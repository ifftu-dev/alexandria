import { beforeEach, describe, expect, it, vi } from 'vitest'
import { computed, ref } from 'vue'
import {
  evaluateAutomationRule,
  isScheduleDue,
  isWithinQuietHours,
  parseAutomationRules,
  parseConsumedAutomationKeys,
  parseExternalReviewQueue,
  parseLocalReminders,
  previewAutomationRule,
  PROHIBITED_AUTOMATION_ACTIONS,
  recordConsumedAutomationKeys,
  resolveQuietHoursActive,
  scheduleSlotDedupeKey,
  validateAutomationRule,
  type AutomationEvaluationResult,
  type AutomationEvent,
  type AutomationRule,
} from '@/domain/automationRules'
import { SettingKeyUnregisteredError } from '@/domain/pluginAutomationSettingsKeys'
import type { AccountRole } from '@/types'

const mocks = vi.hoisted(() => ({
  invoke: vi.fn(),
  roles: null as ReturnType<typeof ref<AccountRole[]>> | null,
  safeMode: null as ReturnType<typeof ref<boolean>> | null,
  byKey: null as ReturnType<typeof ref<Map<string, unknown>>> | null,
  sessionToken: 'session-1' as string | null,
  rulesRef: null as ReturnType<typeof ref<unknown>> | null,
  remindersRef: null as ReturnType<typeof ref<unknown>> | null,
  queueRef: null as ReturnType<typeof ref<unknown>> | null,
  consumedRef: null as ReturnType<typeof ref<unknown>> | null,
  quietEnabledRef: null as ReturnType<typeof ref<boolean | null>> | null,
  quietStartRef: null as ReturnType<typeof ref<string | null>> | null,
  quietEndRef: null as ReturnType<typeof ref<string | null>> | null,
  refreshSettings: vi.fn(async () => undefined),
  setRules: vi.fn(),
  setReminders: vi.fn(),
  setQueue: vi.fn(),
  setConsumed: vi.fn(),
  lockedCallbacks: [] as Array<() => void>,
}))

