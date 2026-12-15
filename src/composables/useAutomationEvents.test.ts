import { beforeEach, describe, expect, it, vi } from 'vitest'
import { formatLocalRfc3339, type AutomationEvaluationResult, type AutomationEvent } from '@/domain/automationRules'

const mocks = vi.hoisted(() => ({
  invoke: vi.fn(),
  sessionToken: 'session-a' as string | null,
  persistenceAvailable: true,
  safeMode: false,
  executeAutomationTrigger: vi.fn(async (_event: AutomationEvent, _opts?: unknown) => []),
  refreshAutomationSettings: vi.fn(async () => undefined),
  listener: null as ((event: { payload: unknown }) => void) | null,
  unlisten: vi.fn(),
  lockedCallbacks: [] as Array<() => void>,
}))

vi.mock('@tauri-apps/api/event', () => ({
  listen: vi.fn(async (_name: string, cb: (event: { payload: unknown }) => void) => {
    mocks.listener = cb
    return mocks.unlisten
  }),
}))

vi.mock('@/composables/useLocalApi', () => ({
  useLocalApi: () => ({ invoke: mocks.invoke }),
}))

vi.mock('@/composables/profileSession', () => ({
  getProfileSessionToken: () => mocks.sessionToken,
}))

vi.mock('@/composables/useProfiles', () => ({
  onProfileReady: () => () => {},
  onProfileLocked: (cb: () => void) => {
    mocks.lockedCallbacks.push(cb)
    return () => {}
  },
}))

vi.mock('@/composables/useAutomationRules', () => ({
  isAutomationPersistenceAvailable: () => mocks.persistenceAvailable,
  isAutomationSafeModeActive: () => mocks.safeMode,
  executeAutomationTrigger: mocks.executeAutomationTrigger,
  refreshAutomationSettings: mocks.refreshAutomationSettings,
}))

import {
  emitFamilyPlanActivityScheduled,
  emitLearningGoalAdded,
  emitSubmissionWaitingReview,
  initAutomationEvents,
  mapNotificationToAutomationEvent,
  runScheduledAutomationCheck,
  teardownAutomationEvents,
} from './useAutomationEvents'

