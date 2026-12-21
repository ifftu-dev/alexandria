<script setup lang="ts">
import { computed, onBeforeUnmount, ref, watch } from 'vue'
import { useI18n } from 'vue-i18n'
import { AppButton, AppBadge } from '@/components/ui'
import { useNavigationDrag, type DragRow, type Placement } from './useNavigationDrag'
import { onProfileLocked } from '@/composables/useProfiles'
import { getProfileSessionToken } from '@/composables/profileSession'
import {
  DEFAULT_DESKTOP_SECTIONS,
  hasAskTab,
  mobileTabMax,
  MOBILE_TAB_MIN,
  TOPBAR_PIN_MAX,
  defaultDesktopSidebarOrderForRole,
  defaultMobileTabsForRole,
  getDestination,
  normalizeDesktopLayout,
  normalizeMobileTabs,
  permittedDestinations,
  useNavigationLayout,
  type DesktopRoleLayout,
  type DesktopSectionId,
  type NavDestination,
  type NavDestinationId,
  type NavSurfaceRole,
} from '@/composables/useNavigationLayout'

const props = defineProps<{ mobileOnly?: boolean; includeMobileLanding?: boolean }>()
const { t } = useI18n()
const nav = useNavigationLayout()
const showLanding = computed(() => !props.mobileOnly || props.includeMobileLanding)

// Allow editing any role the user actually holds (defaults to activeRole).
const availableRoles = computed<NavSurfaceRole[]>(() => {
  const roles: NavSurfaceRole[] = ['learner']
  if (nav.isInstructor.value) roles.push('instructor')
  if (nav.isParent.value) roles.push('guardian')
  return roles
})

const editingRole = ref<NavSurfaceRole>(nav.activeRole.value)

interface DraftState {
  mobileTabs: NavDestinationId[]
  desktop: DesktopRoleLayout
  topBarPinned: NavDestinationId[]
  landingPage: string
}

function cloneDraft(d: DraftState): DraftState {
  return {
    mobileTabs: [...d.mobileTabs],
    desktop: {
      order: [...d.desktop.order],
      hidden: [...d.desktop.hidden],
      sections: [...d.desktop.sections],
      hiddenSections: [...d.desktop.hiddenSections],
    },
    topBarPinned: [...d.topBarPinned],
    landingPage: d.landingPage,
  }
}

/** Always read the actual persisted config for `role` (active or inactive). */
function snapshotCurrent(role: NavSurfaceRole): DraftState {
  const desktop = nav.getDesktopLayoutForRole(role)
  return {
    mobileTabs: [...nav.getMobileTabsForRole(role)],
    desktop: {
      order: [...desktop.order],
      hidden: [...desktop.hidden],
      sections: [...desktop.sections],
      hiddenSections: [...desktop.hiddenSections],
    },
    topBarPinned: [...nav.getTopBarPinnedForRole(role)],
    landingPage: nav.getLandingPageForRole(role),
  }
}

const draft = ref<DraftState>(snapshotCurrent(editingRole.value))
const previousSavedByRole = ref<Partial<Record<NavSurfaceRole, DraftState>>>({})
const saving = ref(false)
const savedNotice = ref(false)
const saveError = ref('')

const isDirty = computed(() => {
  const current = snapshotCurrent(editingRole.value)
  if (props.mobileOnly) {
    return (showLanding.value && draft.value.landingPage !== current.landingPage) ||
      JSON.stringify(draft.value.mobileTabs) !== JSON.stringify(current.mobileTabs)
  }
  return JSON.stringify(draft.value) !== JSON.stringify(current)
})

const previousSavedForRole = computed<DraftState | null>(
  () => previousSavedByRole.value[editingRole.value] ?? null,
)

// When switching active role externally, follow it only if the user doesn't have unsaved edits.
watch(nav.activeRole, (role) => {
  if (!saving.value && !isDirty.value) {
    editingRole.value = role
  }
})

// Switching the role tab in the editor loads that role's actual saved config.
watch(editingRole, (role) => {
  cancelPointerDrag()
  draft.value = snapshotCurrent(role)
  savedNotice.value = false
  saveError.value = ''
})

// Compare with the previous snapshot: when hydration completes the new
// store value already differs from a clean, initially default draft.
watch(() => snapshotCurrent(editingRole.value), (current, previous) => {
  if (saving.value) return
  for (const key of Object.keys(current) as (keyof DraftState)[]) {
    if (JSON.stringify(draft.value[key]) === JSON.stringify(previous[key])) {
      Object.assign(draft.value, { [key]: current[key] })
    }
  }
})
watch(isDirty, dirty => { if (dirty) savedNotice.value = false })
watch(savedNotice, (visible, _, onCleanup) => {
  if (!visible) return
  const timeout = setTimeout(() => { savedNotice.value = false }, 5000)
  onCleanup(() => clearTimeout(timeout))
})

