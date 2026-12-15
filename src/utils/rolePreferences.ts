import { computed, ref, type ComputedRef } from 'vue'

import { useSetting, useSettings, type SettingKind, type SettingScope } from '@/composables/useSettings'
import { onProfileLocked } from '@/composables/useProfiles'

/**
 * Distinct layers of control across instructor, classroom, family/guardian,
 * and organisation surfaces. Kept separate so personal preferences are never
 * confused with authoritative organisation rules or signed access grants.
 */
export type PreferenceProvenance =
  | 'required_org_rule'
  | 'inherited_default'
  | 'custom_override'
  | 'personal_preference'
  | 'access_grant'

export type RolePreferenceScope = 'instructor' | 'classroom' | 'guardian' | 'organisations'

export type InstructorDashboardDensity = 'comfortable' | 'compact'
export type InstructorDashboardSort = 'recent_activity' | 'pending_reviews' | 'enrollments' | 'title'
export type ClassroomChannelType = 'text' | 'announcement'
export type GuardianStartScreen = 'notebooks' | 'planner'
export type GuardianChildTab = 'overview' | 'courses' | 'submissions' | 'classrooms'

export interface ClassroomPreferenceOverride {
  pinned?: boolean
  compact_messages?: boolean
  default_channel_type?: ClassroomChannelType
}

export type ClassroomOverridesMap = Record<string, ClassroomPreferenceOverride>

export interface GuardianChildViewOverride {
  default_tab?: GuardianChildTab
}

export type GuardianChildViewOverridesMap = Record<string, GuardianChildViewOverride>

export interface SettingKeyDefinition<T> {
  readonly key: string
  readonly roleScope: RolePreferenceScope
  readonly syncScope: SettingScope
  readonly kind: SettingKind
  readonly category: string
  readonly label: string
  readonly description: string
  readonly defaultValue: T
  readonly allowedValues?: readonly string[]
  /** True when already wired in src-tauri/src/settings/registry.rs on origin/main. */
  readonly registeredInMain: boolean
}

export const INSTRUCTOR_DENSITY_VALUES: readonly InstructorDashboardDensity[] = ['comfortable', 'compact']
export const INSTRUCTOR_SORT_VALUES: readonly InstructorDashboardSort[] = [
  'recent_activity',
  'pending_reviews',
  'enrollments',
  'title',
]
export const CLASSROOM_CHANNEL_TYPE_VALUES: readonly ClassroomChannelType[] = ['text', 'announcement']
export const GUARDIAN_START_SCREEN_VALUES: readonly GuardianStartScreen[] = ['notebooks', 'planner']
export const GUARDIAN_CHILD_TAB_VALUES: readonly GuardianChildTab[] = [
  'overview',
  'courses',
  'submissions',
  'classrooms',
]

/**
 * Canonical setting key definitions owned by tracks 12–14.
 *
 * Keys with `registeredInMain: false` are standalone definitions wired into
 * `src-tauri/src/settings/registry.rs` (`keys`, `all_entries!`, `lookup!`)
 * by the shared settings registry integration.
 */
