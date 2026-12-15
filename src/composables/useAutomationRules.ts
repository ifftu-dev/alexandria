/**
 * Profile-isolated composable for role-scoped automation rules, automatic
 * local private reminders, and the explicit-review external message queue.
 *
 * Guarantees:
 *  - Persists strictly through `useSetting` (refuses silent fallback writes).
 *  - Enforces plugin safe mode on both direct (`executeRule`) and event-driven
 *    (`executeTrigger`) execution, including already-enabled rules.
 *  - Serializes concurrent event executions to prevent lost updates.
 *  - Guards queued async work with profile generation + session token checks
 *    so locking or switching profiles cancels stale writes.
 *  - Deduplicates reminders and review drafts by `dedupeKey`.
 */

import { computed } from 'vue'
import { getProfileSessionToken } from '@/composables/profileSession'
import { useAccountStatus } from '@/composables/useAccountStatus'
import { usePluginSafeMode } from '@/composables/usePluginSafeMode'
import { onProfileLocked } from '@/composables/useProfiles'
import { useSetting, useSettings } from '@/composables/useSettings'
import {
  evaluateAutomationRule,
  parseAutomationRules,
  parseExternalReviewQueue,
  parseLocalReminders,
  validateAutomationRule,
  type AutomationEvaluationResult,
  type AutomationEvent,
  type AutomationRule,
  type ExternalMessageReviewItem,
  type LocalPrivateReminder,
} from '@/domain/automationRules'
import {
  PLUGIN_AUTOMATION_SETTING_KEYS,
  SettingKeyUnregisteredError,
} from '@/domain/pluginAutomationSettingsKeys'

const { byKey } = useSettings()
const { safeMode } = usePluginSafeMode()
const { roles } = useAccountStatus()

const rulesSetting = useSetting<unknown>(PLUGIN_AUTOMATION_SETTING_KEYS.AUTOMATION_RULES)
const remindersSetting = useSetting<unknown>(PLUGIN_AUTOMATION_SETTING_KEYS.AUTOMATION_REMINDERS)
const reviewQueueSetting = useSetting<unknown>(
  PLUGIN_AUTOMATION_SETTING_KEYS.AUTOMATION_REVIEW_QUEUE,
)

let profileGeneration = 0
let executionChain: Promise<void> = Promise.resolve()

onProfileLocked(() => {
  profileGeneration += 1
  executionChain = Promise.resolve()
})

function captureScope(): () => boolean {
  const gen = profileGeneration
  const session = getProfileSessionToken()
  return () => gen === profileGeneration && session !== null && session === getProfileSessionToken()
}

function enqueueSerialized<T>(task: () => Promise<T>): Promise<T> {
  const run = executionChain.then(task, task)
  executionChain = run.then(
    () => undefined,
    () => undefined,
  )
  return run
}

const persistenceAvailable = computed(
  () =>
    byKey.value.has(PLUGIN_AUTOMATION_SETTING_KEYS.AUTOMATION_RULES) &&
    byKey.value.has(PLUGIN_AUTOMATION_SETTING_KEYS.AUTOMATION_REMINDERS) &&
    byKey.value.has(PLUGIN_AUTOMATION_SETTING_KEYS.AUTOMATION_REVIEW_QUEUE),
)

const allRules = computed<AutomationRule[]>(() => {
  if (rulesSetting.ref.value !== null) return parseAutomationRules(rulesSetting.ref.value)
  return []
})

/** Only rules whose role belongs to the active profile's role set. */
const rules = computed<AutomationRule[]>(() =>
  allRules.value.filter((rule) => roles.value.includes(rule.role)),
)

const reminders = computed<LocalPrivateReminder[]>(() => {
  if (remindersSetting.ref.value !== null) return parseLocalReminders(remindersSetting.ref.value)
  return []
})

const reviewQueue = computed<ExternalMessageReviewItem[]>(() => {
  if (reviewQueueSetting.ref.value !== null) {
    return parseExternalReviewQueue(reviewQueueSetting.ref.value)
  }
  return []
})

