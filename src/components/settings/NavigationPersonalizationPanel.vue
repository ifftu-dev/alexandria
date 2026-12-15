<script setup lang="ts">
import { computed, onBeforeUnmount, ref, watch } from 'vue'
import { useI18n } from 'vue-i18n'
import { AppButton, AppBadge } from '@/components/ui'
import { onProfileLocked } from '@/composables/useProfiles'
import { getProfileSessionToken } from '@/composables/profileSession'
import {
  DEFAULT_DESKTOP_SECTIONS,
  MOBILE_TAB_MAX,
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

const { t } = useI18n()
const nav = useNavigationLayout()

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

// Sync external store updates ONLY when idle & clean — never overwrite a dirty draft
// or clobber mid-save between sequential awaits.
watch(
  [nav.mobileTabIds, nav.desktopLayout, nav.topBarPinnedIds, nav.landingPage],
  () => {
    if (saving.value || isDirty.value) return
    draft.value = snapshotCurrent(editingRole.value)
  },
  { deep: true },
)

onProfileLocked(() => {
  cancelPointerDrag()
  previousSavedByRole.value = {}
  savedNotice.value = false
  saveError.value = ''
})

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

const canAddMobileTab = computed(() => draft.value.mobileTabs.length < MOBILE_TAB_MAX)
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
  draft.value.mobileTabs = normalizeMobileTabs(list, editingRole.value, nav.isInstructor.value)
}

function addMobileTab(id: NavDestinationId, insertIndex?: number) {
  if (!canAddMobileTab.value || id === 'more' || draft.value.mobileTabs.includes(id)) return
  const withoutMore = draft.value.mobileTabs.filter((x) => x !== 'more')
  const pos = insertIndex !== undefined ? Math.max(0, Math.min(insertIndex, withoutMore.length)) : withoutMore.length
  withoutMore.splice(pos, 0, id)
  draft.value.mobileTabs = normalizeMobileTabs([...withoutMore, 'more'], editingRole.value, nav.isInstructor.value)
}

function swapMobileTab(incomingId: NavDestinationId, targetActiveId: NavDestinationId) {
  if (incomingId === 'more' || targetActiveId === 'more') return
  if (draft.value.mobileTabs.includes(incomingId)) return
  const list = [...draft.value.mobileTabs]
  const idx = list.indexOf(targetActiveId)
  if (idx < 0) return
  list[idx] = incomingId
  draft.value.mobileTabs = normalizeMobileTabs(list, editingRole.value, nav.isInstructor.value)
}

function removeMobileTab(id: NavDestinationId) {
  if (!canRemoveMobileTab.value || id === 'more') return
  const next = draft.value.mobileTabs.filter((x) => x !== id)
  draft.value.mobileTabs = normalizeMobileTabs(next, editingRole.value, nav.isInstructor.value)
}

// ── Shared Drag & Drop (HTML5 + Pointer/Touch via handles) ─────────────────
type DragListKind = 'mobile-active' | 'mobile-available' | 'desktop-item'
interface DragSource {
  list: DragListKind
  id: NavDestinationId
}

const dragSource = ref<DragSource | null>(null)
const pointerDragging = ref(false)
const activeDropZone = ref<string | null>(null)
let pointerStart = { x: 0, y: 0, pointerId: -1 }
const DRAG_THRESHOLD_PX = 6

