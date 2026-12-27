<script setup lang="ts">
// First login opens a choice of permitted modes. Later modes get a quiet
// invitation, and Help can replay the current tour from any page.
import { computed, nextTick, onBeforeUnmount, ref, watch } from 'vue'
import { useRoute, useRouter } from 'vue-router'
import { useI18n } from 'vue-i18n'
import { useAccountStatus } from '@/composables/useAccountStatus'
import { useProfiles } from '@/composables/useProfiles'
import { useMode, type AppMode } from '@/composables/useMode'
import { useGuidanceSeen } from '@/composables/useGuidanceSeen'
import { usePhoneShell } from '@/composables/usePhoneLayout'
import { useTourRequest } from '@/composables/useTourRequest'
import { useArrival } from '@/composables/useArrival'
import AppModal from '@/components/ui/AppModal.vue'
import AppButton from '@/components/ui/AppButton.vue'
import PresenceTourPanel from '@/components/layout/PresenceTourPanel.vue'

const props = defineProps<{ landing?: boolean; manualOnly?: boolean }>()
const route = useRoute()
const router = useRouter()
const { t, locale } = useI18n()
const { status } = useAccountStatus()
const { activeProfile, isLockBlocked } = useProfiles()
const { mode, availableModes, setMode } = useMode()
const guidance = useGuidanceSeen()
const phone = usePhoneShell()
const tourRequest = useTourRequest()
const arrival = useArrival()

const profile = computed(() => {
  const p = activeProfile.value
  const account = status.value
  return p && !p.local_child && !isLockBlocked.value && account?.activation_state === 'active'
    && !account.reopen_after_activation ? p.id : null
})

/** A stop: the control it outlines, and the copy under `common.tour.stops.<copy>`. */
interface Stop { id: string; target: string; copy: string; /** A stop that asks for choices. */ panel?: 'learner' | 'guardian' }
const TOUR_HOME: Record<AppMode, string> = { learner: '/home', instructor: '/instructor', guardian: '/guardian' }
const tab = (id: string) => `[data-testid="mobile-tab-${id}"]`
const nav = (id: string) => `[data-tour="nav-${id}"]`
const PROFILE = '[data-tour="profile-menu"]'
const SWITCH = '[data-tour="mode-switch"]'
const CHILD_CARD = '[data-tour="child-cards"]'
const WORKSPACE: Stop = { id: 'workspace', target: '[data-tour="workspace"]', copy: 'workspace' }
// The learner's online status stop rings their own avatar, which carries their dot.
const PRESENCE: Stop = { id: 'presence', target: PROFILE, copy: 'learnerPresence', panel: 'learner' }