export const ROLE_PREFERENCE_KEYS = {
  // Track 12 — Instructor dashboard & classroom preferences
  INSTRUCTOR_DASHBOARD_DENSITY: {
    key: 'instructor.dashboard_density',
    roleScope: 'instructor',
    syncScope: 'sync',
    kind: 'string',
    category: 'Instructor',
    label: 'Instructor dashboard row density',
    description: 'Comfortable or compact table spacing on the instructor dashboard.',
    defaultValue: 'comfortable' as InstructorDashboardDensity,
    allowedValues: INSTRUCTOR_DENSITY_VALUES,
    registeredInMain: false,
  } satisfies SettingKeyDefinition<InstructorDashboardDensity>,

  INSTRUCTOR_DASHBOARD_SORT: {
    key: 'instructor.dashboard_sort',
    roleScope: 'instructor',
    syncScope: 'sync',
    kind: 'string',
    category: 'Instructor',
    label: 'Instructor dashboard default sort',
    description: 'Default sort order for the course overview table on the instructor dashboard.',
    defaultValue: 'recent_activity' as InstructorDashboardSort,
    allowedValues: INSTRUCTOR_SORT_VALUES,
    registeredInMain: false,
  } satisfies SettingKeyDefinition<InstructorDashboardSort>,

  INSTRUCTOR_DASHBOARD_SHOW_DRAFTS: {
    key: 'instructor.dashboard_show_drafts',
    roleScope: 'instructor',
    syncScope: 'sync',
    kind: 'bool',
    category: 'Instructor',
    label: 'Show draft courses on instructor dashboard',
    description: 'Include unpublished drafts alongside published courses on the instructor dashboard.',
    defaultValue: true as boolean,
    registeredInMain: false,
  } satisfies SettingKeyDefinition<boolean>,

  CLASSROOMS_DEFAULT_CHANNEL_TYPE: {
    key: 'classrooms.default_channel_type',
    roleScope: 'classroom',
    syncScope: 'sync',
    kind: 'string',
    category: 'Classrooms',
    label: 'Default new channel type',
    description: 'Preferred channel type pre-selected when creating a classroom channel.',
    defaultValue: 'text' as ClassroomChannelType,
    allowedValues: CLASSROOM_CHANNEL_TYPE_VALUES,
    registeredInMain: false,
  } satisfies SettingKeyDefinition<ClassroomChannelType>,

  CLASSROOMS_MEMBER_PANEL_DEFAULT: {
    key: 'classrooms.member_panel_default',
    roleScope: 'classroom',
    syncScope: 'device',
    kind: 'bool',
    category: 'Classrooms',
    label: 'Show classroom member panel by default',
    description: 'Keep the desktop member sidebar open when entering a classroom on this device.',
    defaultValue: true as boolean,
    registeredInMain: false,
  } satisfies SettingKeyDefinition<boolean>,

  CLASSROOMS_OVERRIDES: {
    key: 'classrooms.classroom_overrides',
    roleScope: 'classroom',
    syncScope: 'sync',
    kind: 'json',
    category: 'Classrooms',
    label: 'Per-classroom personal overrides',
    description: 'Personal per-classroom display preferences (pinned, compact messages, default channel type) keyed by classroom id.',
    defaultValue: {} as ClassroomOverridesMap,
    registeredInMain: false,
  } satisfies SettingKeyDefinition<ClassroomOverridesMap>,

  // Track 13 — Family guardian / child views
  GUARDIAN_START_SCREEN: {
    key: 'guardian.start_screen',
    roleScope: 'guardian',
    syncScope: 'sync',
    kind: 'string',
    category: 'Guardian',
    label: 'Guardian start screen',
    description: 'Open the notebooks or the week planner.',
    defaultValue: 'notebooks' as GuardianStartScreen,
    allowedValues: GUARDIAN_START_SCREEN_VALUES,
    registeredInMain: true,
  } satisfies SettingKeyDefinition<GuardianStartScreen>,

  GUARDIAN_HIGH_CONTRAST: {
    key: 'guardian.high_contrast',
    roleScope: 'guardian',
    syncScope: 'device',
    kind: 'bool',
    category: 'Guardian',
    label: 'High contrast notebooks',
    description: 'Use stronger outlines and chart patterns on this device.',
    defaultValue: false as boolean,
    registeredInMain: true,
  } satisfies SettingKeyDefinition<boolean>,

  GUARDIAN_CHILD_VIEW_OVERRIDES: {
    key: 'guardian.child_view_overrides',
    roleScope: 'guardian',
    syncScope: 'sync',
    kind: 'json',
    category: 'Guardian',
    label: 'Per-child guardian viewing overrides',
    description: 'Guardian-side per-child viewing preferences (default tab) keyed by guardian link id.',
    defaultValue: {} as GuardianChildViewOverridesMap,
    registeredInMain: false,
  } satisfies SettingKeyDefinition<GuardianChildViewOverridesMap>,

  // Track 14 — Organisations settings and access
  ORGANISATIONS_ENABLED: {
    key: 'organisations.enabled',
    roleScope: 'organisations',
    syncScope: 'sync',
    kind: 'bool',
    category: 'Privacy',
    label: 'Receive requests from organisations',
    description: 'Let organisations ask for access to your skills, invite you to assessments and interviews, and send offers.',
    defaultValue: true as boolean,
    registeredInMain: true,
  } satisfies SettingKeyDefinition<boolean>,

  ORGANISATIONS_SHOW_REVOKED_GRANTS: {
    key: 'organisations.show_revoked_grants',
    roleScope: 'organisations',
    syncScope: 'sync',
    kind: 'bool',
    category: 'Organisations',
    label: 'Expand revoked access grants by default',
    description: 'Keep the list of stopped or withdrawn organisation grants expanded in Organisations access.',
    defaultValue: false as boolean,
    registeredInMain: false,
  } satisfies SettingKeyDefinition<boolean>,
} as const

