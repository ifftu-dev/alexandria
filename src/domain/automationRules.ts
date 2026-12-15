/**
 * Role-scoped When / If / Then automation domain, schedule matcher, quiet-hours
 * resolver, policy guard, and evaluator.
 *
 * Safety invariants enforced at parse, validation, and execution boundaries:
 *  - Safe mode blocks all automation execution (direct, event-driven, and
 *    scheduled — including already-enabled rules) with zero side effects.
 *  - Local private reminders (`local_private_reminder`) execute automatically
 *    for the active profile on this device only.
 *  - External messaging (`draft_external_message`) NEVER sends automatically;
 *    it always queues a draft requiring explicit human review.
 *  - Permission grants, grade publication / credential issuance, and child
 *    approvals are strictly prohibited and refused with zero side effects.
 *  - Quiet hours are resolved from actual notification settings; an absent or
 *    unknown `quietHoursActive` value is NEVER assumed to be `false`.
 */

import type { AccountRole } from '@/types'

export const PROHIBITED_AUTOMATION_ACTIONS = [
  'grant_plugin_permission',
  'publish_grade',
  'issue_credential',
  'approve_child_request',
] as const

export type ProhibitedAutomationActionKind = (typeof PROHIBITED_AUTOMATION_ACTIONS)[number]

export const AUTOMATION_WEEKDAYS = ['mon', 'tue', 'wed', 'thu', 'fri', 'sat', 'sun'] as const
export type AutomationWeekday = (typeof AUTOMATION_WEEKDAYS)[number]
export const WEEKDAY_SCHEDULE_PRESET: readonly AutomationWeekday[] = [
  'mon',
  'tue',
  'wed',
  'thu',
  'fri',
] as const

export interface AutomationSchedule {
  readonly days: readonly AutomationWeekday[]
  /** 24-hour local clock `HH:MM`, e.g. `"19:00"`. */
  readonly time: string
}

export type AutomationTriggerKind =
  | 'scheduled_local_time'
  | 'learning_goal_added'
  | 'review_feedback_received'
  | 'submission_waiting_review'
  | 'family_plan_activity_scheduled'
  | 'child_study_goal_summary'

export interface AutomationTriggerSpec {
  readonly kind: AutomationTriggerKind
  readonly roles: readonly AccountRole[]
  readonly labelKey: string
}

export const AUTOMATION_TRIGGERS: readonly AutomationTriggerSpec[] = [
  {
    kind: 'scheduled_local_time',
    roles: ['learner', 'instructor', 'parent'],
    labelKey: 'plugins.automation.triggers.scheduled_local_time',
  },
  {
    kind: 'learning_goal_added',
    roles: ['learner'],
    labelKey: 'plugins.automation.triggers.learning_goal_added',
  },
  {
    kind: 'review_feedback_received',
    roles: ['learner'],
    labelKey: 'plugins.automation.triggers.review_feedback_received',
  },
  {
    kind: 'submission_waiting_review',
    roles: ['instructor'],
    labelKey: 'plugins.automation.triggers.submission_waiting_review',
  },
  {
    kind: 'family_plan_activity_scheduled',
    roles: ['parent'],
    labelKey: 'plugins.automation.triggers.family_plan_activity_scheduled',
  },
  {
    kind: 'child_study_goal_summary',
    roles: ['parent'],
    labelKey: 'plugins.automation.triggers.child_study_goal_summary',
  },
] as const

export type AutomationCondition =
  | { readonly kind: 'due_revision_cards_gte'; readonly minCount: number }
  | { readonly kind: 'pending_count_gte'; readonly minCount: number }
  | { readonly kind: 'upcoming_family_events_gte'; readonly minCount: number }
  | { readonly kind: 'outside_quiet_hours'; readonly enabled: boolean }
  | { readonly kind: 'topic_contains'; readonly query: string }

export type AutomationConditionKind = AutomationCondition['kind']

export type ExternalRecipientGroup = 'instructor' | 'learner' | 'family_member'

export type AutomationAction =
  | {
      readonly kind: 'local_private_reminder'
      readonly title: string
      readonly note: string
    }
  | {
      readonly kind: 'draft_external_message'
      readonly recipientGroup: ExternalRecipientGroup
      readonly subject: string
      readonly body: string
    }

export type AutomationActionKind = AutomationAction['kind']