describe('useAutomationEvents', () => {
  beforeEach(() => {
    teardownAutomationEvents()
    localStorage.clear()
    mocks.invoke.mockReset()
    mocks.invoke.mockResolvedValue([])
    mocks.sessionToken = 'session-a'
    mocks.persistenceAvailable = true
    mocks.safeMode = false
    mocks.executeAutomationTrigger.mockReset()
    mocks.executeAutomationTrigger.mockResolvedValue([])
    mocks.refreshAutomationSettings.mockReset()
    mocks.listener = null
    mocks.unlisten.mockReset()
    Object.defineProperty(document, 'visibilityState', {
      value: 'visible',
      configurable: true,
    })
  })

  it('maps real guardian_learning_update notifications and refuses fabricated or prohibited kinds', () => {
    expect(
      mapNotificationToAutomationEvent({
        id: 'notif-1',
        kind: 'guardian_learning_update',
        title: 'Weekly summary',
        created_at: '2026-12-15T10:00:00Z',
      }),
    ).toEqual({
      trigger: 'child_study_goal_summary',
      topic: 'Weekly summary',
      dedupeKey: 'notif:notif-1',
      occurredAt: '2026-12-15T10:00:00Z',
    })

    expect(
      mapNotificationToAutomationEvent({
        id: 'notif-2',
        kind: 'assessment_requested',
        title: 'Algebra Checkpoint',
        created_at: '2026-12-15T10:00:00Z',
      }),
    ).toBeNull()

    expect(
      mapNotificationToAutomationEvent({
        id: 'notif-3',
        kind: 'guardian_approval_requested',
        title: 'Approve child request',
        created_at: '2026-12-15T10:00:00Z',
      }),
    ).toBeNull()
  })

  it('delegates scheduled checks to native Rust automation_run_scheduled without using localStorage leases', async () => {
    const dueNow = new Date(2026, 11, 15, 19, 0)
    const executed: AutomationEvaluationResult[] = [
      {
        outcome: 'executed_local_reminder',
        reminder: {
          id: 'auto-1',
          ruleId: 'rule-rev',
          ruleName: 'Weekday evening revision',
          role: 'learner',
          title: 'Evening revision',
          note: 'Review due recall cards',
          createdAt: dueNow.toISOString(),
          completed: false,
          dedupeKey: 'rule-rev:sched:2026-12-15:19:00',
        },
      },
    ]
    mocks.invoke.mockResolvedValueOnce(executed).mockResolvedValueOnce([])

    const [first, second] = await Promise.all([
      runScheduledAutomationCheck(dueNow),
      runScheduledAutomationCheck(dueNow),
    ])

    expect(mocks.invoke).toHaveBeenCalledTimes(2)
    expect(mocks.invoke).toHaveBeenCalledWith('automation_run_scheduled', {
      now: formatLocalRfc3339(dueNow),
    })
    expect(first).toEqual(executed)
    expect(second).toEqual([])
    expect(mocks.refreshAutomationSettings).toHaveBeenCalledTimes(1)
    expect(localStorage.length).toBe(0)
  })

  it('performs zero scheduled work while hidden, locked, unregistered, or in safe mode', async () => {
    const dueNow = new Date(2026, 11, 15, 19, 0)

    // Hidden tab/window (foreground-only).
    Object.defineProperty(document, 'visibilityState', {
      value: 'hidden',
      configurable: true,
    })
    await runScheduledAutomationCheck(dueNow)
    expect(mocks.invoke).not.toHaveBeenCalled()

    Object.defineProperty(document, 'visibilityState', {
      value: 'visible',
      configurable: true,
    })

    // Locked profile.
    mocks.sessionToken = null
    await runScheduledAutomationCheck(dueNow)
    expect(mocks.invoke).not.toHaveBeenCalled()

    // Safe mode.
    mocks.sessionToken = 'session-a'
    mocks.safeMode = true
    await runScheduledAutomationCheck(dueNow)
    expect(mocks.invoke).not.toHaveBeenCalled()

    // Unregistered persistence.
    mocks.safeMode = false
    mocks.persistenceAvailable = false
    await runScheduledAutomationCheck(dueNow)
    expect(mocks.invoke).not.toHaveBeenCalled()
  })

  it('drops in-flight scheduled results if profile locks before backend returns', async () => {
    let resolveInvoke!: (v: AutomationEvaluationResult[]) => void
    mocks.invoke.mockImplementationOnce(
      () =>
        new Promise<AutomationEvaluationResult[]>((resolve) => {
          resolveInvoke = resolve
        }),
    )

    const pending = runScheduledAutomationCheck(new Date(2026, 11, 15, 19, 0))
    mocks.sessionToken = null
    for (const cb of mocks.lockedCallbacks) cb()
    resolveInvoke([
      {
        outcome: 'executed_local_reminder',
        reminder: {
          id: 'auto-late',
          ruleId: 'rule-rev',
          ruleName: 'Late',
          role: 'learner',
          title: 'Late',
          note: '',
          createdAt: '2026-12-15T19:00:00Z',
          completed: false,
        },
      },
    ])

    expect(await pending).toEqual([])
    expect(mocks.refreshAutomationSettings).not.toHaveBeenCalled()
  })

  it('validates notifications:new payload shape, enforces session scope, and tears down on lock', async () => {
    await initAutomationEvents()
    expect(mocks.listener).not.toBeNull()

    mocks.listener!({ payload: null })
    mocks.listener!({
      payload: {
        session: 'other-session',
        row: {
          id: 'n-1',
          kind: 'guardian_learning_update',
          title: 'Stale',
          created_at: '2026-12-15T10:00:00Z',
        },
      },
    })
    expect(mocks.executeAutomationTrigger).not.toHaveBeenCalled()

    mocks.listener!({
      payload: {
        session: 'session-a',
        row: {
          id: 'n-2',
          kind: 'guardian_learning_update',
          title: 'Maya completed fractions',
          created_at: '2026-12-15T10:00:00Z',
        },
      },
    })
    expect(mocks.executeAutomationTrigger).toHaveBeenCalledWith({
      trigger: 'child_study_goal_summary',
      topic: 'Maya completed fractions',
      dedupeKey: 'notif:n-2',
      occurredAt: '2026-12-15T10:00:00Z',
    })

    for (const cb of mocks.lockedCallbacks) cb()
    expect(mocks.unlisten).toHaveBeenCalledTimes(1)
  })

  it('dispatches real typed learner, instructor, and family events only while unlocked and not in safe mode', async () => {
    await emitLearningGoalAdded({
      goalId: 'g-1',
      label: 'Linear Algebra',
      occurredAt: '2026-12-15T11:00:00Z',
    })
    expect(mocks.executeAutomationTrigger).toHaveBeenLastCalledWith({
      trigger: 'learning_goal_added',
      topic: 'Linear Algebra',
      dedupeKey: 'goal:g-1',
      quietHoursActive: undefined,
      occurredAt: '2026-12-15T11:00:00Z',
    })

    await emitSubmissionWaitingReview({
      pendingCount: 4,
      topic: 'Physics Lab',
      dedupeKey: 'inbox:1,2,3,4',
      occurredAt: '2026-12-15T11:05:00Z',
    })
    expect(mocks.executeAutomationTrigger).toHaveBeenLastCalledWith({
      trigger: 'submission_waiting_review',
      pendingCount: 4,
      topic: 'Physics Lab',
      dedupeKey: 'inbox:1,2,3,4',
      quietHoursActive: undefined,
      occurredAt: '2026-12-15T11:05:00Z',
    })

    await emitFamilyPlanActivityScheduled({
      title: 'Evening reading',
      scheduledDay: '2026-12-16',
      occurredAt: '2026-12-15T11:10:00Z',
    })
    const callsAfterFirst = mocks.executeAutomationTrigger.mock.calls
    const firstFamilyCall = callsAfterFirst[callsAfterFirst.length - 1]?.[0]
    expect(firstFamilyCall?.trigger).toBe('family_plan_activity_scheduled')
    expect(firstFamilyCall?.topic).toBe('Evening reading')
    expect(firstFamilyCall?.dedupeKey).toMatch(/^family-plan:/)
    expect(firstFamilyCall?.dedupeKey?.toLowerCase()).not.toContain('evening reading')

    // A second distinct plan with the same title on the same day gets a distinct opaque dedupeKey.
    await emitFamilyPlanActivityScheduled({
      title: 'Evening reading',
      scheduledDay: '2026-12-16',
      occurredAt: '2026-12-15T11:11:00Z',
    })
    const callsAfterSecond = mocks.executeAutomationTrigger.mock.calls
    const secondFamilyCall = callsAfterSecond[callsAfterSecond.length - 1]?.[0]
    expect(secondFamilyCall?.dedupeKey).toMatch(/^family-plan:/)
    expect(secondFamilyCall?.dedupeKey).not.toBe(firstFamilyCall?.dedupeKey)
  })
})