function applyDrop(src: DragSource, zone: DragListKind, targetId?: NavDestinationId) {
  if (src.id === 'more') return
  if (zone === 'mobile-active') {
    if (src.list === 'mobile-active') {
      const list = draft.value.mobileTabs.filter((x) => x !== 'more')
      const fromIdx = list.indexOf(src.id)
      const toIdx = !targetId || targetId === 'more' ? list.length - 1 : list.indexOf(targetId)
      if (fromIdx < 0 || toIdx < 0 || fromIdx === toIdx) return
      list.splice(fromIdx, 1)
      list.splice(toIdx, 0, src.id)
      draft.value.mobileTabs = normalizeMobileTabs([...list, 'more'], editingRole.value, nav.isInstructor.value)
    } else if (src.list === 'mobile-available') {
      if (!canAddMobileTab.value) {
        // Cross-list swap at 5-tab capacity when dropped onto a non-More active tab.
        if (targetId && targetId !== 'more') {
          swapMobileTab(src.id, targetId)
        }
        return
      }
      const targetIdx = !targetId || targetId === 'more'
        ? draft.value.mobileTabs.length - 1
        : draft.value.mobileTabs.indexOf(targetId)
      addMobileTab(src.id, targetIdx >= 0 ? targetIdx : undefined)
    }
    return
  }
  if (zone === 'mobile-available') {
    if (src.list === 'mobile-active') removeMobileTab(src.id)
    return
  }
  if (zone === 'desktop-item' && src.list === 'desktop-item' && targetId && src.id !== targetId) {
    const list = [...draft.value.desktop.order]
    const fromIdx = list.indexOf(src.id)
    const toIdx = list.indexOf(targetId)
    if (fromIdx < 0 || toIdx < 0) return
    list.splice(fromIdx, 1)
    list.splice(toIdx, 0, src.id)
    draft.value.desktop.order = list
  }
}

function onDragStart(list: DragListKind, id: NavDestinationId, event: DragEvent) {
  if (id === 'more') {
    event.preventDefault()
    return
  }
  dragSource.value = { list, id }
  event.dataTransfer?.setData('text/plain', id)
  if (event.dataTransfer) event.dataTransfer.effectAllowed = 'move'
}

function onDropMobileActive(targetId: NavDestinationId) {
  const src = dragSource.value
  dragSource.value = null
  if (src) applyDrop(src, 'mobile-active', targetId)
}

function onDropMobileAvailable() {
  const src = dragSource.value
  dragSource.value = null
  if (src) applyDrop(src, 'mobile-available')
}

function onDropDesktopItem(targetId: NavDestinationId) {
  const src = dragSource.value
  dragSource.value = null
  if (src) applyDrop(src, 'desktop-item', targetId)
}

function hitTestDropElement(clientX: number, clientY: number): HTMLElement | null {
  if (typeof document.elementsFromPoint === 'function') {
    const els = document.elementsFromPoint(clientX, clientY)
    for (const el of els) {
      const target = el.closest?.('[data-drop-zone]') as HTMLElement | null
      if (target) return target
    }
  } else if (typeof document.elementFromPoint === 'function') {
    const el = document.elementFromPoint(clientX, clientY)
    const target = el?.closest?.('[data-drop-zone]') as HTMLElement | null
    if (target) return target
  }
  // Fallback for environments without elementFromPoint layout (e.g. jsdom).
  const candidates = document.querySelectorAll<HTMLElement>('[data-drop-zone]')
  let containerMatch: HTMLElement | null = null
  for (const el of candidates) {
    const rect = el.getBoundingClientRect()
    if (rect.width === 0 && rect.height === 0) continue
    if (clientX >= rect.left && clientX <= rect.right && clientY >= rect.top && clientY <= rect.bottom) {
      if (el.dataset.dropId) return el
      containerMatch = el
    }
  }
  return containerMatch
}

function onHandlePointerDown(list: DragListKind, id: NavDestinationId, event: PointerEvent) {
  if (id === 'more') return
  if (event.button !== 0 && event.pointerType === 'mouse') return
  // Prevent HTML5 drag-and-drop on the parent <li> and native touch-scroll
  // gestures from hijacking pointer drag started on the dedicated handle.
  event.preventDefault()
  try {
    ;(event.currentTarget as HTMLElement | null)?.setPointerCapture?.(event.pointerId)
  } catch {
    // Ignore when pointerId is synthetic (e.g. unit tests).
  }
  dragSource.value = { list, id }
  pointerDragging.value = false
  activeDropZone.value = null
  pointerStart = { x: event.clientX, y: event.clientY, pointerId: event.pointerId }
  window.addEventListener('pointermove', onWindowPointerMove)
  window.addEventListener('pointerup', onWindowPointerUp)
  window.addEventListener('pointercancel', onWindowPointerCancel)
  window.addEventListener('keydown', onDragKeydown)
}