function stopsFor(tourMode: AppMode, onPhone: boolean, modes: readonly AppMode[]): Stop[] {
  if (tourMode === 'instructor') {
    const head: Stop[] = [{ id: 'new', target: '[data-tour="new"]', copy: 'instructorNew' }]
    return onPhone
      ? [...head,
          { id: 'courses', target: tab('instructor-courses'), copy: 'instructorCourses' },
          { id: 'inbox', target: tab('instructor-inbox'), copy: 'instructorInbox' },
          { id: 'more', target: tab('more'), copy: 'instructorMore' },
          { id: 'mode', target: PROFILE, copy: 'instructorProfile' }]
      : [...head,
          { id: 'courses', target: nav('instructor-courses'), copy: 'instructorCourses' },
          { id: 'inbox', target: nav('instructor-inbox'), copy: 'instructorInbox' },
          { id: 'classes', target: '[data-tour="section-classrooms"]', copy: 'instructorClasses' },
          { id: 'mode', target: SWITCH, copy: 'instructorSwitch' }]
  }
  if (tourMode === 'guardian') {
    return onPhone
      ? [{ id: 'children', target: tab('guardian-children'), copy: 'guardianChildren' },
          { id: 'presence', target: tab('guardian-children'), copy: 'guardianPresence', panel: 'guardian' },
          { id: 'planner', target: tab('guardian-family'), copy: 'guardianPlanner' },
          { id: 'alerts', target: tab('guardian-alerts'), copy: 'guardianAlerts' },
          { id: 'mode', target: PROFILE, copy: 'guardianProfile' }]
      : [{ id: 'children', target: nav('guardian-children'), copy: 'guardianChildren' },
          { id: 'presence', target: CHILD_CARD, copy: 'guardianPresence', panel: 'guardian' },
          { id: 'planner', target: '[data-tab="planner"]', copy: 'guardianPlanner' },
          { id: 'alerts', target: '[data-tab="alerts"]', copy: 'guardianAlerts' },
          { id: 'mode', target: SWITCH, copy: 'guardianSwitch' }]
  }
  // Learner: the switch says where it leads, or the last stop is search.
  const other = modes.includes('instructor') ? 'Teach' : modes.includes('guardian') ? 'Family' : null
  const head: Stop[] = [
    { id: 'resume', target: '[data-testid="home-resume"]', copy: 'learnerResume' },
    WORKSPACE,
    { id: 'courses', target: '[data-testid="home-widget-courses"]', copy: 'learnerCourses' },
  ]
  if (onPhone) {
    return [...head,
      { id: 'learn', target: tab('learn'), copy: 'learnerLearn' },
      { id: 'live', target: tab('live'), copy: 'learnerLive' },
      { id: 'ask', target: tab('ask'), copy: 'learnerAsk' },
      { id: 'more', target: tab('more'), copy: 'learnerMore' },
      { id: 'mode', target: PROFILE, copy: `learnerProfile${other ?? ''}` }, PRESENCE]
  }
  return [...head,
    { id: 'skills', target: nav('skills'), copy: 'learnerSkills' },
    { id: 'graph', target: '[data-tour="skill-graph"]', copy: 'learnerGraph' },
    other
      ? { id: 'mode', target: SWITCH, copy: `learnerSwitch${other}` }
      : { id: 'search', target: '.topbar-search', copy: 'learnerSearch' }, PRESENCE]
}

function visible(selector: string): HTMLElement | null {
  for (const el of document.querySelectorAll<HTMLElement>(selector)) {
    const r = el.getBoundingClientRect()
    if (r.width > 0 && r.height > 0) return el
  }
  return null
}

const open = ref(false)
const tourMode = ref<AppMode>('learner')
const stops = ref<Stop[]>([])
const index = ref(0)
/** The mode whose tour is on offer; nothing is dimmed or blocked meanwhile. */
const offer = ref<AppMode | null>(null)
/** Offered already this session, so the card does not come back on every visit. */
const offered = new Set<AppMode>()
const total = computed(() => stops.value.length + 1)
const onConcepts = computed(() => open.value && index.value === stops.value.length)
const current = computed(() => (open.value ? stops.value[index.value] : undefined))
let run = 0

const choices = [
  { mode: 'learner', label: 'nav.mode.learner', icon: 'M12 6c-3-2-6-2-10-1v14c4-1 7-1 10 1 3-2 6-2 10-1V5c-4-1-7-1-10 1Zm0 0v14' },
  { mode: 'guardian', label: 'nav.topbar.guardian', icon: 'M12 22S4 18 4 10V5l8-3 8 3v5c0 8-8 12-8 12ZM8.5 11l2.5 2.5 4.5-5' },
  { mode: 'instructor', label: 'nav.mode.instructor', icon: 'M3 4h18v13H3zM12 17v4m-4 0h8M9 8l6 3-6 3z' },
] as const
const permitted = computed(() => choices.filter(choice => availableModes.value.includes(choice.mode)))
const choosing = ref(false)
const starting = ref<AppMode | null>(null)
const failed = ref(false)

function start() { return begin(mode.value) }

async function begin(which: AppMode) {
  if (!profile.value || starting.value || !availableModes.value.includes(which)) return
  const ticket = ++run
  starting.value = which
  failed.value = false
  try {
    if (which !== mode.value) await setMode(which)
    if (ticket !== run) return
    if (mode.value !== which) throw new Error('Mode unavailable')
    const navigating = route.path !== TOUR_HOME[which]
    if (navigating) await router.push(TOUR_HOME[which])
    if (ticket !== run) return
    if (route.path !== TOUR_HOME[which]) throw new Error('Tour home unavailable')
    arrival.end()
    // Mount the destination, never wait for optional cards or network data.
    await nextTick()
    if (navigating) await new Promise(requestAnimationFrame)
    if (ticket !== run) return
    const candidates = stopsFor(which, phone.value, availableModes.value)
    stops.value = candidates.filter(stop => visible(stop.target))
    tourMode.value = which
    offered.add(which)
    offer.value = null
    choosing.value = false
    index.value = 0
    open.value = true
  } catch {
    if (ticket === run) {
      failed.value = true
      choosing.value = true
      offer.value = null
    }
  } finally {
    if (ticket === run) starting.value = null
  }
}
defineExpose({ start })

