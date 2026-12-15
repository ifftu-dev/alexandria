import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import { nextTick } from 'vue'
import { mount } from '@vue/test-utils'
import { i18n } from '@/i18n'
import { useKeyboardShortcuts } from '@/composables/useKeyboardShortcuts'
import { useTouchGestures } from '@/composables/useTouchGestures'
import KeyboardGesturesSettingsPanel from '@/components/settings/KeyboardGesturesSettingsPanel.vue'

vi.mock('@/composables/useLocalApi', () => ({
  useLocalApi: () => ({ invoke: vi.fn().mockResolvedValue(undefined) }),
}))

beforeEach(async () => {
  useKeyboardShortcuts().resetAll()
  await useTouchGestures().setEnabled(false)
  await useTouchGestures().resetAllGestures()
})

afterEach(() => {
  document.body.innerHTML = ''
})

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

  it('keeps touch gestures opt-in by default and allows configuring and resetting bindings once enabled', async () => {
    const wrapper = mountPanel()
    const { bindings } = useTouchGestures()

    expect(wrapper.find('[data-testid="touch-gestures-disabled-hint"]').exists()).toBe(true)
    expect(wrapper.find('[data-testid="touch-gestures-list"]').exists()).toBe(false)

    await wrapper.get('[data-testid="touch-gestures-toggle"]').trigger('click')
    await nextTick()

    expect(wrapper.find('[data-testid="touch-gestures-list"]').exists()).toBe(true)

    const select = wrapper.get('[data-testid="gesture-select-two-finger-swipe-up"]')
    await select.setValue('nav-back')
    await nextTick()

    expect(bindings['two-finger-swipe-up']).toBe('nav-back')
    // Duplicate notice appears because two-finger-swipe-right also maps to nav-back
    expect(wrapper.find('[data-testid="gesture-duplicate-two-finger-swipe-up"]').exists()).toBe(true)

    await wrapper.get('[data-testid="reset-all-gestures"]').trigger('click')
    await nextTick()
    expect(bindings['two-finger-swipe-up']).toBe('none')

    wrapper.unmount()
  })
})
