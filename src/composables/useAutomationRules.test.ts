import { beforeEach, describe, expect, it, vi } from 'vitest'
import { computed, ref } from 'vue'
import {
  evaluateAutomationRule,
  parseAutomationRules,
  previewAutomationRule,
  PROHIBITED_AUTOMATION_ACTIONS,
  validateAutomationRule,
  type AutomationRule,
} from '@/domain/automationRules'
import { SettingKeyUnregisteredError } from '@/domain/pluginAutomationSettingsKeys'
import type { AccountRole } from '@/types'

const mocks = vi.hoisted(() => ({
  roles: null as ReturnType<typeof ref<AccountRole[]>> | null,
  byKey: null as ReturnType<typeof ref<Map<string, unknown>>> | null,
  rulesRef: null as ReturnType<typeof ref<unknown>> | null,
  remindersRef: null as ReturnType<typeof ref<unknown>> | null,
  queueRef: null as ReturnType<typeof ref<unknown>> | null,
  setRules: vi.fn(),
  setReminders: vi.fn(),
  setQueue: vi.fn(),
}))

vi.mock('@/composables/useAccountStatus', () => ({
  useAccountStatus: () => {
    if (!mocks.roles) mocks.roles = ref<AccountRole[]>(['learner'])
    return { roles: mocks.roles }
  },
}))

vi.mock('@/composables/useSettings', () => ({
  useSettings: () => {
    if (!mocks.byKey) mocks.byKey = ref(new Map<string, unknown>())
    return { byKey: computed(() => mocks.byKey!.value) }
  },
  useSetting: (key: string) => {
    if (key === 'automation.rules') {
      mocks.rulesRef = ref<unknown>([])
      mocks.setRules.mockImplementation(async (v: unknown) => {
        mocks.rulesRef!.value = v
      })
      return { ref: mocks.rulesRef, set: mocks.setRules }
    }
    if (key === 'automation.reminders') {
      mocks.remindersRef = ref<unknown>([])
      mocks.setReminders.mockImplementation(async (v: unknown) => {
        mocks.remindersRef!.value = v
      })
      return { ref: mocks.remindersRef, set: mocks.setReminders }
    }
    mocks.queueRef = ref<unknown>([])
    mocks.setQueue.mockImplementation(async (v: unknown) => {
      mocks.queueRef!.value = v
    })
    return { ref: mocks.queueRef, set: mocks.setQueue }
  },
}))

import { useAutomationRules } from './useAutomationRules'

const LEARNER_REMINDER_RULE: AutomationRule = {
  id: 'rule-1',
  name: 'Lesson deadline reminder',
  role: 'learner',
  enabled: true,
  trigger: 'lesson_due_soon',
  conditions: [
    { kind: 'hours_until_due_lte', thresholdHours: 24 },
    { kind: 'outside_quiet_hours', enabled: true },
  ],
  action: {
    kind: 'local_private_reminder',
    title: 'Finish algebra quiz',
    note: 'Review chapter 3 notes first',
  },
  updatedAt: '2026-12-01T00:00:00Z',
}

const INSTRUCTOR_MESSAGE_RULE: AutomationRule = {
  id: 'rule-2',
  name: 'Draft check-in message',
  role: 'instructor',
  enabled: true,
  trigger: 'cohort_inactivity_detected',
  conditions: [{ kind: 'days_inactive_gte', minDays: 3 }],
  action: {
    kind: 'draft_external_message',
    recipientGroup: 'learner',
    subject: 'Checking in on your course progress',
    body: 'Let me know if you need help with the current module.',
  },
  updatedAt: '2026-12-01T00:00:00Z',
}

