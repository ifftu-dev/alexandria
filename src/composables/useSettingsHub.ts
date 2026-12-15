import { computed, ref, watch } from 'vue'
import {
  useSetting,
  useSettings,
  type BulkResetOptions,
  type BulkResetOutcome,
  type BulkResetSnapshotItem,
  type BulkUndoOutcome,
  type SettingEntry,
  type SettingPolicyView,
} from './useSettings'
import { useAccountStatus } from './useAccountStatus'
import { useMode } from './useMode'

export type SettingsTier = 'essentials' | 'advanced' | 'all'

export const SETTINGS_TIERS: readonly SettingsTier[] = ['essentials', 'advanced', 'all']

const LEGACY_INTERNAL_KEYS = new Set([
  'ui.search_pack_offer_seen',
  'ui.dismissed_locale_notices',
  'ui.window_geometry',
  'p2p.relay_registry_cache',
  'identity.local_did',
  'sync.restored_local_hold',
  'sync.pending_conflicts',
  'automation.review_queue',
  'automation.reminders',
  'automation.consumed_keys',
  'privacy.credential_disclosure_history',
])

const LEGACY_PROTECTED_KEYS = new Set([
  'privacy.profile_discoverable',
  'privacy.profile_show_bio',
  'privacy.profile_show_avatar',
  'privacy.credential_sharing_enabled',
  'privacy.credential_share_links_enabled',
  'privacy.credential_selective_only',
  'privacy.credential_stopped_ids',
  'ai.local_only',
  'ai.memory_enabled',
  'ai.memory_proposals_enabled',
  'chat.review_before_send',
  'plugins.safe_mode',
  'plugins.allow_persistent_grants',
  'automation.rules',
  'sentinel.ai_scoring_enabled',
  'sentinel.paste_classifier_enabled',
  'sentinel.camera_enabled',
  'sentinel.keyboard_enabled',
  'talent_index.consent',
  'talent_index.sync',
  'organisations.enabled',
  'organisations.cloud_origin',
  'credentials.status_host',
  'instructor.graph_prefs',
  'search.remember_recent',
  'sync.auto',
  'sync.categories',
  'sync.conflict_strategy',
  'cardano.chain_api_key',
  'dev.local_decisions_only',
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

export interface ResetUndoState {
  profileId: string
  generation: number
  snapshot: BulkResetSnapshotItem[]
}

function fallbackPolicyForEntry(entry: SettingEntry): SettingPolicyView {
  if (entry.policy) return entry.policy
  if (LEGACY_INTERNAL_KEYS.has(entry.key)) {
    return {
      sensitivity: 'internal',
      sync_category: null,
      backup_eligibility: 'excluded',
      reset_policy: 'forbidden',
      raw_editor: 'hidden',
      role_visibility: 'all',
      log_policy: 'redacted',
      policy_control: entry.key.startsWith('sync.'),
      ipc_mutable: false,
      dedicated_section: null,
    }
  }
  const role_visibility = entry.key.startsWith('guardian.')
    ? 'guardian'
    : entry.key.startsWith('instructor.')
      ? 'instructor'
      : 'all'
  if (entry.key === 'cardano.chain_api_key') {
    return {
      sensitivity: 'secret',
      sync_category: null,
      backup_eligibility: 'excluded',
      reset_policy: 'protected',
      raw_editor: 'editable',
      role_visibility,
      log_policy: 'redacted',
      policy_control: false,
      ipc_mutable: true,
      dedicated_section: null,
    }
  }
  if (LEGACY_PROTECTED_KEYS.has(entry.key)) {
    return {
      sensitivity: 'privacy_or_security',
      sync_category: null,
      backup_eligibility: 'excluded',
      reset_policy: 'protected',
      raw_editor: 'dedicated_panel_only',
      role_visibility,
      log_policy: 'key_only',
      policy_control: entry.key.startsWith('sync.'),
      ipc_mutable: true,
      dedicated_section: null,
    }
  }
  return {
    sensitivity: 'standard',
    sync_category: null,
    backup_eligibility: entry.scope === 'sync' ? 'eligible' : 'excluded',
    reset_policy: 'allow_bulk',
    raw_editor: 'editable',
    role_visibility,
    log_policy: 'full',
    policy_control: false,
    ipc_mutable: true,
    dedicated_section: null,
  }
}

export function settingSource(entry: SettingEntry): SettingSourceKind {
  if (entry.is_default) return 'default'
  return entry.scope === 'sync' ? 'profile-sync' : 'profile-device'
}

export function isSettingHidden(entry: SettingEntry): boolean {
  return fallbackPolicyForEntry(entry).raw_editor === 'hidden'
}

export function isSettingRawEditable(entry: SettingEntry): boolean {
  const policy = fallbackPolicyForEntry(entry)
  return policy.ipc_mutable && policy.raw_editor === 'editable'
}

export function isSettingProtected(entry: SettingEntry): boolean {
  return fallbackPolicyForEntry(entry).reset_policy === 'protected'
}

export function isSettingBulkResettable(entry: SettingEntry): boolean {
  const policy = fallbackPolicyForEntry(entry)
  return policy.ipc_mutable && policy.reset_policy === 'allow_bulk'
}

export function isSettingSecret(entry: SettingEntry): boolean {
  return fallbackPolicyForEntry(entry).sensitivity === 'secret'
}

export function dedicatedSectionForSetting(entry: SettingEntry): string | null {
  return fallbackPolicyForEntry(entry).dedicated_section
}

export function isSettingVisibleForRole(
  entry: SettingEntry,
  opts: { isInstructor: boolean; isParent: boolean },
): boolean {
  const role = fallbackPolicyForEntry(entry).role_visibility
  if (role === 'guardian' && !opts.isParent) return false
  if (role === 'instructor' && !opts.isInstructor) return false
  return true
}

export function isSettingInTier(entry: SettingEntry, tier: SettingsTier): boolean {
  if (isSettingHidden(entry)) return false
  if (tier === 'all') return true
  const isEssential = ESSENTIAL_CATEGORIES.has(entry.category)
  return tier === 'essentials' ? isEssential : !isEssential
}

export function useSettingsHub() {
  const { entries, cacheGeneration, resetSettingsBulk, undoSettingsBulkReset } = useSettings()
  const { isInstructor, isParent } = useAccountStatus()
  const { isInstructorMode } = useMode()

  const tierSetting = useSetting<string>('settings.view_tier')
  const favoritesSetting = useSetting<string[]>('settings.favorites')

  const onlyFavorites = ref(false)
  const onlyChanged = ref(false)
  const lastResetUndo = ref<ResetUndoState | null>(null)
  const lastResetSkippedProtected = ref<string[]>([])
  const lastUndoStaleKeys = ref<string[]>([])
  const resetError = ref<string | null>(null)

  // Profile-scoped lifecycle: clear any pending undo snapshot whenever the
  // profile is locked or switched.
  watch(cacheGeneration, () => {
    lastResetUndo.value = null
    lastResetSkippedProtected.value = []
    lastUndoStaleKeys.value = []
    resetError.value = null
  })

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
        !isSettingHidden(e)
        && isSettingVisibleForRole(e, {
          isInstructor: isInstructor.value,
          isParent: isParent.value,
        }),
    ),
  )

  const changedEntries = computed<SettingEntry[]>(() =>
    visibleEntries.value.filter((e) => !e.is_default),
  )

  const bulkResettableChangedEntries = computed<SettingEntry[]>(() =>
    changedEntries.value.filter((e) => isSettingBulkResettable(e)),
  )

  const protectedChangedEntries = computed<SettingEntry[]>(() =>
    changedEntries.value.filter((e) => isSettingProtected(e)),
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

  async function resetWithUndo(
    keys: string[],
    options?: BulkResetOptions,
  ): Promise<BulkResetOutcome | null> {
    resetError.value = null
    lastUndoStaleKeys.value = []

    const includeProtected = options?.includeProtected ?? false
    const eligibleKeys: string[] = []
    const localSkippedProtected: string[] = []

    for (const key of keys) {
      const entry = entries.value.find((e) => e.key === key)
      if (!entry || entry.is_default) continue
      if (isSettingHidden(entry)) continue
      if (isSettingProtected(entry) && !includeProtected) {
        localSkippedProtected.push(key)
        continue
      }
      if (!isSettingBulkResettable(entry) && !(includeProtected && isSettingProtected(entry))) {
        continue
      }
      eligibleKeys.push(key)
    }

    lastResetSkippedProtected.value = localSkippedProtected
    if (eligibleKeys.length === 0) return null

    const generation = cacheGeneration.value
    try {
      const outcome = await resetSettingsBulk(eligibleKeys, options)
      if (generation !== cacheGeneration.value) return null
      lastResetSkippedProtected.value = [
        ...new Set([...localSkippedProtected, ...outcome.skipped_protected]),
      ]
      if (outcome.undo_snapshot.length > 0) {
        lastResetUndo.value = {
          profileId: outcome.profile_id,
          generation,
          snapshot: outcome.undo_snapshot,
        }
      }
      return outcome
    } catch (err) {
      resetError.value = err instanceof Error ? err.message : String(err)
      throw err
    }
  }

  async function undoLastReset(): Promise<BulkUndoOutcome | null> {
    const undo = lastResetUndo.value
    if (!undo) return null
    if (undo.generation !== cacheGeneration.value) {
      lastResetUndo.value = null
      return null
    }
    resetError.value = null
    lastResetUndo.value = null
    try {
      const outcome = await undoSettingsBulkReset(undo.profileId, undo.snapshot)
      if (undo.generation !== cacheGeneration.value) return null
      if (!outcome.applied) {
        lastUndoStaleKeys.value = outcome.stale_keys
      } else {
        lastUndoStaleKeys.value = []
      }
      return outcome
    } catch (err) {
      resetError.value = err instanceof Error ? err.message : String(err)
      throw err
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
    bulkResettableChangedEntries,
    protectedChangedEntries,
    changedCount,
    lastResetUndo,
    lastResetSkippedProtected,
    lastUndoStaleKeys,
    resetError,
    isFavorite,
    toggleFavorite,
    filterEntries,
    resetWithUndo,
    undoLastReset,
  }
}