export type AutomationExecutionPolicy = 'auto_local_private' | 'explicit_review_required'

export interface AutomationRule {
  readonly id: string
  readonly name: string
  readonly role: AccountRole
  readonly enabled: boolean
  readonly trigger: AutomationTriggerKind
  readonly schedule?: AutomationSchedule
  readonly conditions: readonly AutomationCondition[]
  readonly action: AutomationAction
  readonly updatedAt: string
}

export interface AutomationEvent {
  readonly trigger: AutomationTriggerKind
  readonly dueRevisionCards?: number
  readonly pendingCount?: number
  readonly upcomingFamilyEvents?: number
  /**
   * Resolved from `notifications.quiet_hours_*`. When `outside_quiet_hours` is
   * enabled on a rule, `undefined` is treated conservatively (condition fails).
   */
  readonly quietHoursActive?: boolean
  readonly topic?: string
  readonly dedupeKey?: string
  readonly occurredAt: string
}

export interface LocalPrivateReminder {
  readonly id: string
  readonly ruleId: string
  readonly ruleName: string
  readonly role: AccountRole
  readonly title: string
  readonly note: string
  readonly createdAt: string
  readonly completed: boolean
  readonly dedupeKey?: string
}

export interface ExternalMessageReviewItem {
  readonly id: string
  readonly ruleId: string
  readonly ruleName: string
  readonly role: AccountRole
  readonly recipientGroup: ExternalRecipientGroup
  readonly subject: string
  readonly body: string
  readonly createdAt: string
  readonly status: 'pending_review' | 'approved_manual'
  readonly dedupeKey?: string
}

/**
 * Minimal, bounded consumption record persisted on this device so dismissed
 * reminders and discarded review drafts do not reappear on subsequent ticks,
 * inbox refreshes, or relaunches. Never stores reminder text, subject, or body.
 */
export interface ConsumedAutomationKey {
  readonly key: string
  readonly consumedAt: string
}

export const MAX_CONSUMED_AUTOMATION_KEYS = 200

export type AutomationValidationError =
  | { readonly code: 'name_required' }
  | { readonly code: 'role_not_held'; readonly role: AccountRole }
  | { readonly code: 'trigger_role_mismatch'; readonly trigger: AutomationTriggerKind; readonly role: AccountRole }
  | { readonly code: 'schedule_days_required' }
  | { readonly code: 'schedule_time_invalid' }
  | { readonly code: 'reminder_title_required' }
  | { readonly code: 'message_subject_required' }
  | { readonly code: 'message_body_required' }
  | { readonly code: 'prohibited_action'; readonly action: string }

export type AutomationEvaluationResult =
  | { readonly outcome: 'blocked_prohibited_action'; readonly action: string }
  | { readonly outcome: 'blocked_safe_mode' }
  | { readonly outcome: 'blocked_role_mismatch'; readonly role: AccountRole }
  | { readonly outcome: 'skipped_disabled' }
  | { readonly outcome: 'skipped_trigger_mismatch' }
  | { readonly outcome: 'skipped_schedule_not_due' }
  | { readonly outcome: 'skipped_duplicate'; readonly dedupeKey: string }
  | { readonly outcome: 'conditions_not_met'; readonly failedConditions: readonly AutomationConditionKind[] }
  | { readonly outcome: 'executed_local_reminder'; readonly reminder: LocalPrivateReminder }
  | { readonly outcome: 'queued_external_review'; readonly reviewItem: ExternalMessageReviewItem }

export interface QuietHoursSettingsSnapshot {
  readonly enabled: boolean | null
  readonly start: string | null
  readonly end: string | null
}

const CLOCK_RE = /^([01]\d|2[0-3]):([0-5]\d)$/

export function parseClockMinutes(hhmm: string): number | null {
  const match = CLOCK_RE.exec(hhmm.trim())
  if (!match) return null
  const hours = Number.parseInt(match[1]!, 10)
  const minutes = Number.parseInt(match[2]!, 10)
  return hours * 60 + minutes
}

/**
 * Matches `src-tauri/src/notifications/preferences.rs::is_within_quiet_hours`:
 *  - `start === end`: empty window (`false`)
 *  - `start < end`: same-day `[start, end)`
 *  - `start > end`: overnight `now >= start || now < end`
 */
