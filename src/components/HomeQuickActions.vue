<script setup lang="ts">
// The "New" menu: everything a person can start from Home. Wider windows get
// a menu anchored to the button; phones get the same list as a bottom sheet.
import { computed, nextTick, onMounted, onUnmounted, ref } from 'vue'
import { useAccountStatus } from '@/composables/useAccountStatus'
import { usePhoneLayout } from '@/composables/usePhoneLayout'
import { AppButton, AppModal } from '@/components/ui'

const props = defineProps<{ teaching?: boolean; compact?: boolean }>()
const { status } = useAccountStatus()
const open = ref(false)
const root = ref<HTMLElement | null>(null)
const trigger = ref<InstanceType<typeof AppButton> | null>(null)
const menu = ref<HTMLElement | null>(null)

const phone = usePhoneLayout()

interface Item { label: string, to: string, icon: string }
interface Group { title: string | null, items: Item[] }
const DISCUSSION: Item = { label: 'dashboard.quick.items.discussion', to: '/discussions/new', icon: 'M4 5h16v12H9l-5 4z M8 9h8m-8 4h5' }
const groups = computed<Group[]>(() => {
  const account = status.value
  if (!account || account.activation_state !== 'active' || account.reopen_after_activation) return []
  if (props.teaching) {
    if (!account.roles.includes('instructor')) return []
    return [
      { title: 'dashboard.quick.groups.create', items: [
        { label: 'dashboard.quick.items.course', to: '/instructor/composer/new?kind=course', icon: 'M3 4q5-2 9 1 4-3 9-1v15q-5-2-9 1-4-3-9-1z M12 5v15' },
        { label: 'dashboard.quick.items.tutorial', to: '/instructor/composer/new?kind=tutorial', icon: 'M3 5h18v14H3z M10 9l5 3-5 3z' },
        { label: 'dashboard.quick.items.classroom', to: '/classrooms?action=create', icon: 'M3 4h18v13H3z M8 21h8m-4-4v4 M9 10h6m-3-3v6' },
      ] },
      { title: 'dashboard.quick.groups.schedule', items: [
        { label: 'dashboard.quick.items.tutoringSession', to: '/tutoring?action=plan', icon: 'M3 5h18v16H3z M3 10h18M7 3v4m10-4v4 M8 15h3' },
        DISCUSSION,
        { label: 'dashboard.quick.items.proposal', to: '/discussions/new?template=proposal', icon: 'M3 9l9-6 9 6z M6 12v6m6-6v6m6-6v6 M3 21h18' },
      ] },
    ]
  }
  return [{ title: null, items: [
    { label: 'dashboard.quick.items.goal', to: '/goals?add=1', icon: 'M12 3a9 9 0 1 0 9 9 M12 8a4 4 0 1 0 4 4 M12 12l9-9m-5 0h5v5' },
    { label: 'dashboard.quick.items.joinClassroom', to: '/classrooms', icon: 'M3 4h18v13H3z M8 21h8m-4-4v4' },
    { label: 'dashboard.quick.items.joinTutoring', to: '/tutoring?action=join', icon: 'M3 6h12v12H3z M15 10l6-4v12l-6-4z' },
    DISCUSSION,
  ] }]
})

function menuItems(): HTMLElement[] {
  return [...(menu.value?.querySelectorAll<HTMLElement>('[role="menuitem"]') ?? [])]
}
function triggerEl(): HTMLElement | null {
  const el: unknown = trigger.value?.$el
  return el instanceof HTMLElement ? el : null
}
async function toggle() {
  open.value = !open.value
  if (open.value && !phone.value) {
    await nextTick()
    menuItems()[0]?.focus()
  }
}
function close(refocus: boolean) {
  open.value = false
  if (refocus) triggerEl()?.focus()
}
function onMenuKey(e: KeyboardEvent) {
  const items = menuItems()
  const at = items.indexOf(document.activeElement as HTMLElement)
  if (e.key === 'Escape') {
    e.preventDefault()
    close(true)
  } else if (e.key === 'ArrowDown' || e.key === 'ArrowUp') {
    e.preventDefault()
    const step = e.key === 'ArrowDown' ? 1 : -1
    items[(at + step + items.length) % items.length]?.focus()
  } else if (e.key === 'Home' || e.key === 'End') {
    e.preventDefault()
    items[e.key === 'Home' ? 0 : items.length - 1]?.focus()
  } else if (e.key === 'Tab') {
    close(false)
  }
}
function onOutside(e: PointerEvent) {
  if (open.value && !phone.value && root.value && !root.value.contains(e.target as Node)) close(false)
}
onMounted(() => document.addEventListener('pointerdown', onOutside))
onUnmounted(() => document.removeEventListener('pointerdown', onOutside))
</script>

