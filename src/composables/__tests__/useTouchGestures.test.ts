import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import { defineComponent, h, nextTick } from 'vue'
import { mount } from '@vue/test-utils'
import type { SettingEntry } from '@/composables/useSettings'
import {
  INPUT_DEVICE_SETTING_DEFINITIONS,
  TOUCH_GESTURE_BINDINGS_KEY,
  TOUCH_GESTURES_ENABLED_KEY,
} from '@/settings/inputGestureRegistry'

const mocks = vi.hoisted(() => ({
  invoke: vi.fn<(command: string, args?: Record<string, unknown>) => Promise<unknown>>(),
  listen: vi.fn<() => Promise<() => void>>(),
}))

vi.mock('@/composables/useLocalApi', () => ({ useLocalApi: () => ({ invoke: mocks.invoke }) }))
vi.mock('@tauri-apps/api/event', () => ({ listen: mocks.listen }))

function makeDeviceEntries(
  enabled = false,
  bindings: Record<string, string> = {},
  shortcuts: Record<string, unknown> = {},
): SettingEntry[] {
  return [
    {
      key: 'input.keyboard_shortcuts',
      scope: 'sync',
      category: 'Input',
      label: 'Custom keyboard shortcuts',
      description: '',
      kind: 'json',
      default_value: '{}',
      current_value: JSON.stringify(shortcuts),
      is_default: Object.keys(shortcuts).length === 0,
    },
    {
      key: TOUCH_GESTURES_ENABLED_KEY,
      scope: 'device',
      category: 'Input',
      label: 'Touch gesture shortcuts',
      description: '',
      kind: 'bool',
      default_value: 'false',
      current_value: enabled ? 'true' : 'false',
      is_default: !enabled,
    },
    {
      key: TOUCH_GESTURE_BINDINGS_KEY,
      scope: 'device',
      category: 'Input',
      label: 'Touch gesture bindings',
      description: '',
      kind: 'json',
      default_value: '{}',
      current_value: JSON.stringify(bindings),
      is_default: Object.keys(bindings).length === 0,
    },
  ]
}

interface FakeTouchInit {
  identifier: number
  clientX: number
  clientY: number
  target: EventTarget
}

function dispatchTouch(
  type: 'touchstart' | 'touchmove' | 'touchend' | 'touchcancel',
  target: EventTarget,
  touches: FakeTouchInit[],
  changedTouches: FakeTouchInit[] = touches,
): Event {
  const event = new Event(type, { bubbles: true, cancelable: true })
  Object.defineProperty(event, 'touches', { value: touches })
  Object.defineProperty(event, 'changedTouches', { value: changedTouches })
  target.dispatchEvent(event)
  return event
}

function performTwoFingerSwipe(
  target: EventTarget,
  startA: [number, number],
  startB: [number, number],
  endA: [number, number],
  endB: [number, number],
) {
  const tStart: FakeTouchInit[] = [
    { identifier: 1, clientX: startA[0], clientY: startA[1], target },
    { identifier: 2, clientX: startB[0], clientY: startB[1], target },
  ]
  const tEnd: FakeTouchInit[] = [
    { identifier: 1, clientX: endA[0], clientY: endA[1], target },
    { identifier: 2, clientX: endB[0], clientY: endB[1], target },
  ]
  dispatchTouch('touchstart', target, tStart)
  dispatchTouch('touchmove', target, tEnd)
  dispatchTouch('touchend', target, [], tEnd)
}

function performTwoFingerTap(target: EventTarget, a: [number, number], b: [number, number]) {
  const pts: FakeTouchInit[] = [
    { identifier: 1, clientX: a[0], clientY: a[1], target },
    { identifier: 2, clientX: b[0], clientY: b[1], target },
  ]
  dispatchTouch('touchstart', target, pts)
  dispatchTouch('touchend', target, [], pts)
}

beforeEach(() => {
  vi.resetModules()
  mocks.invoke.mockReset().mockImplementation(async (command) => {
    if (command === 'list_settings') return makeDeviceEntries(false, {})
    return undefined
  })
  mocks.listen.mockReset().mockResolvedValue(() => {})
  Object.defineProperty(window, 'innerWidth', { value: 400, configurable: true })
  Object.defineProperty(window, 'innerHeight', { value: 800, configurable: true })
})

afterEach(() => {
  document.body.innerHTML = ''
})

