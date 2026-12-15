/**
 * Profile-scoped app event bridge for role-scoped automation rules.
 *
 * Integration point: call `initAutomationEvents()` once in the app shell
 * (`App.vue`) when a profile unlocks (or rely on the registered
 * `onProfileReady` / `onProfileLocked` lifecycle hooks) and call the typed
 * `emit*` helpers from domain surfaces (Learn, Instructor Review, Family
 * Planner) to feed real app events into `useAutomationRules().executeTrigger()`.
 */

import { readonly, ref } from 'vue'
import { listen, type UnlistenFn } from '@tauri-apps/api/event'
import { getProfileSessionToken } from '@/composables/profileSession'
import { useAutomationRules } from '@/composables/useAutomationRules'
import { onProfileLocked, onProfileReady } from '@/composables/useProfiles'
import type { AutomationEvaluationResult, AutomationEvent } from '@/domain/automationRules'
import type { AppNotification } from '@/types'

const active = ref(false)
let generation = 0
let unlistenNotifications: UnlistenFn | null = null

/**
 * Pure mapper from real backend `notifications:new` rows to scoped automation
 * trigger events. Prohibited domains (child approval requests, credential
 * issuance, permission grants) intentionally map to `null` and never trigger
 * automation rules.
 */
export function mapNotificationToAutomationEvent(
  row: Pick<AppNotification, 'kind' | 'title' | 'created_at'>,
): AutomationEvent | null {
  switch (row.kind) {
    case 'assessment_requested':
      return {
        trigger: 'lesson_due_soon',
        hoursUntilDue: 24,
        topic: row.title,
        occurredAt: row.created_at,
      }
    case 'guardian_learning_update':
      return {
        trigger: 'child_study_goal_summary',
        topic: row.title,
        occurredAt: row.created_at,
      }
    // Explicitly never trigger automation from child approval or credential events.
    case 'guardian_approval_requested':
    case 'guardian_approval_allowed':
    case 'guardian_approval_declined':
    case 'guardian_approval_withdrawn':
    case 'credential_issued':
    case 'interview_invited':
    case 'interview_room_opened':
    case 'offer_sent':
    case 'access_requested':
    case 'classroom_call_started':
    case 'classroom_join_requested':
    case 'guardian_safety_alert':
    case 'guardian_request':
    case 'generic':
      return null
  }
}

async function dispatchAutomationEvent(
  event: AutomationEvent,
): Promise<AutomationEvaluationResult[]> {
  if (!getProfileSessionToken()) return []
  const { executeTrigger, persistenceAvailable } = useAutomationRules()
  if (!persistenceAvailable.value) return []
  return executeTrigger(event)
}

export async function initAutomationEvents(): Promise<void> {
  if (active.value) return
  const session = getProfileSessionToken()
  if (!session) return

  active.value = true
  const gen = ++generation
  try {
    const release = await listen<{ session: string; row: AppNotification }>(
      'notifications:new',
      (event) => {
        if (
          gen !== generation ||
          session !== getProfileSessionToken() ||
          event.payload.session !== session
        ) {
          return
        }
        const mapped = mapNotificationToAutomationEvent(event.payload.row)
        if (mapped) {
          void dispatchAutomationEvent(mapped)
        }
      },
    )
    if (gen !== generation || session !== getProfileSessionToken()) {
      release()
      return
    }
    unlistenNotifications = release
  } catch (error) {
    if (gen === generation) active.value = false
    throw error
  }
}

export function teardownAutomationEvents(): void {
  generation += 1
  active.value = false
  const release = unlistenNotifications
  unlistenNotifications = null
  release?.()
}

onProfileReady(() => {
  void initAutomationEvents().catch(() => {})
})

onProfileLocked(() => {
  teardownAutomationEvents()
})

export function useAutomationEvents() {
  return {
    active: readonly(active),
    initAutomationEvents,
    teardownAutomationEvents,
    dispatchAutomationEvent,
    emitLessonDueSoon: (opts: {
      hoursUntilDue: number
      topic?: string
      quietHoursActive?: boolean
      occurredAt?: string
    }) =>
      dispatchAutomationEvent({
        trigger: 'lesson_due_soon',
        hoursUntilDue: opts.hoursUntilDue,
        topic: opts.topic,
        quietHoursActive: opts.quietHoursActive,
        occurredAt: opts.occurredAt ?? new Date().toISOString(),
      }),
    emitStudyStreakAtRisk: (opts: {
      topic?: string
      quietHoursActive?: boolean
      occurredAt?: string
    } = {}) =>
      dispatchAutomationEvent({
        trigger: 'study_streak_at_risk',
        topic: opts.topic,
        quietHoursActive: opts.quietHoursActive,
        occurredAt: opts.occurredAt ?? new Date().toISOString(),
      }),
    emitReviewFeedbackReceived: (opts: {
      topic?: string
      quietHoursActive?: boolean
      occurredAt?: string
    } = {}) =>
      dispatchAutomationEvent({
        trigger: 'review_feedback_received',
        topic: opts.topic,
        quietHoursActive: opts.quietHoursActive,
        occurredAt: opts.occurredAt ?? new Date().toISOString(),
      }),
    emitSubmissionWaitingReview: (opts: {
      pendingCount: number
      topic?: string
      quietHoursActive?: boolean
      occurredAt?: string
    }) =>
      dispatchAutomationEvent({
        trigger: 'submission_waiting_review',
        pendingCount: opts.pendingCount,
        topic: opts.topic,
        quietHoursActive: opts.quietHoursActive,
        occurredAt: opts.occurredAt ?? new Date().toISOString(),
      }),
    emitCohortInactivityDetected: (opts: {
      daysInactive: number
      topic?: string
      quietHoursActive?: boolean
      occurredAt?: string
    }) =>
      dispatchAutomationEvent({
        trigger: 'cohort_inactivity_detected',
        daysInactive: opts.daysInactive,
        topic: opts.topic,
        quietHoursActive: opts.quietHoursActive,
        occurredAt: opts.occurredAt ?? new Date().toISOString(),
      }),
    emitFamilyPlanItemDue: (opts: {
      hoursUntilDue: number
      topic?: string
      quietHoursActive?: boolean
      occurredAt?: string
    }) =>
      dispatchAutomationEvent({
        trigger: 'family_plan_item_due',
        hoursUntilDue: opts.hoursUntilDue,
        topic: opts.topic,
        quietHoursActive: opts.quietHoursActive,
        occurredAt: opts.occurredAt ?? new Date().toISOString(),
      }),
    emitChildStudyGoalSummary: (opts: {
      topic?: string
      quietHoursActive?: boolean
      occurredAt?: string
    } = {}) =>
      dispatchAutomationEvent({
        trigger: 'child_study_goal_summary',
        topic: opts.topic,
        quietHoursActive: opts.quietHoursActive,
        occurredAt: opts.occurredAt ?? new Date().toISOString(),
      }),
  }
}