<template>
  <div v-if="groups.length" ref="root" class="relative">
    <AppButton
      ref="trigger"
      size="sm"
      :icon="compact"
      :aria-label="$t('dashboard.quick.new')"
      :class="{ 'min-w-11': compact }"
      class="min-h-11 md:min-h-10"
      data-testid="quick-actions"
      data-tour="new"
      :aria-haspopup="phone ? 'dialog' : 'menu'"
      :aria-expanded="open"
      :aria-controls="open && !phone ? 'home-new-menu' : undefined"
      @click="toggle"
    >
      <svg class="size-4" aria-hidden="true" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2.2" stroke-linecap="round"><path d="M12 5v14M5 12h14" /></svg>
      <template v-if="!compact">{{ $t('dashboard.quick.new') }}</template>
      <svg v-if="!compact" class="size-3.5 opacity-80 transition-transform duration-(--duration-base) ease-(--ease-settle)" :class="{ 'rotate-180': open }" aria-hidden="true" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2.5" stroke-linecap="round" stroke-linejoin="round"><path d="M6 9l6 6 6-6" /></svg>
    </AppButton>
    <Transition name="motion-pop">
      <div
        v-if="open && !phone"
        id="home-new-menu"
        ref="menu"
        role="menu"
        :aria-label="$t('dashboard.quick.new')"
        data-testid="home-new-menu"
        class="absolute end-0 top-full z-50 mt-2 w-60 origin-top-right rounded-xl border border-border bg-card p-1.5 shadow-lg"
        @keydown="onMenuKey"
      >
        <template v-for="(group, gi) in groups" :key="gi">
          <p v-if="group.title" class="px-2.5 pb-1 text-[0.6875rem] font-semibold uppercase tracking-wide text-muted-foreground" :class="gi ? 'mt-1 border-t border-border pt-2.5' : 'pt-1.5'" aria-hidden="true">{{ $t(group.title) }}</p>
          <RouterLink
            v-for="item in group.items"
            :key="item.to"
            :to="item.to"
            role="menuitem"
            tabindex="-1"
            class="flex min-h-10 items-center gap-3 rounded-lg px-2.5 py-1.5 text-sm text-foreground outline-none hover:bg-muted focus-visible:bg-muted"
            @click="close(false)"
          >
            <span class="grid size-7 shrink-0 place-items-center rounded-lg bg-primary/10 text-primary">
              <svg class="size-4" aria-hidden="true" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linejoin="round" stroke-linecap="round"><path :d="item.icon" /></svg>
            </span>
            {{ $t(item.label) }}
          </RouterLink>
        </template>
      </div>
    </Transition>
    <AppModal :open="open && phone" phone-sheet :title="$t('dashboard.quick.new')" @close="close(true)">
      <template v-for="(group, gi) in groups" :key="gi">
        <h3 v-if="group.title" class="mb-1.5 text-xs font-semibold uppercase tracking-wide text-muted-foreground" :class="gi ? 'mt-4' : ''">{{ $t(group.title) }}</h3>
        <div class="grid gap-1">
          <RouterLink
            v-for="item in group.items"
            :key="item.to"
            :to="item.to"
            class="pressable flex min-h-12 items-center gap-3 rounded-xl px-2 text-[0.9375rem] font-medium text-foreground hover:bg-muted"
            @click="close(false)"
          >
            <span class="grid size-9 shrink-0 place-items-center rounded-xl bg-primary/10 text-primary">
              <svg class="size-5" aria-hidden="true" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.7" stroke-linejoin="round" stroke-linecap="round"><path :d="item.icon" /></svg>
            </span>
            {{ $t(item.label) }}
          </RouterLink>
        </div>
      </template>
    </AppModal>
  </div>
</template>