describe('automationRules domain policy and evaluator', () => {
  it.each(PROHIBITED_AUTOMATION_ACTIONS)(
    'rejects prohibited action %s at parse, validation, and execution boundaries',
    (prohibited) => {
      const tampered = {
        ...LEARNER_REMINDER_RULE,
        action: { kind: prohibited } as unknown as AutomationRule['action'],
      }

      // Boundary parser drops prohibited rules completely.
      expect(parseAutomationRules([tampered])).toEqual([])

      // Validator returns prohibited_action error.
      const check = validateAutomationRule(tampered, ['learner', 'instructor', 'parent'])
      expect(check.valid).toBe(false)
      if (!check.valid) {
        expect(check.errors.some((e) => e.code === 'prohibited_action')).toBe(true)
      }

      // Runtime evaluator blocks prohibited actions with zero side effects.
      const evalResult = evaluateAutomationRule(
        tampered,
        { trigger: 'lesson_due_soon', hoursUntilDue: 2, occurredAt: '2026-12-01T12:00:00Z' },
        ['learner', 'instructor', 'parent'],
      )
      expect(evalResult).toEqual({ outcome: 'blocked_prohibited_action', action: prohibited })
    },
  )

  it('automatically executes local private reminders when conditions match and respects quiet hours', () => {
    const matched = evaluateAutomationRule(
      LEARNER_REMINDER_RULE,
      {
        trigger: 'lesson_due_soon',
        hoursUntilDue: 12,
        quietHoursActive: false,
        occurredAt: '2026-12-01T12:00:00Z',
      },
      ['learner'],
      { idFactory: () => 'rem-1' },
    )
    expect(matched.outcome).toBe('executed_local_reminder')
    if (matched.outcome === 'executed_local_reminder') {
      expect(matched.reminder.title).toBe('Finish algebra quiz')
      expect(matched.reminder.completed).toBe(false)
    }

    const quiet = evaluateAutomationRule(
      LEARNER_REMINDER_RULE,
      {
        trigger: 'lesson_due_soon',
        hoursUntilDue: 12,
        quietHoursActive: true,
        occurredAt: '2026-12-01T23:00:00Z',
      },
      ['learner'],
    )
    expect(quiet).toEqual({
      outcome: 'conditions_not_met',
      failedConditions: ['outside_quiet_hours'],
    })
  })

  it('always routes external messaging to explicit review queue and enforces role scoping', () => {
    // Learner without instructor role cannot execute instructor rules.
    const blocked = evaluateAutomationRule(
      INSTRUCTOR_MESSAGE_RULE,
      { trigger: 'cohort_inactivity_detected', daysInactive: 5, occurredAt: '2026-12-01T12:00:00Z' },
      ['learner'],
    )
    expect(blocked).toEqual({ outcome: 'blocked_role_mismatch', role: 'instructor' })

    // With instructor role, external messaging queues for explicit review (never auto-sent).
    const preview = previewAutomationRule(
      INSTRUCTOR_MESSAGE_RULE,
      { trigger: 'cohort_inactivity_detected', daysInactive: 5, occurredAt: '2026-12-01T12:00:00Z' },
      ['learner', 'instructor'],
    )
    expect(preview.outcome).toBe('queued_external_review')
    if (preview.outcome === 'queued_external_review') {
      expect(preview.reviewItem.status).toBe('pending_review')
      expect(preview.reviewItem.recipientGroup).toBe('learner')
    }
  })
})

describe('useAutomationRules composable', () => {
  beforeEach(() => {
    if (!mocks.roles) mocks.roles = ref<AccountRole[]>(['learner'])
    mocks.roles.value = ['learner', 'instructor']
    if (!mocks.byKey) mocks.byKey = ref(new Map<string, unknown>())
    mocks.byKey.value = new Map([
      ['automation.rules', { key: 'automation.rules' }],
      ['automation.reminders', { key: 'automation.reminders' }],
      ['automation.review_queue', { key: 'automation.review_queue' }],
    ])
    if (mocks.rulesRef) mocks.rulesRef.value = []
    if (mocks.remindersRef) mocks.remindersRef.value = []
    if (mocks.queueRef) mocks.queueRef.value = []
    mocks.setRules.mockClear()
    mocks.setReminders.mockClear()
    mocks.setQueue.mockClear()
  })

  it('executes triggers into local private reminders and explicit review queue via useSetting', async () => {
    const store = useAutomationRules()
    await store.saveRule(LEARNER_REMINDER_RULE)
    await store.saveRule(INSTRUCTOR_MESSAGE_RULE)

    await store.executeTrigger({
      trigger: 'lesson_due_soon',
      hoursUntilDue: 8,
      quietHoursActive: false,
      occurredAt: '2026-12-01T12:00:00Z',
    })
    expect(store.reminders.value).toHaveLength(1)
    expect(store.reminders.value[0]!.title).toBe('Finish algebra quiz')

    await store.executeTrigger({
      trigger: 'cohort_inactivity_detected',
      daysInactive: 4,
      occurredAt: '2026-12-01T12:00:00Z',
    })
    expect(store.reviewQueue.value).toHaveLength(1)
    expect(store.reviewQueue.value[0]!.status).toBe('pending_review')
    expect(store.pendingReviewCount.value).toBe(1)

    await store.approveReviewItem(store.reviewQueue.value[0]!.id)
    expect(store.reviewQueue.value[0]!.status).toBe('approved_manual')
    expect(store.pendingReviewCount.value).toBe(0)
  })

  it('refuses silent fallback writes when automation keys are unregistered', async () => {
    mocks.byKey!.value = new Map()
    const store = useAutomationRules()
    expect(store.persistenceAvailable.value).toBe(false)
    await expect(store.saveRule(LEARNER_REMINDER_RULE)).rejects.toBeInstanceOf(
      SettingKeyUnregisteredError,
    )
  })
})