export function isWithinQuietHours(
  nowMinutes: number,
  startMinutes: number,
  endMinutes: number,
): boolean {
  if (startMinutes === endMinutes) return false
  if (startMinutes < endMinutes) {
    return nowMinutes >= startMinutes && nowMinutes < endMinutes
  }
  return nowMinutes >= startMinutes || nowMinutes < endMinutes
}

/**
 * Resolve actual quiet-hours state from the notification domain settings
 * (`notifications.quiet_hours_enabled`, `notifications.quiet_hours_start`,
 * `notifications.quiet_hours_end`). Returns `undefined` if quiet-hours
 * settings are unavailable or malformed so callers never assume `false`.
 */
export function resolveQuietHoursActive(
  snapshot: QuietHoursSettingsSnapshot,
  now: Date,
): boolean | undefined {
  if (snapshot.enabled === null) return undefined
  if (snapshot.enabled === false) return false
  const start = parseClockMinutes(snapshot.start ?? '22:00')
  const end = parseClockMinutes(snapshot.end ?? '07:00')
  if (start === null || end === null) return undefined
  const nowMinutes = now.getHours() * 60 + now.getMinutes()
  return isWithinQuietHours(nowMinutes, start, end)
}

const JS_DAY_TO_WEEKDAY: readonly AutomationWeekday[] = [
  'sun',
  'mon',
  'tue',
  'wed',
  'thu',
  'fri',
  'sat',
] as const

export function localWeekdayForDate(now: Date): AutomationWeekday {
  return JS_DAY_TO_WEEKDAY[now.getDay()] ?? 'mon'
}

export function localDateKeyForDate(now: Date): string {
  const y = now.getFullYear()
  const m = String(now.getMonth() + 1).padStart(2, '0')
  const d = String(now.getDate()).padStart(2, '0')
  return `${y}-${m}-${d}`
}

/**
 * Format a `Date` as an RFC 3339 timestamp preserving the local wall-clock
 * timezone offset (e.g. `2026-12-15T19:00:00+05:30`) so backend schedule and
 * quiet-hours evaluation use the caller's exact local clock.
 */
export function formatLocalRfc3339(now: Date): string {
  const y = now.getFullYear()
  const mo = String(now.getMonth() + 1).padStart(2, '0')
  const d = String(now.getDate()).padStart(2, '0')
  const h = String(now.getHours()).padStart(2, '0')
  const mi = String(now.getMinutes()).padStart(2, '0')
  const s = String(now.getSeconds()).padStart(2, '0')
  const offsetMinutes = -now.getTimezoneOffset()
  const sign = offsetMinutes >= 0 ? '+' : '-'
  const absOffset = Math.abs(offsetMinutes)
  const oh = String(Math.floor(absOffset / 60)).padStart(2, '0')
  const om = String(absOffset % 60).padStart(2, '0')
  return `${y}-${mo}-${d}T${h}:${mi}:${s}${sign}${oh}:${om}`
}

/** Monday YYYY-MM-DD of the local week containing `now` (matches `family_planner_week`). */
export function localWeekStartKey(now: Date): string {
  const copy = new Date(now.getFullYear(), now.getMonth(), now.getDate())
  const offsetFromMonday = (copy.getDay() + 6) % 7
  copy.setDate(copy.getDate() - offsetFromMonday)
  return localDateKeyForDate(copy)
}

export function isScheduleDue(schedule: AutomationSchedule, now: Date): boolean {
  const scheduledMinutes = parseClockMinutes(schedule.time)
  if (scheduledMinutes === null || schedule.days.length === 0) return false
  if (!schedule.days.includes(localWeekdayForDate(now))) return false
  const nowMinutes = now.getHours() * 60 + now.getMinutes()
  return nowMinutes >= scheduledMinutes
}

export function scheduleSlotDedupeKey(schedule: AutomationSchedule, now: Date): string {
  return `sched:${localDateKeyForDate(now)}:${schedule.time}`
}

export function isProhibitedActionKind(kind: string): kind is ProhibitedAutomationActionKind {
  return (PROHIBITED_AUTOMATION_ACTIONS as readonly string[]).includes(kind)
}

export function executionPolicyForAction(action: AutomationAction): AutomationExecutionPolicy {
  switch (action.kind) {
    case 'local_private_reminder':
      return 'auto_local_private'
    case 'draft_external_message':
      return 'explicit_review_required'
    default: {
      const _exhaustive: never = action
      return _exhaustive
    }
  }
}

