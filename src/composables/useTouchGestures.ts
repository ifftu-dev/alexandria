/**
 * Opt-in, device-scoped touch gesture shortcuts wired into the existing
 * keyboard shortcut action registry (`dispatchAction`).
 *
 * Safety invariants:
 * - Off by default (`input.touch_gestures_enabled === false`).
 * - Device-scoped (`Scope::Device`), never synced across devices, and reset
 *   when a profile locks so preferences never leak across profiles.
 * - Only safe, reversible navigation actions that already have visible button
 *   and keyboard alternatives are assignable.
 * - Passive listeners (`{ passive: true }`) with strict two-finger parallel
 *   motion, system edge-margin exclusion, pinch-zoom exclusion, and target
 *   guards so scrolling, system back, editable controls, media players, and
 *   drag/reorder surfaces are never disrupted.
 */

import { computed, getCurrentInstance, onMounted, reactive, readonly, ref, watch } from 'vue'
import { useSetting, useSettings } from '@/composables/useSettings'
import {
  dispatchAction,
  useKeyboardShortcuts,
} from '@/composables/useKeyboardShortcuts'
import {
  TOUCH_GESTURE_BINDINGS_KEY,
  TOUCH_GESTURES_ENABLED_KEY,
  inputText,
  type InputPersonalizationI18nKey,
} from '@/settings/inputGestureRegistry'

export const TOUCH_GESTURE_IDS = [
  'two-finger-swipe-right',
  'two-finger-swipe-left',
  'two-finger-swipe-down',
  'two-finger-swipe-up',
  'two-finger-double-tap',
] as const

export type TouchGestureId = (typeof TOUCH_GESTURE_IDS)[number]

/**
 * Existing navigation/UI-chrome shortcut actions that are safe to trigger via
 * touch gestures and always have non-gesture toolbar + keyboard alternatives.
 */
export const SAFE_GESTURE_ACTION_IDS = [
  'nav-back',
  'nav-forward',
  'toggle-sidebar',
  'search',
  'toggle-chat',
  'settings',
] as const

export type SafeGestureActionId = (typeof SAFE_GESTURE_ACTION_IDS)[number]
export type TouchGestureActionId = SafeGestureActionId | 'none'

export type TouchGestureBindings = Record<TouchGestureId, TouchGestureActionId>

export interface TouchGestureDefinition {
  readonly id: TouchGestureId
  readonly i18nKey: InputPersonalizationI18nKey
  readonly defaultAction: TouchGestureActionId
}

export const TOUCH_GESTURE_DEFINITIONS: readonly TouchGestureDefinition[] = [
  {
    id: 'two-finger-swipe-right',
    i18nKey: 'settings.personalization.input.gestureNames.two-finger-swipe-right',
    defaultAction: 'nav-back',
  },
  {
    id: 'two-finger-swipe-left',
    i18nKey: 'settings.personalization.input.gestureNames.two-finger-swipe-left',
    defaultAction: 'nav-forward',
  },
  {
    id: 'two-finger-swipe-down',
    i18nKey: 'settings.personalization.input.gestureNames.two-finger-swipe-down',
    defaultAction: 'search',
  },
  {
    id: 'two-finger-swipe-up',
    i18nKey: 'settings.personalization.input.gestureNames.two-finger-swipe-up',
    defaultAction: 'none',
  },
  {
    id: 'two-finger-double-tap',
    i18nKey: 'settings.personalization.input.gestureNames.two-finger-double-tap',
    defaultAction: 'toggle-sidebar',
  },
] as const

export const DEFAULT_TOUCH_GESTURE_BINDINGS: Readonly<TouchGestureBindings> = {
  'two-finger-swipe-right': 'nav-back',
  'two-finger-swipe-left': 'nav-forward',
  'two-finger-swipe-down': 'search',
  'two-finger-swipe-up': 'none',
  'two-finger-double-tap': 'toggle-sidebar',
}

// ---- Recognition thresholds (exported for deterministic tests) --------

