/**
 * Profile-isolated composable for role-scoped automation rules, automatic
 * local private reminders, and the explicit-review external message queue.
 *
 * Persists strictly through `useSetting` (`automation.rules`,
 * `automation.reminders`, `automation.review_queue`). Refuses writes with
 * `SettingKeyUnregisteredError` when the required backend key is not registered,
 * avoiding silent in-memory fallback writes.
 */

import { computed } from 'vue'
import { useAccountStatus } from '@/composables/useAccountStatus'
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

const rulesSetting = useSetting<unknown>(PLUGIN_AUTOMATION_SETTING_KEYS.AUTOMATION_RULES)
const remindersSetting = useSetting<unknown>(PLUGIN_AUTOMATION_SETTING_KEYS.AUTOMATION_REMINDERS)
const reviewQueueSetting = useSetting<unknown>(
  PLUGIN_AUTOMATION_SETTING_KEYS.AUTOMATION_REVIEW_QUEUE,
)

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

async function persistRules(next: AutomationRule[]): Promise<void> {
  if (!byKey.value.has(PLUGIN_AUTOMATION_SETTING_KEYS.AUTOMATION_RULES)) {
    throw new SettingKeyUnregisteredError(PLUGIN_AUTOMATION_SETTING_KEYS.AUTOMATION_RULES)
  }
  const sanitized = parseAutomationRules(next)
  await rulesSetting.set(sanitized)
}

async function persistReminders(next: LocalPrivateReminder[]): Promise<void> {
  if (!byKey.value.has(PLUGIN_AUTOMATION_SETTING_KEYS.AUTOMATION_REMINDERS)) {
    throw new SettingKeyUnregisteredError(PLUGIN_AUTOMATION_SETTING_KEYS.AUTOMATION_REMINDERS)
  }
  await remindersSetting.set(next.slice(0, 50))
}

async function persistReviewQueue(next: ExternalMessageReviewItem[]): Promise<void> {
  if (!byKey.value.has(PLUGIN_AUTOMATION_SETTING_KEYS.AUTOMATION_REVIEW_QUEUE)) {
    throw new SettingKeyUnregisteredError(PLUGIN_AUTOMATION_SETTING_KEYS.AUTOMATION_REVIEW_QUEUE)
  }
  await reviewQueueSetting.set(next.slice(0, 50))
}

export function useAutomationRules() {
  const { roles } = useAccountStatus()

  /** Only rules whose role belongs to the active profile's role set. */
  const rules = computed<AutomationRule[]>(() =>
    allRules.value.filter((rule) => roles.value.includes(rule.role)),
  )

  const pendingReviewCount = computed(
    () => reviewQueue.value.filter((item) => item.status === 'pending_review').length,
  )

  async function saveRule(rule: AutomationRule): Promise<void> {
    const check = validateAutomationRule(rule, roles.value)
    if (!check.valid) {
      throw new Error(`Invalid automation rule: ${check.errors.map((e) => e.code).join(', ')}`)
    }
    const updated: AutomationRule = { ...rule, updatedAt: new Date().toISOString() }
    const existing = allRules.value
    const idx = existing.findIndex((r) => r.id === updated.id)
    const next =
      idx >= 0 ? existing.map((r, i) => (i === idx ? updated : r)) : [updated, ...existing]
    await persistRules(next)
  }

  async function setRuleEnabled(ruleId: string, enabled: boolean): Promise<void> {
    const next = allRules.value.map((r) =>
      r.id === ruleId ? { ...r, enabled, updatedAt: new Date().toISOString() } : r,
    )
    await persistRules(next)
  }

  async function deleteRule(ruleId: string): Promise<void> {
    await persistRules(allRules.value.filter((r) => r.id !== ruleId))
  }

  async function executeRule(
    rule: AutomationRule,
    event: AutomationEvent,
  ): Promise<AutomationEvaluationResult> {
    const result = evaluateAutomationRule(rule, event, roles.value)
    if (result.outcome === 'executed_local_reminder') {
      await persistReminders([result.reminder, ...reminders.value])
    } else if (result.outcome === 'queued_external_review') {
      await persistReviewQueue([result.reviewItem, ...reviewQueue.value])
    }
    return result
  }

  async function executeTrigger(event: AutomationEvent): Promise<AutomationEvaluationResult[]> {
    const results: AutomationEvaluationResult[] = []
    const nextReminders = [...reminders.value]
    const nextQueue = [...reviewQueue.value]
    let remindersChanged = false
    let queueChanged = false

    for (const rule of rules.value) {
      const result = evaluateAutomationRule(rule, event, roles.value)
      results.push(result)
      if (result.outcome === 'executed_local_reminder') {
        nextReminders.unshift(result.reminder)
        remindersChanged = true
      } else if (result.outcome === 'queued_external_review') {
        nextQueue.unshift(result.reviewItem)
        queueChanged = true
      }
    }

    if (remindersChanged) await persistReminders(nextReminders)
    if (queueChanged) await persistReviewQueue(nextQueue)
    return results
  }

  async function completeReminder(reminderId: string): Promise<void> {
    await persistReminders(
      reminders.value.map((r) => (r.id === reminderId ? { ...r, completed: true } : r)),
    )
  }

  async function dismissReminder(reminderId: string): Promise<void> {
    await persistReminders(reminders.value.filter((r) => r.id !== reminderId))
  }

  async function approveReviewItem(itemId: string): Promise<void> {
    await persistReviewQueue(
      reviewQueue.value.map((item) =>
        item.id === itemId ? { ...item, status: 'approved_manual' } : item,
      ),
    )
  }

  async function dismissReviewItem(itemId: string): Promise<void> {
    await persistReviewQueue(reviewQueue.value.filter((item) => item.id !== itemId))
  }

  return {
    rules,
    reminders,
    reviewQueue,
    pendingReviewCount,
    persistenceAvailable,
    saveRule,
    setRuleEnabled,
    deleteRule,
    executeRule,
    executeTrigger,
    completeReminder,
    dismissReminder,
    approveReviewItem,
    dismissReviewItem,
  }
}