function close() {
  run++
  if (!open.value) return
  open.value = false
  if (profile.value) guidance.mark(tourMode.value)
}
function cancel() {
  run++
  starting.value = null
  choosing.value = false
  failed.value = false
  offer.value = null
  open.value = false
}
watch(profile, () => {
  cancel()
  offered.clear()
}, { flush: 'sync' })
watch(mode, which => {
  if (starting.value === which) return
  if (open.value) close()
  cancel()
}, { flush: 'sync' })
watch(tourRequest.requests, () => { if (!props.manualOnly) void start() })
watch([profile, mode, () => guidance.has(mode.value), () => props.landing], ([id, which, seen, landing]) => {
  if (props.manualOnly || !id || seen !== false || !landing || offered.has(which) || starting.value || open.value) return
  offered.add(which)
  if (choices.some(choice => guidance.has(choice.mode))) offer.value = which
  else choosing.value = true
}, { immediate: true })

function decline() {
  if (profile.value && (offer.value || choosing.value)) guidance.mark(offer.value ?? mode.value)
  cancel()
}

function next() {
  if (onConcepts.value) return close()
  // Include cards that loaded during the tour, without moving the current
  // spotlight or repeating a stop. No polling while the user reads.
  const visited = stops.value.slice(0, index.value + 1)
  const remaining = stopsFor(tourMode.value, phone.value, availableModes.value)
    .filter(stop => !visited.some(past => past.id === stop.id) && visible(stop.target))
  stops.value = [...visited, ...remaining]
  index.value++
}
const back = () => { if (index.value > 0) index.value-- }

// ---- geometry ----
interface Rect { x: number; y: number; w: number; h: number }
type Side = 'top' | 'bottom' | 'left' | 'right'
const hole = ref<Rect | null>(null)
const card = ref<HTMLElement | null>(null)
const nextButton = ref<InstanceType<typeof AppButton> | null>(null)
const cardPos = ref<{ x: number; y: number; side: Side; arrow: number }>({ x: 0, y: 0, side: 'bottom', arrow: 0 })
const PAD = 6
const GAP = 14
const EDGE = 12

function measure() {
  const stop = current.value
  const el = stop && !onConcepts.value ? visible(stop.target) : null
  if (!el) { hole.value = null; return }
  // Small controls may draw outside their box (the raised Ask disc), so take their parts too.
  let { left, top, right, bottom } = el.getBoundingClientRect()
  const parts = el.querySelectorAll('*')
  if (parts.length < 20) {
    for (const part of parts) {
      const r = part.getBoundingClientRect()
      if (!r.width || !r.height) continue
      left = Math.min(left, r.left); top = Math.min(top, r.top)
      right = Math.max(right, r.right); bottom = Math.max(bottom, r.bottom)
    }
  }
  const vw = window.innerWidth
  const vh = window.innerHeight
  // Keep the ring inside the window, so a control at the very edge shows a full outline.
  const x0 = Math.max(8, left - PAD)
  const x1 = Math.min(vw - 8, right + PAD)
  const y0 = Math.max(8, top - PAD)
  const y1 = Math.min(vh - 8, bottom + PAD)
  const h: Rect = { x: x0, y: y0, w: x1 - x0, h: y1 - y0 }
  hole.value = h
  const c = card.value?.getBoundingClientRect()
  const cw = c?.width || 300
  const ch = c?.height || 180
  const fits: Record<Side, boolean> = {
    right: h.x + h.w + GAP + cw <= vw - EDGE,
    left: h.x - GAP - cw >= EDGE,
    bottom: h.y + h.h + GAP + ch <= vh - EDGE,
    top: h.y - GAP - ch >= EDGE,
  }
  const rtl = document.documentElement.dir === 'rtl'
  const inline: Side[] = rtl ? ['left', 'right'] : ['right', 'left']
  const order: Side[] = phone.value
    ? ['top', 'bottom']
    : h.w > vw * 0.5 ? ['bottom', 'top', ...inline] : [inline[0]!, 'bottom', inline[1]!, 'top']
  const side = order.find(s => fits[s]) ?? 'bottom'
  const clamp = (v: number, lo: number, hi: number) => Math.min(Math.max(v, lo), Math.max(lo, hi))
  let x: number
  let y: number
  let arrow: number
  if (side === 'right' || side === 'left') {
    x = side === 'right' ? h.x + h.w + GAP : h.x - GAP - cw
    y = clamp(h.y + h.h / 2 - 40, EDGE, vh - EDGE - ch)
    arrow = clamp(h.y + h.h / 2 - y, 18, ch - 18)
  } else {
    y = side === 'bottom' ? h.y + h.h + GAP : h.y - GAP - ch
    // A tall stop that fits neither side stays on screen (it may cover the ring's edge).
    if (!fits[side]) y = clamp(y, EDGE, vh - EDGE - ch)
    x = clamp(h.x + h.w / 2 - cw / 2, EDGE, vw - EDGE - cw)
    arrow = clamp(h.x + h.w / 2 - x, 18, cw - 18)
  }
  cardPos.value = { x, y, side, arrow }
}

