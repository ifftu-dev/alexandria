/**
 * Profile-scoped app event bridge and single-window foreground scheduler for
 * role-scoped automation rules.
 *
 * Calls module-level `executeAutomationTrigger()` directly so dispatching
 * events allocates zero Vue watchers/computeds. Subscribes to real backend
 * `notifications:new` events (verified shape: `{ session: string, row: AppNotification }`)
 * and enforces a single active scheduler lease per unlocked profile/device
 * across concurrent windows (never runs while locked or in safe mode).
 */

import { readonly, ref } from 'vue'
import { listen, type UnlistenFn } from '@tauri-apps/api/event'
import { getProfileSessionToken } from '@/composables/profileSession'
import {
  executeAutomationTrigger,
  getActiveAutomationRules,
  hasPersistedDedupeKey,
  isAutomationPersistenceAvailable,
  isAutomationSafeModeActive,
} from '@/composables/useAutomationRules'
import { useLocalApi } from '@/composables/useLocalApi'
import { onProfileLocked, onProfileReady } from '@/composables/useProfiles'
import {
  isScheduleDue,
  localWeekStartKey,
  scheduleSlotDedupeKey,
  type AutomationEvaluationResult,
  type AutomationEvent,
  type AutomationRule,
} from '@/domain/automationRules'
import type { AppNotification, InboxItem, PlannerWeek, SavedRecallQuestion } from '@/types'

const { invoke } = useLocalApi()

const SCHEDULE_CHECK_INTERVAL_MS = 60_000
const SCHEDULER_LEASE_TTL_MS = 90_000
const SCHEDULER_LEASE_PREFIX = 'alexandria.automation.scheduler.lease:'

let windowOwnerId = `win-${Date.now()}-${Math.random().toString(36).slice(2, 8)}`
let leasedSession: string | null = null

const active = ref(false)
let generation = 0
let unlistenNotifications: UnlistenFn | null = null
let scheduleTimer: ReturnType<typeof setInterval> | null = null
let onVisibilityChange: (() => void) | null = null
let onBeforeUnload: (() => void) | null = null
const inFlightSlots = new Set<string>()

function opaqueEventId(): string {
  if (typeof globalThis.crypto !== 'undefined' && typeof globalThis.crypto.randomUUID === 'function') {
    return globalThis.crypto.randomUUID()
  }
  return `${Date.now().toString(36)}-${Math.random().toString(36).slice(2, 10)}`
}

/**
 * Derive an opaque, non-reversible tag from the session token so the raw
 * session secret is never written to `localStorage` keys or values.
 */
function opaqueSessionTag(session: string): string {
  let h1 = 0x811c9dc5
  let h2 = 0x01000193
  for (let i = 0; i < session.length; i += 1) {
    const code = session.charCodeAt(i)
    h1 ^= code
    h1 = Math.imul(h1, 0x01000193)
    h2 ^= code + i
    h2 = Math.imul(h2, 0x85ebca6b)
  }
  return `${(h1 >>> 0).toString(16).padStart(8, '0')}${(h2 >>> 0).toString(16).padStart(8, '0')}`
}

function leaseStorageKey(session: string): string {
  return `${SCHEDULER_LEASE_PREFIX}${opaqueSessionTag(session)}`
}

function getLeaseStorage(): Storage | null {
  try {
    if (typeof globalThis.localStorage === 'undefined') return null
    return globalThis.localStorage
  } catch {
    return null
  }
}

/**
 * Acquire or renew the single-window scheduler lease for this profile session.
 * Returns `false` if another live window holds an unexpired lease.
 */
function tryAcquireSchedulerLease(session: string, nowMs: number): boolean {
  const storage = getLeaseStorage()
  if (!storage) return true
  const key = leaseStorageKey(session)
  try {
    const raw = storage.getItem(key)
    if (raw) {
      const parsed = JSON.parse(raw) as { ownerId?: unknown; expiresAt?: unknown }
      if (
        typeof parsed.ownerId === 'string' &&
        typeof parsed.expiresAt === 'number' &&
        parsed.ownerId !== windowOwnerId &&
        parsed.expiresAt > nowMs
      ) {
        return false
      }
    }
    const next = JSON.stringify({
      ownerId: windowOwnerId,
      expiresAt: nowMs + SCHEDULER_LEASE_TTL_MS,
    })
    storage.setItem(key, next)
    // Verify we still own the key after write to detect simultaneous races.
    const verified = JSON.parse(storage.getItem(key) ?? '{}') as { ownerId?: unknown }
    if (verified.ownerId !== windowOwnerId) return false
    leasedSession = session
    return true
  } catch {
    return true
  }
}

function releaseSchedulerLease(session: string | null): void {
  if (!session) return
  const storage = getLeaseStorage()
  if (!storage) return
  const key = leaseStorageKey(session)
  try {
    const raw = storage.getItem(key)
    if (!raw) return
    const parsed = JSON.parse(raw) as { ownerId?: unknown }
    if (parsed.ownerId === windowOwnerId) {
      storage.removeItem(key)
    }
  } catch {
    // ignore storage errors on teardown
  } finally {
    if (leasedSession === session) leasedSession = null
  }
}

export function setSchedulerWindowIdForTests(ownerId: string): void {
  windowOwnerId = ownerId
}