const pendingReviewCount = computed(
  () => reviewQueue.value.filter((item) => item.status === 'pending_review').length,
)

async function persistRules(next: AutomationRule[], isCurrent: () => boolean): Promise<void> {
  if (!isCurrent()) return
  if (!byKey.value.has(PLUGIN_AUTOMATION_SETTING_KEYS.AUTOMATION_RULES)) {
    throw new SettingKeyUnregisteredError(PLUGIN_AUTOMATION_SETTING_KEYS.AUTOMATION_RULES)
  }
  const sanitized = parseAutomationRules(next)
  await rulesSetting.set(sanitized)
}

async function persistReminders(
  next: LocalPrivateReminder[],
  isCurrent: () => boolean,
): Promise<void> {
  if (!isCurrent()) return
  if (!byKey.value.has(PLUGIN_AUTOMATION_SETTING_KEYS.AUTOMATION_REMINDERS)) {
    throw new SettingKeyUnregisteredError(PLUGIN_AUTOMATION_SETTING_KEYS.AUTOMATION_REMINDERS)
  }
  await remindersSetting.set(next.slice(0, 50))
}

async function persistReviewQueue(
  next: ExternalMessageReviewItem[],
  isCurrent: () => boolean,
): Promise<void> {
  if (!isCurrent()) return
  if (!byKey.value.has(PLUGIN_AUTOMATION_SETTING_KEYS.AUTOMATION_REVIEW_QUEUE)) {
    throw new SettingKeyUnregisteredError(PLUGIN_AUTOMATION_SETTING_KEYS.AUTOMATION_REVIEW_QUEUE)
  }
  await reviewQueueSetting.set(next.slice(0, 50))
}

function hasDuplicateReminder(
  existing: readonly LocalPrivateReminder[],
  candidate: LocalPrivateReminder,
): boolean {
  if (!candidate.dedupeKey) return false
  return existing.some((r) => r.dedupeKey === candidate.dedupeKey)
}

function hasDuplicateReviewItem(
  existing: readonly ExternalMessageReviewItem[],
  candidate: ExternalMessageReviewItem,
): boolean {
  if (!candidate.dedupeKey) return false
  return existing.some((item) => item.dedupeKey === candidate.dedupeKey)
}

async function saveRule(rule: AutomationRule): Promise<void> {
  const isCurrent = captureScope()
  const check = validateAutomationRule(rule, roles.value)
  if (!check.valid) {
    throw new Error(`Invalid automation rule: ${check.errors.map((e) => e.code).join(', ')}`)
  }
  return enqueueSerialized(async () => {
    if (!isCurrent()) return
    const updated: AutomationRule = { ...rule, updatedAt: new Date().toISOString() }
    const existing = allRules.value
    const idx = existing.findIndex((r) => r.id === updated.id)
    const next =
      idx >= 0 ? existing.map((r, i) => (i === idx ? updated : r)) : [updated, ...existing]
    await persistRules(next, isCurrent)
  })
}

async function setRuleEnabled(ruleId: string, enabled: boolean): Promise<void> {
  const isCurrent = captureScope()
  return enqueueSerialized(async () => {
    if (!isCurrent()) return
    const next = allRules.value.map((r) =>
      r.id === ruleId ? { ...r, enabled, updatedAt: new Date().toISOString() } : r,
    )
    await persistRules(next, isCurrent)
  })
}

async function deleteRule(ruleId: string): Promise<void> {
  const isCurrent = captureScope()
  return enqueueSerialized(async () => {
    if (!isCurrent()) return
    await persistRules(
      allRules.value.filter((r) => r.id !== ruleId),
      isCurrent,
    )
  })
}

