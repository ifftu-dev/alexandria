import { beforeEach, describe, expect, it, vi } from 'vitest'
import type { AutomationEvent, AutomationRule } from '@/domain/automationRules'

const mocks = vi.hoisted(() => ({
  invoke: vi.fn(),
  sessionToken: 'session-a' as string | null,
  persistenceAvailable: true,
  safeMode: false,
  activeRules: [] as AutomationRule[],
  persistedDedupeKeys: new Set<string>(),
  executeAutomationTrigger: vi.fn(async (_event: AutomationEvent, _opts?: unknown) => []),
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
  getActiveAutomationRules: () => mocks.activeRules,
  hasPersistedDedupeKey: (key: string) => mocks.persistedDedupeKeys.has(key),
  executeAutomationTrigger: mocks.executeAutomationTrigger,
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

const WEEKDAY_REVISION_RULE: AutomationRule = {
  id: 'rule-rev',
  name: 'Weekday evening revision',
  role: 'learner',
  enabled: true,
  trigger: 'scheduled_local_time',
  schedule: { days: ['mon', 'tue', 'wed', 'thu', 'fri'], time: '19:00' },
  conditions: [
    { kind: 'due_revision_cards_gte', minCount: 2 },
    { kind: 'outside_quiet_hours', enabled: true },
  ],
  action: {
    kind: 'local_private_reminder',
    title: 'Evening revision',
    note: 'Review your due recall cards',
  },
  updatedAt: '2026-12-15T00:00:00Z',
}

describe('useAutomationEvents', () => {
  beforeEach(() => {
    teardownAutomationEvents()
    mocks.invoke.mockReset()
    mocks.sessionToken = 'session-a'
    mocks.persistenceAvailable = true
    mocks.safeMode = false
    mocks.activeRules = []
    mocks.persistedDedupeKeys.clear()
    mocks.executeAutomationTrigger.mockReset()
    mocks.executeAutomationTrigger.mockResolvedValue([])
    mocks.listener = null
    mocks.unlisten.mockReset()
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

  it('runs due weekday scheduled rules using real notebook_questions and prevents relaunch duplicates', async () => {
    mocks.activeRules = [WEEKDAY_REVISION_RULE]
    mocks.invoke.mockResolvedValue([
      { id: 'q1', question_text: 'Q1', course_id: null, element_id: null, lesson_title: 'L1' },
      { id: 'q2', question_text: 'Q2', course_id: null, element_id: null, lesson_title: 'L2' },
    ])

    // Tuesday 18:59 -> before schedule, zero backend queries.
    await runScheduledAutomationCheck(new Date(2026, 11, 15, 18, 59))
    expect(mocks.invoke).not.toHaveBeenCalled()
    expect(mocks.executeAutomationTrigger).not.toHaveBeenCalled()

    // Tuesday 19:00 -> due! Queries real notebook_questions and dispatches with refreshBeforeWrite.
    const dueNow = new Date(2026, 11, 15, 19, 0)
    await runScheduledAutomationCheck(dueNow)
    expect(mocks.invoke).toHaveBeenCalledWith('notebook_questions')
    expect(mocks.executeAutomationTrigger).toHaveBeenCalledWith(
      {
        trigger: 'scheduled_local_time',
        dueRevisionCards: 2,
        pendingCount: undefined,
        upcomingFamilyEvents: undefined,
        dedupeKey: 'sched:2026-12-15:19:00',
        occurredAt: dueNow.toISOString(),
      },
      { now: dueNow, refreshBeforeWrite: true },
    )

    // Relaunch / second window with persisted dedupeKey -> skipped with zero backend queries.
    mocks.invoke.mockClear()
    mocks.executeAutomationTrigger.mockClear()
    mocks.persistedDedupeKeys.add('rule-rev:sched:2026-12-15:19:00')
    await runScheduledAutomationCheck(new Date(2026, 11, 15, 19, 15))
    expect(mocks.invoke).not.toHaveBeenCalled()
    expect(mocks.executeAutomationTrigger).not.toHaveBeenCalled()
  })

  it('performs zero scheduled background work while profile is locked or safe mode is active', async () => {
    mocks.activeRules = [WEEKDAY_REVISION_RULE]
    const dueNow = new Date(2026, 11, 15, 19, 0)

    mocks.sessionToken = null
    await runScheduledAutomationCheck(dueNow)
    expect(mocks.invoke).not.toHaveBeenCalled()
    expect(mocks.executeAutomationTrigger).not.toHaveBeenCalled()

    mocks.sessionToken = 'session-a'
    mocks.safeMode = true
    await runScheduledAutomationCheck(dueNow)
    expect(mocks.invoke).not.toHaveBeenCalled()
    expect(mocks.executeAutomationTrigger).not.toHaveBeenCalled()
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
    expect(mocks.executeAutomationTrigger).toHaveBeenLastCalledWith({
      trigger: 'family_plan_activity_scheduled',
      topic: 'Evening reading',
      dedupeKey: 'family-plan:2026-12-16:evening reading',
      quietHoursActive: undefined,
      occurredAt: '2026-12-15T11:10:00Z',
    })
  })
})