export const STANDALONE_NEW_SETTING_KEYS = Object.values(ROLE_PREFERENCE_KEYS).filter(
  (def) => !def.registeredInMain,
)

export function normalizeEnum<T extends string>(value: unknown, allowed: readonly T[], fallback: T): T {
  return typeof value === 'string' && (allowed as readonly string[]).includes(value) ? (value as T) : fallback
}

export function normalizeClassroomOverrides(raw: unknown): ClassroomOverridesMap {
  if (!raw || typeof raw !== 'object' || Array.isArray(raw)) return {}
  const out: ClassroomOverridesMap = {}
  for (const [id, entry] of Object.entries(raw as Record<string, unknown>)) {
    if (!id || !entry || typeof entry !== 'object' || Array.isArray(entry)) continue
    const rec = entry as Record<string, unknown>
    const clean: ClassroomPreferenceOverride = {}
    if (typeof rec.pinned === 'boolean') clean.pinned = rec.pinned
    if (typeof rec.compact_messages === 'boolean') clean.compact_messages = rec.compact_messages
    if (
      typeof rec.default_channel_type === 'string' &&
      (CLASSROOM_CHANNEL_TYPE_VALUES as readonly string[]).includes(rec.default_channel_type)
    ) {
      clean.default_channel_type = rec.default_channel_type as ClassroomChannelType
    }
    if (Object.keys(clean).length > 0) out[id] = clean
  }
  return out
}

export function normalizeChildViewOverrides(raw: unknown): GuardianChildViewOverridesMap {
  if (!raw || typeof raw !== 'object' || Array.isArray(raw)) return {}
  const out: GuardianChildViewOverridesMap = {}
  for (const [linkId, entry] of Object.entries(raw as Record<string, unknown>)) {
    if (!linkId || !entry || typeof entry !== 'object' || Array.isArray(entry)) continue
    const rec = entry as Record<string, unknown>
    const clean: GuardianChildViewOverride = {}
    if (
      typeof rec.default_tab === 'string' &&
      (GUARDIAN_CHILD_TAB_VALUES as readonly string[]).includes(rec.default_tab)
    ) {
      clean.default_tab = rec.default_tab as GuardianChildTab
    }
    if (Object.keys(clean).length > 0) out[linkId] = clean
  }
  return out
}

// Per-key serialized write queues so rapid edits (especially read-modify-write
// updates on JSON override maps) never clobber one another.
const keyQueues = new Map<string, Promise<void>>()
const inflightCounts = ref<Record<string, number>>({})
let sessionGeneration = 0

onProfileLocked(() => {
  sessionGeneration += 1
  keyQueues.clear()
  inflightCounts.value = {}
})

function bumpInflight(key: string, delta: 1 | -1): void {
  const next = Math.max(0, (inflightCounts.value[key] ?? 0) + delta)
  if (next === 0) {
    const copy = { ...inflightCounts.value }
    delete copy[key]
    inflightCounts.value = copy
  } else {
    inflightCounts.value = { ...inflightCounts.value, [key]: next }
  }
}

function enqueueKeyOperation(key: string, task: () => Promise<void>): Promise<void> {
  const gen = sessionGeneration
  const previous = keyQueues.get(key) ?? Promise.resolve()
  bumpInflight(key, 1)

  const run = previous
    .catch(() => undefined)
    .then(async () => {
      if (gen !== sessionGeneration) {
        throw new Error(`Preference update cancelled because the profile locked (${key})`)
      }
      await task()
    })

  const settled = run.then(
    () => undefined,
    () => undefined,
  )
  keyQueues.set(key, settled)

  return run.finally(() => {
    if (gen === sessionGeneration) {
      bumpInflight(key, -1)
    }
    if (keyQueues.get(key) === settled) {
      keyQueues.delete(key)
    }
  })
}