const unsubscribe = onProfileLocked(() => {
  cancelPointerDrag()
  previousSavedByRole.value = {}
  savedNotice.value = false
  saveError.value = ''
})
onBeforeUnmount(() => unsubscribe?.())

const rolePermitted = computed<NavDestination[]>(() =>
  permittedDestinations(editingRole.value, nav.isInstructor.value),
)

const activeMobileDestinations = computed<NavDestination[]>(() =>
  draft.value.mobileTabs
    .map((id) => getDestination(id))
    .filter((d): d is NavDestination => Boolean(d)),
)

const availableMobileDestinations = computed<NavDestination[]>(() => {
  const activeSet = new Set(draft.value.mobileTabs)
  return rolePermitted.value.filter((d) => d.id !== 'more' && !activeSet.has(d.id))
})

const canAddMobileTab = computed(() => draft.value.mobileTabs.length < mobileTabMax(hasAskTab(editingRole.value, nav.askTabChosen.value)))
const canRemoveMobileTab = computed(() => draft.value.mobileTabs.length > MOBILE_TAB_MIN)

function moveMobileTab(id: NavDestinationId, delta: -1 | 1) {
  if (id === 'more') return
  const list = [...draft.value.mobileTabs]
  const idx = list.indexOf(id)
  if (idx < 0) return
  const target = idx + delta
  // Keep `more` locked at the last index.
  if (target < 0 || target >= list.length - 1) return
  list.splice(idx, 1)
  list.splice(target, 0, id)
  draft.value.mobileTabs = normalizeMobileTabs(list, editingRole.value, nav.isInstructor.value, nav.askTabChosen.value)
}

function addMobileTab(id: NavDestinationId) {
  if (!canAddMobileTab.value || id === 'more' || draft.value.mobileTabs.includes(id)) return
  const withoutMore = draft.value.mobileTabs.filter((x) => x !== 'more')
  withoutMore.push(id)
  draft.value.mobileTabs = normalizeMobileTabs([...withoutMore, 'more'], editingRole.value, nav.isInstructor.value, nav.askTabChosen.value)
}

function swapMobileTab(incomingId: NavDestinationId, targetActiveId: NavDestinationId) {
  if (incomingId === 'more' || targetActiveId === 'more') return
  if (draft.value.mobileTabs.includes(incomingId)) return
  const list = [...draft.value.mobileTabs]
  const idx = list.indexOf(targetActiveId)
  if (idx < 0) return
  list[idx] = incomingId
  draft.value.mobileTabs = normalizeMobileTabs(list, editingRole.value, nav.isInstructor.value, nav.askTabChosen.value)
}

function removeMobileTab(id: NavDestinationId) {
  if (!canRemoveMobileTab.value || id === 'more') return
  const next = draft.value.mobileTabs.filter((x) => x !== id)
  draft.value.mobileTabs = normalizeMobileTabs(next, editingRole.value, nav.isInstructor.value, nav.askTabChosen.value)
}

function placement(source: DragRow, target: DragRow, after: boolean): Placement | null {
  if (source.list === target.list && source.id === target.id) return null
  if (target.list === 'mobile-available') {
    return source.list === 'mobile-active' && canRemoveMobileTab.value ? { ...target, edge: 'remove' } : null
  }
  if (target.list === 'mobile-active') {
    if (source.list !== 'mobile-active' && source.list !== 'mobile-available') return null
    if (source.list === 'mobile-available' && !canAddMobileTab.value) {
      return target.id && target.id !== 'more' ? { ...target, edge: 'swap' } : null
    }
    if (!target.id || target.id === 'more') return { ...target, id: 'more', edge: 'before' }
  } else if (target.list !== source.list) return null
  return { ...target, edge: after ? 'after' : 'before' }
}

function insertAtEdge<T extends string>(items: T[], id: T, target: Placement) {
  const next = items.filter(item => item !== id)
  const index = next.findIndex(item => item === target.id)
  if (index < 0) return items
  next.splice(index + Number(target.edge === 'after'), 0, id)
  return next
}

function applyDrop(source: DragRow, target: Placement) {
  if (saving.value) return
  if (source.list === 'desktop-section') {
    const sections = draft.value.desktop.sections
    const section = sections.find(sec => sec === source.id)
    if (section) draft.value.desktop.sections = insertAtEdge(sections, section, target)
    return
  }
  const id = rolePermitted.value.find(dest => dest.id === source.id)?.id
  if (!id || id === 'more') return
  if (target.list === 'desktop-item') {
    draft.value.desktop.order = insertAtEdge(draft.value.desktop.order, id, target)
  } else if (target.edge === 'remove') {
    removeMobileTab(id)
  } else if (target.edge === 'swap') {
    const outgoing = draft.value.mobileTabs.find(tab => tab === target.id)
    if (outgoing) swapMobileTab(id, outgoing)
  } else {
    draft.value.mobileTabs = insertAtEdge(draft.value.mobileTabs, id, target)
  }
}