describe('isolated device registry definitions', () => {
  it('declares touch gesture keys as device-scoped and opt-in by default', () => {
    const enabledDef = INPUT_DEVICE_SETTING_DEFINITIONS.find(
      (d) => d.key === TOUCH_GESTURES_ENABLED_KEY,
    )
    const bindingsDef = INPUT_DEVICE_SETTING_DEFINITIONS.find(
      (d) => d.key === TOUCH_GESTURE_BINDINGS_KEY,
    )

    expect(enabledDef).toBeDefined()
    expect(enabledDef?.scope).toBe('device')
    expect(enabledDef?.kind).toBe('bool')
    expect(enabledDef?.default_value).toBe('false')

    expect(bindingsDef).toBeDefined()
    expect(bindingsDef?.scope).toBe('device')
    expect(bindingsDef?.kind).toBe('json')
    expect(bindingsDef?.default_value).toBe('{}')
  })
})

describe('useTouchGestures', () => {
  it('stays disabled by default and ignores gestures until opted in', async () => {
    const { useKeyboardShortcuts } = await import('@/composables/useKeyboardShortcuts')
    const { useTouchGestures } = await import('@/composables/useTouchGestures')
    const calls: string[] = []

    const wrapper = mount(defineComponent({
      setup() {
        const { registerAction } = useKeyboardShortcuts()
        registerAction('nav-back', () => calls.push('nav-back'))
        useTouchGestures()
        return () => h('div', { class: 'surface' })
      },
    }), { attachTo: document.body })

    performTwoFingerSwipe(wrapper.element, [100, 300], [100, 360], [220, 300], [220, 360])
    expect(calls).toEqual([])
    wrapper.unmount()
  })

  it('dispatches safe navigation actions through the existing shortcut lifecycle when enabled', async () => {
    const { useKeyboardShortcuts } = await import('@/composables/useKeyboardShortcuts')
    const { useTouchGestures, initTouchGesturesFromSettings } = await import('@/composables/useTouchGestures')
    const calls: string[] = []

    await initTouchGesturesFromSettings()

    const wrapper = mount(defineComponent({
      setup() {
        const { registerAction } = useKeyboardShortcuts()
        registerAction('nav-back', () => calls.push('nav-back'))
        registerAction('nav-forward', () => calls.push('nav-forward'))
        registerAction('search', () => calls.push('search'))
        registerAction('toggle-sidebar', () => calls.push('toggle-sidebar'))
        useTouchGestures()
        return () => h('div', { class: 'surface' })
      },
    }), { attachTo: document.body })

    const gestures = useTouchGestures()
    await gestures.setEnabled(true)

    // Two-finger swipe right → nav-back
    performTwoFingerSwipe(wrapper.element, [100, 300], [100, 360], [220, 300], [220, 360])
    // Two-finger swipe left → nav-forward
    performTwoFingerSwipe(wrapper.element, [260, 300], [260, 360], [120, 300], [120, 360])
    // Two-finger swipe down → search
    performTwoFingerSwipe(wrapper.element, [150, 200], [210, 200], [150, 320], [210, 320])
    // Two-finger double tap → toggle-sidebar
    performTwoFingerTap(wrapper.element, [160, 300], [220, 300])
    performTwoFingerTap(wrapper.element, [160, 300], [220, 300])

    expect(calls).toEqual(['nav-back', 'nav-forward', 'search', 'toggle-sidebar'])
    expect(mocks.invoke).toHaveBeenCalledWith('set_setting', {
      key: TOUCH_GESTURES_ENABLED_KEY,
      value: 'true',
    })

    wrapper.unmount()
  })

  it('never disrupts single-finger scroll, pinch-zoom, or system edge zones', async () => {
    const { useKeyboardShortcuts } = await import('@/composables/useKeyboardShortcuts')
    const { useTouchGestures, isInSystemEdgeZone, initTouchGesturesFromSettings } = await import('@/composables/useTouchGestures')
    const calls: string[] = []

    await initTouchGesturesFromSettings()

    const wrapper = mount(defineComponent({
      setup() {
        const { registerAction } = useKeyboardShortcuts()
        registerAction('nav-back', () => calls.push('nav-back'))
        registerAction('nav-forward', () => calls.push('nav-forward'))
        useTouchGestures()
        return () => h('div')
      },
    }), { attachTo: document.body })

    await useTouchGestures().setEnabled(true)

    // Single-finger horizontal swipe (scrolling)
    const oneStart: FakeTouchInit[] = [{ identifier: 1, clientX: 100, clientY: 300, target: wrapper.element }]
    const oneEnd: FakeTouchInit[] = [{ identifier: 1, clientX: 260, clientY: 300, target: wrapper.element }]
    dispatchTouch('touchstart', wrapper.element, oneStart)
    dispatchTouch('touchmove', wrapper.element, oneEnd)
    dispatchTouch('touchend', wrapper.element, [], oneEnd)

    // Pinch-to-zoom (fingers spreading apart)
    performTwoFingerSwipe(wrapper.element, [180, 300], [220, 300], [100, 300], [320, 300])

    // Starting inside left system back edge zone (x = 12 < 28)
    expect(isInSystemEdgeZone(12, 300, 400, 800)).toBe(true)
    performTwoFingerSwipe(wrapper.element, [12, 300], [12, 360], [160, 300], [160, 360])

    expect(calls).toEqual([])
    wrapper.unmount()
  })

  it('blocks gestures on editable controls, media elements, canvas, and drag/reorder surfaces', async () => {
    const { isGestureBlockedTarget } = await import('@/composables/useTouchGestures')

    const input = document.createElement('input')
    const textarea = document.createElement('textarea')
    const editable = document.createElement('div')
    editable.setAttribute('contenteditable', 'true')
    const video = document.createElement('video')
    const audio = document.createElement('audio')
    const canvas = document.createElement('canvas')
    const draggable = document.createElement('div')
    draggable.setAttribute('draggable', 'true')
    const reorderChild = document.createElement('span')
    const reorderContainer = document.createElement('div')
    reorderContainer.setAttribute('data-reorder', 'true')
    reorderContainer.appendChild(reorderChild)
    const noGesture = document.createElement('div')
    noGesture.setAttribute('data-no-gestures', 'true')
    const touchActionNone = document.createElement('div')
    touchActionNone.style.touchAction = 'none'
    const normalDiv = document.createElement('div')

    for (const el of [
      input,
      textarea,
      editable,
      video,
      audio,
      canvas,
      draggable,
      reorderChild,
      noGesture,
      touchActionNone,
    ]) {
      expect(isGestureBlockedTarget(el), el.tagName).toBe(true)
    }
    expect(isGestureBlockedTarget(normalDiv)).toBe(false)
  })

  it('isolates both keyboard shortcuts and touch gestures across profile lock and switch', async () => {
    const { clearSettingsCache } = await import('@/composables/useSettings')
    const { useKeyboardShortcuts, initShortcutsFromSettings } = await import('@/composables/useKeyboardShortcuts')
    const { useTouchGestures, initTouchGesturesFromSettings } = await import('@/composables/useTouchGestures')

    // Profile A: custom keyboard shortcut + touch gestures enabled + custom binding
    mocks.invoke.mockImplementation(async (command) => {
      if (command === 'list_settings') {
        return makeDeviceEntries(
          true,
          { 'two-finger-swipe-up': 'settings' },
          { search: { mod: true, shift: false, alt: false, key: 'k' } },
        )
      }
      return undefined
    })

    await initShortcutsFromSettings()
    await initTouchGesturesFromSettings()
    await nextTick()

    const kb = useKeyboardShortcuts()
    const gestures = useTouchGestures()
    expect(kb.shortcuts.search!.keys.key).toBe('k')
    expect(gestures.enabled.value).toBe(true)
    expect(gestures.bindings['two-finger-swipe-up']).toBe('settings')

    // Profile A locks -> clearSettingsCache triggers automatic profile-lock isolation
    clearSettingsCache()
    await nextTick()

    expect(kb.shortcuts.search!.keys.key).toBe('f')
    expect(gestures.enabled.value).toBe(false)
    expect(gestures.bindings['two-finger-swipe-up']).toBe('none')

    // Profile B unlocks with defaults -> none of Profile A's preferences leak
    mocks.invoke.mockImplementation(async (command) => {
      if (command === 'list_settings') return makeDeviceEntries(false, {}, {})
      return undefined
    })
    await initShortcutsFromSettings()
    await initTouchGesturesFromSettings()
    await nextTick()

    expect(kb.shortcuts.search!.keys.key).toBe('f')
    expect(gestures.enabled.value).toBe(false)
    expect(gestures.bindings['two-finger-swipe-up']).toBe('none')
  })

  it('does not mutate touch gesture state before a write succeeds and reports localized errors on failure', async () => {
    const { useTouchGestures, initTouchGesturesFromSettings } = await import('@/composables/useTouchGestures')
    await initTouchGesturesFromSettings()
    const gestures = useTouchGestures()

    let resolveWrite!: () => void
    let rejectWrite!: (err: Error) => void
    const pendingToggle = new Promise<void>((res, rej) => {
      resolveWrite = res
      rejectWrite = rej
    })

    mocks.invoke.mockImplementationOnce(async () => pendingToggle)
    const togglePromise = gestures.setEnabled(true)

    // State must NOT flip while the IPC write is still pending.
    expect(gestures.enabled.value).toBe(false)

    rejectWrite(new Error('storage readonly'))
    expect(await togglePromise).toBe(false)
    expect(gestures.enabled.value).toBe(false)
    expect(gestures.saveError.value).toContain('storage readonly')

    // Now test a succeeding write followed by a failing binding update.
    mocks.invoke.mockImplementationOnce(async () => undefined)
    expect(await gestures.setEnabled(true)).toBe(true)
    expect(gestures.enabled.value).toBe(true)
    expect(gestures.saveError.value).toBeNull()

    mocks.invoke.mockRejectedValueOnce(new Error('write denied'))
    expect(await gestures.setGestureAction('two-finger-swipe-up', 'settings')).toBe(false)
    expect(gestures.bindings['two-finger-swipe-up']).toBe('none')
    expect(gestures.saveError.value).toContain('write denied')
    void resolveWrite
  })

  it('prevents pending shortcut and gesture writes from corrupting the next profile after lock', async () => {
    const { clearSettingsCache } = await import('@/composables/useSettings')
    const { useKeyboardShortcuts, initShortcutsFromSettings } = await import('@/composables/useKeyboardShortcuts')
    const { useTouchGestures, initTouchGesturesFromSettings } = await import('@/composables/useTouchGestures')

    await initShortcutsFromSettings()
    await initTouchGesturesFromSettings()
    await nextTick()

    const kb = useKeyboardShortcuts()
    const gestures = useTouchGestures()

    let rejectShortcutWrite!: (err: Error) => void
    const pendingShortcut = new Promise<void>((_, rej) => { rejectShortcutWrite = rej })
    let resolveGestureWrite!: () => void
    const pendingGesture = new Promise<void>((res) => { resolveGestureWrite = res })

    mocks.invoke.mockImplementation(async (command, args) => {
      if (command === 'set_setting' && args?.key === 'input.keyboard_shortcuts') return pendingShortcut
      if (command === 'set_setting' && args?.key === TOUCH_GESTURES_ENABLED_KEY) return pendingGesture
      if (command === 'list_settings') {
        return makeDeviceEntries(
          false,
          { 'two-finger-swipe-up': 'toggle-chat' },
          { search: { mod: true, shift: false, alt: false, key: 'p' } },
        )
      }
      return undefined
    })

    // Profile A starts both writes, which remain pending.
    const kbResult = kb.updateShortcut('search', { mod: true, shift: false, alt: false, key: 'k' })
    const gesturePromise = gestures.setEnabled(true)

    // Profile A locks while writes are still pending, then Profile B unlocks.
    clearSettingsCache()
    await nextTick()
    await initShortcutsFromSettings()
    await initTouchGesturesFromSettings()
    await nextTick()

    expect(kb.shortcuts.search!.keys.key).toBe('p')
    expect(gestures.enabled.value).toBe(false)
    expect(gestures.bindings['two-finger-swipe-up']).toBe('toggle-chat')

    // Profile A's pending writes now settle (one rejects, one resolves late).
    rejectShortcutWrite(new Error('profile A locked'))
    resolveGestureWrite()
    if (kbResult.status === 'updated') {
      expect(await kbResult.persisted).toBe(false)
    }
    expect(await gesturePromise).toBe(false)
    await nextTick()

    // Profile B's state and error banners must remain completely untouched.
    expect(kb.shortcuts.search!.keys.key).toBe('p')
    expect(kb.saveError.value).toBeNull()
    expect(gestures.enabled.value).toBe(false)
    expect(gestures.bindings['two-finger-swipe-up']).toBe('toggle-chat')
    expect(gestures.saveError.value).toBeNull()
  })

  it('refuses writes and stays unready when profile is not hydrated or device keys are absent', async () => {
    const { useTouchGestures, initTouchGesturesFromSettings } = await import('@/composables/useTouchGestures')
    const gestures = useTouchGestures()

    // Before hydration: ready is false and all setters refuse to mutate or report success.
    expect(gestures.ready.value).toBe(false)
    expect(await gestures.setEnabled(true)).toBe(false)
    expect(gestures.enabled.value).toBe(false)
    expect(gestures.saveError.value).toBeTruthy()
    expect(await gestures.setGestureAction('two-finger-swipe-up', 'settings')).toBe(false)
    expect(gestures.bindings['two-finger-swipe-up']).toBe('none')
    expect(await gestures.resetAllGestures()).toBe(false)

    // Hydrate with registry missing the new device keys -> still refuses writes.
    mocks.invoke.mockImplementation(async (command) => {
      if (command === 'list_settings') {
        return makeDeviceEntries(false, {}).filter(
          (e) => e.key !== TOUCH_GESTURES_ENABLED_KEY && e.key !== TOUCH_GESTURE_BINDINGS_KEY,
        )
      }
      return undefined
    })
    await initTouchGesturesFromSettings()
    expect(gestures.ready.value).toBe(false)
    expect(await gestures.setEnabled(true)).toBe(false)
    expect(gestures.enabled.value).toBe(false)
    expect(await gestures.setGestureAction('two-finger-swipe-up', 'settings')).toBe(false)
    expect(gestures.bindings['two-finger-swipe-up']).toBe('none')
    expect(mocks.invoke).not.toHaveBeenCalledWith('set_setting', expect.anything())
  })

  it('serializes rapid gesture edits so earlier edits are preserved and drops queued writes on lock', async () => {
    const { clearSettingsCache } = await import('@/composables/useSettings')
    const { useTouchGestures, initTouchGesturesFromSettings } = await import('@/composables/useTouchGestures')

    await initTouchGesturesFromSettings()
    const gestures = useTouchGestures()
    expect(await gestures.setEnabled(true)).toBe(true)

    const resolvers: Array<() => void> = []
    const writtenPayloads: string[] = []
    mocks.invoke.mockImplementation((command, args) => {
      if (command === 'set_setting' && args?.key === TOUCH_GESTURE_BINDINGS_KEY) {
        writtenPayloads.push(String(args.value ?? ''))
        return new Promise<void>((res) => { resolvers.push(res) })
      }
      return Promise.resolve(undefined)
    })

    const p1 = gestures.setGestureAction('two-finger-swipe-up', 'settings')
    const p2 = gestures.setGestureAction('two-finger-swipe-down', 'toggle-chat')
    await Promise.resolve()

    // Serialized: only first write hits IPC until it resolves.
    expect(gestures.saving.value).toBe(true)
    expect(writtenPayloads).toHaveLength(1)
    expect(JSON.parse(writtenPayloads[0]!)).toEqual({ 'two-finger-swipe-up': 'settings' })

    resolvers[0]!()
    expect(await p1).toBe(true)
    await Promise.resolve()

    // Second write layers on top of the first without losing it.
    expect(writtenPayloads).toHaveLength(2)
    expect(JSON.parse(writtenPayloads[1]!)).toEqual({
      'two-finger-swipe-up': 'settings',
      'two-finger-swipe-down': 'toggle-chat',
    })

    resolvers[1]!()
    expect(await p2).toBe(true)
    expect(gestures.saving.value).toBe(false)
    expect(gestures.bindings['two-finger-swipe-up']).toBe('settings')
    expect(gestures.bindings['two-finger-swipe-down']).toBe('toggle-chat')

    // Now queue two edits and lock mid-first-write: queued second write must never hit IPC.
    const p3 = gestures.setGestureAction('two-finger-swipe-up', 'nav-back')
    const p4 = gestures.setGestureAction('two-finger-swipe-left', 'settings')
    await Promise.resolve()
    expect(writtenPayloads).toHaveLength(3)

    clearSettingsCache()
    await nextTick()
    expect(gestures.saving.value).toBe(false)

    resolvers[2]!()
    expect(await p3).toBe(false)
    expect(await p4).toBe(false)
    expect(writtenPayloads).toHaveLength(3)
  })
})