function onWindowPointerMove(event: PointerEvent) {
  if (!dragSource.value) return
  if (pointerStart.pointerId !== -1 && event.pointerId !== pointerStart.pointerId) return
  const dx = event.clientX - pointerStart.x
  const dy = event.clientY - pointerStart.y
  if (!pointerDragging.value && Math.hypot(dx, dy) < DRAG_THRESHOLD_PX) return
  pointerDragging.value = true
  const hit = hitTestDropElement(event.clientX, event.clientY)
  activeDropZone.value = hit
    ? `${hit.dataset.dropZone}:${hit.dataset.dropId ?? ''}`
    : null
}

function onWindowPointerUp(event: PointerEvent) {
  const src = dragSource.value
  const wasDragging = pointerDragging.value
  cancelPointerDrag()
  if (!src || !wasDragging) return
  const hit = hitTestDropElement(event.clientX, event.clientY)
  if (!hit) return
  const zone = hit.dataset.dropZone as DragListKind | undefined
  const targetId = hit.dataset.dropId as NavDestinationId | undefined
  if (zone) applyDrop(src, zone, targetId)
}

function onWindowPointerCancel() {
  cancelPointerDrag()
}

function onDragKeydown(event: KeyboardEvent) {
  if (event.key === 'Escape') {
    cancelPointerDrag()
  }
}

function cancelPointerDrag() {
  dragSource.value = null
  pointerDragging.value = false
  activeDropZone.value = null
  pointerStart = { x: 0, y: 0, pointerId: -1 }
  window.removeEventListener('pointermove', onWindowPointerMove)
  window.removeEventListener('pointerup', onWindowPointerUp)
  window.removeEventListener('pointercancel', onWindowPointerCancel)
  window.removeEventListener('keydown', onDragKeydown)
}

onBeforeUnmount(cancelPointerDrag)

// Desktop sidebar helpers
const desktopOrderDestinations = computed<NavDestination[]>(() =>
  draft.value.desktop.order
    .map((id) => getDestination(id))
    .filter((d): d is NavDestination => Boolean(d)),
)

function moveDesktopItem(id: NavDestinationId, delta: -1 | 1) {
  const list = [...draft.value.desktop.order]
  const idx = list.indexOf(id)
  const target = idx + delta
  if (idx < 0 || target < 0 || target >= list.length) return
  list.splice(idx, 1)
  list.splice(target, 0, id)
  draft.value.desktop.order = list
}

function toggleDesktopItemHidden(id: NavDestinationId) {
  const set = new Set(draft.value.desktop.hidden)
  if (set.has(id)) set.delete(id)
  else set.add(id)
  draft.value.desktop.hidden = [...set]
}

function moveDesktopSection(sec: DesktopSectionId, delta: -1 | 1) {
  const list = [...draft.value.desktop.sections]
  const idx = list.indexOf(sec)
  const target = idx + delta
  if (idx < 0 || target < 0 || target >= list.length) return
  list.splice(idx, 1)
  list.splice(target, 0, sec)
  draft.value.desktop.sections = list
}

