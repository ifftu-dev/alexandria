import { beforeEach, describe, expect, it, vi } from 'vitest'
import { computed, ref } from 'vue'
import {
  evaluateAutomationRule,
  isScheduleDue,
  isWithinQuietHours,
  parseAutomationRules,
  previewAutomationRule,
  PROHIBITED_AUTOMATION_ACTIONS,
  resolveQuietHoursActive,
  scheduleSlotDedupeKey,
  validateAutomationRule,
  type AutomationRule,
} from '@/domain/automationRules'
import { SettingKeyUnregisteredError } from '@/domain/pluginAutomationSettingsKeys'
import type { AccountRole } from '@/types'

const mocks = vi.hoisted(() => ({
  roles: null as ReturnType<typeof ref<AccountRole[]>> | null,
  safeMode: null as ReturnType<typeof ref<boolean>> | null,
  byKey: null as ReturnType<typeof ref<Map<string, unknown>>> | null,
  sessionToken: 'session-1' as string | null,
  rulesRef: null as ReturnType<typeof ref<unknown>> | null,
  remindersRef: null as ReturnType<typeof ref<unknown>> | null,
  queueRef: null as ReturnType<typeof ref<unknown>> | null,
  quietEnabledRef: null as ReturnType<typeof ref<boolean | null>> | null,
  quietStartRef: null as ReturnType<typeof ref<string | null>> | null,
  quietEndRef: null as ReturnType<typeof ref<string | null>> | null,
  refreshSettings: vi.fn(async () => undefined),
  setRules: vi.fn(),
  setReminders: vi.fn(),
  setQueue: vi.fn(),
  lockedCallbacks: [] as Array<() => void>,
}))

vi.mock('@/composables/profileSession', () => ({
  getProfileSessionToken: () => mocks.sessionToken,
}))

