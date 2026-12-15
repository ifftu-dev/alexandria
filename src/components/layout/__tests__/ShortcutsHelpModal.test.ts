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
import ShortcutsHelpModal from '@/components/layout/ShortcutsHelpModal.vue'

const mocks = vi.hoisted(() => ({
  invoke: vi.fn<(command: string, args?: Record<string, unknown>) => Promise<unknown>>(),
  listen: vi.fn<() => Promise<() => void>>(),
}))

vi.mock('@/composables/useLocalApi', () => ({
  useLocalApi: () => ({ invoke: mocks.invoke }),
}))
vi.mock('@tauri-apps/api/event', () => ({ listen: mocks.listen }))

function makeSettingsEntries(): SettingEntry[] {
  return [
    {
      key: TOUCH_GESTURES_ENABLED_KEY,
      scope: 'device',
      category: 'Input',
      label: 'Touch gesture shortcuts',
      description: '',
      kind: 'bool',
      default_value: 'false',
      current_value: 'false',
      is_default: true,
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
    if (command === 'list_settings') return makeSettingsEntries()
    return undefined
  })
  mocks.listen.mockReset().mockResolvedValue(() => {})
  clearSettingsCache()
  await useKeyboardShortcuts().resetAll()
  await initTouchGesturesFromSettings()
})

afterEach(() => {
  document.body.innerHTML = ''
})

describe('ShortcutsHelpModal', () => {
  it('shows live keyboard shortcuts and hides touch gestures when gestures are off', () => {
    const wrapper = mount(ShortcutsHelpModal, {
      props: { open: true },
      global: {
        plugins: [i18n],
        stubs: { Teleport: true },
      },
    })

    expect(wrapper.text()).toContain('Search')
    expect(wrapper.find('[data-testid="shortcuts-modal-gestures"]').exists()).toBe(false)
    wrapper.unmount()
  })

  it('shows active touch gestures alongside keyboard shortcuts when opt-in gestures are enabled', async () => {
    await useTouchGestures().setEnabled(true)

    const wrapper = mount(ShortcutsHelpModal, {
      props: { open: true },
      global: {
        plugins: [i18n],
        stubs: { Teleport: true },
      },
    })
    await nextTick()

    const gestureSection = wrapper.get('[data-testid="shortcuts-modal-gestures"]')
    expect(gestureSection.text()).toContain('Two-finger swipe right')
    expect(gestureSection.text()).toContain('Navigate back')
    // Unassigned default ('two-finger-swipe-up' -> 'none') is omitted
    expect(gestureSection.text()).not.toContain('Two-finger swipe up')
    wrapper.unmount()
  })
})