const { begin, cancel: cancelPointerDrag, state: dragState, preview, rowStyle } = useNavigationDrag(placement, applyDrop)

// Desktop sidebar helpers
const desktopOrderDestinations = computed<NavDestination[]>(() =>
  draft.value.desktop.order
    .map((id) => getDestination(id))
    .filter((d): d is NavDestination => Boolean(d)),
)

const desktopGroups = computed(() => [
  {
    kind: 'desktop-item' as const,
    prefix: 'desktop',
    title: t('settings.navigation.sidebarItems'),
    rows: desktopOrderDestinations.value.map(item => ({
      id: item.id, label: t(item.labelKey), icon: item.icon,
      hidden: draft.value.desktop.hidden.includes(item.id),
      toggle: () => toggleHidden(draft.value.desktop.hidden, item.id),
      fixed: false,
      move: (delta: number) => moveRow(draft.value.desktop.order, item.id, delta),
    })),
  },
  {
    kind: 'desktop-section' as const,
    prefix: 'section',
    title: t('settings.navigation.sidebarSections'),
    // The skill graph is pinned below the sidebar list, so it can be hidden but not reordered.
    rows: [
      ...draft.value.desktop.sections.filter(id => id !== 'skill_graph'),
      ...draft.value.desktop.sections.filter(id => id === 'skill_graph'),
    ].map(id => ({
      id, label: sectionLabel(id), icon: getDestination(id === 'skill_graph' ? 'skills' : id)?.icon,
      fixed: id === 'skill_graph',
      hidden: draft.value.desktop.hiddenSections.includes(id),
      toggle: () => toggleHidden(draft.value.desktop.hiddenSections, id),
      move: (delta: number) => {
        const sections = draft.value.desktop.sections
        const movable = sections.filter(sec => sec !== 'skill_graph')
        moveRow(movable, id, delta)
        draft.value.desktop.sections = [...movable, ...sections.filter(sec => sec === 'skill_graph')]
      },
    })),
  },
])

const liftedIcon = computed(() => {
  const row = preview.value?.row
  if (!row) return
  return desktopGroups.value.find(group => group.kind === row.list)?.rows.find(item => item.id === row.id)?.icon
    ?? rolePermitted.value.find(item => item.id === row.id)?.icon
})

function moveRow<T>(rows: T[], id: T, delta: number) {
  const index = rows.indexOf(id)
  const to = index + delta
  if (index < 0 || to < 0 || to >= rows.length) return
  rows.splice(index, 1)
  rows.splice(to, 0, id)
}

function toggleHidden<T>(hidden: T[], id: T) {
  const index = hidden.indexOf(id)
  if (index < 0) hidden.push(id)
  else hidden.splice(index, 1)
}

function sectionLabel(sec: DesktopSectionId): string {
  if (sec === 'tutoring') return t('settings.navigation.sectionTutoring')
  if (sec === 'classrooms') return t('settings.navigation.sectionClassrooms')
  return t('settings.navigation.sectionSkillGraph')
}

// Top bar pinning helpers
const pinnableDestinations = computed<NavDestination[]>(() =>
  rolePermitted.value.filter((d) => d.supportsTopBarPin),
)

function toggleTopBarPin(id: NavDestinationId) {
  const list = [...draft.value.topBarPinned]
  const idx = list.indexOf(id)
  if (idx >= 0) {
    list.splice(idx, 1)
  } else if (list.length < TOPBAR_PIN_MAX) {
    list.push(id)
  }
  draft.value.topBarPinned = list
}

// Landing page options
const landingOptions = computed<NavDestination[]>(() =>
  rolePermitted.value.filter((d) => d.supportsLanding),
)

async function persistDiff(targetRole: NavSurfaceRole, baseline: DraftState, submission: DraftState) {
  const session = getProfileSessionToken()
  if (JSON.stringify(submission.mobileTabs) !== JSON.stringify(baseline.mobileTabs)) {
    await nav.saveMobileTabsForRole(targetRole, submission.mobileTabs)
    if (session !== getProfileSessionToken()) return false
  }
  if (!props.mobileOnly && JSON.stringify(submission.desktop) !== JSON.stringify(baseline.desktop)) {
    await nav.saveDesktopLayoutForRole(targetRole, submission.desktop)
    if (session !== getProfileSessionToken()) return false
  }
  if (!props.mobileOnly && JSON.stringify(submission.topBarPinned) !== JSON.stringify(baseline.topBarPinned)) {
    await nav.saveTopBarPinnedForRole(targetRole, submission.topBarPinned)
    if (session !== getProfileSessionToken()) return false
  }
  if (showLanding.value && submission.landingPage !== baseline.landingPage) {
    await nav.saveLandingPageForRole(targetRole, submission.landingPage)
    if (session !== getProfileSessionToken()) return false
  }
  return true
}