export const GESTURE_THRESHOLDS = {
  /** Keep clear of iOS/Android system back, home indicator, and system sheets. */
  systemEdgeMarginPx: 28,
  /** Minimum per-finger displacement for a two-finger swipe. */
  minSwipeDistancePx: 56,
  /** Primary axis must dominate cross axis by at least this ratio. */
  axisDominanceRatio: 1.6,
  /** Maximum inter-finger distance change before treating motion as pinch/zoom. */
  maxPinchDeltaPx: 36,
  /** Maximum pinch delta relative to average travel distance. */
  maxPinchRatio: 0.45,
  /** Maximum elapsed time for a swipe gesture. */
  maxSwipeDurationMs: 650,
  /** Maximum touch hold time for a single tap in a two-finger double tap. */
  maxTapDurationMs: 260,
  /** Maximum finger drift during a tap. */
  maxTapDriftPx: 18,
  /** Maximum gap between the two taps of a two-finger double tap. */
  maxDoubleTapGapMs: 380,
} as const

// ---- Guards -----------------------------------------------------------

const EDITABLE_TAGS = new Set(['INPUT', 'TEXTAREA', 'SELECT'])
const MEDIA_OR_CANVAS_TAGS = new Set(['VIDEO', 'AUDIO', 'CANVAS'])
const INTERACTIVE_ROLES = new Set([
  'textbox',
  'searchbox',
  'combobox',
  'slider',
  'spinbutton',
])

const BLOCKED_SELECTOR = [
  '[data-no-gestures]',
  '[data-gesture-ignore]',
  '[data-media-player]',
  '[data-media-controls]',
  '[data-draggable]',
  '[data-reorder]',
  '[data-dnd]',
  '[draggable="true"]',
  '[aria-grabbed="true"]',
].join(',')

export function isTouchGestureId(value: unknown): value is TouchGestureId {
  return typeof value === 'string' && (TOUCH_GESTURE_IDS as readonly string[]).includes(value)
}

export function isTouchGestureActionId(value: unknown): value is TouchGestureActionId {
  return (
    value === 'none' ||
    (typeof value === 'string' && (SAFE_GESTURE_ACTION_IDS as readonly string[]).includes(value))
  )
}

/**
 * Returns true if the touch target lies inside an editable control, media
 * element, canvas, drag/reorder surface, or explicit opt-out container.
 */
export function isGestureBlockedTarget(target: EventTarget | null): boolean {
  if (!target || !(target instanceof Element)) return false

  if (target.closest(BLOCKED_SELECTOR)) return true

  let current: Element | null = target
  while (current) {
    const tag = current.tagName.toUpperCase()
    if (EDITABLE_TAGS.has(tag) || MEDIA_OR_CANVAS_TAGS.has(tag)) return true

    if (current instanceof HTMLElement) {
      if (current.isContentEditable) return true
      const contentEditable = current.getAttribute('contenteditable')
      if (contentEditable === '' || contentEditable === 'true' || contentEditable === 'plaintext-only') {
        return true
      }
      if (current.style.touchAction === 'none') return true
    }

    const role = current.getAttribute('role')
    if (role && INTERACTIVE_ROLES.has(role)) return true

    if (typeof window !== 'undefined' && typeof window.getComputedStyle === 'function') {
      const touchAction = window.getComputedStyle(current).touchAction
      if (touchAction === 'none') return true
    }

    current = current.parentElement
  }

  return false
}

/**
 * Returns true if a starting point is too close to any viewport edge, keeping
 * OS edge-swipe back/forward and system overlays undisturbed.
 */
export function isInSystemEdgeZone(
  clientX: number,
  clientY: number,
  viewportWidth: number,
  viewportHeight: number,
): boolean {
  const margin = GESTURE_THRESHOLDS.systemEdgeMarginPx
  if (viewportWidth > margin * 2) {
    if (clientX < margin || clientX > viewportWidth - margin) return true
  }
  if (viewportHeight > margin * 2) {
    if (clientY < margin || clientY > viewportHeight - margin) return true
  }
  return false
}

// ---- Reactive singleton state ----------------------------------------

const enabled = ref(false)
const bindings: TouchGestureBindings = reactive({ ...DEFAULT_TOUCH_GESTURE_BINDINGS })
const saveError = ref<string | null>(null)
const saving = ref(false)
let initialized = false
let listenerInstalled = false
let profileGeneration = 0
let writeQueue: Promise<void> = Promise.resolve()
const inFlightWrites = new Map<number, number>()

function updateSavingState() {
  saving.value = (inFlightWrites.get(profileGeneration) ?? 0) > 0
}