export function triggersForRole(role: AccountRole): AutomationTriggerSpec[] {
  return AUTOMATION_TRIGGERS.filter((t) => t.roles.includes(role))
}

export function isTriggerAllowedForRole(trigger: AutomationTriggerKind, role: AccountRole): boolean {
  return AUTOMATION_TRIGGERS.some((t) => t.kind === trigger && t.roles.includes(role))
}

export function dedupeKeyForRuleEvent(ruleId: string, event: AutomationEvent): string | undefined {
  const raw = event.dedupeKey?.trim()
  if (!raw) return undefined
  return `${ruleId}:${raw}`
}

export function createDraftRule(role: AccountRole): AutomationRule {
  const defaultCondition: AutomationCondition =
    role === 'learner'
      ? { kind: 'due_revision_cards_gte', minCount: 1 }
      : role === 'instructor'
        ? { kind: 'pending_count_gte', minCount: 1 }
        : { kind: 'upcoming_family_events_gte', minCount: 1 }

  return {
    id: `rule-${Date.now()}-${Math.random().toString(36).slice(2, 8)}`,
    name: '',
    role,
    enabled: true,
    trigger: 'scheduled_local_time',
    schedule: {
      days: [...WEEKDAY_SCHEDULE_PRESET],
      time: '19:00',
    },
    conditions: [defaultCondition, { kind: 'outside_quiet_hours', enabled: true }],
    action: {
      kind: 'local_private_reminder',
      title: '',
      note: '',
    },
    updatedAt: new Date().toISOString(),
  }
}

export function validateAutomationRule(
  rule: Pick<AutomationRule, 'name' | 'role' | 'trigger' | 'schedule' | 'action'>,
  activeRoles: readonly AccountRole[],
):
  | { readonly valid: true; readonly errors: readonly [] }
  | { readonly valid: false; readonly errors: readonly AutomationValidationError[] } {
  const errors: AutomationValidationError[] = []

  const rawActionKind = (rule.action as { kind?: unknown } | null)?.kind
  if (typeof rawActionKind !== 'string' || isProhibitedActionKind(rawActionKind)) {
    errors.push({ code: 'prohibited_action', action: String(rawActionKind ?? 'unknown') })
  }

  if (!rule.name.trim()) {
    errors.push({ code: 'name_required' })
  }

  if (!activeRoles.includes(rule.role)) {
    errors.push({ code: 'role_not_held', role: rule.role })
  }

  if (!isTriggerAllowedForRole(rule.trigger, rule.role)) {
    errors.push({ code: 'trigger_role_mismatch', trigger: rule.trigger, role: rule.role })
  }

  if (rule.trigger === 'scheduled_local_time') {
    if (!rule.schedule || rule.schedule.days.length === 0) {
      errors.push({ code: 'schedule_days_required' })
    }
    if (!rule.schedule || parseClockMinutes(rule.schedule.time) === null) {
      errors.push({ code: 'schedule_time_invalid' })
    }
  }

  if (rawActionKind === 'local_private_reminder') {
    const action = rule.action as Extract<AutomationAction, { kind: 'local_private_reminder' }>
    if (!action.title.trim()) {
      errors.push({ code: 'reminder_title_required' })
    }
  } else if (rawActionKind === 'draft_external_message') {
    const action = rule.action as Extract<AutomationAction, { kind: 'draft_external_message' }>
    if (!action.subject.trim()) {
      errors.push({ code: 'message_subject_required' })
    }
    if (!action.body.trim()) {
      errors.push({ code: 'message_body_required' })
    }
  } else if (typeof rawActionKind === 'string' && !isProhibitedActionKind(rawActionKind)) {
    errors.push({ code: 'prohibited_action', action: rawActionKind })
  }

  if (errors.length === 0) return { valid: true, errors: [] }
  return { valid: false, errors }
}

