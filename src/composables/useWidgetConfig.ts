/**
 * Profile-isolated composable for dashboard widget configuration and
 * consumption.
 *
 * Persists strictly via `useSetting<WidgetConfigMap>('dashboard.widget_config')`
 * without silent in-memory fallback writes. The dashboard layout track consumes
 * `useDashboardWidgetPreferences()` / `useWidgetConfig()` to read enabled
 * widgets, ordering, and validated options for the active profile's roles.
 */

import { computed } from 'vue'
import { useAccountStatus } from '@/composables/useAccountStatus'
import { useSetting, useSettings } from '@/composables/useSettings'
import {
  PLUGIN_AUTOMATION_SETTING_KEYS,
  SettingKeyUnregisteredError,
} from '@/domain/pluginAutomationSettingsKeys'
import {
  cloneWidgetConfigMap,
  defaultEntryForDefinition,
  defaultWidgetConfigMap,
  parseWidgetConfigMap,
  resolveWidgetsForRoles,
  WIDGET_CONFIG_CATALOG,
  type ResolvedDashboardWidget,
  type WidgetConfigMap,
  type WidgetId,
  type WidgetOptionValue,
} from '@/domain/widgetConfig'

const { byKey } = useSettings()
const widgetConfigSetting = useSetting<unknown>(
  PLUGIN_AUTOMATION_SETTING_KEYS.DASHBOARD_WIDGET_CONFIG,
)

const persistenceAvailable = computed(() =>
  byKey.value.has(PLUGIN_AUTOMATION_SETTING_KEYS.DASHBOARD_WIDGET_CONFIG),
)

const configMap = computed<WidgetConfigMap>(() => {
  if (widgetConfigSetting.ref.value !== null) {
    return parseWidgetConfigMap(widgetConfigSetting.ref.value)
  }
  return defaultWidgetConfigMap()
})

async function saveConfig(next: WidgetConfigMap): Promise<void> {
  if (!persistenceAvailable.value) {
    throw new SettingKeyUnregisteredError(PLUGIN_AUTOMATION_SETTING_KEYS.DASHBOARD_WIDGET_CONFIG)
  }
  const sanitized = parseWidgetConfigMap(next)
  await widgetConfigSetting.set(sanitized)
}

async function resetWidget(widgetId: WidgetId): Promise<void> {
  const def = WIDGET_CONFIG_CATALOG.find((d) => d.id === widgetId)
  if (!def) return
  const next = cloneWidgetConfigMap(configMap.value)
  next[widgetId] = defaultEntryForDefinition(def)
  await saveConfig(next)
}

async function resetAll(): Promise<void> {
  await saveConfig(defaultWidgetConfigMap())
}

export function useWidgetConfig() {
  const { roles } = useAccountStatus()

  const configuredWidgets = computed<ResolvedDashboardWidget[]>(() =>
    resolveWidgetsForRoles(configMap.value, roles?.value ?? ['learner']),
  )

  /** Enabled, role-filtered widgets sorted in configured order. */
  const visibleWidgets = computed<ResolvedDashboardWidget[]>(() =>
    configuredWidgets.value.filter((item) => item.config.enabled),
  )

  const widgetOrder = computed<WidgetId[]>(() =>
    visibleWidgets.value.map((item) => item.definition.id),
  )

  function getWidgetConfig(id: WidgetId): ResolvedDashboardWidget | null {
    return configuredWidgets.value.find((item) => item.definition.id === id) ?? null
  }

  function isWidgetEnabled(id: WidgetId): boolean {
    const resolved = getWidgetConfig(id)
    return resolved?.config.enabled ?? false
  }

  function getWidgetOption<T extends WidgetOptionValue>(
    id: WidgetId,
    key: string,
    fallback: T,
  ): T {
    const resolved = getWidgetConfig(id)
    const raw = resolved?.config.options[key]
    if (typeof raw === typeof fallback) {
      return raw as T
    }
    return fallback
  }

  return {
    configMap,
    configuredWidgets,
    visibleWidgets,
    widgetOrder,
    persistenceAvailable,
    getWidgetConfig,
    isWidgetEnabled,
    getWidgetOption,
    saveConfig,
    resetWidget,
    resetAll,
  }
}

/**
 * Read-only consumption API for the dashboard layout track (`Home.vue`).
 * Returns role-scoped, ordered widget visibility and validated per-widget options.
 */
export function useDashboardWidgetPreferences() {
  const {
    visibleWidgets,
    widgetOrder,
    persistenceAvailable,
    getWidgetConfig,
    isWidgetEnabled,
    getWidgetOption,
  } = useWidgetConfig()

  return {
    visibleWidgets,
    widgetOrder,
    persistenceAvailable,
    getWidgetConfig,
    isWidgetEnabled,
    getWidgetOption,
  }
}
