/**
 * Profile-scoped app event bridge and foreground trigger for the native Rust
 * per-profile automation scheduler.
 *
 * Calls module-level `executeAutomationTrigger()` and the native
 * `automation_run_scheduled` Tauri command directly so dispatching events
 * allocates zero Vue watchers/computeds. Subscribes to real backend
 * `notifications:new` events (verified shape: `{ session: string, row: AppNotification }`)
 * and relies on SQLite `BEGIN IMMEDIATE` transactions in Rust (never
 * `localStorage` leases) for cross-window scheduling and deduplication
 * authority.
 */

import { readonly, ref } from 'vue'
import { listen, type UnlistenFn } from '@tauri-apps/api/event'
import { getProfileSessionToken } from '@/composables/profileSession'
import {
  executeAutomationTrigger,
  isAutomationPersistenceAvailable,
  isAutomationSafeModeActive,
  refreshAutomationSettings,
} from '@/composables/useAutomationRules'
import { useLocalApi } from '@/composables/useLocalApi'
import { onProfileLocked, onProfileReady } from '@/composables/useProfiles'
import type { AutomationEvaluationResult, AutomationEvent } from '@/domain/automationRules'
import type { AppNotification } from '@/types'

const { invoke } = useLocalApi()

const SCHEDULE_CHECK_INTERVAL_MS = 60_000

const active = ref(false)
let generation = 0
let unlistenNotifications: UnlistenFn | null = null
let scheduleTimer: ReturnType<typeof setInterval> | null = null
let onVisibilityChange: (() => void) | null = null

function opaqueEventId(): string {
  if (typeof globalThis.crypto !== 'undefined' && typeof globalThis.crypto.randomUUID === 'function') {
    return globalThis.crypto.randomUUID()
  }
  return `${Date.now().toString(36)}-${Math.random().toString(36).slice(2, 10)}`
}

function isNotificationRow(
  value: unknown,
): value is Pick<AppNotification, 'id' | 'kind' | 'title' | 'created_at'> {
  if (typeof value !== 'object' || value === null) return false
  const record = value as Record<string, unknown>
  return (
    typeof record.id === 'string' &&
    typeof record.kind === 'string' &&
    typeof record.title === 'string' &&
    typeof record.created_at === 'string'
  )
}

/**
 * Pure mapper from real backend `notifications:new` rows to scoped automation
 * trigger events. Only maps notifications whose payload carries real data for
 * an existing trigger; never fabricates deadlines or triggers from prohibited
 * domains (child approvals, credential issuance).
 */
export function mapNotificationToAutomationEvent(
  row: Pick<AppNotification, 'id' | 'kind' | 'title' | 'created_at'>,
): AutomationEvent | null {
  switch (row.kind) {
    case 'guardian_learning_update':
      return {
        trigger: 'child_study_goal_summary',
        topic: row.title,
        dedupeKey: `notif:${row.id}`,
        occurredAt: row.created_at,
      }
    case 'assessment_requested':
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
    case 'application_stage_changed':
    case 'application_notice':
    case 'application_closed':
    case 'application_interview_offered':
    case 'interview_feedback_sent':
    case 'interview_feedback_overdue':
    case 'council_report':
    case 'course_match':
    case 'generic':
      return null
  }
}

export async function dispatchAutomationEvent(
  event: AutomationEvent,
): Promise<AutomationEvaluationResult[]> {
  if (!getProfileSessionToken()) return []
  if (isAutomationSafeModeActive()) return []
  if (!isAutomationPersistenceAvailable()) return []
  return executeAutomationTrigger(event)
}

/**
 * Trigger the native Rust foreground scheduler for the active unlocked profile.
 *
 * Performs zero backend calls while locked, hidden, in safe mode, or when
 * automation persistence keys are unregistered. Cross-window concurrency and
 * slot deduplication are enforced authoritatively in SQLite by Rust.
 */
export async function runScheduledAutomationCheck(): Promise<AutomationEvaluationResult[]> {
  const session = getProfileSessionToken()
  if (!session) return []
  if (typeof document !== 'undefined' && document.visibilityState === 'hidden') return []
  if (isAutomationSafeModeActive()) return []
  if (!isAutomationPersistenceAvailable()) return []

  const gen = generation
  const isCurrent = () =>
    gen === generation &&
    session === getProfileSessionToken() &&
    !isAutomationSafeModeActive()

  const results = await invoke<AutomationEvaluationResult[]>('automation_run_scheduled')
  if (!isCurrent()) return []

  if (
    results.some(
      (r) => r.outcome === 'executed_local_reminder' || r.outcome === 'queued_external_review',
    )
  ) {
    await refreshAutomationSettings()
  }
  return results
}