export function clearSchedulerLeaseForTests(session: string): void {
  const storage = getLeaseStorage()
  if (storage) storage.removeItem(leaseStorageKey(session))
  leasedSession = null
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

function countOpenFamilyActivities(week: PlannerWeek | null): number | undefined {
  if (!week) return undefined
  const activeIds = new Set<string>()
  for (const act of [...week.activities, ...week.carry_over]) {
    if (act.status !== 'ended') activeIds.add(act.id)
  }
  return activeIds.size
}

/**
 * Evaluate due `scheduled_local_time` rules in the foreground for the active
 * profile. Enforces a single-window scheduler lease per profile/device and
 * performs zero backend queries while locked, in safe mode, when another
 * window owns the lease, or when no scheduled rule is due for an unconsumed
 * local date+time slot.
 */
export async function runScheduledAutomationCheck(
  now: Date = new Date(),
): Promise<AutomationEvaluationResult[]> {
  const session = getProfileSessionToken()
  if (!session) return []
  if (isAutomationSafeModeActive()) return []
  if (!isAutomationPersistenceAvailable()) return []
  if (!tryAcquireSchedulerLease(session, now.getTime())) return []

  const gen = generation
  const isCurrent = () =>
    gen === generation &&
    session === getProfileSessionToken() &&
    !isAutomationSafeModeActive()

  const dueRules: Array<{ rule: AutomationRule; slotKey: string; fullKey: string }> = []
  for (const rule of getActiveAutomationRules()) {
    if (!rule.enabled || rule.trigger !== 'scheduled_local_time' || !rule.schedule) continue
    if (!isScheduleDue(rule.schedule, now)) continue
    const slotKey = scheduleSlotDedupeKey(rule.schedule, now)
    const fullKey = `${rule.id}:${slotKey}`
    if (hasPersistedDedupeKey(fullKey) || inFlightSlots.has(fullKey)) continue
    dueRules.push({ rule, slotKey, fullKey })
  }

  if (dueRules.length === 0) return []

  for (const item of dueRules) inFlightSlots.add(item.fullKey)
  try {
    const needsRevisionCards = dueRules.some(({ rule }) =>
      rule.conditions.some((c) => c.kind === 'due_revision_cards_gte'),
    )
    const needsPendingReviews = dueRules.some(({ rule }) =>
      rule.conditions.some((c) => c.kind === 'pending_count_gte'),
    )
    const needsFamilyEvents = dueRules.some(({ rule }) =>
      rule.conditions.some((c) => c.kind === 'upcoming_family_events_gte'),
    )

    const [revisionQuestions, instructorInbox, familyWeek] = await Promise.all([
      needsRevisionCards
        ? invoke<SavedRecallQuestion[]>('notebook_questions').catch(() => null)
        : Promise.resolve(null),
      needsPendingReviews
        ? invoke<InboxItem[]>('instructor_inbox').catch(() => null)
        : Promise.resolve(null),
      needsFamilyEvents
        ? invoke<PlannerWeek>('family_planner_week', { start: localWeekStartKey(now) }).catch(
            () => null,
          )
        : Promise.resolve(null),
    ])

    if (!isCurrent()) return []

    const dueRevisionCards = Array.isArray(revisionQuestions) ? revisionQuestions.length : undefined
    const pendingCount = Array.isArray(instructorInbox)
      ? instructorInbox.filter((i) => i.kind === 'irl_submission').length
      : undefined
    const upcomingFamilyEvents = countOpenFamilyActivities(familyWeek)

    const uniqueSlots = new Set(dueRules.map((d) => d.slotKey))
    const allResults: AutomationEvaluationResult[] = []
    for (const slotKey of uniqueSlots) {
      if (!isCurrent()) break
      const results = await executeAutomationTrigger(
        {
          trigger: 'scheduled_local_time',
          dueRevisionCards,
          pendingCount,
          upcomingFamilyEvents,
          dedupeKey: slotKey,
          occurredAt: now.toISOString(),
        },
        { now, refreshBeforeWrite: true },
      )
      allResults.push(...results)
    }
    return allResults
  } finally {
    for (const item of dueRules) inFlightSlots.delete(item.fullKey)
  }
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
      void runScheduledAutomationCheck()
    }, SCHEDULE_CHECK_INTERVAL_MS)

    if (typeof document !== 'undefined') {
      onVisibilityChange = () => {
        if (
          document.visibilityState === 'visible' &&
          gen === generation &&
          session === getProfileSessionToken()
        ) {
          void runScheduledAutomationCheck()
        }
      }
      document.addEventListener('visibilitychange', onVisibilityChange)
    }

    if (typeof window !== 'undefined') {
      onBeforeUnload = () => {
        releaseSchedulerLease(leasedSession)
      }
      window.addEventListener('beforeunload', onBeforeUnload)
    }

    void runScheduledAutomationCheck()
  } catch (error) {
    if (gen === generation) active.value = false
    throw error
  }
}

export function teardownAutomationEvents(): void {
  generation += 1
  active.value = false
  inFlightSlots.clear()
  releaseSchedulerLease(leasedSession)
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
  if (onBeforeUnload && typeof window !== 'undefined') {
    window.removeEventListener('beforeunload', onBeforeUnload)
    onBeforeUnload = null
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
