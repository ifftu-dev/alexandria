// Domain types for Track 16: per-profile category sync controls, conflict
// handling, offline peer outcomes, and encrypted preference backups.
// Mirrors `src-tauri/src/domain/sync.rs` in `snake_case`.

export const SYNC_CATEGORY_IDS = [
  'appearance',
  'input',
  'learning',
  'notifications',
  'chat',
  'guardian',
  'integrity',
  'privacy',
] as const

export type SyncCategoryId = (typeof SYNC_CATEGORY_IDS)[number]

export type SyncCategoryPolicy = Record<SyncCategoryId, boolean>

export const DEFAULT_SYNC_CATEGORY_POLICY: SyncCategoryPolicy = {
  appearance: true,
  input: true,
  learning: true,
  notifications: true,
  chat: true,
  guardian: true,
  integrity: true,
  privacy: true,
}

export const ALL_OFF_SYNC_CATEGORY_POLICY: SyncCategoryPolicy = {
  appearance: false,
  input: false,
  learning: false,
  notifications: false,
  chat: false,
  guardian: false,
  integrity: false,
  privacy: false,
}

export const SYNC_CONFLICT_STRATEGIES = [
  'lww',
  'keep_local',
  'keep_remote',
  'manual',
] as const

export type SyncConflictStrategy = (typeof SYNC_CONFLICT_STRATEGIES)[number]

export type SyncConflictChoice = 'keep_local' | 'apply_remote'

export interface SyncConflict {
  key: string
  category: SyncCategoryId
  label: string
  local_value: string
  local_updated_at: string
  remote_value: string
  remote_updated_at: string
  peer_id: string
  detected_at: string
  review_revision: string
  relaxes_restriction?: boolean
}

export interface SyncPeerOutcome {
  device_id: string
  device_name: string | null
  peer_id: string
  status: 'synced' | 'offline' | 'error'
  rows_sent: number
  rows_received: number
  rows_merged: number
  conflicts_detected: number
  error: string | null
}

export interface SyncResultWithOutcomes {
  rows_sent: number
  rows_received: number
  rows_merged: number
  table_stats: [string, number, number][]
  duration_ms: number
  peer_outcomes?: SyncPeerOutcome[]
  conflicts_detected?: number
}

export interface BackupExportResult {
  bundle_json: string
  created_at: string
  included_categories: SyncCategoryId[]
  setting_count: number
  excluded_classes: string[]
  cipher: string
  kdf: string
}

export type BackupDiffStatus = 'unchanged' | 'changed' | 'added' | 'rejected'

export interface BackupSettingDiff {
  key: string
  category: SyncCategoryId | null
  label: string
  current_value: string
  backup_value: string
  default_value: string
  status: BackupDiffStatus
  reject_reason: string | null
}

export interface BackupCategorySummary {
  category: SyncCategoryId
  total: number
  changed: number
  unchanged: number
  rejected: number
}

export interface BackupInspectResult {
  verified: boolean
  format_version: number
  created_at: string
  cipher: string
  kdf: string
  excluded_classes: string[]
  categories: BackupCategorySummary[]
  diffs: BackupSettingDiff[]
  changed_count: number
  unchanged_count: number
  rejected_count: number
}

export interface RestoredLocalHoldEntry {
  key: string
  category: SyncCategoryId
  label: string
  restored_value: string
  held_at: string
  hold_revision: string
  current_value: string
  is_default: boolean
  review_revision: string
}

export interface RestoredHoldReleaseApproval {
  key: string
  expected_value: string
  expected_revision: string
}

export interface BackupRestoreResult {
  applied_keys: string[]
  skipped_keys: string[]
  rejected_keys: string[]
  held_keys: string[]
}

/**
 * Setting key definitions owned by Track 16, supplied separately so the
 * shared settings registry (`src-tauri/src/settings/registry.rs`) can wire
 * them without merge conflicts.
 */
export const TRACK_16_SETTING_KEYS = {
  syncCategories: 'sync.categories',
  syncConflictStrategy: 'sync.conflict_strategy',
  syncPendingConflicts: 'sync.pending_conflicts',
  syncRestoredLocalHold: 'sync.restored_local_hold',
} as const
