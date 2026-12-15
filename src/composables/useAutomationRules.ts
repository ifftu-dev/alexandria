/**
 * Profile-isolated composable for role-scoped automation rules, automatic
 * local private reminders, explicit-review external message queue, and
 * bounded device-local consumption records.
 *
 * Guarantees:
 *  - Persists strictly through `useSetting` (refuses silent fallback writes).
 *  - Enforces plugin safe mode on direct (`executeRule`), event-driven
 *    (`executeAutomationTrigger`), and scheduled execution — including
 *    already-enabled rules.
 *  - Resolves actual notification quiet hours (`notifications.quiet_hours_*`)
 *    when not explicitly provided on an event; never assumes absent = false.
 *  - Persists bounded `{ key, consumedAt }` consumption records (zero message
 *    body, subject, or reminder text) so dismissed reminders and discarded
 *    review drafts never reappear on subsequent ticks, inbox refreshes, or
 *    relaunches while later scheduled days continue to run.
 *  - Serializes concurrent event executions and guards queued async work with
 *    profile generation + session token checks.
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
  parseConsumedAutomationKeys,
  parseExternalReviewQueue,
  parseLocalReminders,
  recordConsumedAutomationKeys,
  resolveQuietHoursActive,
  validateAutomationRule,
  type AutomationEvaluationResult,
  type AutomationEvent,
  type AutomationRule,
  type ConsumedAutomationKey,
  type ExternalMessageReviewItem,
  type LocalPrivateReminder,
} from '@/domain/automationRules'
import {
  PLUGIN_AUTOMATION_SETTING_KEYS,
  SettingKeyUnregisteredError,
} from '@/domain/pluginAutomationSettingsKeys'

const { byKey, refresh: refreshSettings } = useSettings()
const { safeMode } = usePluginSafeMode()
const { roles } = useAccountStatus()

const rulesSetting = useSetting<unknown>(PLUGIN_AUTOMATION_SETTING_KEYS.AUTOMATION_RULES)
const remindersSetting = useSetting<unknown>(PLUGIN_AUTOMATION_SETTING_KEYS.AUTOMATION_REMINDERS)
const reviewQueueSetting = useSetting<unknown>(
  PLUGIN_AUTOMATION_SETTING_KEYS.AUTOMATION_REVIEW_QUEUE,
)
const consumedKeysSetting = useSetting<unknown>(
  PLUGIN_AUTOMATION_SETTING_KEYS.AUTOMATION_CONSUMED_KEYS,
)

// Exact quiet-hours settings keys owned by the notifications/AI domain.
const quietHoursEnabledSetting = useSetting<boolean>('notifications.quiet_hours_enabled')
const quietHoursStartSetting = useSetting<string>('notifications.quiet_hours_start')
const quietHoursEndSetting = useSetting<string>('notifications.quiet_hours_end')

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
    byKey.value.has(PLUGIN_AUTOMATION_SETTING_KEYS.AUTOMATION_REVIEW_QUEUE) &&
    byKey.value.has(PLUGIN_AUTOMATION_SETTING_KEYS.AUTOMATION_CONSUMED_KEYS),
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

const consumedKeys = computed<ConsumedAutomationKey[]>(() => {
  if (consumedKeysSetting.ref.value !== null) {
    return parseConsumedAutomationKeys(consumedKeysSetting.ref.value)
  }
  return []
})

const pendingReviewCount = computed(
  () => reviewQueue.value.filter((item) => item.status === 'pending_review').length,
)

export function currentQuietHoursActive(now: Date = new Date()): boolean | undefined {
  return resolveQuietHoursActive(
    {
      enabled: quietHoursEnabledSetting.ref.value,
      start: quietHoursStartSetting.ref.value,
      end: quietHoursEndSetting.ref.value,
    },
    now,
  )
}

function withResolvedQuietHours(event: AutomationEvent, now: Date): AutomationEvent {
  if (event.quietHoursActive !== undefined) return event
  const resolved = currentQuietHoursActive(now)
  if (resolved === undefined) return event
  return { ...event, quietHoursActive: resolved }
}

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

async function persistConsumedKeys(
  keysToAdd: readonly string[],
  consumedAt: string,
  isCurrent: () => boolean,
): Promise<void> {
  if (keysToAdd.length === 0 || !isCurrent()) return
  if (!byKey.value.has(PLUGIN_AUTOMATION_SETTING_KEYS.AUTOMATION_CONSUMED_KEYS)) {
    throw new SettingKeyUnregisteredError(PLUGIN_AUTOMATION_SETTING_KEYS.AUTOMATION_CONSUMED_KEYS)
  }
  const next = recordConsumedAutomationKeys(consumedKeys.value, keysToAdd, consumedAt)
  await consumedKeysSetting.set(next)
}

function isKeyAlreadyConsumed(
  key: string | undefined,
  currentReminders: readonly LocalPrivateReminder[],
  currentQueue: readonly ExternalMessageReviewItem[],
  currentConsumed: readonly ConsumedAutomationKey[],
): boolean {
  if (!key) return false
  return (
    currentConsumed.some((entry) => entry.key === key) ||
    currentReminders.some((r) => r.dedupeKey === key) ||
    currentQueue.some((item) => item.dedupeKey === key)
  )
}

export function hasPersistedDedupeKey(fullDedupeKey: string): boolean {
  return isKeyAlreadyConsumed(
    fullDedupeKey,
    reminders.value,
    reviewQueue.value,
    consumedKeys.value,
  )
}

export function getActiveAutomationRules(): readonly AutomationRule[] {
  return rules.value
}

export function isAutomationSafeModeActive(): boolean {
  return safeMode.value
}

export function isAutomationPersistenceAvailable(): boolean {
  return persistenceAvailable.value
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
  options?: { readonly now?: Date; readonly refreshBeforeWrite?: boolean },
): Promise<AutomationEvaluationResult> {
  const isCurrent = captureScope()
  const evalNow = options?.now ?? new Date(event.occurredAt)
  return enqueueSerialized(async () => {
    if (!isCurrent()) return { outcome: 'skipped_disabled' }
    if (options?.refreshBeforeWrite && typeof refreshSettings === 'function') {
      await refreshSettings().catch(() => {})
      if (!isCurrent()) return { outcome: 'skipped_disabled' }
    }
    const resolvedEvent = withResolvedQuietHours(event, evalNow)
    const result = evaluateAutomationRule(rule, resolvedEvent, roles.value, {
      safeMode: safeMode.value,
      now: evalNow,
    })
    if (result.outcome === 'executed_local_reminder') {
      if (
        isKeyAlreadyConsumed(
          result.reminder.dedupeKey,
          reminders.value,
          reviewQueue.value,
          consumedKeys.value,
        )
      ) {
        return { outcome: 'skipped_duplicate', dedupeKey: result.reminder.dedupeKey ?? '' }
      }
      // Persist the output first so a write failure never silently consumes the slot.
      await persistReminders([result.reminder, ...reminders.value], isCurrent)
      if (result.reminder.dedupeKey) {
        await persistConsumedKeys([result.reminder.dedupeKey], event.occurredAt, isCurrent)
      }
    } else if (result.outcome === 'queued_external_review') {
      if (
        isKeyAlreadyConsumed(
          result.reviewItem.dedupeKey,
          reminders.value,
          reviewQueue.value,
          consumedKeys.value,
        )
      ) {
        return { outcome: 'skipped_duplicate', dedupeKey: result.reviewItem.dedupeKey ?? '' }
      }
      await persistReviewQueue([result.reviewItem, ...reviewQueue.value], isCurrent)
      if (result.reviewItem.dedupeKey) {
        await persistConsumedKeys([result.reviewItem.dedupeKey], event.occurredAt, isCurrent)
      }
    }
    return result
  })
}

/**
 * Module-level serialized trigger execution (creates zero reactive watchers per call).
 */
