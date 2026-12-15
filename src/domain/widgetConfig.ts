/**
 * Widget configuration interface and validation domain.
 *
 * Track 15 owns this configuration contract and editor UI; the dashboard track
 * owns layout rendering and consumes `resolveWidgetsForRoles()` / `useWidgetConfig()`.
 */

import type { AccountRole } from '@/types'

export type WidgetId =
  | 'continue_learning'
  | 'upcoming_deadlines'
  | 'skill_progress'
  | 'review_inbox'
  | 'family_planner'
  | 'automation_reminders'

export type WidgetOptionValue = boolean | number | string

export type WidgetFieldSpec =
  | {
      readonly kind: 'toggle'
      readonly key: string
      readonly labelKey: string
      readonly defaultValue: boolean
    }
  | {
      readonly kind: 'number'
      readonly key: string
      readonly labelKey: string
      readonly min: number
      readonly max: number
      readonly step: number
      readonly defaultValue: number
    }
  | {
      readonly kind: 'select'
      readonly key: string
      readonly labelKey: string
      readonly options: readonly { readonly value: string; readonly labelKey: string }[]
      readonly defaultValue: string
    }

export interface WidgetConfigDefinition {
  readonly id: WidgetId
  readonly titleKey: string
  readonly descriptionKey: string
  readonly allowedRoles: readonly AccountRole[]
  readonly defaultEnabled: boolean
  readonly defaultOrder: number
  readonly fields: readonly WidgetFieldSpec[]
}

export interface WidgetConfigEntry {
  enabled: boolean
  order: number
  options: Record<string, WidgetOptionValue>
}

export type WidgetConfigMap = Record<WidgetId, WidgetConfigEntry>

export interface ResolvedDashboardWidget {
  readonly definition: WidgetConfigDefinition
  readonly config: WidgetConfigEntry
}

export const WIDGET_CONFIG_CATALOG: readonly WidgetConfigDefinition[] = [
  {
    id: 'continue_learning',
    titleKey: 'plugins.widgets.items.continue_learning.title',
    descriptionKey: 'plugins.widgets.items.continue_learning.description',
    allowedRoles: ['learner'],
    defaultEnabled: true,
    defaultOrder: 0,
    fields: [
      {
        kind: 'number',
        key: 'maxItems',
        labelKey: 'plugins.widgets.items.continue_learning.maxItems',
        min: 1,
        max: 8,
        step: 1,
        defaultValue: 3,
      },
      {
        kind: 'toggle',
        key: 'showProgressBar',
        labelKey: 'plugins.widgets.items.continue_learning.showProgressBar',
        defaultValue: true,
      },
    ],
  },
  {
    id: 'upcoming_deadlines',
    titleKey: 'plugins.widgets.items.upcoming_deadlines.title',
    descriptionKey: 'plugins.widgets.items.upcoming_deadlines.description',
    allowedRoles: ['learner', 'instructor'],
    defaultEnabled: true,
    defaultOrder: 1,
    fields: [
      {
        kind: 'select',
        key: 'horizonDays',
        labelKey: 'plugins.widgets.items.upcoming_deadlines.horizonDays',
        options: [
          { value: '3', labelKey: 'plugins.widgets.options.days3' },
          { value: '7', labelKey: 'plugins.widgets.options.days7' },
          { value: '14', labelKey: 'plugins.widgets.options.days14' },
        ],
        defaultValue: '7',
      },
      {
        kind: 'toggle',
        key: 'includeCompleted',
        labelKey: 'plugins.widgets.items.upcoming_deadlines.includeCompleted',
        defaultValue: false,
      },
    ],
  },
  {
    id: 'skill_progress',
    titleKey: 'plugins.widgets.items.skill_progress.title',
    descriptionKey: 'plugins.widgets.items.skill_progress.description',
    allowedRoles: ['learner'],
    defaultEnabled: true,
    defaultOrder: 2,
    fields: [
      {
        kind: 'select',
        key: 'displayStyle',
        labelKey: 'plugins.widgets.items.skill_progress.displayStyle',
        options: [
          { value: 'compact', labelKey: 'plugins.widgets.options.styleCompact' },
          { value: 'detailed', labelKey: 'plugins.widgets.options.styleDetailed' },
        ],
        defaultValue: 'compact',
      },
      {
        kind: 'toggle',
        key: 'showTargets',
        labelKey: 'plugins.widgets.items.skill_progress.showTargets',
        defaultValue: true,
      },
    ],
  },
  {
    id: 'review_inbox',
    titleKey: 'plugins.widgets.items.review_inbox.title',
    descriptionKey: 'plugins.widgets.items.review_inbox.description',
    allowedRoles: ['instructor'],
    defaultEnabled: true,
    defaultOrder: 3,
    fields: [
      {
        kind: 'number',
        key: 'maxItems',
        labelKey: 'plugins.widgets.items.review_inbox.maxItems',
        min: 1,
        max: 15,
        step: 1,
        defaultValue: 5,
      },
      {
        kind: 'toggle',
        key: 'onlyUnassigned',
        labelKey: 'plugins.widgets.items.review_inbox.onlyUnassigned',
        defaultValue: false,
      },
    ],
  },
  {
    id: 'family_planner',
    titleKey: 'plugins.widgets.items.family_planner.title',
    descriptionKey: 'plugins.widgets.items.family_planner.description',
    allowedRoles: ['parent'],
    defaultEnabled: true,
    defaultOrder: 4,
    fields: [
      {
        kind: 'select',
        key: 'horizonDays',
        labelKey: 'plugins.widgets.items.family_planner.horizonDays',
        options: [
          { value: '3', labelKey: 'plugins.widgets.options.days3' },
          { value: '7', labelKey: 'plugins.widgets.options.days7' },
          { value: '14', labelKey: 'plugins.widgets.options.days14' },
        ],
        defaultValue: '7',
      },
      {
        kind: 'toggle',
        key: 'compactMode',
        labelKey: 'plugins.widgets.items.family_planner.compactMode',
        defaultValue: false,
      },
    ],
  },
  {
    id: 'automation_reminders',
    titleKey: 'plugins.widgets.items.automation_reminders.title',
    descriptionKey: 'plugins.widgets.items.automation_reminders.description',
    allowedRoles: ['learner', 'instructor', 'parent'],
    defaultEnabled: true,
    defaultOrder: 5,
    fields: [
      {
        kind: 'number',
        key: 'maxItems',
        labelKey: 'plugins.widgets.items.automation_reminders.maxItems',
        min: 1,
        max: 10,
        step: 1,
        defaultValue: 4,
      },
      {
        kind: 'toggle',
        key: 'showCompleted',
        labelKey: 'plugins.widgets.items.automation_reminders.showCompleted',
        defaultValue: false,
      },
    ],
  },
] as const

