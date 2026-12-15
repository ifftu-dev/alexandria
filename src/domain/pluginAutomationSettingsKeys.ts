/**
 * Standalone Track 15 setting key definitions.
 *
 * Mirrors `src-tauri/src/settings/plugin_automation_keys.rs`.
 * Once merged into `src-tauri/src/settings/registry.rs`, `useSetting()` reads
 * and writes these keys directly against the per-profile SQLCipher store.
 */

import type { SettingKind, SettingScope } from '@/composables/useSettings'

export interface StandaloneSettingKeySpec {
  readonly key: string
  readonly scope: SettingScope
  readonly kind: SettingKind
  readonly category: 'Plugins' | 'Dashboard' | 'Automation'
  readonly defaultValue: string
}

export const PLUGIN_AUTOMATION_SETTING_KEYS = {
  PLUGINS_SAFE_MODE: 'plugins.safe_mode',
  PLUGINS_ALLOW_PERSISTENT_GRANTS: 'plugins.allow_persistent_grants',
  DASHBOARD_WIDGET_CONFIG: 'dashboard.widget_config',
  AUTOMATION_RULES: 'automation.rules',
  AUTOMATION_REMINDERS: 'automation.reminders',
  AUTOMATION_REVIEW_QUEUE: 'automation.review_queue',
  AUTOMATION_CONSUMED_KEYS: 'automation.consumed_keys',
} as const

export class SettingKeyUnregisteredError extends Error {
  readonly key: string

  constructor(key: string) {
    super(`Setting key "${key}" is not registered in the backend settings registry; write refused to avoid silent fallback.`)
    this.name = 'SettingKeyUnregisteredError'
    this.key = key
  }
}

export type PluginAutomationSettingKey =
  (typeof PLUGIN_AUTOMATION_SETTING_KEYS)[keyof typeof PLUGIN_AUTOMATION_SETTING_KEYS]

export const STANDALONE_SETTING_KEY_SPECS: readonly StandaloneSettingKeySpec[] = [
  {
    key: PLUGIN_AUTOMATION_SETTING_KEYS.PLUGINS_SAFE_MODE,
    scope: 'device',
    kind: 'bool',
    category: 'Plugins',
    defaultValue: 'false',
  },
  {
    key: PLUGIN_AUTOMATION_SETTING_KEYS.PLUGINS_ALLOW_PERSISTENT_GRANTS,
    scope: 'sync',
    kind: 'bool',
    category: 'Plugins',
    defaultValue: 'true',
  },
  {
    key: PLUGIN_AUTOMATION_SETTING_KEYS.DASHBOARD_WIDGET_CONFIG,
    scope: 'sync',
    kind: 'json',
    category: 'Dashboard',
    defaultValue: '{}',
  },
  {
    key: PLUGIN_AUTOMATION_SETTING_KEYS.AUTOMATION_RULES,
    scope: 'sync',
    kind: 'json',
    category: 'Automation',
    defaultValue: '[]',
  },
  {
    key: PLUGIN_AUTOMATION_SETTING_KEYS.AUTOMATION_REMINDERS,
    scope: 'device',
    kind: 'json',
    category: 'Automation',
    defaultValue: '[]',
  },
  {
    key: PLUGIN_AUTOMATION_SETTING_KEYS.AUTOMATION_REVIEW_QUEUE,
    scope: 'device',
    kind: 'json',
    category: 'Automation',
    defaultValue: '[]',
  },
  {
    key: PLUGIN_AUTOMATION_SETTING_KEYS.AUTOMATION_CONSUMED_KEYS,
    scope: 'device',
    kind: 'json',
    category: 'Automation',
    defaultValue: '[]',
  },
] as const
