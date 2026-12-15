import { computed, ref } from 'vue'
import { useSetting, useSettings, type SettingEntry } from './useSettings'
import { useAccountStatus } from './useAccountStatus'
import { useMode } from './useMode'

export type SettingsTier = 'essentials' | 'advanced' | 'all'

export const SETTINGS_TIERS: readonly SettingsTier[] = ['essentials', 'advanced', 'all']

const INTERNAL_KEYS = new Set([
  'ui.search_pack_offer_seen',
  'ui.dismissed_locale_notices',
  'ui.window_geometry',
  'p2p.relay_registry_cache',
  'identity.local_did',
  // Device-internal sync holds, pending conflict queues, automation review
  // queues, and append-only credential disclosure history must never be
  // exposed to raw edits or cleared by bulk Settings reset.
  'sync.restored_local_hold',
  'sync.pending_conflicts',
  'automation.review_queue',
  'automation.reminders',
  'automation.consumed_keys',
  'privacy.credential_disclosure_history',
])

// Restrictions that users edit through dedicated panels and must never be
// silently lifted by a generic bulk Settings reset.
const BULK_RESET_PROTECTED_KEYS = new Set([
  'privacy.credential_stopped_ids',
])

const ESSENTIAL_CATEGORIES = new Set([
  'AI',
  'Appearance',
  'Navigation',
  'Dashboard',
  'Workspaces',
  'Learning',
  'Locale',
  'Notifications',
  'Privacy',
  'Guardian',
  'Skill graph',
  'Settings',
])

export type SettingSourceKind = 'default' | 'profile-sync' | 'profile-device'

export function settingSource(entry: SettingEntry): SettingSourceKind {
  if (entry.is_default) return 'default'
  return entry.scope === 'sync' ? 'profile-sync' : 'profile-device'
}

export function isSettingVisibleForRole(
  entry: SettingEntry,
  opts: { isInstructor: boolean; isParent: boolean },
): boolean {
  if (entry.key.startsWith('guardian.') && !opts.isParent) return false
  if (entry.key.startsWith('instructor.') && !opts.isInstructor) return false
  return true
}

export function isSettingInTier(entry: SettingEntry, tier: SettingsTier): boolean {
  if (INTERNAL_KEYS.has(entry.key)) return false
  if (tier === 'all') return true
  const isEssential = ESSENTIAL_CATEGORIES.has(entry.category)
  return tier === 'essentials' ? isEssential : !isEssential
}

export function useSettingsHub() {
  const { entries, setSetting, resetSetting } = useSettings()
  const { isInstructor, isParent } = useAccountStatus()
  const { isInstructorMode } = useMode()

  const tierSetting = useSetting<string>('settings.view_tier')
  const favoritesSetting = useSetting<string[]>('settings.favorites')

  const onlyFavorites = ref(false)
  const onlyChanged = ref(false)
  const lastResetUndo = ref<{ key: string; value: string }[] | null>(null)

  const tier = computed<SettingsTier>({
    get: () => {
      const v = tierSetting.ref.value
      return v === 'essentials' || v === 'advanced' || v === 'all' ? v : 'essentials'
    },
    set: (next) => {
      void tierSetting.set(next)
    },
  })

  const favorites = computed<string[]>(() => {
    const raw = favoritesSetting.ref.value
    if (!Array.isArray(raw)) return []
    return raw.filter((x): x is string => typeof x === 'string' && x.length > 0)
  })

  const roleLabel = computed<'instructor' | 'guardian' | 'learner'>(() => {
    if (isInstructorMode.value) return 'instructor'
    if (isParent.value) return 'guardian'
    return 'learner'
  })

  const visibleEntries = computed<SettingEntry[]>(() =>
    entries.value.filter(
      (e) =>
        !INTERNAL_KEYS.has(e.key)
        && isSettingVisibleForRole(e, {
          isInstructor: isInstructor.value,
          isParent: isParent.value,
        }),
    ),
  )

  const changedEntries = computed<SettingEntry[]>(() =>
    visibleEntries.value.filter((e) => !e.is_default),
  )

  const changedCount = computed(() => changedEntries.value.length)

  function isFavorite(id: string): boolean {
    return favorites.value.includes(id)
  }

  async function toggleFavorite(id: string): Promise<void> {
    const set = new Set(favorites.value)
    if (set.has(id)) set.delete(id)
    else set.add(id)
    await favoritesSetting.set([...set])
  }

  function filterEntries(query: string): SettingEntry[] {
    const q = query.trim().toLowerCase()
    const terms = q ? q.split(/\s+/).filter(Boolean) : []
    return visibleEntries.value.filter((e) => {
      if (onlyFavorites.value && !favorites.value.includes(e.key)) return false
      if (onlyChanged.value && e.is_default) return false
      if (!terms.length && !onlyFavorites.value && !onlyChanged.value) {
        if (!isSettingInTier(e, tier.value)) return false
      }
      if (terms.length) {
        const hay = `${e.label} ${e.description} ${e.key} ${e.category}`.toLowerCase()
        return terms.every((term) => hay.includes(term))
      }
      return true
    })
  }

  async function resetWithUndo(keys: string[]): Promise<void> {
    const snapshot: { key: string; value: string }[] = []
    for (const key of keys) {
      if (INTERNAL_KEYS.has(key) || BULK_RESET_PROTECTED_KEYS.has(key)) continue
      const entry = entries.value.find((e) => e.key === key)
      if (entry && !entry.is_default) {
        snapshot.push({ key, value: entry.current_value })
      }
    }
    if (snapshot.length === 0) return
    lastResetUndo.value = snapshot
    for (const item of snapshot) {
      await resetSetting(item.key)
    }
  }

  async function undoLastReset(): Promise<void> {
    const snapshot = lastResetUndo.value
    if (!snapshot) return
    lastResetUndo.value = null
    for (const item of snapshot) {
      await setSetting(item.key, item.value)
    }
  }

  return {
    tier,
    favorites,
    onlyFavorites,
    onlyChanged,
    roleLabel,
    visibleEntries,
    changedEntries,
    changedCount,
    lastResetUndo,
    isFavorite,
    toggleFavorite,
    filterEntries,
    resetWithUndo,
    undoLastReset,
  }
}