function evaluateCondition(condition: AutomationCondition, event: AutomationEvent): boolean {
  switch (condition.kind) {
    case 'due_revision_cards_gte':
      return (
        typeof event.dueRevisionCards === 'number' &&
        event.dueRevisionCards >= condition.minCount
      )
    case 'pending_count_gte':
      return typeof event.pendingCount === 'number' && event.pendingCount >= condition.minCount
    case 'upcoming_family_events_gte':
      return (
        typeof event.upcomingFamilyEvents === 'number' &&
        event.upcomingFamilyEvents >= condition.minCount
      )
    case 'outside_quiet_hours':
      // Never assume absent quietHoursActive === false; require explicit false.
      return !condition.enabled || event.quietHoursActive === false
    case 'topic_contains': {
      const q = condition.query.trim().toLowerCase()
      if (!q) return true
      return (event.topic ?? '').toLowerCase().includes(q)
    }
    default: {
      const _exhaustive: never = condition
      return _exhaustive
    }
  }
}

/**
 * Evaluate a single automation rule against an event.
 * Pure function: produces the resulting reminder or review queue item without
 * mutating external state, so both live execution and editor preview share one
 * exact implementation.
 */
export function evaluateAutomationRule(
  rule: AutomationRule,
  event: AutomationEvent,
  activeRoles: readonly AccountRole[],
  options?: {
    readonly safeMode?: boolean
    readonly ignoreDisabled?: boolean
    readonly now?: Date
    readonly idFactory?: () => string
  },
): AutomationEvaluationResult {
  const rawActionKind = (rule.action as { kind?: unknown } | null)?.kind
  if (
    typeof rawActionKind !== 'string' ||
    isProhibitedActionKind(rawActionKind) ||
    (rawActionKind !== 'local_private_reminder' && rawActionKind !== 'draft_external_message')
  ) {
    return { outcome: 'blocked_prohibited_action', action: String(rawActionKind ?? 'unknown') }
  }

  if (options?.safeMode) {
    return { outcome: 'blocked_safe_mode' }
  }

  if (!activeRoles.includes(rule.role) || !isTriggerAllowedForRole(rule.trigger, rule.role)) {
    return { outcome: 'blocked_role_mismatch', role: rule.role }
  }

  if (!options?.ignoreDisabled && !rule.enabled) {
    return { outcome: 'skipped_disabled' }
  }

  if (rule.trigger !== event.trigger) {
    return { outcome: 'skipped_trigger_mismatch' }
  }

  if (rule.trigger === 'scheduled_local_time') {
    const evalNow = options?.now ?? new Date(event.occurredAt)
    if (!rule.schedule || !isScheduleDue(rule.schedule, evalNow)) {
      return { outcome: 'skipped_schedule_not_due' }
    }
  }

  const failedConditions: AutomationConditionKind[] = []
  for (const cond of rule.conditions) {
    if (!evaluateCondition(cond, event)) {
      failedConditions.push(cond.kind)
    }
  }
  if (failedConditions.length > 0) {
    return { outcome: 'conditions_not_met', failedConditions }
  }

  const nextId =
    options?.idFactory ??
    (() => `auto-${Date.now()}-${Math.random().toString(36).slice(2, 8)}`)
  const dedupeKey = dedupeKeyForRuleEvent(rule.id, event)

  switch (rule.action.kind) {
    case 'local_private_reminder':
      return {
        outcome: 'executed_local_reminder',
        reminder: {
          id: nextId(),
          ruleId: rule.id,
          ruleName: rule.name,
          role: rule.role,
          title: rule.action.title.trim(),
          note: rule.action.note.trim(),
          createdAt: event.occurredAt,
          completed: false,
          ...(dedupeKey ? { dedupeKey } : {}),
        },
      }
    case 'draft_external_message':
      return {
        outcome: 'queued_external_review',
        reviewItem: {
          id: nextId(),
          ruleId: rule.id,
          ruleName: rule.name,
          role: rule.role,
          recipientGroup: rule.action.recipientGroup,
          subject: rule.action.subject.trim(),
          body: rule.action.body.trim(),
          createdAt: event.occurredAt,
          status: 'pending_review',
          ...(dedupeKey ? { dedupeKey } : {}),
        },
      }
    default: {
      const _exhaustive: never = rule.action
      return _exhaustive
    }
  }
}

export function previewAutomationRule(
  draftRule: AutomationRule,
  sampleEvent: AutomationEvent,
  activeRoles: readonly AccountRole[],
  options?: { readonly safeMode?: boolean; readonly now?: Date },
): AutomationEvaluationResult {
  return evaluateAutomationRule(draftRule, sampleEvent, activeRoles, {
    safeMode: options?.safeMode,
    now: options?.now,
    ignoreDisabled: true,
    idFactory: () => 'preview',
  })
}