function beginInFlightWrite(generation: number) {
  inFlightWrites.set(generation, (inFlightWrites.get(generation) ?? 0) + 1)
  updateSavingState()
}

function endInFlightWrite(generation: number) {
  const next = (inFlightWrites.get(generation) ?? 1) - 1
  if (next <= 0) inFlightWrites.delete(generation)
  else inFlightWrites.set(generation, next)
  updateSavingState()
}

function enqueueWrite(generation: number, task: () => Promise<boolean>): Promise<boolean> {
  beginInFlightWrite(generation)
  const run = writeQueue.then(async (): Promise<boolean> => {
    if (generation !== profileGeneration) return false
    try {
      return await task()
    } finally {
      endInFlightWrite(generation)
    }
  })
  writeQueue = run.then(
    () => undefined,
    () => undefined,
  )
  return run
}

function errorMessage(err: unknown): string {
  return err instanceof Error ? err.message : String(err)
}

// Lazy-created setting handles (wired on init so tests can reset modules cleanly).
let enabledSetting: ReturnType<typeof useSetting<boolean>> | null = null
let bindingsSetting: ReturnType<typeof useSetting<Record<string, unknown>>> | null = null

interface TrackedTouch {
  id: number
  startX: number
  startY: number
  lastX: number
  lastY: number
}

interface ActiveGestureCandidate {
  startTime: number
  initialDistance: number
  touches: [TrackedTouch, TrackedTouch]
  cancelled: boolean
}

let activeCandidate: ActiveGestureCandidate | null = null
let lastTwoFingerTapAt: number | null = null

function clearCandidate() {
  activeCandidate = null
}

function resetBindingsInMemory() {
  for (const id of TOUCH_GESTURE_IDS) {
    bindings[id] = DEFAULT_TOUCH_GESTURE_BINDINGS[id]
  }
}

function applyBindingsRecord(raw: unknown) {
  resetBindingsInMemory()
  if (!raw || typeof raw !== 'object' || Array.isArray(raw)) return
  for (const [key, value] of Object.entries(raw as Record<string, unknown>)) {
    if (isTouchGestureId(key) && isTouchGestureActionId(value)) {
      bindings[key] = value
    }
  }
}

function collectBindingOverrides(source: Readonly<TouchGestureBindings> = bindings): Partial<TouchGestureBindings> {
  const overrides: Partial<TouchGestureBindings> = {}
  for (const id of TOUCH_GESTURE_IDS) {
    if (source[id] !== DEFAULT_TOUCH_GESTURE_BINDINGS[id]) {
      overrides[id] = source[id]
    }
  }
  return overrides
}

function init() {
  if (initialized) return
  initialized = true

  const { ready, byKey } = useSettings()
  enabledSetting = useSetting<boolean>(TOUCH_GESTURES_ENABLED_KEY)
  bindingsSetting = useSetting<Record<string, unknown>>(TOUCH_GESTURE_BINDINGS_KEY)

  const syncFromSettings = () => {
    if (!ready.value) return
    if (byKey.value.has(TOUCH_GESTURES_ENABLED_KEY)) {
      enabled.value = enabledSetting?.ref.value === true
    } else {
      enabled.value = false
    }
    if (byKey.value.has(TOUCH_GESTURE_BINDINGS_KEY)) {
      applyBindingsRecord(bindingsSetting?.ref.value)
    } else {
      resetBindingsInMemory()
    }
  }

  watch(ready, (isReady, wasReady) => {
    if (wasReady && !isReady) {
      resetTouchGesturesForProfileLock()
    } else if (isReady) {
      syncFromSettings()
    }
  })

  watch([enabledSetting.ref, bindingsSetting.ref], () => {
    syncFromSettings()
  }, { deep: true })

  if (ready.value) {
    syncFromSettings()
  }
}

/** Clear the last touch gesture persistence error, if any. */
export function clearGestureSaveError(): void {
  saveError.value = null
}

/**
 * Reset in-memory touch gesture state, advance profile generation, and cancel
 * any in-flight gesture when the active profile locks.
 */
export function resetTouchGesturesForProfileLock(): void {
  profileGeneration += 1
  updateSavingState()
  saveError.value = null
  enabled.value = false
  resetBindingsInMemory()
  clearCandidate()
  lastTwoFingerTapAt = null
}

