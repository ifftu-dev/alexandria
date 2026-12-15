/**
 * Role-scoped When / If / Then automation domain, policy guard, and evaluator.
 *
 * Safety invariants enforced at parse, validation, and execution boundaries:
 *  - Safe mode blocks all automation execution (direct and event-driven,
 *    including already-enabled rules) with zero side effects.
 *  - Local private reminders (`local_private_reminder`) execute automatically
 *    for the active profile on this device only.
 *  - External messaging (`draft_external_message`) NEVER sends automatically;
 *    it always queues a draft requiring explicit human review.
 *  - Permission grants, grade publication / credential issuance, and child
 *    approvals are strictly prohibited and refused with zero side effects.
 *  - Only triggers backed by real, wired domain event sources are offered.
 */

import type { AccountRole } from '@/types'

export const PROHIBITED_AUTOMATION_ACTIONS = [
  'grant_plugin_permission',
  'publish_grade',
  'issue_credential',
  'approve_child_request',
] as const

export type ProhibitedAutomationActionKind = (typeof PROHIBITED_AUTOMATION_ACTIONS)[number]

export type AutomationTriggerKind =
  | 'learning_goal_added'
  | 'review_feedback_received'
  | 'submission_waiting_review'
  | 'family_plan_activity_scheduled'
  | 'child_study_goal_summary'

export interface AutomationTriggerSpec {
  readonly kind: AutomationTriggerKind
  readonly role: AccountRole
  readonly labelKey: string
}

export const AUTOMATION_TRIGGERS: readonly AutomationTriggerSpec[] = [
  { kind: 'learning_goal_added', role: 'learner', labelKey: 'plugins.automation.triggers.learning_goal_added' },
  { kind: 'review_feedback_received', role: 'learner', labelKey: 'plugins.automation.triggers.review_feedback_received' },
  { kind: 'submission_waiting_review', role: 'instructor', labelKey: 'plugins.automation.triggers.submission_waiting_review' },
  { kind: 'family_plan_activity_scheduled', role: 'parent', labelKey: 'plugins.automation.triggers.family_plan_activity_scheduled' },
  { kind: 'child_study_goal_summary', role: 'parent', labelKey: 'plugins.automation.triggers.child_study_goal_summary' },
] as const

export type AutomationCondition =
  | { readonly kind: 'pending_count_gte'; readonly minCount: number }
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
  readonly conditions: readonly AutomationCondition[]
  readonly action: AutomationAction
  readonly updatedAt: string
}

export interface AutomationEvent {
  readonly trigger: AutomationTriggerKind
  readonly pendingCount?: number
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

export type AutomationValidationError =
  | { readonly code: 'name_required' }
  | { readonly code: 'role_not_held'; readonly role: AccountRole }
  | { readonly code: 'trigger_role_mismatch'; readonly trigger: AutomationTriggerKind; readonly role: AccountRole }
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
  | { readonly outcome: 'skipped_duplicate'; readonly dedupeKey: string }
  | { readonly outcome: 'conditions_not_met'; readonly failedConditions: readonly AutomationConditionKind[] }
  | { readonly outcome: 'executed_local_reminder'; readonly reminder: LocalPrivateReminder }
  | { readonly outcome: 'queued_external_review'; readonly reviewItem: ExternalMessageReviewItem }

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
  return AUTOMATION_TRIGGERS.filter((t) => t.role === role)
}

export function isTriggerAllowedForRole(trigger: AutomationTriggerKind, role: AccountRole): boolean {
  return AUTOMATION_TRIGGERS.some((t) => t.kind === trigger && t.role === role)
}

export function dedupeKeyForRuleEvent(ruleId: string, event: AutomationEvent): string | undefined {
  const raw = event.dedupeKey?.trim()
  if (!raw) return undefined
  return `${ruleId}:${raw}`
}

export function createDraftRule(role: AccountRole): AutomationRule {
  const defaultTrigger = triggersForRole(role)[0]?.kind ?? 'learning_goal_added'
  return {
    id: `rule-${Date.now()}-${Math.random().toString(36).slice(2, 8)}`,
    name: '',
    role,
    enabled: true,
    trigger: defaultTrigger,
    conditions: [{ kind: 'outside_quiet_hours', enabled: true }],
    action: {
      kind: 'local_private_reminder',
      title: '',
      note: '',
    },
    updatedAt: new Date().toISOString(),
  }
}

export function validateAutomationRule(
  rule: Pick<AutomationRule, 'name' | 'role' | 'trigger' | 'action'>,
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
    case 'pending_count_gte':
      return typeof event.pendingCount === 'number' && event.pendingCount >= condition.minCount
    case 'outside_quiet_hours':
      return !condition.enabled || !event.quietHoursActive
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
    readonly idFactory?: () => string
  },
): AutomationEvaluationResult {
  // Defense in depth: reject prohibited or unknown actions even if a rule
  // arrived from tampered storage or another device.
  const rawActionKind = (rule.action as { kind?: unknown } | null)?.kind
  if (
    typeof rawActionKind !== 'string' ||
    isProhibitedActionKind(rawActionKind) ||
    (rawActionKind !== 'local_private_reminder' && rawActionKind !== 'draft_external_message')
  ) {
    return { outcome: 'blocked_prohibited_action', action: String(rawActionKind ?? 'unknown') }
  }

  // Safe mode pauses all automation execution (direct and event-driven),
  // including already-enabled rules.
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
  options?: { readonly safeMode?: boolean },
): AutomationEvaluationResult {
  return evaluateAutomationRule(draftRule, sampleEvent, activeRoles, {
    safeMode: options?.safeMode,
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

function parseCondition(raw: unknown): AutomationCondition | null {
  if (!isRecord(raw) || typeof raw.kind !== 'string') return null
  switch (raw.kind) {
    case 'pending_count_gte':
      return typeof raw.minCount === 'number' && Number.isFinite(raw.minCount)
        ? { kind: 'pending_count_gte', minCount: Math.max(1, Math.min(500, Math.round(raw.minCount))) }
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
    if (!triggerSpec || triggerSpec.role !== item.role) continue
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