function isRecord(v: unknown): v is Record<string, unknown> {
  return typeof v === 'object' && v !== null && !Array.isArray(v)
}

function isAccountRole(v: unknown): v is AccountRole {
  return v === 'learner' || v === 'instructor' || v === 'parent'
}

function isWeekday(v: unknown): v is AutomationWeekday {
  return typeof v === 'string' && (AUTOMATION_WEEKDAYS as readonly string[]).includes(v)
}

function parseSchedule(raw: unknown): AutomationSchedule | null {
  if (!isRecord(raw)) return null
  if (!Array.isArray(raw.days) || typeof raw.time !== 'string') return null
  if (parseClockMinutes(raw.time) === null) return null
  const seen = new Set<AutomationWeekday>()
  const days: AutomationWeekday[] = []
  for (const d of raw.days) {
    if (isWeekday(d) && !seen.has(d)) {
      seen.add(d)
      days.push(d)
    }
  }
  if (days.length === 0) return null
  return { days, time: raw.time.trim() }
}

function parseCondition(raw: unknown): AutomationCondition | null {
  if (!isRecord(raw) || typeof raw.kind !== 'string') return null
  switch (raw.kind) {
    case 'due_revision_cards_gte':
      return typeof raw.minCount === 'number' && Number.isFinite(raw.minCount)
        ? { kind: 'due_revision_cards_gte', minCount: Math.max(1, Math.min(500, Math.round(raw.minCount))) }
        : null
    case 'pending_count_gte':
      return typeof raw.minCount === 'number' && Number.isFinite(raw.minCount)
        ? { kind: 'pending_count_gte', minCount: Math.max(1, Math.min(500, Math.round(raw.minCount))) }
        : null
    case 'upcoming_family_events_gte':
      return typeof raw.minCount === 'number' && Number.isFinite(raw.minCount)
        ? {
            kind: 'upcoming_family_events_gte',
            minCount: Math.max(1, Math.min(500, Math.round(raw.minCount))),
          }
        : null
    case 'outside_quiet_hours':
      return { kind: 'outside_quiet_hours', enabled: Boolean(raw.enabled) }
    case 'topic_contains':
      return typeof raw.query === 'string'
        ? { kind: 'topic_contains', query: raw.query.slice(0, 120) }
        : null
    default:
      return null
  }
}

function parseAction(raw: unknown): AutomationAction | null {
  if (!isRecord(raw) || typeof raw.kind !== 'string') return null
  if (isProhibitedActionKind(raw.kind)) return null
  if (raw.kind === 'local_private_reminder') {
    if (typeof raw.title !== 'string') return null
    return {
      kind: 'local_private_reminder',
      title: raw.title,
      note: typeof raw.note === 'string' ? raw.note : '',
    }
  }
  if (raw.kind === 'draft_external_message') {
    const recipient = raw.recipientGroup
    if (recipient !== 'instructor' && recipient !== 'learner' && recipient !== 'family_member') {
      return null
    }
    if (typeof raw.subject !== 'string' || typeof raw.body !== 'string') return null
    return {
      kind: 'draft_external_message',
      recipientGroup: recipient,
      subject: raw.subject,
      body: raw.body,
    }
  }
  return null
}

/**
 * Boundary parser for persisted/synced automation rules. Drops malformed rules,
 * unsupported triggers, and any rule attempting a prohibited action.
 */
export function parseAutomationRules(raw: unknown): AutomationRule[] {
  if (!Array.isArray(raw)) return []
  const out: AutomationRule[] = []
  for (const item of raw) {
    if (!isRecord(item)) continue
    if (typeof item.id !== 'string' || typeof item.name !== 'string') continue
    if (!isAccountRole(item.role)) continue
    if (typeof item.trigger !== 'string') continue
    const triggerSpec = AUTOMATION_TRIGGERS.find((t) => t.kind === item.trigger)
    if (!triggerSpec || !triggerSpec.roles.includes(item.role)) continue
    const schedule =
      triggerSpec.kind === 'scheduled_local_time' ? parseSchedule(item.schedule) : undefined
    if (triggerSpec.kind === 'scheduled_local_time' && !schedule) continue
    const action = parseAction(item.action)
    if (!action) continue
    const conditions = Array.isArray(item.conditions)
      ? item.conditions.map(parseCondition).filter((c): c is AutomationCondition => c !== null)
      : []
    out.push({
      id: item.id,
      name: item.name,
      role: item.role,
      enabled: typeof item.enabled === 'boolean' ? item.enabled : true,
      trigger: triggerSpec.kind,
      ...(schedule ? { schedule } : {}),
      conditions,
      action,
      updatedAt: typeof item.updatedAt === 'string' ? item.updatedAt : new Date().toISOString(),
    })
  }
  return out
}

