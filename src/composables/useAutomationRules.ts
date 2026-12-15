/**
 * Profile-isolated composable for role-scoped automation rules, automatic
 * local private reminders, explicit-review external message queue, and
 * bounded device-local consumption records.
 *
 * Guarantees:
 *  - Rules (`automation.rules`) persist strictly through `useSetting` (refuses
 *    silent fallback writes).
 *  - All rule execution and reminder/review-queue mutations delegate to native
 *    Rust Tauri commands (`automation_execute_event`,
 *    `automation_update_reminder`, `automation_update_review_item`) that commit
 *    outputs and `automation.consumed_keys` atomically inside a SQLite
 *    `BEGIN IMMEDIATE` transaction under the active profile's `ProfileLease`.
 *  - Enforces plugin safe mode on direct (`executeRule`), event-driven
 *    (`executeAutomationTrigger`), and scheduled execution — including
 *    already-enabled rules.
 *  - Resolves actual notification quiet hours (`notifications.quiet_hours_*`);
 *    never assumes absent = false.
 *  - Guards queued async work with profile generation + session token checks.
 */

import { computed } from 'vue'
import { getProfileSessionToken } from '@/composables/profileSession'
import { useAccountStatus } from '@/composables/useAccountStatus'
import { useLocalApi } from '@/composables/useLocalApi'
import { usePluginSafeMode } from '@/composables/usePluginSafeMode'
import { onProfileLocked } from '@/composables/useProfiles'
import { useSetting, useSettings } from '@/composables/useSettings'
import {
  formatLocalRfc3339,
  isProhibitedActionKind,
  parseAutomationRules,
  parseConsumedAutomationKeys,
  parseExternalReviewQueue,
  parseLocalReminders,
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

const { invoke } = useLocalApi()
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

function ensurePersistenceAvailable(): void {
  const required = [
    PLUGIN_AUTOMATION_SETTING_KEYS.AUTOMATION_RULES,
    PLUGIN_AUTOMATION_SETTING_KEYS.AUTOMATION_REMINDERS,
    PLUGIN_AUTOMATION_SETTING_KEYS.AUTOMATION_REVIEW_QUEUE,
    PLUGIN_AUTOMATION_SETTING_KEYS.AUTOMATION_CONSUMED_KEYS,
  ]
  for (const key of required) {
    if (!byKey.value.has(key)) {
      throw new SettingKeyUnregisteredError(key)
    }
  }
}

export async function refreshAutomationSettings(): Promise<void> {
  if (typeof refreshSettings === 'function') {
    await refreshSettings().catch(() => {})
  }
}

async function persistRules(next: AutomationRule[], isCurrent: () => boolean): Promise<void> {
  if (!isCurrent()) return
  if (!byKey.value.has(PLUGIN_AUTOMATION_SETTING_KEYS.AUTOMATION_RULES)) {
    throw new SettingKeyUnregisteredError(PLUGIN_AUTOMATION_SETTING_KEYS.AUTOMATION_RULES)
  }
  const sanitized = parseAutomationRules(next)
  await rulesSetting.set(sanitized)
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
  options?: { readonly now?: Date },
): Promise<AutomationEvaluationResult> {
  const isCurrent = captureScope()
  const rawActionKind = (rule.action as { kind?: unknown } | null)?.kind
  if (
    typeof rawActionKind !== 'string' ||
    isProhibitedActionKind(rawActionKind) ||
    (rawActionKind !== 'local_private_reminder' && rawActionKind !== 'draft_external_message')
  ) {
    return { outcome: 'blocked_prohibited_action', action: String(rawActionKind ?? 'unknown') }
  }
  if (safeMode.value) {
    return { outcome: 'blocked_safe_mode' }
  }
  return enqueueSerialized(async () => {
    if (!isCurrent()) return { outcome: 'skipped_disabled' }
    if (safeMode.value) return { outcome: 'blocked_safe_mode' }
    ensurePersistenceAvailable()
    const results = await invoke<AutomationEvaluationResult[]>('automation_execute_event', {
      event,
      ruleId: rule.id,
      now: options?.now ? formatLocalRfc3339(options.now) : null,
    })
    if (!isCurrent()) return { outcome: 'skipped_disabled' }
    const result = results[0] ?? { outcome: 'skipped_disabled' }
    if (
      result.outcome === 'executed_local_reminder' ||
      result.outcome === 'queued_external_review'
    ) {
      await refreshAutomationSettings()
    }
    return result
  })
}

/**
 * Module-level serialized trigger execution delegated to the native Rust
 * transactional SQLite evaluator (creates zero reactive watchers per call).
 */
export async function executeAutomationTrigger(
  event: AutomationEvent,
  options?: { readonly now?: Date },
): Promise<AutomationEvaluationResult[]> {
  const isCurrent = captureScope()
  return enqueueSerialized(async () => {
    if (!isCurrent()) return []
    if (safeMode.value) return [{ outcome: 'blocked_safe_mode' }]
    ensurePersistenceAvailable()
    const results = await invoke<AutomationEvaluationResult[]>('automation_execute_event', {
      event,
      ruleId: null,
      now: options?.now ? formatLocalRfc3339(options.now) : null,
    })
    if (!isCurrent()) return []
    if (
      results.some(
        (r) => r.outcome === 'executed_local_reminder' || r.outcome === 'queued_external_review',
      )
    ) {
      await refreshAutomationSettings()
    }
    return results
  })
}

async function completeReminder(reminderId: string): Promise<void> {
  const isCurrent = captureScope()
  return enqueueSerialized(async () => {
    if (!isCurrent()) return
    ensurePersistenceAvailable()
    const changed = await invoke<boolean>('automation_update_reminder', {
      reminderId,
      action: 'complete',
    })
    if (changed && isCurrent()) {
      await refreshAutomationSettings()
    }
  })
}

async function dismissReminder(reminderId: string): Promise<void> {
  const isCurrent = captureScope()
  return enqueueSerialized(async () => {
    if (!isCurrent()) return
    ensurePersistenceAvailable()
    const changed = await invoke<boolean>('automation_update_reminder', {
      reminderId,
      action: 'dismiss',
    })
    if (changed && isCurrent()) {
      await refreshAutomationSettings()
    }
  })
}

async function approveReviewItem(itemId: string): Promise<void> {
  const isCurrent = captureScope()
  return enqueueSerialized(async () => {
    if (!isCurrent()) return
    ensurePersistenceAvailable()
    const changed = await invoke<boolean>('automation_update_review_item', {
      itemId,
      action: 'approve_manual',
    })
    if (changed && isCurrent()) {
      await refreshAutomationSettings()
    }
  })
}

async function dismissReviewItem(itemId: string): Promise<void> {
  const isCurrent = captureScope()
  return enqueueSerialized(async () => {
    if (!isCurrent()) return
    ensurePersistenceAvailable()
    const changed = await invoke<boolean>('automation_update_review_item', {
      itemId,
      action: 'dismiss',
    })
    if (changed && isCurrent()) {
      await refreshAutomationSettings()
    }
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