/** Brings the stop's control into its own scroller's view (the page, or the sidebar's nav). */
function reveal(el: HTMLElement) {
  let scroller = el.parentElement
  while (scroller && !/(auto|scroll)/.test(getComputedStyle(scroller).overflowY)) scroller = scroller.parentElement
  if (!scroller) return
  const area = scroller.getBoundingClientRect()
  const r = el.getBoundingClientRect()
  if (r.top >= area.top + 8 && r.bottom <= area.bottom - 8) return
  scroller.scrollTop += r.height > area.height * 0.6
    ? r.top - area.top - 8
    : r.top - area.top - (area.height - r.height) / 2
}

async function focusStop() {
  if (!open.value || onConcepts.value) { hole.value = null; return }
  await nextTick()
  const stop = current.value
  const el = stop ? visible(stop.target) : null
  if (el) reveal(el)
  measure()
  await nextTick()
  // The card's size is known once it has rendered with this stop's copy.
  requestAnimationFrame(() => { measure(); requestAnimationFrame(measure) })
  const nextEl: unknown = nextButton.value?.$el
  if (nextEl instanceof HTMLElement && !card.value?.contains(document.activeElement)) nextEl.focus({ preventScroll: true })
}
watch([open, index, phone, locale], focusStop, { flush: 'post' })

function onMove() { if (open.value && !onConcepts.value) measure() }
function onKey(e: KeyboardEvent) {
  if (!open.value || onConcepts.value) return
  const rtl = document.documentElement.dir === 'rtl'
  if (e.key === 'Escape') { e.preventDefault(); close() }
  else if (e.key === (rtl ? 'ArrowLeft' : 'ArrowRight')) { e.preventDefault(); next() }
  else if (e.key === (rtl ? 'ArrowRight' : 'ArrowLeft')) { e.preventDefault(); back() }
  else if (e.key === 'Tab' && card.value) {
    // Keep focus in the card while the page is dimmed.
    const items = [...card.value.querySelectorAll<HTMLElement>('button')]
    const at = items.indexOf(document.activeElement as HTMLElement)
    e.preventDefault()
    items[(at + (e.shiftKey ? -1 : 1) + items.length) % items.length]?.focus()
  }
}
window.addEventListener('resize', onMove)
document.addEventListener('scroll', onMove, true)
window.addEventListener('keydown', onKey)
onBeforeUnmount(() => {
  run++
  window.removeEventListener('resize', onMove)
  document.removeEventListener('scroll', onMove, true)
  window.removeEventListener('keydown', onKey)
})

const IDEAS = [
  { id: 'credentials', icon: 'M7 3h10v18l-5-3-5 3z M10 8h4m-4 4h4' },
  { id: 'peers', icon: 'M6 6a2 2 0 1 0 0 .01M18 6a2 2 0 1 0 0 .01M12 18a2 2 0 1 0 0 .01M7.5 7.5 11 16.5M16.5 7.5 13 16.5M8 6h8' },
  { id: 'graph', icon: 'M5 18a2 2 0 1 0 0 .01M12 6a2 2 0 1 0 0 .01M19 14a2 2 0 1 0 0 .01M6.5 16.5 10.5 7.5M13.5 7.5l4.3 5' },
] as const
const progress = (n: number) => t('common.tour.progress', { current: n, total: total.value })
</script>