async function executeRule(
  rule: AutomationRule,
  event: AutomationEvent,
): Promise<AutomationEvaluationResult> {
  const isCurrent = captureScope()
  return enqueueSerialized(async () => {
    if (!isCurrent()) return { outcome: 'skipped_disabled' }
    const result = evaluateAutomationRule(rule, event, roles.value, {
      safeMode: safeMode.value,
    })
    if (result.outcome === 'executed_local_reminder') {
      if (hasDuplicateReminder(reminders.value, result.reminder)) {
        return { outcome: 'skipped_duplicate', dedupeKey: result.reminder.dedupeKey ?? '' }
      }
      await persistReminders([result.reminder, ...reminders.value], isCurrent)
    } else if (result.outcome === 'queued_external_review') {
      if (hasDuplicateReviewItem(reviewQueue.value, result.reviewItem)) {
        return { outcome: 'skipped_duplicate', dedupeKey: result.reviewItem.dedupeKey ?? '' }
      }
      await persistReviewQueue([result.reviewItem, ...reviewQueue.value], isCurrent)
    }
    return result
  })
}

/**
 * Module-level serialized trigger execution (creates zero reactive watchers per call).
 */
export async function executeAutomationTrigger(
  event: AutomationEvent,
): Promise<AutomationEvaluationResult[]> {
  const isCurrent = captureScope()
  return enqueueSerialized(async () => {
    if (!isCurrent()) return []
    const results: AutomationEvaluationResult[] = []
    const nextReminders = [...reminders.value]
    const nextQueue = [...reviewQueue.value]
    let remindersChanged = false
    let queueChanged = false

    for (const rule of rules.value) {
      const result = evaluateAutomationRule(rule, event, roles.value, {
        safeMode: safeMode.value,
      })
      if (result.outcome === 'executed_local_reminder') {
        if (hasDuplicateReminder(nextReminders, result.reminder)) {
          results.push({ outcome: 'skipped_duplicate', dedupeKey: result.reminder.dedupeKey ?? '' })
          continue
        }
        nextReminders.unshift(result.reminder)
        remindersChanged = true
      } else if (result.outcome === 'queued_external_review') {
        if (hasDuplicateReviewItem(nextQueue, result.reviewItem)) {
          results.push({ outcome: 'skipped_duplicate', dedupeKey: result.reviewItem.dedupeKey ?? '' })
          continue
        }
        nextQueue.unshift(result.reviewItem)
        queueChanged = true
      }
      results.push(result)
    }

    if (remindersChanged) await persistReminders(nextReminders, isCurrent)
    if (queueChanged) await persistReviewQueue(nextQueue, isCurrent)
    return results
  })
}

export function isAutomationPersistenceAvailable(): boolean {
  return persistenceAvailable.value
}

async function completeReminder(reminderId: string): Promise<void> {
  const isCurrent = captureScope()
  return enqueueSerialized(async () => {
    if (!isCurrent()) return
    await persistReminders(
      reminders.value.map((r) => (r.id === reminderId ? { ...r, completed: true } : r)),
      isCurrent,
    )
  })
}

async function dismissReminder(reminderId: string): Promise<void> {
  const isCurrent = captureScope()
  return enqueueSerialized(async () => {
    if (!isCurrent()) return
    await persistReminders(
      reminders.value.filter((r) => r.id !== reminderId),
      isCurrent,
    )
  })
}

async function approveReviewItem(itemId: string): Promise<void> {
  const isCurrent = captureScope()
  return enqueueSerialized(async () => {
    if (!isCurrent()) return
    await persistReviewQueue(
      reviewQueue.value.map((item) =>
        item.id === itemId ? { ...item, status: 'approved_manual' } : item,
      ),
      isCurrent,
    )
  })
}

async function dismissReviewItem(itemId: string): Promise<void> {
  const isCurrent = captureScope()
  return enqueueSerialized(async () => {
    if (!isCurrent()) return
    await persistReviewQueue(
      reviewQueue.value.filter((item) => item.id !== itemId),
      isCurrent,
    )
  })
}

export function useAutomationRules() {
  return {
    rules,
    reminders,
    reviewQueue,
    pendingReviewCount,
    persistenceAvailable,
    safeMode,
    saveRule,
    setRuleEnabled,
    deleteRule,
    executeRule,
    executeTrigger: executeAutomationTrigger,
    completeReminder,
    dismissReminder,
    approveReviewItem,
    dismissReviewItem,
  }
}