vi.mock('@/composables/useProfiles', () => ({
  onProfileLocked: (cb: () => void) => {
    mocks.lockedCallbacks.push(cb)
    return () => {}
  },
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
    if (!mocks.byKey) mocks.byKey = ref(new Map<string, unknown>())
    return {
      byKey: computed(() => mocks.byKey!.value),
      refresh: mocks.refreshSettings,
    }
  },
  useSetting: (key: string) => {
    if (key === 'notifications.quiet_hours_enabled') {
      mocks.quietEnabledRef = ref<boolean | null>(false)
      return { ref: mocks.quietEnabledRef, set: vi.fn() }
    }
    if (key === 'notifications.quiet_hours_start') {
      mocks.quietStartRef = ref<string | null>('22:00')
      return { ref: mocks.quietStartRef, set: vi.fn() }
    }
    if (key === 'notifications.quiet_hours_end') {
      mocks.quietEndRef = ref<string | null>('07:00')
      return { ref: mocks.quietEndRef, set: vi.fn() }
    }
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
  name: 'Goal reminder',
  role: 'learner',
  enabled: true,
  trigger: 'learning_goal_added',
  conditions: [{ kind: 'outside_quiet_hours', enabled: true }],
  action: {
    kind: 'local_private_reminder',
    title: 'Plan first study session',
    note: 'Break goal into weekly steps',
  },
  updatedAt: '2026-12-01T00:00:00Z',
}

const INSTRUCTOR_MESSAGE_RULE: AutomationRule = {
  id: 'rule-2',
  name: 'Draft inbox follow-up',
  role: 'instructor',
  enabled: true,
  trigger: 'submission_waiting_review',
  conditions: [{ kind: 'pending_count_gte', minCount: 2 }],
  action: {
    kind: 'draft_external_message',
    recipientGroup: 'learner',
    subject: 'Update on your submission review',
    body: 'Thanks for submitting; I will share feedback shortly.',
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

      expect(parseAutomationRules([tampered])).toEqual([])

      const check = validateAutomationRule(tampered, ['learner', 'instructor', 'parent'])
      expect(check.valid).toBe(false)
      if (!check.valid) {
        expect(check.errors.some((e) => e.code === 'prohibited_action')).toBe(true)
      }

      const evalResult = evaluateAutomationRule(
        tampered,
        { trigger: 'learning_goal_added', topic: 'Algebra', occurredAt: '2026-12-01T12:00:00Z' },
        ['learner', 'instructor', 'parent'],
      )
      expect(evalResult).toEqual({ outcome: 'blocked_prohibited_action', action: prohibited })
    },
  )

  it('enforces local clock boundaries for weekday evening schedules and fail-closed quiet hours', () => {
    const weekdayEvening = { days: ['mon', 'tue', 'wed', 'thu', 'fri'] as const, time: '19:00' }
    // Tuesday 2026-12-15 18:59 -> not due yet.
    expect(isScheduleDue(weekdayEvening, new Date(2026, 11, 15, 18, 59))).toBe(false)
    // Tuesday 2026-12-15 19:00 -> exact boundary due!
    expect(isScheduleDue(weekdayEvening, new Date(2026, 11, 15, 19, 0))).toBe(true)
    // Saturday 2026-12-19 19:30 -> weekend, not due.
    expect(isScheduleDue(weekdayEvening, new Date(2026, 11, 19, 19, 30))).toBe(false)
    expect(scheduleSlotDedupeKey(weekdayEvening, new Date(2026, 11, 15, 19, 0))).toBe(
      'sched:2026-12-15:19:00',
    )

    // Overnight quiet hours 22:00 -> 07:00.
    expect(isWithinQuietHours(21 * 60 + 59, 22 * 60, 7 * 60)).toBe(false)
    expect(isWithinQuietHours(22 * 60, 22 * 60, 7 * 60)).toBe(true)
    expect(isWithinQuietHours(6 * 60 + 59, 22 * 60, 7 * 60)).toBe(true)
    expect(isWithinQuietHours(7 * 60, 22 * 60, 7 * 60)).toBe(false)
    // Equal start/end window is empty.
    expect(isWithinQuietHours(10 * 60, 10 * 60, 10 * 60)).toBe(false)

    // Unregistered quiet-hours setting resolves to undefined (never assumed false).
    expect(
      resolveQuietHoursActive(
        { enabled: null, start: null, end: null },
        new Date(2026, 11, 15, 19, 0),
      ),
    ).toBeUndefined()

    // Missing quietHoursActive fails closed when outside_quiet_hours is enabled.
    const unknownQuiet = evaluateAutomationRule(
      LEARNER_REMINDER_RULE,
      { trigger: 'learning_goal_added', occurredAt: '2026-12-15T19:00:00Z' },
      ['learner'],
    )
    expect(unknownQuiet).toEqual({
      outcome: 'conditions_not_met',
      failedConditions: ['outside_quiet_hours'],
    })
  })

  it('blocks already-enabled rules when safeMode is active', () => {
    const blocked = evaluateAutomationRule(
      LEARNER_REMINDER_RULE,
      { trigger: 'learning_goal_added', topic: 'Algebra', occurredAt: '2026-12-01T12:00:00Z' },
      ['learner'],
      { safeMode: true },
    )
    expect(blocked).toEqual({ outcome: 'blocked_safe_mode' })
  })

  it('automatically executes local private reminders when conditions match and respects quiet hours', () => {
    const matched = evaluateAutomationRule(
      LEARNER_REMINDER_RULE,
      {
        trigger: 'learning_goal_added',
        topic: 'Algebra',
        dedupeKey: 'goal:g1',
        quietHoursActive: false,
        occurredAt: '2026-12-01T12:00:00Z',
      },
      ['learner'],
      { idFactory: () => 'rem-1' },
    )
    expect(matched.outcome).toBe('executed_local_reminder')
    if (matched.outcome === 'executed_local_reminder') {
      expect(matched.reminder.title).toBe('Plan first study session')
      expect(matched.reminder.dedupeKey).toBe('rule-1:goal:g1')
    }

    const quiet = evaluateAutomationRule(
      LEARNER_REMINDER_RULE,
      {
        trigger: 'learning_goal_added',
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
    const blocked = evaluateAutomationRule(
      INSTRUCTOR_MESSAGE_RULE,
      { trigger: 'submission_waiting_review', pendingCount: 3, occurredAt: '2026-12-01T12:00:00Z' },
      ['learner'],
    )
    expect(blocked).toEqual({ outcome: 'blocked_role_mismatch', role: 'instructor' })

    const preview = previewAutomationRule(
      INSTRUCTOR_MESSAGE_RULE,
      { trigger: 'submission_waiting_review', pendingCount: 3, occurredAt: '2026-12-01T12:00:00Z' },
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
    mocks.sessionToken = 'session-1'
    if (!mocks.safeMode) mocks.safeMode = ref(false)
    mocks.safeMode.value = false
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
    if (mocks.quietEnabledRef) mocks.quietEnabledRef.value = false
    if (mocks.quietStartRef) mocks.quietStartRef.value = '22:00'
    if (mocks.quietEndRef) mocks.quietEndRef.value = '07:00'
    mocks.refreshSettings.mockClear()
    mocks.setRules.mockReset()
    mocks.setRules.mockImplementation(async (v: unknown) => {
      mocks.rulesRef!.value = v
    })
    mocks.setReminders.mockReset()
    mocks.setReminders.mockImplementation(async (v: unknown) => {
      mocks.remindersRef!.value = v
    })
    mocks.setQueue.mockReset()
    mocks.setQueue.mockImplementation(async (v: unknown) => {
      mocks.queueRef!.value = v
    })
  })

  it('enforces safe mode on direct executeRule and event-driven executeTrigger for already-enabled rules', async () => {
    const store = useAutomationRules()
    await store.saveRule(LEARNER_REMINDER_RULE)
    mocks.safeMode!.value = true

    const direct = await store.executeRule(LEARNER_REMINDER_RULE, {
      trigger: 'learning_goal_added',
      topic: 'Physics',
      occurredAt: '2026-12-01T12:00:00Z',
    })
    expect(direct).toEqual({ outcome: 'blocked_safe_mode' })

    const eventDriven = await store.executeTrigger({
      trigger: 'learning_goal_added',
      topic: 'Physics',
      occurredAt: '2026-12-01T12:00:00Z',
    })
    expect(eventDriven).toEqual([{ outcome: 'blocked_safe_mode' }])
    expect(store.reminders.value).toHaveLength(0)
  })

  it('serializes concurrent events and deduplicates repeated reminders', async () => {
    const store = useAutomationRules()
    await store.saveRule(LEARNER_REMINDER_RULE)

    // Slow down reminder writes to prove concurrent triggers do not clobber each other.
    mocks.setReminders.mockImplementation(async (v: unknown) => {
      await new Promise((r) => setTimeout(r, 15))
      mocks.remindersRef!.value = v
    })

    const [first, duplicate, second] = await Promise.all([
      store.executeTrigger({
        trigger: 'learning_goal_added',
        topic: 'Goal A',
        dedupeKey: 'goal:A',
        occurredAt: '2026-12-01T12:00:00Z',
      }),
      store.executeTrigger({
        trigger: 'learning_goal_added',
        topic: 'Goal A',
        dedupeKey: 'goal:A',
        occurredAt: '2026-12-01T12:00:01Z',
      }),
      store.executeTrigger({
        trigger: 'learning_goal_added',
        topic: 'Goal B',
        dedupeKey: 'goal:B',
        occurredAt: '2026-12-01T12:00:02Z',
      }),
    ])

    expect(first[0]?.outcome).toBe('executed_local_reminder')
    expect(duplicate[0]?.outcome).toBe('skipped_duplicate')
    expect(second[0]?.outcome).toBe('executed_local_reminder')
    expect(store.reminders.value).toHaveLength(2)
  })

  it('drops queued async writes if profile locks before execution completes', async () => {
    const store = useAutomationRules()
    await store.saveRule(LEARNER_REMINDER_RULE)

    let releaseFirst!: () => void
    mocks.setReminders.mockImplementationOnce(async (v: unknown) => {
      await new Promise<void>((resolve) => {
        releaseFirst = resolve
      })
      mocks.remindersRef!.value = v
    })

    const first = store.executeTrigger({
      trigger: 'learning_goal_added',
      dedupeKey: 'goal:1',
      occurredAt: '2026-12-01T12:00:00Z',
    })
    const queued = store.executeTrigger({
      trigger: 'learning_goal_added',
      dedupeKey: 'goal:2',
      occurredAt: '2026-12-01T12:00:01Z',
    })

    // Let the first serialized task enter setReminders before locking.
    await Promise.resolve()
    await Promise.resolve()

    // Lock the profile while the first write is still in flight.
    mocks.sessionToken = null
    for (const cb of mocks.lockedCallbacks) cb()
    releaseFirst()

    await first
    const queuedResult = await queued
    expect(queuedResult).toEqual([])
    expect(mocks.setReminders).toHaveBeenCalledTimes(1)
  })

  it('resolves actual notification quiet hours and blocks when inside overnight quiet window', async () => {
    const store = useAutomationRules()
    await store.saveRule(LEARNER_REMINDER_RULE)

    // Quiet hours 22:00-07:00 enabled; at 22:30 local, outside_quiet_hours blocks.
    mocks.quietEnabledRef!.value = true
    mocks.quietStartRef!.value = '22:00'
    mocks.quietEndRef!.value = '07:00'

    const duringQuiet = await store.executeTrigger(
      { trigger: 'learning_goal_added', occurredAt: new Date(2026, 11, 15, 22, 30).toISOString() },
      { now: new Date(2026, 11, 15, 22, 30) },
    )
    expect(duringQuiet).toEqual([
      { outcome: 'conditions_not_met', failedConditions: ['outside_quiet_hours'] },
    ])

    // At 19:00 local (outside 22:00-07:00), reminder runs automatically.
    const outsideQuiet = await store.executeTrigger(
      { trigger: 'learning_goal_added', occurredAt: new Date(2026, 11, 15, 19, 0).toISOString() },
      { now: new Date(2026, 11, 15, 19, 0) },
    )
    expect(outsideQuiet[0]?.outcome).toBe('executed_local_reminder')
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