export async function initAutomationEvents(): Promise<void> {
  if (active.value) return
  const session = getProfileSessionToken()
  if (!session) return

  active.value = true
  const gen = ++generation
  try {
    const release = await listen<unknown>('notifications:new', (event) => {
      if (gen !== generation || session !== getProfileSessionToken()) return
      const payload = event.payload
      if (typeof payload !== 'object' || payload === null) return
      const record = payload as Record<string, unknown>
      if (record.session !== session || !isNotificationRow(record.row)) return

      const mapped = mapNotificationToAutomationEvent(record.row)
      if (mapped) {
        void dispatchAutomationEvent(mapped)
      }
    })
    if (gen !== generation || session !== getProfileSessionToken()) {
      release()
      return
    }
    unlistenNotifications = release

    scheduleTimer = setInterval(() => {
      if (gen !== generation || session !== getProfileSessionToken()) return
      if (typeof document !== 'undefined' && document.visibilityState === 'hidden') return
      void runScheduledAutomationCheck().catch(() => {})
    }, SCHEDULE_CHECK_INTERVAL_MS)

    if (typeof document !== 'undefined') {
      onVisibilityChange = () => {
        if (
          document.visibilityState === 'visible' &&
          gen === generation &&
          session === getProfileSessionToken()
        ) {
          void runScheduledAutomationCheck().catch(() => {})
        }
      }
      document.addEventListener('visibilitychange', onVisibilityChange)
    }

    void runScheduledAutomationCheck().catch(() => {})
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
  if (scheduleTimer !== null) {
    clearInterval(scheduleTimer)
    scheduleTimer = null
  }
  if (onVisibilityChange && typeof document !== 'undefined') {
    document.removeEventListener('visibilitychange', onVisibilityChange)
    onVisibilityChange = null
  }
}

onProfileReady(() => {
  void initAutomationEvents().catch(() => {})
})

onProfileLocked(() => {
  teardownAutomationEvents()
})

export function emitLearningGoalAdded(opts: {
  goalId: string
  label: string
  quietHoursActive?: boolean
  occurredAt?: string
}): Promise<AutomationEvaluationResult[]> {
  return dispatchAutomationEvent({
    trigger: 'learning_goal_added',
    topic: opts.label,
    dedupeKey: `goal:${opts.goalId}`,
    quietHoursActive: opts.quietHoursActive,
    occurredAt: opts.occurredAt ?? new Date().toISOString(),
  })
}

export function emitReviewFeedbackReceived(opts: {
  submissionId: string
  topic?: string
  quietHoursActive?: boolean
  occurredAt?: string
}): Promise<AutomationEvaluationResult[]> {
  return dispatchAutomationEvent({
    trigger: 'review_feedback_received',
    topic: opts.topic,
    dedupeKey: `irl-feedback:${opts.submissionId}`,
    quietHoursActive: opts.quietHoursActive,
    occurredAt: opts.occurredAt ?? new Date().toISOString(),
  })
}

export function emitSubmissionWaitingReview(opts: {
  pendingCount: number
  topic?: string
  dedupeKey?: string
  quietHoursActive?: boolean
  occurredAt?: string
}): Promise<AutomationEvaluationResult[]> {
  return dispatchAutomationEvent({
    trigger: 'submission_waiting_review',
    pendingCount: opts.pendingCount,
    topic: opts.topic,
    dedupeKey: opts.dedupeKey,
    quietHoursActive: opts.quietHoursActive,
    occurredAt: opts.occurredAt ?? new Date().toISOString(),
  })
}

export function emitFamilyPlanActivityScheduled(opts: {
  title: string
  scheduledDay: string
  activityId?: string
  quietHoursActive?: boolean
  occurredAt?: string
}): Promise<AutomationEvaluationResult[]> {
  const opaqueId = opts.activityId?.trim() || opaqueEventId()
  return dispatchAutomationEvent({
    trigger: 'family_plan_activity_scheduled',
    topic: opts.title,
    dedupeKey: `family-plan:${opaqueId}`,
    quietHoursActive: opts.quietHoursActive,
    occurredAt: opts.occurredAt ?? new Date().toISOString(),
  })
}

export function emitChildStudyGoalSummary(opts: {
  sourceId?: string
  topic?: string
  quietHoursActive?: boolean
  occurredAt?: string
} = {}): Promise<AutomationEvaluationResult[]> {
  return dispatchAutomationEvent({
    trigger: 'child_study_goal_summary',
    topic: opts.topic,
    dedupeKey: opts.sourceId ? `child-summary:${opts.sourceId}` : undefined,
    quietHoursActive: opts.quietHoursActive,
    occurredAt: opts.occurredAt ?? new Date().toISOString(),
  })
}

export function useAutomationEvents() {
  return {
    active: readonly(active),
    initAutomationEvents,
    teardownAutomationEvents,
    runScheduledAutomationCheck,
    dispatchAutomationEvent,
    emitLearningGoalAdded,
    emitReviewFeedbackReceived,
    emitSubmissionWaitingReview,
    emitFamilyPlanActivityScheduled,
    emitChildStudyGoalSummary,
  }
}
