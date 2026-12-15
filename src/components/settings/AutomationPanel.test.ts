import { flushPromises, mount } from '@vue/test-utils'
import { beforeEach, describe, expect, it, vi } from 'vitest'
import { computed, ref } from 'vue'
import { createI18n } from 'vue-i18n'
import en from '@/locales/en'
import type { AccountRole } from '@/types'

const mocks = vi.hoisted(() => ({
  push: vi.fn(),
  roles: null as ReturnType<typeof ref<AccountRole[]>> | null,
  safeMode: null as ReturnType<typeof ref<boolean>> | null,
  byKey: null as ReturnType<typeof ref<Map<string, unknown>>> | null,
  rulesRef: null as ReturnType<typeof ref<unknown>> | null,
  remindersRef: null as ReturnType<typeof ref<unknown>> | null,
  queueRef: null as ReturnType<typeof ref<unknown>> | null,
  clipboardWrite: vi.fn(async () => undefined),
}))

vi.mock('vue-router', () => ({
  useRouter: () => ({ push: mocks.push }),
}))

vi.mock('@/composables/profileSession', () => ({
  getProfileSessionToken: () => 'session-1',
}))

vi.mock('@/composables/useProfiles', () => ({
  onProfileLocked: () => () => {},
  onProfileReady: () => () => {},
}))

vi.mock('@/composables/usePluginSafeMode', () => ({
  usePluginSafeMode: () => {
    if (!mocks.safeMode) mocks.safeMode = ref(false)
    return { safeMode: computed(() => mocks.safeMode!.value) }
  },
}))

vi.mock('@/composables/useAccountStatus', () => ({
  useAccountStatus: () => {
    if (!mocks.roles) mocks.roles = ref<AccountRole[]>(['learner'])
    return { roles: mocks.roles }
  },
}))

vi.mock('@/composables/useSettings', () => ({
  useSettings: () => {
    if (!mocks.byKey) {
      mocks.byKey = ref(
        new Map<string, unknown>([
          ['automation.rules', { key: 'automation.rules' }],
          ['automation.reminders', { key: 'automation.reminders' }],
          ['automation.review_queue', { key: 'automation.review_queue' }],
        ]),
      )
    }
    return { byKey: computed(() => mocks.byKey!.value) }
  },
  useSetting: (key: string) => {
    if (key === 'automation.rules') {
      mocks.rulesRef = ref<unknown>([])
      return {
        ref: mocks.rulesRef,
        set: vi.fn(async (v: unknown) => {
          mocks.rulesRef!.value = v
        }),
      }
    }
    if (key === 'automation.reminders') {
      mocks.remindersRef = ref<unknown>([])
      return {
        ref: mocks.remindersRef,
        set: vi.fn(async (v: unknown) => {
          mocks.remindersRef!.value = v
        }),
      }
    }
    mocks.queueRef = ref<unknown>([])
    return {
      ref: mocks.queueRef,
      set: vi.fn(async (v: unknown) => {
        mocks.queueRef!.value = v
      }),
    }
  },
}))

import AutomationPanel from './AutomationPanel.vue'

function render() {
  return mount(AutomationPanel, {
    global: {
      plugins: [createI18n({ legacy: false, locale: 'en', messages: { en } })],
    },
  })
}