export function defaultEntryForDefinition(def: WidgetConfigDefinition): WidgetConfigEntry {
  const options: Record<string, WidgetOptionValue> = {}
  for (const field of def.fields) {
    options[field.key] = field.defaultValue
  }
  return {
    enabled: def.defaultEnabled,
    order: def.defaultOrder,
    options,
  }
}

export function defaultWidgetConfigMap(): WidgetConfigMap {
  const out = {} as WidgetConfigMap
  for (const def of WIDGET_CONFIG_CATALOG) {
    out[def.id] = defaultEntryForDefinition(def)
  }
  return out
}

function isPlainRecord(value: unknown): value is Record<string, unknown> {
  return typeof value === 'object' && value !== null && !Array.isArray(value)
}

function sanitizeFieldValue(field: WidgetFieldSpec, raw: unknown): WidgetOptionValue {
  switch (field.kind) {
    case 'toggle':
      return typeof raw === 'boolean' ? raw : field.defaultValue
    case 'number': {
      if (typeof raw !== 'number' || !Number.isFinite(raw)) return field.defaultValue
      const clamped = Math.min(field.max, Math.max(field.min, Math.round(raw / field.step) * field.step))
      return clamped
    }
    case 'select': {
      if (typeof raw === 'string' && field.options.some((o) => o.value === raw)) {
        return raw
      }
      return field.defaultValue
    }
  }
}

/**
 * Parse unknown persisted/synced widget config JSON into a complete, validated
 * `WidgetConfigMap`. Unknown widget IDs or out-of-range values fall back safely.
 */
export function parseWidgetConfigMap(raw: unknown): WidgetConfigMap {
  const defaults = defaultWidgetConfigMap()
  if (!isPlainRecord(raw)) return defaults

  for (const def of WIDGET_CONFIG_CATALOG) {
    const candidate = raw[def.id]
    if (!isPlainRecord(candidate)) continue

    const entry = defaults[def.id]
    if (typeof candidate.enabled === 'boolean') {
      entry.enabled = candidate.enabled
    }
    if (typeof candidate.order === 'number' && Number.isInteger(candidate.order) && candidate.order >= 0) {
      entry.order = candidate.order
    }
    if (isPlainRecord(candidate.options)) {
      for (const field of def.fields) {
        entry.options[field.key] = sanitizeFieldValue(field, candidate.options[field.key])
      }
    }
  }
  return defaults
}

export function cloneWidgetConfigMap(map: WidgetConfigMap): WidgetConfigMap {
  return parseWidgetConfigMap(JSON.parse(JSON.stringify(map)))
}

export function availableWidgetsForRoles(roles: readonly AccountRole[]): WidgetConfigDefinition[] {
  const roleSet = new Set<AccountRole>(roles.length > 0 ? roles : ['learner'])
  return WIDGET_CONFIG_CATALOG.filter((def) => def.allowedRoles.some((r) => roleSet.has(r)))
}

export function resolveWidgetsForRoles(
  configMap: WidgetConfigMap,
  roles: readonly AccountRole[],
): ResolvedDashboardWidget[] {
  return availableWidgetsForRoles(roles)
    .map((definition) => ({
      definition,
      config: configMap[definition.id] ?? defaultEntryForDefinition(definition),
    }))
    .sort((a, b) => a.config.order - b.config.order || a.definition.defaultOrder - b.definition.defaultOrder)
}

export function moveWidgetOrder(
  configMap: WidgetConfigMap,
  roles: readonly AccountRole[],
  widgetId: WidgetId,
  direction: 'up' | 'down',
): WidgetConfigMap {
  const next = cloneWidgetConfigMap(configMap)
  const ordered = resolveWidgetsForRoles(next, roles)
  const idx = ordered.findIndex((item) => item.definition.id === widgetId)
  if (idx < 0) return next
  const targetIdx = direction === 'up' ? idx - 1 : idx + 1
  if (targetIdx < 0 || targetIdx >= ordered.length) return next

  const ids = ordered.map((item) => item.definition.id)
  const [moved] = ids.splice(idx, 1)
  if (!moved) return next
  ids.splice(targetIdx, 0, moved)

  ids.forEach((id, position) => {
    next[id].order = position
  })
  return next
}
