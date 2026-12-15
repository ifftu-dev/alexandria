import { beforeEach, describe, expect, it, vi } from 'vitest'
import type { AutomationEvent } from '@/domain/automationRules'

const mocks = vi.hoisted(() => ({
  sessionToken: 'session-a' as string | null,
  persistenceAvailable: true,
  executeAutomationTrigger: vi.fn(async (_event: AutomationEvent) => []),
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
  executeAutomationTrigger: mocks.executeAutomationTrigger,
}))

import {
  emitFamilyPlanActivityScheduled,
  emitLearningGoalAdded,
  emitSubmissionWaitingReview,
  initAutomationEvents,
  mapNotificationToAutomationEvent,
  teardownAutomationEvents,
} from './useAutomationEvents'

describe('useAutomationEvents', () => {
  beforeEach(() => {
    teardownAutomationEvents()
    mocks.sessionToken = 'session-a'
    mocks.persistenceAvailable = true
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

    // assessment_requested has no due-hours field and must not fabricate 24h deadlines.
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

    expect(
      mapNotificationToAutomationEvent({
        id: 'notif-4',
        kind: 'credential_issued',
        title: 'Credential issued',
        created_at: '2026-12-15T10:00:00Z',
      }),
    ).toBeNull()
  })

  it('validates notifications:new payload shape, enforces session scope, and tears down on lock', async () => {
    await initAutomationEvents()
    expect(mocks.listener).not.toBeNull()

    // Malformed payload is ignored safely.
    mocks.listener!({ payload: null })
    mocks.listener!({ payload: { session: 'session-a', row: { kind: 'guardian_learning_update' } } })
    expect(mocks.executeAutomationTrigger).not.toHaveBeenCalled()

    // Stale session payload is ignored.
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

    // Valid matching session payload dispatches directly to module-level executeAutomationTrigger.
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

  it('dispatches real typed learner, instructor, and family events only while unlocked and persisted', async () => {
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

    mocks.executeAutomationTrigger.mockReset()
    mocks.sessionToken = null
    await emitLearningGoalAdded({ goalId: 'g-2', label: 'Locked' })
    expect(mocks.executeAutomationTrigger).not.toHaveBeenCalled()

    mocks.sessionToken = 'session-a'
    mocks.persistenceAvailable = false
    await emitLearningGoalAdded({ goalId: 'g-3', label: 'Unregistered' })
    expect(mocks.executeAutomationTrigger).not.toHaveBeenCalled()
  })
})
