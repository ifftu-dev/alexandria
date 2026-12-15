import { flushPromises, mount } from '@vue/test-utils'
import { beforeEach, describe, expect, it, vi } from 'vitest'
import { computed, ref } from 'vue'
import { createI18n } from 'vue-i18n'
import en from '@/locales/en'
import type { AccountRole } from '@/types'

const mocks = vi.hoisted(() => ({
  roles: null as ReturnType<typeof ref<AccountRole[]>> | null,
  byKey: null as ReturnType<typeof ref<Map<string, unknown>>> | null,
  rulesRef: null as ReturnType<typeof ref<unknown>> | null,
  remindersRef: null as ReturnType<typeof ref<unknown>> | null,
  queueRef: null as ReturnType<typeof ref<unknown>> | null,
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

describe('AutomationPanel editor, preview, save/cancel, and execution', () => {
  beforeEach(() => {
    if (!mocks.roles) mocks.roles = ref<AccountRole[]>(['learner'])
    mocks.roles.value = ['learner', 'instructor']
    if (mocks.rulesRef) mocks.rulesRef.value = []
    if (mocks.remindersRef) mocks.remindersRef.value = []
    if (mocks.queueRef) mocks.queueRef.value = []
  })

  it('supports previewing, cancelling without saving, and saving + running a local private reminder rule', async () => {
    const wrapper = render()
    await flushPromises()

    // Open editor and test Cancel discards draft cleanly.
    await wrapper.get('[data-testid=automation-new-rule]').trigger('click')
    await wrapper.get('[data-testid=editor-name-input] input').setValue('Draft to discard')
    await wrapper.get('[data-testid=editor-cancel]').trigger('click')
    expect(wrapper.find('[data-testid=automation-rule-editor]').exists()).toBe(false)
    expect(wrapper.find('[data-testid=automation-rules-list]').exists()).toBe(false)

    // Create a real local private reminder rule and verify live preview updates.
    await wrapper.get('[data-testid=automation-new-rule]').trigger('click')
    await wrapper.get('[data-testid=editor-name-input] input').setValue('Daily study reminder')
    await wrapper.get('[data-testid=editor-reminder-title] input').setValue('Finish lesson 4')
    expect(wrapper.get('[data-testid=preview-outcome]').text()).toContain('local private reminder')

    // Adjust preview hours above threshold (24) so preview switches to conditions not met.
    await wrapper.get('[data-testid=preview-hours-input]').setValue('48')
    expect(wrapper.get('[data-testid=preview-outcome]').text()).toContain('conditions not met')

    // Save rule and execute a test trigger.
    await wrapper.get('[data-testid=automation-rule-editor]').trigger('submit')
    await flushPromises()
    expect(wrapper.find('[data-testid=automation-rules-list]').exists()).toBe(true)

    const runButton = wrapper.find('[data-testid^=rule-run-]')
    await runButton.trigger('click')
    await flushPromises()

    expect(wrapper.get('[data-testid=automation-reminders-list]').text()).toContain('Finish lesson 4')
  })

  it('queues external message drafts for explicit review and never sends automatically', async () => {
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

    // Explicitly approve the draft.
    await wrapper.find('[data-testid^=review-approve-]').trigger('click')
    await flushPromises()
    expect(wrapper.get('[data-testid=automation-review-queue-list]').text()).toContain('Approved for manual send')
  })
})
