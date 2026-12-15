import { computed } from 'vue'
import { useSetting } from './useSettings'

export type HomeWidgetId =
  | 'hero'
  | 'interviews'
  | 'cockpit'
  | 'goals'
  | 'enrolled'
  | 'recommended'
  | 'tutorials'

export const DEFAULT_HOME_WIDGET_ORDER: readonly HomeWidgetId[] = [
  'hero',
  'interviews',
  'cockpit',
  'goals',
  'enrolled',
  'recommended',
  'tutorials',
]

export interface HomeWidgetsConfig {
  order: HomeWidgetId[]
  hidden: HomeWidgetId[]
}

const VALID_IDS = new Set<string>(DEFAULT_HOME_WIDGET_ORDER)

export function normalizeHomeWidgets(raw: unknown): HomeWidgetsConfig {
  const obj = raw && typeof raw === 'object' ? (raw as Partial<HomeWidgetsConfig>) : {}
  const order: HomeWidgetId[] = []
  const seen = new Set<HomeWidgetId>()

  for (const id of Array.isArray(obj.order) ? obj.order : []) {
    if (typeof id === 'string' && VALID_IDS.has(id) && !seen.has(id as HomeWidgetId)) {
      seen.add(id as HomeWidgetId)
      order.push(id as HomeWidgetId)
    }
  }
  for (const id of DEFAULT_HOME_WIDGET_ORDER) {
    if (!seen.has(id)) {
      seen.add(id)
      order.push(id)
    }
  }

  const hidden: HomeWidgetId[] = []
  const seenHidden = new Set<HomeWidgetId>()
  for (const id of Array.isArray(obj.hidden) ? obj.hidden : []) {
    if (typeof id === 'string' && VALID_IDS.has(id) && !seenHidden.has(id as HomeWidgetId)) {
      seenHidden.add(id as HomeWidgetId)
      hidden.push(id as HomeWidgetId)
    }
  }

  return { order, hidden }
}

export function useHomeLayout() {
  const widgetsSetting = useSetting<HomeWidgetsConfig>('home.widgets')

  const config = computed<HomeWidgetsConfig>(() =>
    normalizeHomeWidgets(widgetsSetting.ref.value),
  )

  const visibleWidgets = computed<HomeWidgetId[]>(() => {
    const hiddenSet = new Set(config.value.hidden)
    return config.value.order.filter((id) => !hiddenSet.has(id))
  })

  async function saveWidgets(next: HomeWidgetsConfig): Promise<void> {
    await widgetsSetting.set(normalizeHomeWidgets(next))
  }

  async function resetWidgets(): Promise<void> {
    await widgetsSetting.reset()
  }

  return {
    config,
    visibleWidgets,
    saveWidgets,
    resetWidgets,
  }
}