/** Hydrate touch gesture preferences after profile unlock. */
export async function initTouchGesturesFromSettings(): Promise<void> {
  init()
  const generation = ++profileGeneration
  updateSavingState()
  saveError.value = null
  const { initialize, byKey } = useSettings()
  await initialize()
  if (generation !== profileGeneration) return
  enabled.value = byKey.value.has(TOUCH_GESTURES_ENABLED_KEY)
    ? enabledSetting?.ref.value === true
    : false
  if (byKey.value.has(TOUCH_GESTURE_BINDINGS_KEY)) {
    applyBindingsRecord(bindingsSetting?.ref.value)
  } else {
    resetBindingsInMemory()
  }
}

// ---- Touch event recognition -----------------------------------------

function distanceBetween(ax: number, ay: number, bx: number, by: number): number {
  return Math.hypot(bx - ax, by - ay)
}

function viewportSize(): { width: number; height: number } {
  if (typeof window === 'undefined') return { width: 0, height: 0 }
  return { width: window.innerWidth || 0, height: window.innerHeight || 0 }
}

function triggerGesture(gestureId: TouchGestureId): boolean {
  if (!enabled.value) return false
  const { isSuspended } = useKeyboardShortcuts()
  if (isSuspended.value) return false
  const action = bindings[gestureId]
  if (!action || action === 'none') return false
  return dispatchAction(action)
}

function onTouchStart(e: TouchEvent) {
  if (!enabled.value) return
  if (e.defaultPrevented) {
    clearCandidate()
    return
  }

  // Only exact 2-finger touches qualify; 1-finger stays native scroll/tap,
  // 3+ fingers belong to the OS.
  if (e.touches.length !== 2) {
    if (e.touches.length > 2) {
      clearCandidate()
      lastTwoFingerTapAt = null
    }
    return
  }

  const t0 = e.touches[0]
  const t1 = e.touches[1]
  if (!t0 || !t1) return

  if (isGestureBlockedTarget(t0.target) || isGestureBlockedTarget(t1.target)) {
    clearCandidate()
    lastTwoFingerTapAt = null
    return
  }

  const { width, height } = viewportSize()
  if (
    isInSystemEdgeZone(t0.clientX, t0.clientY, width, height) ||
    isInSystemEdgeZone(t1.clientX, t1.clientY, width, height)
  ) {
    clearCandidate()
    lastTwoFingerTapAt = null
    return
  }

  activeCandidate = {
    startTime: Date.now(),
    initialDistance: distanceBetween(t0.clientX, t0.clientY, t1.clientX, t1.clientY),
    touches: [
      { id: t0.identifier, startX: t0.clientX, startY: t0.clientY, lastX: t0.clientX, lastY: t0.clientY },
      { id: t1.identifier, startX: t1.clientX, startY: t1.clientY, lastX: t1.clientX, lastY: t1.clientY },
    ],
    cancelled: false,
  }
}

function onTouchMove(e: TouchEvent) {
  if (!activeCandidate || activeCandidate.cancelled) return
  if (e.defaultPrevented || e.touches.length > 2) {
    activeCandidate.cancelled = true
    return
  }

  for (let i = 0; i < e.touches.length; i++) {
    const touch = e.touches[i]
    if (!touch) continue
    const tracked = activeCandidate.touches.find((t) => t.id === touch.identifier)
    if (tracked) {
      tracked.lastX = touch.clientX
      tracked.lastY = touch.clientY
    }
  }
}