export interface RolePreferenceHandle<T> {
  readonly definition: SettingKeyDefinition<T>
  readonly value: ComputedRef<T>
  readonly isOverride: ComputedRef<boolean>
  readonly isRegistered: ComputedRef<boolean>
  readonly loading: ComputedRef<boolean>
  readonly available: ComputedRef<boolean>
  readonly saving: ComputedRef<boolean>
  readonly provenance: ComputedRef<'inherited_default' | 'custom_override'>
  set: (next: T) => Promise<void>
  /**
   * Serialized read-modify-write for this key. `updater` receives the latest
   * committed value when its turn arrives in the per-key queue; returning
   * `null` resets the setting back to its registry default.
   */
  update: (updater: (current: T) => T | null) => Promise<void>
  reset: () => Promise<void>
}

/**
 * Role-scoped preference backed strictly by `useSetting<T>` and the backend
 * settings registry. Never fabricates persistence for unregistered or loading
 * keys: writes reject honestly when the key is unavailable, and concurrent
 * writes on the same key are serialized so rapid edits never lose updates.
 */
export function useRolePreference<T>(
  definition: SettingKeyDefinition<T>,
  normalize?: (raw: unknown) => T,
): RolePreferenceHandle<T> {
  const setting = useSetting<T>(definition.key)
  const settingsStore = typeof useSettings === 'function' ? useSettings() : null

  const entry = computed(() => settingsStore?.byKey?.value?.get(definition.key) ?? null)
  const isRegistered = computed(() => entry.value !== null)
  const loading = computed(
    () =>
      Boolean(settingsStore?.loading?.value) ||
      (settingsStore?.ready?.value === false && entry.value === null),
  )
  const available = computed(() => isRegistered.value && !loading.value)
  const saving = computed(() => (inflightCounts.value[definition.key] ?? 0) > 0)

  const coerce = (raw: unknown): T => {
    if (normalize) return normalize(raw)
    if (definition.allowedValues && typeof definition.defaultValue === 'string') {
      return normalizeEnum(raw, definition.allowedValues, definition.defaultValue) as T
    }
    if (definition.kind === 'bool') {
      return (typeof raw === 'boolean' ? raw : definition.defaultValue) as T
    }
    return (raw === null || raw === undefined ? definition.defaultValue : raw) as T
  }

  const readCurrent = (): T => (entry.value ? coerce(setting.ref.value) : definition.defaultValue)

  const value = computed<T>(readCurrent)

  const isOverride = computed<boolean>(() => (entry.value ? !entry.value.is_default : false))

  const provenance = computed<'inherited_default' | 'custom_override'>(() =>
    isOverride.value ? 'custom_override' : 'inherited_default',
  )

  function ensureAvailable(): void {
    if (loading.value) {
      throw new Error(`Setting "${definition.key}" is still loading`)
    }
    if (!entry.value) {
      throw new Error(`Setting "${definition.key}" is not available in the backend registry`)
    }
  }

  function set(next: T): Promise<void> {
    const normalized = coerce(next)
    return enqueueKeyOperation(definition.key, async () => {
      ensureAvailable()
      await setting.set(normalized)
    })
  }

  function update(updater: (current: T) => T | null): Promise<void> {
    return enqueueKeyOperation(definition.key, async () => {
      ensureAvailable()
      const current = readCurrent()
      const next = updater(current)
      if (next === null) {
        await setting.reset()
        return
      }
      await setting.set(coerce(next))
    })
  }

  function reset(): Promise<void> {
    return enqueueKeyOperation(definition.key, async () => {
      ensureAvailable()
      await setting.reset()
    })
  }

  return {
    definition,
    value,
    isOverride,
    isRegistered,
    loading,
    available,
    saving,
    provenance,
    set,
    update,
    reset,
  }
}