function toggleDesktopSectionHidden(sec: DesktopSectionId) {
  const set = new Set(draft.value.desktop.hiddenSections)
  if (set.has(sec)) set.delete(sec)
  else set.add(sec)
  draft.value.desktop.hiddenSections = [...set]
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
  if (JSON.stringify(submission.desktop) !== JSON.stringify(baseline.desktop)) {
    await nav.saveDesktopLayoutForRole(targetRole, submission.desktop)
    if (session !== getProfileSessionToken()) return false
  }
  if (JSON.stringify(submission.topBarPinned) !== JSON.stringify(baseline.topBarPinned)) {
    await nav.saveTopBarPinnedForRole(targetRole, submission.topBarPinned)
    if (session !== getProfileSessionToken()) return false
  }
  if (submission.landingPage !== baseline.landingPage) {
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
    await nav.resetDesktopLayoutForRole(targetRole)
    if (session !== getProfileSessionToken()) return
    await nav.resetTopBarPinnedForRole(targetRole)
    if (session !== getProfileSessionToken()) return
    if (baseline.landingPage !== 'auto') {
      await nav.saveLandingPageForRole(targetRole, 'auto')
      if (session !== getProfileSessionToken()) return
    }
    previousSavedByRole.value = { ...previousSavedByRole.value, [targetRole]: baseline }
    if (editingRole.value === targetRole) {
      draft.value = {
        mobileTabs: defaultMobileTabsForRole(targetRole, nav.isInstructor.value),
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
  <div class="space-y-6" data-settings-group="navigation">
    <div class="flex flex-wrap items-start justify-between gap-3">
      <div>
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
          class="rounded-md px-2.5 py-1 text-xs font-medium capitalize transition-colors"
          :class="editingRole === r ? 'bg-card text-foreground shadow-xs' : 'text-muted-foreground hover:text-foreground'"
          :data-testid="`nav-role-${r}`"
          @click="editingRole = r"
        >
          {{ r }}
        </button>
      </div>
    </div>

    <!-- 02: Mobile Bottom Bar -->
    <div class="rounded-xl border border-border bg-card p-4 space-y-4">
      <div>
        <h5 class="text-sm font-semibold text-foreground">{{ t('settings.navigation.mobileTitle') }}</h5>
        <p class="text-xs text-muted-foreground mt-0.5">{{ t('settings.navigation.mobileDesc') }}</p>
      </div>

      <div class="grid gap-4 md:grid-cols-2">
        <!-- Active tabs -->
        <div
          class="rounded-lg border border-border/80 bg-background/60 p-3 space-y-2"
          data-testid="mobile-active-list"
          data-drop-zone="mobile-active"
          @dragover.prevent
          @drop.prevent="onDropMobileActive('more')"
        >
          <div class="flex items-center justify-between">
            <span class="text-xs font-semibold text-foreground">
              {{ t('settings.navigation.activeTabs', { count: activeMobileDestinations.length }) }}
            </span>
            <span class="text-[11px] text-muted-foreground">{{ t('settings.navigation.dragHint') }}</span>
          </div>

          <ul class="space-y-1.5">
            <li
              v-for="(item, idx) in activeMobileDestinations"
              :key="item.id"
              :draggable="item.id !== 'more'"
              class="flex items-center justify-between gap-2 rounded-lg border bg-card px-2.5 py-2 text-sm transition-colors"
              :class="[
                item.id === 'more' ? 'opacity-90 border-dashed border-border' : 'border-border',
                activeDropZone === `mobile-active:${item.id}` ? 'border-primary ring-1 ring-primary/40' : '',
              ]"
              :data-testid="`mobile-active-item-${item.id}`"
              data-drop-zone="mobile-active"
              :data-drop-id="item.id"
              @dragstart="onDragStart('mobile-active', item.id, $event)"
              @dragover.prevent
              @drop.stop.prevent="onDropMobileActive(item.id)"
            >
              <div class="flex items-center gap-2 min-w-0">
                <button
                  v-if="item.id !== 'more'"
                  type="button"
                  draggable="false"
                  class="touch-none cursor-grab rounded p-1 text-muted-foreground hover:bg-muted hover:text-foreground"
                  :aria-label="t('settings.navigation.dragHandle', { label: t(item.mobileLabelKey ?? item.labelKey) })"
                  :data-testid="`mobile-drag-handle-${item.id}`"
                  @touchstart.prevent
                  @pointerdown="onHandlePointerDown('mobile-active', item.id, $event)"
                >
                  <svg class="h-3.5 w-3.5 pointer-events-none" viewBox="0 0 24 24" fill="currentColor" aria-hidden="true">
                    <circle cx="9" cy="6" r="1.5" /><circle cx="15" cy="6" r="1.5" />
                    <circle cx="9" cy="12" r="1.5" /><circle cx="15" cy="12" r="1.5" />
                    <circle cx="9" cy="18" r="1.5" /><circle cx="15" cy="18" r="1.5" />
                  </svg>
                </button>
                <span class="text-xs font-mono text-muted-foreground">{{ idx + 1 }}</span>
                <span class="truncate font-medium text-foreground">{{ t(item.mobileLabelKey ?? item.labelKey) }}</span>
                <AppBadge v-if="item.id === 'more'" variant="secondary">{{ t('settings.navigation.lockedLast') }}</AppBadge>
              </div>
              <div v-if="item.id !== 'more'" class="flex items-center gap-1 shrink-0">
                <AppButton
                  variant="ghost"
                  size="xs"
                  :disabled="idx === 0"
                  :aria-label="t('settings.navigation.moveUp')"
                  :data-testid="`mobile-up-${item.id}`"
                  @click="moveMobileTab(item.id, -1)"
                >
                  ↑
                </AppButton>
                <AppButton
                  variant="ghost"
                  size="xs"
                  :disabled="idx >= activeMobileDestinations.length - 2"
                  :aria-label="t('settings.navigation.moveDown')"
                  :data-testid="`mobile-down-${item.id}`"
                  @click="moveMobileTab(item.id, 1)"
                >
                  ↓
                </AppButton>
                <AppButton
                  variant="outline"
                  size="xs"
                  :disabled="!canRemoveMobileTab"
                  :data-testid="`mobile-remove-${item.id}`"
                  @click="removeMobileTab(item.id)"
                >
                  {{ t('settings.navigation.removeTab') }}
                </AppButton>
              </div>
            </li>
          </ul>
          <p v-if="!canRemoveMobileTab" class="text-[11px] text-muted-foreground">{{ t('settings.navigation.minTabsHint') }}</p>
          <p v-else class="text-[11px] text-muted-foreground">{{ t('settings.navigation.homeOptionalHint') }}</p>
        </div>

        <!-- Available in More -->
        <div
          class="rounded-lg border bg-background/60 p-3 space-y-2 transition-colors"
          :class="activeDropZone?.startsWith('mobile-available:') ? 'border-primary ring-1 ring-primary/40' : 'border-border/80'"
          data-testid="mobile-available-list"
          data-drop-zone="mobile-available"
          @dragover.prevent
          @drop.prevent="onDropMobileAvailable"
        >
          <span class="block text-xs font-semibold text-foreground">{{ t('settings.navigation.availableDestinations') }}</span>
          <ul class="space-y-1.5">
            <li
              v-for="item in availableMobileDestinations"
              :key="item.id"
              draggable="true"
              class="flex items-center justify-between gap-2 rounded-lg border border-border bg-card px-2.5 py-2 text-sm"
              :data-testid="`mobile-avail-item-${item.id}`"
              @dragstart="onDragStart('mobile-available', item.id, $event)"
            >
              <div class="flex items-center gap-2 min-w-0">
                <button
                  type="button"
                  draggable="false"
                  class="touch-none cursor-grab rounded p-1 text-muted-foreground hover:bg-muted hover:text-foreground"
                  :aria-label="t('settings.navigation.dragHandle', { label: t(item.mobileLabelKey ?? item.labelKey) })"
                  :data-testid="`mobile-avail-drag-handle-${item.id}`"
                  @touchstart.prevent
                  @pointerdown="onHandlePointerDown('mobile-available', item.id, $event)"
                >
                  <svg class="h-3.5 w-3.5 pointer-events-none" viewBox="0 0 24 24" fill="currentColor" aria-hidden="true">
                    <circle cx="9" cy="6" r="1.5" /><circle cx="15" cy="6" r="1.5" />
                    <circle cx="9" cy="12" r="1.5" /><circle cx="15" cy="12" r="1.5" />
                    <circle cx="9" cy="18" r="1.5" /><circle cx="15" cy="18" r="1.5" />
                  </svg>
                </button>
                <span class="truncate text-foreground">{{ t(item.mobileLabelKey ?? item.labelKey) }}</span>
              </div>
              <AppButton
                variant="outline"
                size="xs"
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

    <!-- 03: Desktop Sidebar, Sections, Top Bar Pinning, Landing Page -->
    <div class="rounded-xl border border-border bg-card p-4 space-y-5">
      <div>
        <h5 class="text-sm font-semibold text-foreground">{{ t('settings.navigation.desktopTitle') }}</h5>
        <p class="text-xs text-muted-foreground mt-0.5">{{ t('settings.navigation.desktopDesc') }}</p>
      </div>

      <!-- Sidebar items -->
      <div class="space-y-2">
        <h6 class="text-xs font-semibold uppercase tracking-wide text-muted-foreground">{{ t('settings.navigation.sidebarItems') }}</h6>
        <ul class="space-y-1.5">
          <li
            v-for="(item, idx) in desktopOrderDestinations"
            :key="item.id"
            draggable="true"
            class="flex items-center justify-between gap-2 rounded-lg border bg-background/60 px-3 py-2 text-sm transition-colors"
            :class="[
              draft.desktop.hidden.includes(item.id) ? 'opacity-60' : '',
              activeDropZone === `desktop-item:${item.id}` ? 'border-primary ring-1 ring-primary/40' : 'border-border',
            ]"
            :data-testid="`desktop-item-${item.id}`"
            data-drop-zone="desktop-item"
            :data-drop-id="item.id"
            @dragstart="onDragStart('desktop-item', item.id, $event)"
            @dragover.prevent
            @drop.prevent="onDropDesktopItem(item.id)"
          >
            <div class="flex items-center gap-2 min-w-0">
              <button
                type="button"
                draggable="false"
                class="touch-none cursor-grab rounded p-1 text-muted-foreground hover:bg-muted hover:text-foreground"
                :aria-label="t('settings.navigation.dragHandle', { label: t(item.labelKey) })"
                :data-testid="`desktop-drag-handle-${item.id}`"
                @touchstart.prevent
                @pointerdown="onHandlePointerDown('desktop-item', item.id, $event)"
              >
                <svg class="h-3.5 w-3.5 pointer-events-none" viewBox="0 0 24 24" fill="currentColor" aria-hidden="true">
                  <circle cx="9" cy="6" r="1.5" /><circle cx="15" cy="6" r="1.5" />
                  <circle cx="9" cy="12" r="1.5" /><circle cx="15" cy="12" r="1.5" />
                  <circle cx="9" cy="18" r="1.5" /><circle cx="15" cy="18" r="1.5" />
                </svg>
              </button>
              <span class="truncate font-medium text-foreground">{{ t(item.labelKey) }}</span>
            </div>
            <div class="flex items-center gap-1 shrink-0">
              <AppButton
                variant="ghost"
                size="xs"
                :disabled="idx === 0"
                :aria-label="t('settings.navigation.moveUp')"
                :data-testid="`desktop-up-${item.id}`"
                @click="moveDesktopItem(item.id, -1)"
              >
                ↑
              </AppButton>
              <AppButton
                variant="ghost"
                size="xs"
                :disabled="idx >= desktopOrderDestinations.length - 1"
                :aria-label="t('settings.navigation.moveDown')"
                :data-testid="`desktop-down-${item.id}`"
                @click="moveDesktopItem(item.id, 1)"
              >
                ↓
              </AppButton>
              <AppButton
                variant="outline"
                size="xs"
                :data-testid="`desktop-toggle-${item.id}`"
                @click="toggleDesktopItemHidden(item.id)"
              >
                {{ draft.desktop.hidden.includes(item.id) ? t('settings.navigation.showItem') : t('settings.navigation.hideItem') }}
              </AppButton>
            </div>
          </li>
        </ul>
        <p class="text-[11px] text-muted-foreground">{{ t('settings.navigation.hiddenReachableNote') }}</p>
      </div>

      <!-- Sidebar sections -->
      <div class="space-y-2 border-t border-border/60 pt-4">
        <h6 class="text-xs font-semibold uppercase tracking-wide text-muted-foreground">{{ t('settings.navigation.sidebarSections') }}</h6>
        <ul class="space-y-1.5">
          <li
            v-for="(sec, idx) in draft.desktop.sections"
            :key="sec"
            class="flex items-center justify-between gap-2 rounded-lg border border-border bg-background/60 px-3 py-2 text-sm"
            :class="draft.desktop.hiddenSections.includes(sec) ? 'opacity-60' : ''"
          >
            <span class="font-medium text-foreground">{{ sectionLabel(sec) }}</span>
            <div class="flex items-center gap-1 shrink-0">
              <AppButton
                variant="ghost"
                size="xs"
                :disabled="idx === 0"
                :aria-label="t('settings.navigation.moveUp')"
                @click="moveDesktopSection(sec, -1)"
              >
                ↑
              </AppButton>
              <AppButton
                variant="ghost"
                size="xs"
                :disabled="idx >= draft.desktop.sections.length - 1"
                :aria-label="t('settings.navigation.moveDown')"
                @click="moveDesktopSection(sec, 1)"
              >
                ↓
              </AppButton>
              <AppButton
                variant="outline"
                size="xs"
                @click="toggleDesktopSectionHidden(sec)"
              >
                {{ draft.desktop.hiddenSections.includes(sec) ? t('settings.navigation.showItem') : t('settings.navigation.hideItem') }}
              </AppButton>
            </div>
          </li>
        </ul>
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
            class="pressable rounded-lg border px-3 py-1.5 text-xs font-medium transition-colors"
            :class="draft.topBarPinned.includes(dest.id)
              ? 'border-primary bg-primary/10 text-primary'
              : 'border-border bg-background text-muted-foreground hover:text-foreground'"
            :disabled="!draft.topBarPinned.includes(dest.id) && draft.topBarPinned.length >= TOPBAR_PIN_MAX"
            :data-testid="`topbar-pin-${dest.id}`"
            @click="toggleTopBarPin(dest.id)"
          >
            {{ t(dest.mobileLabelKey ?? dest.labelKey) }}
          </button>
        </div>
      </div>

      <!-- Landing page -->
      <div class="space-y-2 border-t border-border/60 pt-4">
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

    <p v-if="saveError" role="alert" class="rounded-lg border border-error/40 bg-error/10 px-3 py-2 text-xs text-error" data-testid="nav-save-error">
      {{ saveError }}
    </p>

    <!-- Save / Cancel / Undo / Reset bar -->
    <div class="flex flex-wrap items-center justify-between gap-3 rounded-xl border border-border bg-muted/30 p-3">
      <div class="text-xs text-muted-foreground">
        <span v-if="isDirty" class="font-medium text-foreground">{{ t('settings.navigation.unsavedChanges') }}</span>
        <span v-else-if="savedNotice" class="font-medium text-success">{{ t('settings.navigation.savedBanner') }}</span>
      </div>
      <div class="flex flex-wrap items-center gap-2">
        <AppButton
          v-if="previousSavedForRole"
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
          data-testid="nav-reset-btn"
          @click="resetRoleDefaults"
        >
          {{ t('settings.navigation.resetRoleDefault') }}
        </AppButton>
        <AppButton
          v-if="isDirty"
          variant="outline"
          size="sm"
          data-testid="nav-cancel-btn"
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
</template>
