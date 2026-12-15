import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import { nextTick } from 'vue'
import { mount } from '@vue/test-utils'
import { i18n } from '@/i18n'
import { clearSettingsCache, type SettingEntry } from '@/composables/useSettings'
import { useKeyboardShortcuts } from '@/composables/useKeyboardShortcuts'
import { useTouchGestures, initTouchGesturesFromSettings } from '@/composables/useTouchGestures'
import {
  TOUCH_GESTURE_BINDINGS_KEY,
  TOUCH_GESTURES_ENABLED_KEY,
} from '@/settings/inputGestureRegistry'
import KeyboardGesturesSettingsPanel from '@/components/settings/KeyboardGesturesSettingsPanel.vue'

const mocks = vi.hoisted(() => ({
  invoke: vi.fn<(command: string, args?: Record<string, unknown>) => Promise<unknown>>(),
  listen: vi.fn<() => Promise<() => void>>(),
}))

vi.mock('@/composables/useLocalApi', () => ({
  useLocalApi: () => ({ invoke: mocks.invoke }),
}))
vi.mock('@tauri-apps/api/event', () => ({ listen: mocks.listen }))

function makeSettingsEntries(enabled = false): SettingEntry[] {
  return [
    {
      key: 'input.keyboard_shortcuts',
      scope: 'sync',
      category: 'Input',
      label: 'Custom keyboard shortcuts',
      description: '',
      kind: 'json',
      default_value: '{}',
      current_value: '{}',
      is_default: true,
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
      current_value: '{}',
      is_default: true,
    },
  ]
}

beforeEach(async () => {
  mocks.invoke.mockReset().mockImplementation(async (command) => {
    if (command === 'list_settings') return makeSettingsEntries(false)
    return undefined
  })
  mocks.listen.mockReset().mockResolvedValue(() => {})
  clearSettingsCache()
  await useKeyboardShortcuts().resetAll()
  useKeyboardShortcuts().clearError()
  await useTouchGestures().setEnabled(false)
  await useTouchGestures().resetAllGestures()
  useTouchGestures().clearError()
})

afterEach(() => {
  document.body.innerHTML = ''
})

async function flushAsync() {
  for (let i = 0; i < 6; i++) await Promise.resolve()
  await nextTick()
}

function mountPanel() {
  return mount(KeyboardGesturesSettingsPanel, {
    global: { plugins: [i18n] },
    attachTo: document.body,
  })
}

