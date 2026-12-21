import { computed } from 'vue'
import { useAccountStatus } from '@/composables/useAccountStatus'
import { useSetting, useSettings } from '@/composables/useSettings'
import { customizationPlatform } from './usePlatform'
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

export function useWidgetConfig() {
  const { roles } = useAccountStatus()

  const { byKey } = useSettings()
  const key = `dashboard.widget_config_${customizationPlatform()}`
  const widgetConfigSetting = useSetting<unknown>(key)
  const legacyConfig = useSetting<unknown>(PLUGIN_AUTOMATION_SETTING_KEYS.DASHBOARD_WIDGET_CONFIG)

  const persistenceAvailable = computed(() => byKey.value.has(key))

  const configMap = computed<WidgetConfigMap>(() => {
    const entry = byKey.value.get(key)
    return parseWidgetConfigMap(
      entry && !entry.is_default ? widgetConfigSetting.ref.value : legacyConfig.ref.value,
    )
  })

  async function saveConfig(next: WidgetConfigMap): Promise<void> {
    if (!persistenceAvailable.value) throw new SettingKeyUnregisteredError(key)
    await widgetConfigSetting.set(parseWidgetConfigMap(next))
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
