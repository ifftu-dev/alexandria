import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import { nextTick } from 'vue'
import { mount } from '@vue/test-utils'
import { i18n } from '@/i18n'
import { useKeyboardShortcuts } from '@/composables/useKeyboardShortcuts'
import { useTouchGestures } from '@/composables/useTouchGestures'
import ShortcutsHelpModal from '@/components/layout/ShortcutsHelpModal.vue'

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