describe('KeyboardGesturesSettingsPanel', () => {
  it('rebinds a shortcut, suspends global dispatch while recording, and resets cleanly', async () => {
    const wrapper = mountPanel()
    const { shortcuts, isSuspended } = useKeyboardShortcuts()

    const trigger = wrapper.get('[data-testid="shortcut-trigger-search"]')
    await trigger.trigger('click')
    await nextTick()

    expect(isSuspended.value).toBe(true)
    const recorder = wrapper.get('[data-testid="shortcut-recorder-search"]')
    expect(document.activeElement).toBe(recorder.element)

    await recorder.trigger('keydown', { key: 'k', ctrlKey: true, metaKey: true })
    await nextTick()

    expect(isSuspended.value).toBe(false)
    expect(shortcuts.search!.keys.key).toBe('k')

    // Per-row reset restores default
    await wrapper.get('[data-testid="shortcut-reset-search"]').trigger('click')
    expect(shortcuts.search!.keys.key).toBe('f')

    wrapper.unmount()
  })

  it('cancels recording on Escape without changing the binding', async () => {
    const wrapper = mountPanel()
    const { shortcuts, isSuspended } = useKeyboardShortcuts()

    await wrapper.get('[data-testid="shortcut-trigger-search"]').trigger('click')
    await nextTick()
    expect(isSuspended.value).toBe(true)

    await wrapper.get('[data-testid="shortcut-recorder-search"]').trigger('keydown', { key: 'Escape' })
    await nextTick()

    expect(isSuspended.value).toBe(false)
    expect(shortcuts.search!.keys.key).toBe('f')
    expect(wrapper.find('[data-testid="shortcut-recorder-search"]').exists()).toBe(false)

    wrapper.unmount()
  })

  it('surfaces a conflict alert and supports swapping bindings cleanly', async () => {
    const wrapper = mountPanel()
    const { shortcuts } = useKeyboardShortcuts()

    await wrapper.get('[data-testid="shortcut-trigger-search"]').trigger('click')
    await nextTick()

    // Press toggle-sidebar's default binding (Cmd/Ctrl+B)
    await wrapper.get('[data-testid="shortcut-recorder-search"]').trigger('keydown', {
      key: 'b',
      ctrlKey: true,
      metaKey: true,
    })
    await nextTick()

    expect(wrapper.find('[data-testid="shortcut-conflict-alert"]').exists()).toBe(true)
    expect(shortcuts.search!.keys.key).toBe('f')
    expect(shortcuts['toggle-sidebar']!.keys.key).toBe('b')

    await wrapper.get('[data-testid="shortcut-conflict-swap"]').trigger('click')
    await nextTick()

    expect(wrapper.find('[data-testid="shortcut-conflict-alert"]').exists()).toBe(false)
    expect(shortcuts.search!.keys.key).toBe('b')
    expect(shortcuts['toggle-sidebar']!.keys.key).toBe('f')

    // Reset all restores both
    await wrapper.get('[data-testid="reset-all-shortcuts"]').trigger('click')
    expect(shortcuts.search!.keys.key).toBe('f')
    expect(shortcuts['toggle-sidebar']!.keys.key).toBe('b')

    wrapper.unmount()
  })

  it('disables touch gesture controls until settings are ready and keys exist', async () => {
    const wrapper = mountPanel()
    const toggle = wrapper.get('[data-testid="touch-gestures-toggle"]')
    expect((toggle.element as HTMLButtonElement).disabled).toBe(true)

    await initTouchGesturesFromSettings()
    await nextTick()
    expect((toggle.element as HTMLButtonElement).disabled).toBe(false)

    wrapper.unmount()
  })

  it('keeps touch gestures opt-in by default and allows configuring and resetting bindings once enabled', async () => {
    await initTouchGesturesFromSettings()
    const wrapper = mountPanel()
    const { bindings } = useTouchGestures()

    expect(wrapper.find('[data-testid="touch-gestures-disabled-hint"]').exists()).toBe(true)
    expect(wrapper.find('[data-testid="touch-gestures-list"]').exists()).toBe(false)

    await wrapper.get('[data-testid="touch-gestures-toggle"]').trigger('click')
    await flushAsync()

    expect(wrapper.find('[data-testid="touch-gestures-list"]').exists()).toBe(true)

    const select = wrapper.get('[data-testid="gesture-select-two-finger-swipe-up"]')
    await select.setValue('nav-back')
    await flushAsync()

    expect(bindings['two-finger-swipe-up']).toBe('nav-back')
    // Duplicate notice appears because two-finger-swipe-right also maps to nav-back
    expect(wrapper.find('[data-testid="gesture-duplicate-two-finger-swipe-up"]').exists()).toBe(true)

    await wrapper.get('[data-testid="reset-all-gestures"]').trigger('click')
    await flushAsync()
    expect(bindings['two-finger-swipe-up']).toBe('none')

    wrapper.unmount()
  })

  it('displays localized errors and rolls back UI state when shortcut or gesture writes fail', async () => {
    await initTouchGesturesFromSettings()
    const wrapper = mountPanel()
    const { shortcuts } = useKeyboardShortcuts()

    // Failing keyboard shortcut write
    mocks.invoke.mockRejectedValueOnce(new Error('sqlite busy'))
    await wrapper.get('[data-testid="shortcut-trigger-search"]').trigger('click')
    await nextTick()
    await wrapper.get('[data-testid="shortcut-recorder-search"]').trigger('keydown', {
      key: 'k',
      ctrlKey: true,
      metaKey: true,
    })
    await flushAsync()

    expect(shortcuts.search!.keys.key).toBe('f')
    expect(wrapper.get('[data-testid="shortcut-save-error"]').text()).toContain('sqlite busy')

    // Enable gestures first, then fail a gesture binding update and confirm select snaps back
    await wrapper.get('[data-testid="touch-gestures-toggle"]').trigger('click')
    await flushAsync()

    mocks.invoke.mockRejectedValueOnce(new Error('permission denied'))
    const select = wrapper.get('[data-testid="gesture-select-two-finger-swipe-up"]')
    await select.setValue('settings')
    await flushAsync()

    expect((select.element as HTMLSelectElement).value).toBe('none')
    expect(wrapper.get('[data-testid="gesture-save-error"]').text()).toContain('permission denied')

    wrapper.unmount()
  })
})