<template>
  <button v-if="manualOnly && profile" class="block text-primary underline min-h-11" @click="tourRequest.request()">{{ $t('common.tour.title') }}</button>
  <AppModal v-if="!manualOnly" :open="choosing && !!profile" :phone-sheet="phone"
    :title="$t(permitted.length > 1 ? 'common.tour.choose' : 'common.tour.title')" max-width="27rem" @close="decline">
    <div class="grid gap-2" data-testid="tour-chooser">
      <button v-for="choice in permitted" :key="choice.mode" type="button"
        :data-testid="`tour-start-${choice.mode}`" :data-modal-initial-focus="choice.mode === mode || undefined"
        class="tour-choice pressable flex w-full items-center gap-3 rounded-xl border border-border p-3 text-start hover:bg-muted"
        :disabled="!!starting" :aria-busy="starting === choice.mode" @click="begin(choice.mode)">
        <span class="grid size-10 shrink-0 place-items-center rounded-xl bg-primary/10 text-primary">
          <svg viewBox="0 0 24 24" fill="none" class="size-5" stroke="currentColor" stroke-width="1.7" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true"><path :d="choice.icon" /></svg>
        </span>
        <span class="min-w-0 flex-1 break-words">
          <strong class="block text-sm font-semibold">{{ $t(choice.label) }}</strong>
          <span class="mt-0.5 block text-sm leading-relaxed text-muted-foreground">{{ $t(`common.tour.offer.${choice.mode}`) }}</span>
        </span>
        <svg v-if="starting !== choice.mode" class="size-4 shrink-0 text-muted-foreground rtl:rotate-180" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" aria-hidden="true"><path d="m9 6 6 6-6 6" /></svg>
        <span v-else class="text-xs" role="status">{{ $t('common.actions.loading') }}</span>
      </button>
      <p v-if="failed" role="alert" class="text-sm text-destructive">{{ $t('common.tour.failed') }}</p>
    </div>
    <template #footer>
      <div class="flex flex-wrap items-center justify-between gap-2">
        <span class="text-sm text-muted-foreground">{{ $t('common.tour.concepts.again') }}</span>
        <button type="button" class="pressable min-h-11 rounded-lg px-3 text-sm font-medium hover:bg-muted" data-testid="tour-dismiss" @click="decline">{{ $t('common.tour.skip') }}</button>
      </div>
    </template>
  </AppModal>
  <Teleport v-if="!manualOnly" to="body">
    <section v-if="offer && !open && !!profile && landing" class="tour-offer" aria-labelledby="tour-offer-title" data-testid="tour-offer">
      <h2 id="tour-offer-title" class="text-base font-semibold text-foreground">{{ $t('common.tour.offer.title') }}</h2>
      <p class="mt-1 text-sm leading-relaxed text-muted-foreground">{{ $t(`common.tour.offer.${offer}`) }}</p>
      <div class="mt-3 flex items-center justify-end gap-1">
        <button type="button" class="min-h-11 rounded-lg px-3 text-sm font-medium text-muted-foreground hover:text-foreground" data-testid="tour-offer-later" @click="decline">{{ $t('common.tour.offer.later') }}</button>
        <AppButton size="sm" class="min-h-11 px-4" :disabled="!!starting" data-testid="tour-offer-start" @click="start">{{ $t('common.tour.offer.start') }}</AppButton>
      </div>
    </section>
    <div v-if="open && !!profile && current" class="tour-layer" data-testid="tour-layer">
      <svg class="tour-dim" aria-hidden="true">
        <defs>
          <mask id="tour-mask">
            <rect width="100%" height="100%" fill="white" />
            <rect v-if="hole" class="tour-cut" :x="hole.x" :y="hole.y" :width="hole.w" :height="hole.h" rx="14" fill="black" />
          </mask>
        </defs>
        <rect width="100%" height="100%" class="tour-scrim" mask="url(#tour-mask)" />
      </svg>
      <div v-if="hole" class="tour-hole" :style="{ left: `${hole.x}px`, top: `${hole.y}px`, width: `${hole.w}px`, height: `${hole.h}px` }" aria-hidden="true" />
      <div
        ref="card"
        class="tour-card"
        :class="[`tour-card--${cardPos.side}`, { 'tour-card--phone': phone, 'tour-card--wide': current.panel }]"
        role="dialog"
        aria-modal="true"
        :aria-labelledby="`tour-title-${current.id}`"
        :aria-describedby="`tour-body-${current.id}`"
        data-testid="tour-card"
        :style="{ left: `${cardPos.x}px`, top: `${cardPos.y}px`, '--arrow': `${cardPos.arrow}px`, visibility: hole ? 'visible' : 'hidden' }"
      >
        <span class="tour-arrow" aria-hidden="true" />
        <div class="flex items-center justify-between gap-3">
          <p class="text-xs font-medium text-muted-foreground tabular-nums">{{ progress(index + 1) }}</p>
          <div class="flex gap-1" aria-hidden="true">
            <span
              v-for="i in total"
              :key="i"
              class="tour-dot h-1.5 rounded-full"
              :class="i - 1 === index ? 'w-4 bg-primary' : i - 1 < index ? 'w-1.5 bg-primary/50' : 'w-1.5 bg-muted-foreground/25'"
            />
          </div>
        </div>
        <div aria-live="polite">
          <h2 :id="`tour-title-${current.id}`" class="mt-2 font-serif text-lg font-semibold leading-snug text-foreground">{{ $t(`common.tour.stops.${current.copy}.title`) }}</h2>
          <p :id="`tour-body-${current.id}`" class="mt-1 text-sm leading-relaxed text-muted-foreground">{{ $t(`common.tour.stops.${current.copy}.body`) }}</p>
        </div>
        <PresenceTourPanel v-if="current.panel" :kind="current.panel" />
        <div class="mt-3 flex items-center justify-between gap-2">
          <button type="button" class="min-h-10 text-sm text-muted-foreground hover:text-foreground" data-testid="tour-skip" @click="close">{{ $t('common.tour.skip') }}</button>
          <div class="flex items-center gap-1">
            <button v-if="index" type="button" class="min-h-10 rounded-lg px-3 text-sm font-medium text-foreground hover:bg-muted" data-testid="tour-back" @click="back">{{ $t('common.actions.back') }}</button>
            <AppButton ref="nextButton" size="sm" class="min-h-10 px-4" data-testid="tour-next" @click="next">{{ $t('common.actions.next') }}</AppButton>
          </div>
        </div>
      </div>
    </div>
  </Teleport>
  <AppModal v-if="!manualOnly" :open="onConcepts && !!profile" max-width="44rem" phone-sheet @close="close">
    <template #header>
      <div>
        <p class="text-xs font-medium text-muted-foreground tabular-nums">{{ progress(total) }}</p>
        <h2 class="mt-1 font-serif text-xl font-semibold text-foreground">{{ $t('common.tour.concepts.title') }}</h2>
      </div>
    </template>
    <div class="grid gap-3 sm:grid-cols-3" data-testid="tour-concepts">
      <div v-for="idea in IDEAS" :key="idea.id" class="flex gap-3 rounded-xl border border-border bg-background/60 p-3 sm:block sm:p-4">
        <span class="grid size-10 shrink-0 place-items-center rounded-xl bg-primary/10 text-primary">
          <svg class="size-5" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.7" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true"><path :d="idea.icon" /></svg>
        </span>
        <div>
          <h3 class="text-[0.9375rem] font-semibold text-foreground sm:mt-3">{{ $t(`common.tour.concepts.${idea.id}.title`) }}</h3>
          <p class="mt-1 text-sm leading-relaxed text-muted-foreground">{{ $t(`common.tour.concepts.${idea.id}.body`) }}</p>
        </div>
      </div>
    </div>
    <p class="mt-4 flex items-start gap-2 rounded-lg bg-warning/10 px-3 py-2 text-sm text-foreground">
      <svg class="mt-0.5 size-4 shrink-0 text-warning-text" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" aria-hidden="true"><path d="M12 9v4m0 4h.01M10.3 3.9 2 18a2 2 0 0 0 1.7 3h16.6a2 2 0 0 0 1.7-3L13.7 3.9a2 2 0 0 0-3.4 0z" /></svg>
      <span>{{ $t('common.tour.concepts.backup') }}</span>
    </p>
    <template #footer>
      <div class="flex flex-wrap items-center justify-between gap-2">
        <span class="text-sm text-muted-foreground">{{ $t('common.tour.concepts.again') }}</span>
        <div class="flex items-center gap-1">
          <button v-if="stops.length" type="button" class="min-h-11 rounded-lg px-3 text-sm font-medium text-foreground hover:bg-muted" data-testid="tour-back" @click="back">{{ $t('common.actions.back') }}</button>
          <AppButton size="sm" class="min-h-11 px-5" data-testid="tour-done" @click="close">{{ $t('common.tour.concepts.done') }}</AppButton>
        </div>
      </div>
    </template>
  </AppModal>