vi.mock('@/composables/useLocalApi', () => ({
  useLocalApi: () => ({ invoke: mocks.invoke }),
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
    if (key === 'automation.consumed_keys') {
      mocks.consumedRef = ref<unknown>([])
      mocks.setConsumed.mockImplementation(async (v: unknown) => {
        mocks.consumedRef!.value = v
      })
      return { ref: mocks.consumedRef, set: mocks.setConsumed }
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

function installTransactionalBackendMock() {
  mocks.invoke.mockReset()
  mocks.invoke.mockImplementation(async (cmd: string, args?: Record<string, unknown>) => {
    const activeRoles = mocks.roles?.value ?? ['learner']
    const safeMode = mocks.safeMode?.value ?? false
    const rules = parseAutomationRules(mocks.rulesRef?.value ?? [])
    const reminders = parseLocalReminders(mocks.remindersRef?.value ?? [])
    const queue = parseExternalReviewQueue(mocks.queueRef?.value ?? [])
    const consumed = parseConsumedAutomationKeys(mocks.consumedRef?.value ?? [])

    if (cmd === 'automation_execute_event') {
      const rawEvent = args?.event as AutomationEvent
      const ruleId = (args?.ruleId as string | null | undefined) ?? null
      const evalNow = new Date(rawEvent.occurredAt)
      // Mirror backend: ignore caller quietHoursActive and always recompute from settings.
      const resolvedQuiet = resolveQuietHoursActive(
        {
          enabled: mocks.quietEnabledRef?.value ?? null,
          start: mocks.quietStartRef?.value ?? null,
          end: mocks.quietEndRef?.value ?? null,
        },
        evalNow,
      )
      const event: AutomationEvent =
        resolvedQuiet === undefined
          ? { ...rawEvent, quietHoursActive: undefined }
          : { ...rawEvent, quietHoursActive: resolvedQuiet }
      const targetRules = ruleId
        ? rules.filter((r) => r.id === ruleId)
        : rules.filter((r) => activeRoles.includes(r.role))

      const nextReminders = [...reminders]
      const nextQueue = [...queue]
      const addedKeys: string[] = []
      const results: AutomationEvaluationResult[] = []

      const isConsumed = (key: string | undefined) =>
        Boolean(
          key &&
            (consumed.some((c) => c.key === key) ||
              nextReminders.some((r) => r.dedupeKey === key) ||
              nextQueue.some((q) => q.dedupeKey === key) ||
              addedKeys.includes(key)),
        )

      for (const rule of targetRules) {
        const res = evaluateAutomationRule(rule, event, activeRoles, {
          safeMode,
          now: evalNow,
        })
        if (res.outcome === 'executed_local_reminder') {
          if (isConsumed(res.reminder.dedupeKey)) {
            results.push({ outcome: 'skipped_duplicate', dedupeKey: res.reminder.dedupeKey ?? '' })
            continue
          }
          nextReminders.unshift(res.reminder)
          if (res.reminder.dedupeKey) addedKeys.push(res.reminder.dedupeKey)
        } else if (res.outcome === 'queued_external_review') {
          if (isConsumed(res.reviewItem.dedupeKey)) {
            results.push({
              outcome: 'skipped_duplicate',
              dedupeKey: res.reviewItem.dedupeKey ?? '',
            })
            continue
          }
          nextQueue.unshift(res.reviewItem)
          if (res.reviewItem.dedupeKey) addedKeys.push(res.reviewItem.dedupeKey)
        }
        results.push(res)
      }

      mocks.remindersRef!.value = nextReminders.slice(0, 50)
      mocks.queueRef!.value = nextQueue.slice(0, 50)
      if (addedKeys.length > 0) {
        mocks.consumedRef!.value = recordConsumedAutomationKeys(
          consumed,
          addedKeys,
          event.occurredAt,
        )
      }
      return results
    }

    if (cmd === 'automation_update_reminder') {
      const reminderId = String(args?.reminderId ?? '')
      const action = String(args?.action ?? '')
      if (action === 'complete') {
        mocks.remindersRef!.value = reminders.map((r) =>
          r.id === reminderId ? { ...r, completed: true } : r,
        )
        return true
      }
      if (action === 'dismiss') {
        const target = reminders.find((r) => r.id === reminderId)
        if (!target) return false
        if (target.dedupeKey) {
          mocks.consumedRef!.value = recordConsumedAutomationKeys(
            consumed,
            [target.dedupeKey],
            new Date().toISOString(),
          )
        }
        mocks.remindersRef!.value = reminders.filter((r) => r.id !== reminderId)
        return true
      }
      return false
    }

    if (cmd === 'automation_update_review_item') {
      const itemId = String(args?.itemId ?? '')
      const action = String(args?.action ?? '')
      if (action === 'approve_manual') {
        mocks.queueRef!.value = queue.map((item) =>
          item.id === itemId ? { ...item, status: 'approved_manual' } : item,
        )
        return true
      }
      if (action === 'dismiss') {
        const target = queue.find((item) => item.id === itemId)
        if (!target) return false
        if (target.dedupeKey) {
          mocks.consumedRef!.value = recordConsumedAutomationKeys(
            consumed,
            [target.dedupeKey],
            new Date().toISOString(),
          )
        }
        mocks.queueRef!.value = queue.filter((item) => item.id !== itemId)
        return true
      }
      return false
    }

    throw new Error(`unexpected command ${cmd}`)
  })
}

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
      ['automation.consumed_keys', { key: 'automation.consumed_keys' }],
    ])
    if (mocks.rulesRef) mocks.rulesRef.value = []
    if (mocks.remindersRef) mocks.remindersRef.value = []
    if (mocks.queueRef) mocks.queueRef.value = []
    if (mocks.consumedRef) mocks.consumedRef.value = []
    if (mocks.quietEnabledRef) mocks.quietEnabledRef.value = false
    if (mocks.quietStartRef) mocks.quietStartRef.value = '22:00'
    if (mocks.quietEndRef) mocks.quietEndRef.value = '07:00'
    mocks.refreshSettings.mockClear()
    mocks.setRules.mockReset()
    mocks.setRules.mockImplementation(async (v: unknown) => {
      mocks.rulesRef!.value = v
    })
    mocks.setReminders.mockReset()
    mocks.setQueue.mockReset()
    mocks.setConsumed.mockReset()
    installTransactionalBackendMock()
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
    expect(mocks.invoke).not.toHaveBeenCalled()
    expect(store.reminders.value).toHaveLength(0)
  })

  it('delegates concurrent triggers to transactional backend commands and never writes internal keys directly', async () => {
    const store = useAutomationRules()
    await store.saveRule(LEARNER_REMINDER_RULE)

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
    expect(mocks.setReminders).not.toHaveBeenCalled()
    expect(mocks.setQueue).not.toHaveBeenCalled()
    expect(mocks.setConsumed).not.toHaveBeenCalled()
  })

  it('drops queued async backend calls if profile locks before execution completes', async () => {
    const store = useAutomationRules()
    await store.saveRule(LEARNER_REMINDER_RULE)

    let releaseFirst!: () => void
    mocks.invoke.mockImplementationOnce(async () => {
      await new Promise<void>((resolve) => {
        releaseFirst = resolve
      })
      return []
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

    await new Promise((r) => setTimeout(r, 0))

    // Lock the profile while the first IPC call is in flight.
    mocks.sessionToken = null
    for (const cb of mocks.lockedCallbacks) cb()
    releaseFirst()

    expect(await first).toEqual([])
    expect(await queued).toEqual([])
    expect(mocks.invoke).toHaveBeenCalledTimes(1)
  })

  it('resolves actual notification quiet hours and blocks when inside overnight quiet window', async () => {
    const store = useAutomationRules()
    await store.saveRule(LEARNER_REMINDER_RULE)

    mocks.quietEnabledRef!.value = true
    mocks.quietStartRef!.value = '22:00'
    mocks.quietEndRef!.value = '07:00'

    const duringQuiet = await store.executeTrigger({
      trigger: 'learning_goal_added',
      quietHoursActive: false,
      occurredAt: new Date(2026, 11, 15, 22, 30).toISOString(),
    })
    expect(duringQuiet).toEqual([
      { outcome: 'conditions_not_met', failedConditions: ['outside_quiet_hours'] },
    ])

    const outsideQuiet = await store.executeTrigger({
      trigger: 'learning_goal_added',
      occurredAt: new Date(2026, 11, 15, 19, 0).toISOString(),
    })
    expect(outsideQuiet[0]?.outcome).toBe('executed_local_reminder')
  })

  it('rejects rules with malformed conditions or missing enabled flag so saves cannot erase restrictions', async () => {
    const parsed = parseAutomationRules([
      {
        ...LEARNER_REMINDER_RULE,
        id: 'rule-bad-cond',
        conditions: [
          { kind: 'outside_quiet_hours', enabled: true },
          { kind: 'unknown_guard', strict: true },
        ],
      },
      {
        ...LEARNER_REMINDER_RULE,
        id: 'rule-bad-quiet',
        conditions: [{ kind: 'outside_quiet_hours', enabled: 'yes' }],
      },
      {
        ...LEARNER_REMINDER_RULE,
        id: 'rule-missing-enabled',
        enabled: undefined,
      },
      {
        ...LEARNER_REMINDER_RULE,
        id: 'rule-valid-disabled',
        enabled: false,
      },
    ])
    expect(parsed.map((r) => r.id)).toEqual(['rule-valid-disabled'])
    expect(parsed[0]?.enabled).toBe(false)

    const store = useAutomationRules()
    await expect(
      store.saveRule({
        ...LEARNER_REMINDER_RULE,
        conditions: [
          { kind: 'outside_quiet_hours', enabled: true },
          { kind: 'unknown_guard' } as unknown as AutomationRule['conditions'][number],
        ],
      }),
    ).rejects.toThrow(/invalid conditions/i)
    expect(mocks.setRules).not.toHaveBeenCalled()
  })

  it('prevents dismissed scheduled reminders and discarded inbox drafts from reappearing, retains no body/subject, and still runs on a later day', async () => {
    const store = useAutomationRules()
    const scheduledRule: AutomationRule = {
      id: 'rule-sched',
      name: 'Weekday evening recall',
      role: 'learner',
      enabled: true,
      trigger: 'scheduled_local_time',
      schedule: { days: ['mon', 'tue', 'wed', 'thu', 'fri'], time: '19:00' },
      conditions: [{ kind: 'due_revision_cards_gte', minCount: 1 }],
      action: {
        kind: 'local_private_reminder',
        title: 'Private recall title',
        note: 'Private recall note',
      },
      updatedAt: '2026-12-15T00:00:00Z',
    }
    await store.saveRule(scheduledRule)
    await store.saveRule(INSTRUCTOR_MESSAGE_RULE)

    const tueNow = new Date(2026, 11, 15, 19, 0)
    const tueRes = await store.executeTrigger({
      trigger: 'scheduled_local_time',
      dueRevisionCards: 2,
      dedupeKey: 'sched:2026-12-15:19:00',
      occurredAt: tueNow.toISOString(),
    })
    expect(tueRes.some((r) => r.outcome === 'executed_local_reminder')).toBe(true)
    expect(store.reminders.value).toHaveLength(1)

    await store.dismissReminder(store.reminders.value[0]!.id)
    expect(store.reminders.value).toHaveLength(0)

    const tueLater = new Date(2026, 11, 15, 19, 5)
    const tueReplay = await store.executeTrigger({
      trigger: 'scheduled_local_time',
      dueRevisionCards: 2,
      dedupeKey: 'sched:2026-12-15:19:00',
      occurredAt: tueLater.toISOString(),
    })
    expect(tueReplay.some((r) => r.outcome === 'skipped_duplicate')).toBe(true)
    expect(store.reminders.value).toHaveLength(0)

    const wedNow = new Date(2026, 11, 16, 19, 0)
    const wedRes = await store.executeTrigger({
      trigger: 'scheduled_local_time',
      dueRevisionCards: 2,
      dedupeKey: 'sched:2026-12-16:19:00',
      occurredAt: wedNow.toISOString(),
    })
    expect(wedRes.some((r) => r.outcome === 'executed_local_reminder')).toBe(true)
    expect(store.reminders.value).toHaveLength(1)

    await store.executeTrigger({
      trigger: 'submission_waiting_review',
      pendingCount: 3,
      dedupeKey: 'instructor-inbox:s1,s2,s3',
      occurredAt: '2026-12-15T20:00:00Z',
    })
    expect(store.reviewQueue.value).toHaveLength(1)
    await store.dismissReviewItem(store.reviewQueue.value[0]!.id)
    expect(store.reviewQueue.value).toHaveLength(0)

    const inboxRefresh = await store.executeTrigger({
      trigger: 'submission_waiting_review',
      pendingCount: 3,
      dedupeKey: 'instructor-inbox:s1,s2,s3',
      occurredAt: '2026-12-15T20:05:00Z',
    })
    expect(inboxRefresh.some((r) => r.outcome === 'skipped_duplicate')).toBe(true)
    expect(store.reviewQueue.value).toHaveLength(0)

    const rawConsumed = JSON.stringify(mocks.consumedRef!.value)
    expect(rawConsumed).toContain('rule-sched:sched:2026-12-15:19:00')
    expect(rawConsumed).toContain('rule-2:instructor-inbox:s1,s2,s3')
    expect(rawConsumed).not.toContain('Update on your submission review')
    expect(rawConsumed).not.toContain('Thanks for submitting')
    expect(rawConsumed).not.toContain('Private recall title')
    expect(rawConsumed).not.toContain('Private recall note')
  })

  it('recovers cleanly on retry after a failed backend transaction without consuming the slot', async () => {
    const store = useAutomationRules()
    await store.saveRule(INSTRUCTOR_MESSAGE_RULE)

    mocks.invoke.mockRejectedValueOnce(new Error('database error: simulated disk error'))
    await expect(
      store.executeTrigger({
        trigger: 'submission_waiting_review',
        pendingCount: 3,
        dedupeKey: 'instructor-inbox:s10',
        occurredAt: '2026-12-15T12:00:00Z',
      }),
    ).rejects.toThrow('simulated disk error')
    expect(store.reviewQueue.value).toHaveLength(0)
    expect(store.consumedKeys.value).toHaveLength(0)

    const retryResults = await store.executeTrigger({
      trigger: 'submission_waiting_review',
      pendingCount: 3,
      dedupeKey: 'instructor-inbox:s10',
      occurredAt: '2026-12-15T12:00:01Z',
    })
    expect(retryResults.some((r) => r.outcome === 'queued_external_review')).toBe(true)
    expect(store.reviewQueue.value).toHaveLength(1)
    expect(store.consumedKeys.value.map((c) => c.key)).toContain('rule-2:instructor-inbox:s10')
  })

  it('keeps real family activity titles out of consumed_keys and does not collapse duplicate titles', async () => {
    mocks.roles!.value = ['learner', 'parent']
    const store = useAutomationRules()
    const familyRule: AutomationRule = {
      id: 'rule-fam',
      name: 'Family reminder',
      role: 'parent',
      enabled: true,
      trigger: 'family_plan_activity_scheduled',
      conditions: [],
      action: {
        kind: 'local_private_reminder',
        title: 'Prepare family materials',
        note: '',
      },
      updatedAt: '2026-12-15T00:00:00Z',
    }
    await store.saveRule(familyRule)

    await store.executeTrigger({
      trigger: 'family_plan_activity_scheduled',
      topic: 'Secret Therapy Reading',
      dedupeKey: 'family-plan:opaque-1',
      occurredAt: '2026-12-15T14:00:00Z',
    })
    await store.executeTrigger({
      trigger: 'family_plan_activity_scheduled',
      topic: 'Secret Therapy Reading',
      dedupeKey: 'family-plan:opaque-2',
      occurredAt: '2026-12-15T14:05:00Z',
    })

    expect(store.reminders.value).toHaveLength(2)
    const rawConsumed = JSON.stringify(mocks.consumedRef!.value)
    expect(rawConsumed).toContain('rule-fam:family-plan:opaque-1')
    expect(rawConsumed).toContain('rule-fam:family-plan:opaque-2')
    expect(rawConsumed).not.toContain('Secret Therapy Reading')
  })

  it('refuses silent fallback writes when automation keys are unregistered', async () => {
    mocks.byKey!.value = new Map()
    const store = useAutomationRules()
    expect(store.persistenceAvailable.value).toBe(false)
    await expect(store.saveRule(LEARNER_REMINDER_RULE)).rejects.toBeInstanceOf(
      SettingKeyUnregisteredError,
    )
    await expect(
      store.executeTrigger({
        trigger: 'learning_goal_added',
        occurredAt: '2026-12-15T14:00:00Z',
      }),
    ).rejects.toBeInstanceOf(SettingKeyUnregisteredError)
  })
})