export function parseLocalReminders(raw: unknown): LocalPrivateReminder[] {
  if (!Array.isArray(raw)) return []
  const out: LocalPrivateReminder[] = []
  for (const item of raw) {
    if (!isRecord(item)) continue
    if (
      typeof item.id !== 'string' ||
      typeof item.ruleId !== 'string' ||
      typeof item.ruleName !== 'string' ||
      !isAccountRole(item.role) ||
      typeof item.title !== 'string'
    ) {
      continue
    }
    out.push({
      id: item.id,
      ruleId: item.ruleId,
      ruleName: item.ruleName,
      role: item.role,
      title: item.title,
      note: typeof item.note === 'string' ? item.note : '',
      createdAt: typeof item.createdAt === 'string' ? item.createdAt : new Date().toISOString(),
      completed: Boolean(item.completed),
      ...(typeof item.dedupeKey === 'string' ? { dedupeKey: item.dedupeKey } : {}),
    })
  }
  return out
}

export function parseConsumedAutomationKeys(raw: unknown): ConsumedAutomationKey[] {
  if (!Array.isArray(raw)) return []
  const seen = new Set<string>()
  const out: ConsumedAutomationKey[] = []
  for (const item of raw) {
    if (!isRecord(item) || typeof item.key !== 'string') continue
    const key = item.key.trim()
    if (!key || seen.has(key)) continue
    seen.add(key)
    out.push({
      key: key.slice(0, 240),
      consumedAt:
        typeof item.consumedAt === 'string' ? item.consumedAt : new Date().toISOString(),
    })
    if (out.length >= MAX_CONSUMED_AUTOMATION_KEYS) break
  }
  return out
}

export function recordConsumedAutomationKeys(
  existing: readonly ConsumedAutomationKey[],
  keysToAdd: readonly string[],
  consumedAt: string,
): ConsumedAutomationKey[] {
  const next: ConsumedAutomationKey[] = []
  const seen = new Set<string>()
  for (const rawKey of keysToAdd) {
    const key = rawKey.trim().slice(0, 240)
    if (!key || seen.has(key)) continue
    seen.add(key)
    next.push({ key, consumedAt })
  }
  for (const entry of existing) {
    if (seen.has(entry.key)) continue
    seen.add(entry.key)
    next.push(entry)
    if (next.length >= MAX_CONSUMED_AUTOMATION_KEYS) break
  }
  return next.slice(0, MAX_CONSUMED_AUTOMATION_KEYS)
}

export function parseExternalReviewQueue(raw: unknown): ExternalMessageReviewItem[] {
  if (!Array.isArray(raw)) return []
  const out: ExternalMessageReviewItem[] = []
  for (const item of raw) {
    if (!isRecord(item)) continue
    if (
      typeof item.id !== 'string' ||
      typeof item.ruleId !== 'string' ||
      typeof item.ruleName !== 'string' ||
      !isAccountRole(item.role) ||
      typeof item.subject !== 'string' ||
      typeof item.body !== 'string'
    ) {
      continue
    }
    const recipient = item.recipientGroup
    if (recipient !== 'instructor' && recipient !== 'learner' && recipient !== 'family_member') {
      continue
    }
    const status = item.status === 'approved_manual' ? 'approved_manual' : 'pending_review'
    out.push({
      id: item.id,
      ruleId: item.ruleId,
      ruleName: item.ruleName,
      role: item.role,
      recipientGroup: recipient,
      subject: item.subject,
      body: item.body,
      createdAt: typeof item.createdAt === 'string' ? item.createdAt : new Date().toISOString(),
      status,
      ...(typeof item.dedupeKey === 'string' ? { dedupeKey: item.dedupeKey } : {}),
    })
  }
  return out
}