function onTouchEnd(e: TouchEvent) {
  if (!activeCandidate) return
  const candidate = activeCandidate

  // Update final positions from changedTouches.
  for (let i = 0; i < e.changedTouches.length; i++) {
    const touch = e.changedTouches[i]
    if (!touch) continue
    const tracked = candidate.touches.find((t) => t.id === touch.identifier)
    if (tracked) {
      tracked.lastX = touch.clientX
      tracked.lastY = touch.clientY
    }
  }

  // Wait until all fingers lift before evaluating.
  if (e.touches.length > 0) return

  clearCandidate()
  if (candidate.cancelled || !enabled.value) {
    lastTwoFingerTapAt = null
    return
  }

  const now = Date.now()
  const elapsed = now - candidate.startTime
  const [a, b] = candidate.touches

  const dxA = a.lastX - a.startX
  const dyA = a.lastY - a.startY
  const dxB = b.lastX - b.startX
  const dyB = b.lastY - b.startY
  const distA = Math.hypot(dxA, dyA)
  const distB = Math.hypot(dxB, dyB)

  // Check two-finger double tap first (small drift, quick release).
  if (
    elapsed <= GESTURE_THRESHOLDS.maxTapDurationMs &&
    distA <= GESTURE_THRESHOLDS.maxTapDriftPx &&
    distB <= GESTURE_THRESHOLDS.maxTapDriftPx
  ) {
    if (
      lastTwoFingerTapAt !== null &&
      now - lastTwoFingerTapAt <= GESTURE_THRESHOLDS.maxDoubleTapGapMs
    ) {
      lastTwoFingerTapAt = null
      triggerGesture('two-finger-double-tap')
    } else {
      lastTwoFingerTapAt = now
    }
    return
  }

  // Any non-tap motion resets double-tap tracking.
  lastTwoFingerTapAt = null

  if (elapsed > GESTURE_THRESHOLDS.maxSwipeDurationMs) return

  // Exclude pinch/zoom gestures where inter-finger distance changes materially.
  const finalDistance = distanceBetween(a.lastX, a.lastY, b.lastX, b.lastY)
  const pinchDelta = Math.abs(finalDistance - candidate.initialDistance)
  const avgTravel = (distA + distB) / 2
  if (
    pinchDelta > GESTURE_THRESHOLDS.maxPinchDeltaPx ||
    (avgTravel > 0 && pinchDelta / avgTravel > GESTURE_THRESHOLDS.maxPinchRatio)
  ) {
    return
  }

  const avgDx = (dxA + dxB) / 2
  const avgDy = (dyA + dyB) / 2
  const absDx = Math.abs(avgDx)
  const absDy = Math.abs(avgDy)

  // Horizontal two-finger parallel swipe
  if (
    absDx >= GESTURE_THRESHOLDS.minSwipeDistancePx &&
    absDx >= absDy * GESTURE_THRESHOLDS.axisDominanceRatio &&
    Math.abs(dxA) >= GESTURE_THRESHOLDS.minSwipeDistancePx &&
    Math.abs(dxB) >= GESTURE_THRESHOLDS.minSwipeDistancePx &&
    dxA * dxB > 0
  ) {
    triggerGesture(avgDx > 0 ? 'two-finger-swipe-right' : 'two-finger-swipe-left')
    return
  }

  // Vertical two-finger parallel swipe
  if (
    absDy >= GESTURE_THRESHOLDS.minSwipeDistancePx &&
    absDy >= absDx * GESTURE_THRESHOLDS.axisDominanceRatio &&
    Math.abs(dyA) >= GESTURE_THRESHOLDS.minSwipeDistancePx &&
    Math.abs(dyB) >= GESTURE_THRESHOLDS.minSwipeDistancePx &&
    dyA * dyB > 0
  ) {
    triggerGesture(avgDy > 0 ? 'two-finger-swipe-down' : 'two-finger-swipe-up')
  }
}

function onTouchCancel() {
  clearCandidate()
  lastTwoFingerTapAt = null
}

function installTouchListeners() {
  if (listenerInstalled || typeof document === 'undefined') return
  listenerInstalled = true
  document.addEventListener('touchstart', onTouchStart, { passive: true })
  document.addEventListener('touchmove', onTouchMove, { passive: true })
  document.addEventListener('touchend', onTouchEnd, { passive: true })
  document.addEventListener('touchcancel', onTouchCancel, { passive: true })
}

// ---- Mutations --------------------------------------------------------

function setEnabled(value: boolean): Promise<boolean> {
  init()
  const generation = profileGeneration
  return enqueueWrite(generation, async () => {
    const { ready, byKey } = useSettings()
    if (!ready.value || !byKey.value.has(TOUCH_GESTURES_ENABLED_KEY) || !enabledSetting) {
      if (generation === profileGeneration) {
        saveError.value = inputText('settings.personalization.input.gestureUnavailableError')
      }
      return false
    }
    saveError.value = null
    try {
      await enabledSetting.set(value)
    } catch (err) {
      if (generation === profileGeneration) {
        saveError.value = inputText('settings.personalization.input.saveGestureError', {
          msg: errorMessage(err),
        })
      }
      return false
    }
    if (generation !== profileGeneration) return false
    enabled.value = value
    if (!value) {
      clearCandidate()
      lastTwoFingerTapAt = null
    }
    return true
  })
}