</template>

<style scoped>
.tour-choice:focus-visible {
  outline-offset: -2px;
  box-shadow: none;
  background: color-mix(in srgb, var(--app-primary) 6%, var(--app-card));
}
.tour-offer {
  position: fixed;
  z-index: 40;
  inset-block-end: 2.75rem;
  inset-inline-end: 1rem;
  width: 19rem;
  max-width: calc(100vw - 24px);
  padding: 1rem 1rem 0.75rem;
  border: 1px solid var(--app-border);
  border-radius: 1rem;
  background: var(--app-card);
  box-shadow: 0 18px 48px rgb(0 0 0 / 0.28), 0 2px 6px rgb(0 0 0 / 0.12);
}
@media (max-width: 767px) {
  .tour-offer { inset-inline: 12px; width: auto; inset-block-end: calc(3.875rem + var(--sab, env(safe-area-inset-bottom, 0px))); }
}
.tour-layer { position: fixed; inset: 0; z-index: 90; }
.tour-dim { position: absolute; inset: 0; width: 100%; height: 100%; }
.tour-scrim { fill: rgb(15 23 42 / 0.5); }
:root.dark .tour-scrim { fill: rgb(0 0 0 / 0.62); }
.tour-cut {
  transition-property: x, y, width, height;
  transition-duration: var(--duration-base);
  transition-timing-function: var(--ease-settle);
}
.tour-hole {
  position: absolute;
  border-radius: 14px;
  pointer-events: none;
  box-shadow: 0 0 0 2px var(--app-primary), 0 0 0 6px color-mix(in srgb, var(--app-primary) 28%, transparent);
  transition-property: left, top, width, height;
  transition-duration: var(--duration-base);
  transition-timing-function: var(--ease-settle);
}
.tour-card {
  position: absolute;
  width: 19rem;
  max-width: calc(100vw - 24px);
  padding: 1rem 1rem 0.75rem;
  border: 1px solid var(--app-border);
  border-radius: 1rem;
  background: var(--app-card);
  box-shadow: 0 18px 48px rgb(0 0 0 / 0.28), 0 2px 6px rgb(0 0 0 / 0.12);
  transition-property: left, top;
  transition-duration: var(--duration-base);
  transition-timing-function: var(--ease-settle);
}
.tour-card--wide { width: 25rem; max-height: calc(100dvh - 24px); overflow-y: auto; }
.tour-card--phone { width: calc(100vw - 24px); }
.tour-dot {
  transition-property: width, background-color;
  transition-duration: var(--duration-base);
}
.tour-arrow {
  position: absolute;
  width: 12px;
  height: 12px;
  background: var(--app-card);
  border: 1px solid var(--app-border);
  transform: rotate(45deg);
}
.tour-card--right .tour-arrow { left: -7px; top: calc(var(--arrow) - 6px); border-top: 0; border-right: 0; }
.tour-card--left .tour-arrow { right: -7px; top: calc(var(--arrow) - 6px); border-bottom: 0; border-left: 0; }
.tour-card--bottom .tour-arrow { top: -7px; left: calc(var(--arrow) - 6px); border-bottom: 0; border-right: 0; }
.tour-card--top .tour-arrow { bottom: -7px; left: calc(var(--arrow) - 6px); border-top: 0; border-left: 0; }
</style>