async function saveAll() {
  const targetRole = editingRole.value
  const baseline = cloneDraft(snapshotCurrent(targetRole))
  const submission = cloneDraft(draft.value)

  saving.value = true
  savedNotice.value = false
  saveError.value = ''
  try {
    const completed = await persistDiff(targetRole, baseline, submission)
    if (!completed) return
    previousSavedByRole.value = { ...previousSavedByRole.value, [targetRole]: baseline }
    if (editingRole.value === targetRole) {
      draft.value = cloneDraft(snapshotCurrent(targetRole))
    }
    savedNotice.value = true
  } catch (err) {
    saveError.value = t('settings.navigation.saveError', {
      msg: err instanceof Error ? err.message : String(err),
    })
  } finally {
    saving.value = false
  }
}

function cancelDraft() {
  draft.value = snapshotCurrent(editingRole.value)
  savedNotice.value = false
  saveError.value = ''
}

async function undoLastSave() {
  const targetRole = editingRole.value
  const prev = previousSavedByRole.value[targetRole]
  if (!prev) return
  const baseline = cloneDraft(snapshotCurrent(targetRole))
  const submission = cloneDraft(prev)

  saving.value = true
  savedNotice.value = false
  saveError.value = ''
  try {
    const completed = await persistDiff(targetRole, baseline, submission)
    if (!completed) return
    const nextMap = { ...previousSavedByRole.value }
    delete nextMap[targetRole]
    previousSavedByRole.value = nextMap
    if (editingRole.value === targetRole) {
      draft.value = cloneDraft(snapshotCurrent(targetRole))
    }
  } catch (err) {
    saveError.value = t('settings.navigation.saveError', {
      msg: err instanceof Error ? err.message : String(err),
    })
  } finally {
    saving.value = false
  }
}

async function resetRoleDefaults() {
  const targetRole = editingRole.value
  const session = getProfileSessionToken()
  const baseline = cloneDraft(snapshotCurrent(targetRole))

  saving.value = true
  savedNotice.value = false
  saveError.value = ''
  try {
    await nav.resetMobileTabsForRole(targetRole)
    if (session !== getProfileSessionToken()) return
    if (!props.mobileOnly) {
      await nav.resetDesktopLayoutForRole(targetRole)
      if (session !== getProfileSessionToken()) return
      await nav.resetTopBarPinnedForRole(targetRole)
      if (session !== getProfileSessionToken()) return
    }
    if (showLanding.value && baseline.landingPage !== 'auto') {
      await nav.saveLandingPageForRole(targetRole, 'auto')
      if (session !== getProfileSessionToken()) return
    }
    previousSavedByRole.value = { ...previousSavedByRole.value, [targetRole]: baseline }
    if (editingRole.value === targetRole) {
      draft.value = props.mobileOnly ? snapshotCurrent(targetRole) : {
        mobileTabs: defaultMobileTabsForRole(targetRole, nav.isInstructor.value, nav.askTabChosen.value),
        desktop: normalizeDesktopLayout(
          {
            order: defaultDesktopSidebarOrderForRole(targetRole, nav.isInstructor.value),
            hidden: [],
            sections: [...DEFAULT_DESKTOP_SECTIONS],
            hiddenSections: [],
          },
          targetRole,
          nav.isInstructor.value,
        ),
        topBarPinned: [],
        landingPage: 'auto',
      }
    }
    savedNotice.value = true
  } catch (err) {
    saveError.value = t('settings.navigation.saveError', {
      msg: err instanceof Error ? err.message : String(err),
    })
  } finally {
    saving.value = false
  }
}
</script>