function setGestureAction(
  gestureId: TouchGestureId,
  action: TouchGestureActionId,
): Promise<boolean> {
  init()
  const generation = profileGeneration
  return enqueueWrite(generation, async () => {
    const { ready, byKey } = useSettings()
    if (!ready.value || !byKey.value.has(TOUCH_GESTURE_BINDINGS_KEY) || !bindingsSetting) {
      if (generation === profileGeneration) {
        saveError.value = inputText('settings.personalization.input.gestureUnavailableError')
      }
      return false
    }
    saveError.value = null
    // Compute next bindings inside the serialized task so rapid consecutive
    // edits layer on top of the latest persisted state instead of clobbering.
    const nextBindings: TouchGestureBindings = { ...bindings, [gestureId]: action }
    try {
      await bindingsSetting.set(collectBindingOverrides(nextBindings))
    } catch (err) {
      if (generation === profileGeneration) {
        saveError.value = inputText('settings.personalization.input.saveGestureError', {
          msg: errorMessage(err),
        })
      }
      return false
    }
    if (generation !== profileGeneration) return false
    bindings[gestureId] = action
    return true
  })
}

function resetGesture(gestureId: TouchGestureId): Promise<boolean> {
  return setGestureAction(gestureId, DEFAULT_TOUCH_GESTURE_BINDINGS[gestureId])
}

function resetAllGestures(): Promise<boolean> {
  init()
  const generation = profileGeneration
  return enqueueWrite(generation, async () => {
    const { ready, byKey } = useSettings()
    if (!ready.value || !byKey.value.has(TOUCH_GESTURE_BINDINGS_KEY) || !bindingsSetting) {
      if (generation === profileGeneration) {
        saveError.value = inputText('settings.personalization.input.gestureUnavailableError')
      }
      return false
    }
    saveError.value = null
    try {
      await bindingsSetting.reset()
    } catch (err) {
      if (generation === profileGeneration) {
        saveError.value = inputText('settings.personalization.input.saveGestureError', {
          msg: errorMessage(err),
        })
      }
      return false
    }
    if (generation !== profileGeneration) return false
    resetBindingsInMemory()
    return true
  })
}

/** Return another gesture already mapped to the same non-'none' action, if any. */
export function findGestureActionDuplicate(
  gestureId: TouchGestureId,
  action: TouchGestureActionId,
): TouchGestureId | null {
  if (action === 'none') return null
  for (const id of TOUCH_GESTURE_IDS) {
    if (id !== gestureId && bindings[id] === action) return id
  }
  return null
}

export function gestureName(id: TouchGestureId): string {
  const def = TOUCH_GESTURE_DEFINITIONS.find((g) => g.id === id)
  return def ? inputText(def.i18nKey) : id
}

const hasCustomGestureBindings = computed(() =>
  TOUCH_GESTURE_IDS.some((id) => bindings[id] !== DEFAULT_TOUCH_GESTURE_BINDINGS[id]),
)

const gesturesReady = computed(() => {
  const { ready, byKey } = useSettings()
  return (
    ready.value &&
    byKey.value.has(TOUCH_GESTURES_ENABLED_KEY) &&
    byKey.value.has(TOUCH_GESTURE_BINDINGS_KEY)
  )
})

export function useTouchGestures() {
  init()

  if (getCurrentInstance()) {
    onMounted(() => {
      installTouchListeners()
    })
  }

  return {
    enabled: readonly(enabled),
    bindings: readonly(bindings) as Readonly<TouchGestureBindings>,
    definitions: TOUCH_GESTURE_DEFINITIONS,
    safeActions: SAFE_GESTURE_ACTION_IDS,
    hasCustomBindings: hasCustomGestureBindings,
    ready: gesturesReady,
    saving: readonly(saving),
    saveError: readonly(saveError),
    clearError: clearGestureSaveError,
    setEnabled,
    setGestureAction,
    resetGesture,
    resetAllGestures,
    findDuplicateAction: findGestureActionDuplicate,
    gestureName,
  }
}