export async function executeAutomationTrigger(
  event: AutomationEvent,
  options?: { readonly now?: Date; readonly refreshBeforeWrite?: boolean },
): Promise<AutomationEvaluationResult[]> {
  const isCurrent = captureScope()
  const evalNow = options?.now ?? new Date(event.occurredAt)
  return enqueueSerialized(async () => {
    if (!isCurrent()) return []
    if (options?.refreshBeforeWrite && typeof refreshSettings === 'function') {
      await refreshSettings().catch(() => {})
      if (!isCurrent()) return []
    }
    const resolvedEvent = withResolvedQuietHours(event, evalNow)
    const results: AutomationEvaluationResult[] = []
    const nextReminders = [...reminders.value]
    const nextQueue = [...reviewQueue.value]
    const currentConsumed = consumedKeys.value
    const reminderConsumedKeys: string[] = []
    const queueConsumedKeys: string[] = []
    let remindersChanged = false
    let queueChanged = false

    for (const rule of rules.value) {
      const result = evaluateAutomationRule(rule, resolvedEvent, roles.value, {
        safeMode: safeMode.value,
        now: evalNow,
      })
      if (result.outcome === 'executed_local_reminder') {
        const key = result.reminder.dedupeKey
        if (
          isKeyAlreadyConsumed(key, nextReminders, nextQueue, currentConsumed) ||
          (key !== undefined &&
            (reminderConsumedKeys.includes(key) || queueConsumedKeys.includes(key)))
        ) {
          results.push({ outcome: 'skipped_duplicate', dedupeKey: key ?? '' })
          continue
        }
        nextReminders.unshift(result.reminder)
        remindersChanged = true
        if (key) reminderConsumedKeys.push(key)
      } else if (result.outcome === 'queued_external_review') {
        const key = result.reviewItem.dedupeKey
        if (
          isKeyAlreadyConsumed(key, nextReminders, nextQueue, currentConsumed) ||
          (key !== undefined &&
            (reminderConsumedKeys.includes(key) || queueConsumedKeys.includes(key)))
        ) {
          results.push({ outcome: 'skipped_duplicate', dedupeKey: key ?? '' })
          continue
        }
        nextQueue.unshift(result.reviewItem)
        queueChanged = true
        if (key) queueConsumedKeys.push(key)
      }
      results.push(result)
    }

    // Persist outputs first, then record consumed keys only for outputs that succeeded
    // so partial or full write failures can be retried idempotently without losing work.
    const persistedKeys: string[] = []
    let writeError: unknown = null
    if (remindersChanged) {
      try {
        await persistReminders(nextReminders, isCurrent)
        persistedKeys.push(...reminderConsumedKeys)
      } catch (err) {
        writeError = err
      }
    }
    if (queueChanged) {
      try {
        await persistReviewQueue(nextQueue, isCurrent)
        persistedKeys.push(...queueConsumedKeys)
      } catch (err) {
        writeError ??= err
      }
    }
    if (persistedKeys.length > 0) {
      await persistConsumedKeys(persistedKeys, event.occurredAt, isCurrent)
    }
    if (writeError !== null) {
      throw writeError
    }
    return results
  })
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
    const target = reminders.value.find((r) => r.id === reminderId)
    if (target?.dedupeKey) {
      await persistConsumedKeys([target.dedupeKey], new Date().toISOString(), isCurrent)
    }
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
    const target = reviewQueue.value.find((item) => item.id === itemId)
    if (target?.dedupeKey) {
      await persistConsumedKeys([target.dedupeKey], new Date().toISOString(), isCurrent)
    }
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
    consumedKeys,
    pendingReviewCount,
    persistenceAvailable,
    safeMode,
    currentQuietHoursActive,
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
