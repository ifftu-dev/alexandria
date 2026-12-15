import { beforeEach, describe, expect, it, vi } from 'vitest'
import { computed } from 'vue'
import type { AutomationEvent } from '@/domain/automationRules'

const mocks = vi.hoisted(() => ({
  sessionToken: 'session-a' as string | null,
  persistenceAvailable: true,
  executeTrigger: vi.fn(async (_event: AutomationEvent) => []),
  listener: null as ((event: { payload: { session: string; row: unknown } }) => void) | null,
  unlisten: vi.fn(),
  lockedCallbacks: [] as Array<() => void>,
}))

vi.mock('@tauri-apps/api/event', () => ({
  listen: vi.fn(async (_name: string, cb: (event: { payload: { session: string; row: unknown } }) => void) => {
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
  useAutomationRules: () => ({
    persistenceAvailable: computed(() => mocks.persistenceAvailable),
    executeTrigger: mocks.executeTrigger,
  }),
}))

import {
  initAutomationEvents,
  mapNotificationToAutomationEvent,
  teardownAutomationEvents,
  useAutomationEvents,
} from './useAutomationEvents'

describe('useAutomationEvents', () => {
  beforeEach(() => {
    teardownAutomationEvents()
    mocks.sessionToken = 'session-a'
    mocks.persistenceAvailable = true
    mocks.executeTrigger.mockReset()
    mocks.executeTrigger.mockResolvedValue([])
    mocks.listener = null
    mocks.unlisten.mockReset()
  })

  it('maps scoped notification kinds and refuses child-approval or credential kinds', () => {
    expect(
      mapNotificationToAutomationEvent({
        kind: 'assessment_requested',
        title: 'Algebra Checkpoint',
        created_at: '2026-12-15T10:00:00Z',
      }),
    ).toEqual({
      trigger: 'lesson_due_soon',
      hoursUntilDue: 24,
      topic: 'Algebra Checkpoint',
      occurredAt: '2026-12-15T10:00:00Z',
    })

    expect(
      mapNotificationToAutomationEvent({
        kind: 'guardian_learning_update',
        title: 'Weekly summary',
        created_at: '2026-12-15T10:00:00Z',
      }),
    ).toEqual({
      trigger: 'child_study_goal_summary',
      topic: 'Weekly summary',
      occurredAt: '2026-12-15T10:00:00Z',
    })

    expect(
      mapNotificationToAutomationEvent({
        kind: 'guardian_approval_requested',
        title: 'Approve child request',
        created_at: '2026-12-15T10:00:00Z',
      }),
    ).toBeNull()

    expect(
      mapNotificationToAutomationEvent({
        kind: 'credential_issued',
        title: 'Credential issued',
        created_at: '2026-12-15T10:00:00Z',
      }),
    ).toBeNull()
  })

  it('bridges profile-scoped notifications:new events to executeTrigger and ignores stale sessions', async () => {
    await initAutomationEvents()
    expect(mocks.listener).not.toBeNull()

    // Stale session payload is ignored.
    mocks.listener!({
      payload: {
        session: 'other-session',
        row: {
          kind: 'assessment_requested',
          title: 'Stale',
          created_at: '2026-12-15T10:00:00Z',
        },
      },
    })
    expect(mocks.executeTrigger).not.toHaveBeenCalled()

    // Matching session payload dispatches executeTrigger.
    mocks.listener!({
      payload: {
        session: 'session-a',
        row: {
          kind: 'assessment_requested',
          title: 'Calculus Quiz',
          created_at: '2026-12-15T10:00:00Z',
        },
      },
    })
    expect(mocks.executeTrigger).toHaveBeenCalledWith({
      trigger: 'lesson_due_soon',
      hoursUntilDue: 24,
      topic: 'Calculus Quiz',
      occurredAt: '2026-12-15T10:00:00Z',
    })

    // Profile lock tears down the listener.
    for (const cb of mocks.lockedCallbacks) cb()
    expect(mocks.unlisten).toHaveBeenCalledTimes(1)
  })

  it('dispatches typed domain events through executeTrigger only while unlocked and persisted', async () => {
    const events = useAutomationEvents()
    await events.emitSubmissionWaitingReview({
      pendingCount: 4,
      topic: 'Physics Lab',
      occurredAt: '2026-12-15T11:00:00Z',
    })
    expect(mocks.executeTrigger).toHaveBeenCalledWith({
      trigger: 'submission_waiting_review',
      pendingCount: 4,
      topic: 'Physics Lab',
      quietHoursActive: undefined,
      occurredAt: '2026-12-15T11:00:00Z',
    })

    // Locked profile does not dispatch.
    mocks.executeTrigger.mockReset()
    mocks.sessionToken = null
    await events.emitLessonDueSoon({ hoursUntilDue: 6 })
    expect(mocks.executeTrigger).not.toHaveBeenCalled()

    // Unregistered settings keys do not dispatch silent writes.
    mocks.sessionToken = 'session-a'
    mocks.persistenceAvailable = false
    await events.emitLessonDueSoon({ hoursUntilDue: 6 })
    expect(mocks.executeTrigger).not.toHaveBeenCalled()
  })
})
