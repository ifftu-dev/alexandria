import { computed, type Ref } from 'vue'
import type { WidgetId } from '@/domain/widgetConfig'
import { usePlatform } from './usePlatform'
import { useSetting } from './useSettings'

// The list also provides the tie-break order used by the original widget layout.
export const HOME_SECTIONS = {
  interviews: { widget: 'upcoming_deadlines', label: 'settings.dashboard.widgets.interviews', offset: 0 },
  hero: { widget: 'continue_learning', label: 'plugins.widgets.items.continue_learning.title', offset: 0 },
  metrics: { widget: 'skill_progress', label: 'dashboard.home.metrics.title', offset: 0 },
  goals: { widget: 'upcoming_deadlines', label: 'dashboard.home.goals.title', offset: 0 },
  skill_graph: { widget: 'skill_progress', label: 'dashboard.home.graph.title', offset: 0 },
  courses: { widget: 'continue_learning', label: 'dashboard.home.courses.title', offset: 1 },
  tutorials: { widget: 'continue_learning', label: 'dashboard.home.tutorials.title', offset: 1 },
  review_inbox: { widget: 'review_inbox', label: 'plugins.widgets.items.review_inbox.title', offset: 0 },
  family_planner: { widget: 'family_planner', label: 'plugins.widgets.items.family_planner.title', offset: 0 },
  automation_reminders: { widget: 'automation_reminders', label: 'plugins.widgets.items.automation_reminders.title', offset: 0 },
} as const satisfies Record<string, { widget: WidgetId; label: string; offset: number }>

export type HomeSectionId = keyof typeof HOME_SECTIONS
const sectionIds = Object.keys(HOME_SECTIONS) as HomeSectionId[]

export function defaultHomeSectionOrder(widgetOrder: readonly WidgetId[], mobile = false): HomeSectionId[] {
  const rank = (id: HomeSectionId) => {
    const section = HOME_SECTIONS[id]
    const index = widgetOrder.indexOf(section.widget)
    return (index < 0 ? Infinity : index) + section.offset
  }
  const order = [...sectionIds].sort((a, b) => rank(a) - rank(b))
  // On phones the learner can resume before scrolling through metrics.
  // Respect explicit section order (resolved below) and desktop pairing.
  if (mobile) {
    const first: HomeSectionId[] = ['interviews', 'hero', 'courses', 'tutorials']
    return [...first, ...order.filter(id => !first.includes(id))]
  }
  order.splice(order.indexOf('metrics'), 1)
  order.splice(order.indexOf('hero'), 0, 'metrics')
  return order
}

export function resolveHomeSectionOrder(saved: unknown, defaults: readonly HomeSectionId[]): HomeSectionId[] {
  const known = new Set<string>(defaults)
  const ids = Array.isArray(saved)
    ? saved.filter((id): id is HomeSectionId => typeof id === 'string' && known.has(id))
    : []
  return [...new Set([...ids, ...defaults])]
}

export function useHomeSectionOrder(widgetOrder: Readonly<Ref<readonly WidgetId[]>>) {
  const { isMobilePlatform } = usePlatform()
  const setting = useSetting<string[]>(isMobilePlatform ? 'home.section_order_mobile' : 'home.section_order_desktop')
  const order = computed(() => resolveHomeSectionOrder(setting.ref.value, defaultHomeSectionOrder(widgetOrder.value, isMobilePlatform)))
  const ready = computed(() => setting.ref.value !== null)
  const customized = computed(() => Array.isArray(setting.ref.value) && setting.ref.value.length > 0)
  return { order, ready, customized, save: setting.set, reset: setting.reset }
}