describe('AutomationPanel editor, preview, save/cancel, safe mode, and review path', () => {
  beforeEach(() => {
    if (!mocks.roles) mocks.roles = ref<AccountRole[]>(['learner'])
    mocks.roles.value = ['learner', 'instructor']
    if (!mocks.safeMode) mocks.safeMode = ref(false)
    mocks.safeMode.value = false
    if (mocks.rulesRef) mocks.rulesRef.value = []
    if (mocks.remindersRef) mocks.remindersRef.value = []
    if (mocks.queueRef) mocks.queueRef.value = []
    mocks.push.mockReset()
    mocks.clipboardWrite.mockReset()
    Object.defineProperty(navigator, 'clipboard', {
      value: { writeText: mocks.clipboardWrite },
      configurable: true,
    })
  })

  it('supports previewing, cancelling without saving, safe-mode pausing, and running a local reminder rule', async () => {
    const wrapper = render()
    await flushPromises()

    // Open editor and test Cancel discards draft cleanly.
    await wrapper.get('[data-testid=automation-new-rule]').trigger('click')
    await wrapper.get('[data-testid=editor-name-input] input').setValue('Draft to discard')
    await wrapper.get('[data-testid=editor-cancel]').trigger('click')
    expect(wrapper.find('[data-testid=automation-rule-editor]').exists()).toBe(false)
    expect(wrapper.find('[data-testid=automation-rules-list]').exists()).toBe(false)

    // Create a local private reminder rule and verify live preview updates with quiet hours.
    await wrapper.get('[data-testid=automation-new-rule]').trigger('click')
    await wrapper.get('[data-testid=editor-name-input] input').setValue('Goal planning reminder')
    await wrapper.get('[data-testid=editor-reminder-title] input').setValue('Plan weekly steps')
    expect(wrapper.get('[data-testid=preview-outcome]').text()).toContain('local private reminder')

    await wrapper.get('[data-testid=preview-quiet-hours-switch]').trigger('click')
    expect(wrapper.get('[data-testid=preview-outcome]').text()).toContain('conditions not met')

    await wrapper.get('[data-testid=automation-rule-editor]').trigger('submit')
    await flushPromises()
    expect(wrapper.find('[data-testid=automation-rules-list]').exists()).toBe(true)

    // Turning on safe mode shows the paused banner and disables execution.
    mocks.safeMode!.value = true
    await flushPromises()
    expect(wrapper.find('[data-testid=automation-safe-mode-banner]').exists()).toBe(true)
    expect(wrapper.find('[data-testid^=rule-run-]').attributes('disabled')).toBeDefined()

    // Turning off safe mode allows running the rule.
    mocks.safeMode!.value = false
    await flushPromises()
    await wrapper.find('[data-testid^=rule-run-]').trigger('click')
    await flushPromises()

    expect(wrapper.get('[data-testid=automation-reminders-list]').text()).toContain('Plan weekly steps')
  })

  it('queues external message drafts for explicit review with a real copy and navigate path', async () => {
    const wrapper = render()
    await flushPromises()

    await wrapper.get('[data-testid=automation-new-rule]').trigger('click')
    await wrapper.get('[data-testid=editor-name-input] input').setValue('Check-in draft')
    await wrapper.get('[data-testid=editor-action-select]').setValue('draft_external_message')
    await wrapper.get('[data-testid=editor-message-subject] input').setValue('Quick check-in')
    await wrapper.get('[data-testid=editor-message-body] textarea').setValue('How is the module going?')

    expect(wrapper.get('[data-testid=preview-outcome]').text()).toContain('explicit review')
    expect(wrapper.get('[data-testid=editor-prohibited-notice]').text()).toContain('Prohibited actions')

    await wrapper.get('[data-testid=automation-rule-editor]').trigger('submit')
    await flushPromises()

    await wrapper.find('[data-testid^=rule-run-]').trigger('click')
    await flushPromises()

    const queueText = wrapper.get('[data-testid=automation-review-queue-list]').text()
    expect(queueText).toContain('Quick check-in')
    expect(queueText).toContain('Needs explicit review')

    // Open the real review workspace, copy the draft, open destination, and mark reviewed.
    await wrapper.find('[data-testid^=review-inspect-]').trigger('click')
    await flushPromises()
    expect(wrapper.find('[data-testid^=review-workspace-]').exists()).toBe(true)

    await wrapper.find('[data-testid^=review-copy-]').trigger('click')
    await flushPromises()
    expect(mocks.clipboardWrite).toHaveBeenCalledWith('Quick check-in\n\nHow is the module going?')

    await wrapper.find('[data-testid^=review-open-]').trigger('click')
    expect(mocks.push).toHaveBeenCalledWith('/courses')

    await wrapper.find('[data-testid^=review-approve-]').trigger('click')
    await flushPromises()
    expect(wrapper.get('[data-testid=automation-review-queue-list]').text()).toContain('Reviewed for manual send')
  })
})