<template>
  <div class="flex flex-col gap-5" data-settings-group="navigation">
    <div class="flex flex-wrap items-start justify-between gap-3">
      <div v-if="!mobileOnly">
        <h4 class="settings-group-title">{{ t('settings.navigation.title') }}</h4>
        <p class="text-xs text-muted-foreground">{{ t('settings.navigation.subtitle') }}</p>
      </div>
      <AppBadge variant="secondary">{{ t('settings.navigation.deviceScopeNote') }}</AppBadge>
    </div>

    <!-- Role selector when user holds multiple roles -->
    <div v-if="availableRoles.length > 1" class="flex flex-wrap items-center gap-2">
      <span class="text-xs text-muted-foreground">{{ t('settings.navigation.roleContext', { role: editingRole }) }}</span>
      <div class="inline-flex rounded-lg border border-border bg-muted/40 p-0.5">
        <button
          v-for="r in availableRoles"
          :key="r"
          type="button"
          class="max-md:min-h-11 rounded-md px-2.5 py-1 text-xs font-medium capitalize transition-colors"
          :class="editingRole === r ? 'bg-card text-foreground shadow-xs' : 'text-muted-foreground hover:text-foreground'"
          :disabled="saving || (isDirty && editingRole !== r)"
          :aria-pressed="editingRole === r"
          :data-testid="`nav-role-${r}`"
          @click="editingRole = r"
        >
          {{ r }}
        </button>
      </div>
    </div>

    <div :inert="saving" class="flex flex-col gap-5 [reading-flow:flex-visual]">
      <!-- 02: Mobile Bottom Bar -->
      <div class="@container rounded-xl border border-border bg-card p-2 md:p-4 space-y-4">
        <div>
          <h5 class="text-sm font-semibold text-foreground">{{ t('settings.navigation.mobileTitle') }}</h5>
          <p class="text-xs text-muted-foreground mt-0.5">{{ t('settings.navigation.mobileDesc') }}</p>
        </div>

        <div class="grid grid-cols-1 gap-3 @[48rem]:grid-cols-2">
          <!-- Active tabs -->
          <div
            class="rounded-lg border border-border/80 bg-background/60 p-3 space-y-2"
            data-testid="mobile-active-list"
            data-drop-zone="mobile-active"
          >
            <div class="flex flex-wrap items-center justify-between gap-x-2">
              <span class="text-xs font-semibold text-foreground">
                {{ t('settings.navigation.activeTabs', { count: activeMobileDestinations.length }) }}
              </span>
              <span class="text-[11px] text-muted-foreground">{{ t('settings.navigation.dragHint') }}</span>
            </div>

            <ul class="space-y-1.5">
              <li
                v-for="(item, idx) in activeMobileDestinations"
                :key="item.id"
                class="sort-row flex items-center justify-between gap-1 rounded-lg border bg-card pe-1 py-1 text-sm transition-colors"
                :class="item.id === 'more' ? 'opacity-90 border-dashed border-border ps-3 min-h-11' : 'border-border'"
                :style="rowStyle('mobile-active', item.id)"
                :data-placement="dragState('mobile-active', item.id)"
                :data-testid="`mobile-active-item-${item.id}`"
                data-drop-zone="mobile-active"
                :data-drop-id="item.id"
              >
                <div class="flex items-center gap-2 min-w-0">
                  <button
                    v-if="item.id !== 'more'"
                    type="button"
                    class="drag-grip"
                    :aria-label="t('settings.navigation.dragHandle', { label: t(item.mobileLabelKey ?? item.labelKey) })"
                    :data-testid="`mobile-drag-handle-${item.id}`"
                    @touchstart.prevent
                    @pointerdown="begin('mobile-active', item.id, t(item.mobileLabelKey ?? item.labelKey), $event)"
                  >
                    <span class="grip-dots" aria-hidden="true"></span>
                  </button>
                  <span class="hidden md:inline text-xs font-mono text-muted-foreground">{{ idx + 1 }}</span>
                  <span class="[overflow-wrap:anywhere] min-w-0 font-medium text-foreground">{{ t(item.mobileLabelKey ?? item.labelKey) }}</span>
                  <AppBadge v-if="item.id === 'more'" variant="secondary">{{ t('settings.navigation.lockedLast') }}</AppBadge>
                </div>
                <div v-if="item.id !== 'more'" class="flex items-center gap-1 shrink-0">
                  <button
                    v-for="dir in ([-1, 1] as const)" :key="dir" type="button" class="row-control"
                    :disabled="dir === -1 ? idx === 0 : idx >= activeMobileDestinations.length - 2"
                    :aria-label="t(dir === -1 ? 'settings.navigation.moveUp' : 'settings.navigation.moveDown') + ' · ' + t(item.mobileLabelKey ?? item.labelKey)"
                    :data-testid="'mobile-' + (dir === -1 ? 'up-' : 'down-') + item.id"
                    @click="moveMobileTab(item.id, dir)"
                  >
                    <svg class="size-4" :class="{ 'rotate-180': dir === 1 }" viewBox="0 0 20 20" fill="none" stroke="currentColor" stroke-width="1.8" aria-hidden="true"><path d="m5 12 5-5 5 5" /></svg>
                  </button>
                  <button
                    type="button" class="row-control"
                    :disabled="!canRemoveMobileTab"
                    :aria-label="t('settings.navigation.removeTab') + ' · ' + t(item.mobileLabelKey ?? item.labelKey)"
                    :title="t('settings.navigation.removeTab')"
                    :data-testid="`mobile-remove-${item.id}`"
                    @click="removeMobileTab(item.id)"
                  >
                    <svg class="size-5" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.7" aria-hidden="true"><circle cx="12" cy="12" r="9"/><path d="M7 12h10"/></svg>
                  </button>
                </div>
              </li>
            </ul>
            <p v-if="!canRemoveMobileTab" class="text-[11px] text-muted-foreground">{{ t('settings.navigation.minTabsHint') }}</p>
            <p v-else class="text-[11px] text-muted-foreground">{{ t('settings.navigation.homeOptionalHint') }}</p>
          </div>

          <!-- Available in More -->
          <div
            class="rounded-lg border bg-background/60 p-3 space-y-2 transition-colors"
            :class="dragState('mobile-available', '') === 'remove' ? 'border-primary ring-1 ring-primary/40' : 'border-border/80'"
            data-testid="mobile-available-list"
            data-drop-zone="mobile-available"
          >
            <span class="block text-xs font-semibold text-foreground">{{ t('settings.navigation.availableDestinations') }}</span>
            <ul class="space-y-1.5">
              <li
                v-for="item in availableMobileDestinations"
                :key="item.id"
                class="sort-row flex items-center justify-between gap-1 rounded-lg border border-border bg-card pe-1 py-1 text-sm"
                :data-placement="dragState('mobile-available', item.id)"
                :data-testid="`mobile-avail-item-${item.id}`"
              >
                <div class="flex items-center gap-2 min-w-0">
                  <button
                    type="button"
                    class="drag-grip"
                    :aria-label="t('settings.navigation.dragHandle', { label: t(item.mobileLabelKey ?? item.labelKey) })"
                    :data-testid="`mobile-avail-drag-handle-${item.id}`"
                    @touchstart.prevent
                    @pointerdown="begin('mobile-available', item.id, t(item.mobileLabelKey ?? item.labelKey), $event)"
                  >
                    <span class="grip-dots" aria-hidden="true"></span>
                  </button>
                  <span class="[overflow-wrap:anywhere] min-w-0 text-foreground">{{ t(item.mobileLabelKey ?? item.labelKey) }}</span>
                </div>
                <AppButton
                  variant="outline"
                  size="xs"
                  class="max-md:min-h-11 max-md:min-w-11"
                  :aria-label="t('settings.navigation.addTab') + ' · ' + t(item.mobileLabelKey ?? item.labelKey)"
                  :disabled="!canAddMobileTab"
                  :data-testid="`mobile-add-${item.id}`"
                  @click="addMobileTab(item.id)"
                >
                  {{ t('settings.navigation.addTab') }}
                </AppButton>
              </li>
            </ul>
            <p v-if="!canAddMobileTab" class="text-[11px] text-muted-foreground">{{ t('settings.navigation.swapHint') }}</p>
          </div>
        </div>
      </div>

      <!-- 03: Desktop Sidebar, Sections, Top Bar Pinning -->
      <div v-if="!mobileOnly" class="md:order-first rounded-xl border border-border bg-card p-3 md:p-4 space-y-4">
        <div>
          <h5 class="text-sm font-semibold text-foreground">{{ t('settings.navigation.desktopTitle') }}</h5>
          <p class="text-xs text-muted-foreground mt-0.5">{{ t('settings.navigation.desktopDesc') }}</p>
        </div>

        <p class="text-xs text-muted-foreground">{{ t('settings.navigation.dragHint') }}</p>
        <div v-for="group in desktopGroups" :key="group.kind" class="space-y-2">
          <h6 class="text-xs font-semibold uppercase tracking-wide text-muted-foreground">{{ group.title }}</h6>
          <ol class="sort-stack space-y-1.5" :aria-label="group.title">
            <li
              v-for="(row, idx) in group.rows"
              :key="row.id"
              class="sort-row flex items-center gap-1 rounded-lg border border-border/70 bg-muted/30 ps-3 pe-1 py-0.5 text-sm hover:bg-muted/70 focus-within:bg-muted/70"
              :style="rowStyle(group.kind, row.id)"
              :data-testid="group.kind + '-' + row.id"
              :data-drop-zone="row.fixed ? undefined : group.kind"
              :data-drop-id="row.fixed ? undefined : row.id"
              :data-placement="dragState(group.kind, row.id)"
            >
              <button
                v-if="!row.fixed"
                type="button"
                class="drag-grip order-last"
                :aria-label="t('settings.navigation.dragHandle', { label: row.label })"
                :data-testid="group.prefix + '-drag-handle-' + row.id"
                @touchstart.prevent
                @pointerdown="begin(group.kind, row.id, row.label, $event)"
                @keydown.up.prevent="row.move(-1)"
                @keydown.down.prevent="row.move(1)"
              >
                <span class="grip-dots" aria-hidden="true"></span>
              </button>
              <div
                class="flex min-w-0 flex-1 items-center gap-2 self-stretch select-none"
                :class="[row.hidden ? 'text-muted-foreground line-through' : 'font-medium text-foreground', { 'cursor-grab': !row.fixed }]"
                @pointerdown="!row.fixed && $event.pointerType === 'mouse' && begin(group.kind, row.id, row.label, $event)"
              >
                <svg class="size-5 shrink-0 text-muted-foreground" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.75" aria-hidden="true">
                  <path v-if="row.icon" stroke-linecap="round" stroke-linejoin="round" :d="row.icon" />
                  <g v-else><circle cx="12" cy="12" r="8.25"/><circle cx="12" cy="12" r="4.5"/><circle cx="12" cy="12" r="1"/></g>
                </svg>
                <span class="py-2">{{ row.label }}</span>
              </div>
              <button
                v-for="dir in (row.fixed ? [] : [-1, 1] as const)" :key="dir" type="button" class="row-control"
                :disabled="group.rows[idx + dir]?.fixed !== false"
                :aria-label="t(dir === -1 ? 'settings.navigation.moveUp' : 'settings.navigation.moveDown') + ' · ' + row.label"
                :data-testid="group.prefix + (dir === -1 ? '-up-' : '-down-') + row.id"
                @click="row.move(dir)"
              >
                <svg class="size-4" :class="{ 'rotate-180': dir === 1 }" viewBox="0 0 20 20" fill="none" stroke="currentColor" stroke-width="1.8" aria-hidden="true"><path d="m5 12 5-5 5 5" /></svg>
              </button>
              <button
                type="button" class="row-control"
                :class="{ 'text-primary-text bg-primary/10': row.hidden }"
                :aria-label="t(row.hidden ? 'settings.navigation.showItem' : 'settings.navigation.hideItem') + ' · ' + row.label"
                :title="t(row.hidden ? 'settings.navigation.showItem' : 'settings.navigation.hideItem')"
                :data-testid="group.prefix + '-toggle-' + row.id"
                @click="row.toggle()"
              >
                <svg class="size-5" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.7" stroke-linecap="round" aria-hidden="true">
                  <path d="M2 12Q12-3 22 12Q12 27 2 12Z"/><circle cx="12" cy="12" r="3"/>
                  <path v-if="row.hidden" d="M3 3l18 18"/>
                </svg>
              </button>
            </li>
          </ol>
          <p v-if="group.kind === 'desktop-item'" class="text-xs text-muted-foreground">{{ t('settings.navigation.hiddenReachableNote') }}</p>
        </div>

        <!-- Top bar pinned shortcuts -->
        <div class="space-y-2 border-t border-border/60 pt-4">
          <h6 class="text-xs font-semibold uppercase tracking-wide text-muted-foreground">{{ t('settings.navigation.topbarTitle') }}</h6>
          <p class="text-xs text-muted-foreground">{{ t('settings.navigation.topbarDesc') }}</p>
          <div class="flex flex-wrap gap-2">
            <button
              v-for="dest in pinnableDestinations"
              :key="dest.id"
              type="button"
              class="pressable max-md:min-h-11 rounded-lg border px-3 py-1.5 text-xs font-medium transition-colors"
              :class="draft.topBarPinned.includes(dest.id)
                ? 'border-primary bg-primary/10 text-primary-text'
                : 'border-border bg-background text-muted-foreground hover:text-foreground'"
              :disabled="!draft.topBarPinned.includes(dest.id) && draft.topBarPinned.length >= TOPBAR_PIN_MAX"
              :aria-pressed="draft.topBarPinned.includes(dest.id)"
              :data-testid="`topbar-pin-${dest.id}`"
              @click="toggleTopBarPin(dest.id)"
            >
              {{ t(dest.mobileLabelKey ?? dest.labelKey) }}
            </button>
          </div>
        </div>

      </div>
      <!-- Landing page -->
      <div v-if="showLanding" class="space-y-2 rounded-xl border border-border bg-card p-3 md:p-4">
        <label for="nav-landing-select" class="block text-xs font-semibold uppercase tracking-wide text-muted-foreground">
          {{ t('settings.navigation.landingTitle') }}
        </label>
        <p class="text-xs text-muted-foreground">{{ t('settings.navigation.landingDesc') }}</p>
        <select
          id="nav-landing-select"
          v-model="draft.landingPage"
          class="w-full max-w-xs rounded-lg border border-input bg-background px-3 py-2 text-sm text-foreground"
          data-testid="nav-landing-select"
        >
          <option value="auto">{{ t('settings.navigation.landingAuto') }}</option>
          <option v-for="dest in landingOptions" :key="dest.id" :value="dest.path.split('?')[0]">
            {{ t(dest.labelKey) }}
          </option>
        </select>
      </div>
    </div>
    <div data-nav-actions class="rounded-xl border border-border bg-card p-3" :class="{ 'sticky bottom-0 z-10 shadow-lg': isDirty || saving || saveError || savedNotice }">
      <p v-if="saveError" role="alert" class="rounded-lg border border-error/40 bg-error/10 px-3 py-2 text-xs text-error" data-testid="nav-save-error">
        {{ saveError }}
      </p>

      <!-- Save / Cancel / Undo / Reset bar -->
      <div class="flex flex-wrap items-center justify-between gap-2">
        <div role="status" class="text-xs text-muted-foreground">
          <span v-if="isDirty" class="font-medium text-foreground">{{ t('settings.navigation.unsavedChanges') }}</span>
          <span v-else-if="savedNotice" class="font-medium text-success-text">{{ t('settings.navigation.savedBanner') }}</span>
        </div>
        <div class="flex flex-wrap items-center gap-2">
          <AppButton
            v-if="previousSavedForRole && !isDirty" :disabled="saving"
            variant="ghost"
            size="sm"
            data-testid="nav-undo-btn"
            @click="undoLastSave"
          >
            {{ t('settings.navigation.undoChanges') }}
          </AppButton>
          <AppButton
            variant="ghost"
            size="sm"
            :disabled="saving" data-testid="nav-reset-btn"
            @click="resetRoleDefaults"
          >
            {{ t('settings.navigation.resetRoleDefault') }}
          </AppButton>
          <AppButton
            v-if="isDirty"
            variant="outline"
            size="sm"
            :disabled="saving" data-testid="nav-cancel-btn"
            @click="cancelDraft"
          >
            {{ t('settings.navigation.cancelChanges') }}
          </AppButton>
          <AppButton
            size="sm"
            :disabled="!isDirty || saving"
            :loading="saving"
            data-testid="nav-save-btn"
            @click="saveAll"
          >
            {{ t('settings.navigation.saveChanges') }}
          </AppButton>
        </div>
      </div>
    </div>
    <Teleport to="body">
      <div v-if="preview" data-testid="nav-drag-preview" aria-hidden="true"
        class="lifted-row fixed pointer-events-none flex items-center gap-2 rounded-lg px-3 text-sm font-medium text-foreground"
        :style="{
          left: preview.x + 'px', top: preview.y + 'px', width: preview.width + 'px',
          height: preview.height + 'px', transformOrigin: preview.grabX + 'px ' + preview.grabY + 'px',
        }">
        <svg class="size-5 shrink-0 text-primary" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.75">
          <path v-if="liftedIcon" stroke-linecap="round" stroke-linejoin="round" :d="liftedIcon" />
          <circle v-else cx="12" cy="12" r="8" />
        </svg>
        <span class="truncate flex-1">{{ preview.label }}</span>
        <span class="grip-dots text-muted-foreground"></span>
      </div>
    </Teleport>
  </div>
</template>

<style scoped>
.sort-row { position: relative; }
.drag-grip, .row-control {
  display: grid;
  place-items: center;
  flex: none;
  width: 2rem;
  height: 2.5rem;
  color: var(--app-muted-foreground);
  border-radius: .5rem;
}
.drag-grip { cursor: grab; touch-action: none; }
.drag-grip:active { cursor: grabbing; }
.row-control:disabled { opacity: .28; }
.drag-grip:hover, .row-control:enabled:hover {
  color: var(--app-primary-ink);
  background: var(--app-muted);
}
.grip-dots {
  display: block;
  pointer-events: none;
  width: 12px;
  height: 18px;
  background: radial-gradient(circle, currentColor 1.5px, transparent 1.7px) 0 0 / 6px 6px;
}
.lifted-row {
  z-index: 1000;
  background: color-mix(in srgb, var(--app-card) 92%, var(--app-primary));
  border: 1px solid color-mix(in srgb, var(--app-primary) 35%, var(--app-border));
  box-shadow: 0 16px 32px -8px rgb(0 0 0 / .26), 0 4px 10px rgb(0 0 0 / .12);
}
:root[data-motion="full"] .lifted-row { transform: rotate(-1.4deg); }
:root[data-motion="full"] :is(ol, ul):has(> [data-placement="dragging"]) > .sort-row { transition: transform var(--duration-fast) ease-out; }
.sort-row[data-placement="dragging"] {
  background: color-mix(in srgb, var(--app-primary) 6%, transparent);
  border: 1px dashed color-mix(in srgb, var(--app-primary) 45%, var(--app-border));
}
.sort-row[data-placement="dragging"] > * { opacity: 0; }
.sort-stack:has([data-placement="dragging"]) .sort-row { cursor: grabbing; }

[data-placement="swap"] { outline: 2px solid var(--app-primary); background: color-mix(in srgb, var(--app-primary) 12%, var(--app-card)); }
ul:not(:has(> [data-placement="dragging"])) > [data-placement="before"]::before,
ul:not(:has(> [data-placement="dragging"])) > [data-placement="after"]::after {
  content: "";
  position: absolute;
  inset-inline: 4px;
  height: 2px;
  background: var(--app-primary);
  box-shadow: 0 0 0 1px var(--app-card);
  pointer-events: none;
  z-index: 1;
}
[data-placement="before"]::before { top: -1px; }
[data-placement="after"]::after { bottom: -1px; }
@media (max-width: 767px), (pointer: coarse) {
  .row-control, .drag-grip { width: 44px; height: 44px; }
}
</style>
