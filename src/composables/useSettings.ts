// Reactive mirror of the per-profile settings store.
//
// The canonical registry lives on the backend
// (`src-tauri/src/settings/registry.rs`). The frontend never owns a
// list of keys; it pulls the whole registry via `list_settings` on
// mount and listens for `settings-changed` events so multiple
// windows + sync deliveries stay coherent.
//
// Code wanting a single typed setting should call
// `useSetting('ui.theme')` for a `Ref<string>` that auto-updates
// (and writes back via `setSetting`).

import { computed, readonly, ref, watch } from 'vue'
import { listen, type UnlistenFn } from '@tauri-apps/api/event'

import { useLocalApi } from './useLocalApi'

const { invoke } = useLocalApi()

export type SettingScope = 'sync' | 'device'
export type SettingKind = 'bool' | 'int' | 'float' | 'string' | 'json'
export type SettingSensitivity = 'standard' | 'privacy_or_security' | 'internal' | 'secret'
export type SettingBackupEligibility = 'eligible' | 'excluded'
export type SettingResetPolicy = 'allow_bulk' | 'protected' | 'forbidden'
export type SettingRawEditorPolicy = 'editable' | 'dedicated_panel_only' | 'hidden'
export type SettingRoleVisibility = 'all' | 'instructor' | 'guardian'
export type SettingLogPolicy = 'full' | 'key_only' | 'redacted'

export interface SettingPolicyView {
  sensitivity: SettingSensitivity
  sync_category: string | null
  backup_eligibility: SettingBackupEligibility
  reset_policy: SettingResetPolicy
  raw_editor: SettingRawEditorPolicy
  role_visibility: SettingRoleVisibility
  log_policy: SettingLogPolicy
  policy_control: boolean
  ipc_mutable: boolean
  dedicated_section: string | null
}

export interface SettingEntry {
  key: string
  scope: SettingScope
  category: string
  label: string
  description: string
  kind: SettingKind
  default_value: string
  current_value: string
  is_default: boolean
  policy?: SettingPolicyView
}

export interface BulkResetSnapshotItem {
  key: string
  previous_value: string
  previous_updated_at: string | null
  reset_updated_at?: string
}

export interface BulkResetOutcome {
  profile_id: string
  reset_keys: string[]
  skipped_protected: string[]
  skipped_forbidden: string[]
  undo_snapshot: BulkResetSnapshotItem[]
}

export interface BulkUndoOutcome {
  applied: boolean
  restored_keys: string[]
  stale_keys: string[]
}

export interface SettingWriteOptions {
  fromRawEditor?: boolean
  confirmedRelaxation?: boolean
}

export interface BulkResetOptions {
  includeProtected?: boolean
  confirmedRelaxation?: boolean
}

// Module-level singleton state.
const entries = ref<SettingEntry[]>([])
const ready = ref(false)
const loading = ref(false)
const refreshError = ref<string | null>(null)
const cacheGenerationRef = ref(0)
let unlisten: UnlistenFn | null = null
let cacheGeneration = 0
let initialization: Promise<void> | null = null
// Settings events can arrive before the originating IPC resolves. Preserve
// writes acknowledged since a list request started, without losing updates
// from other windows to unrelated keys in the same snapshot.
let revision = 0
let appliedRefresh = 0
const lastWrite = new Map<string, number>()

/**
 * Clear the local cache. Called when the active profile is locked —
 * keeps composables that derive from `entries` (theme, shortcuts,
 * recents, sentinel toggles) from showing the previous profile's
 * values while the picker is up.
 */
export function clearSettingsCache(): void {
  cacheGeneration++
  lastWrite.clear()
  cacheGenerationRef.value = cacheGeneration
  entries.value = []
  ready.value = false
  loading.value = false
  refreshError.value = null
  initialization = null
  const release = unlisten
  unlisten = null
  release?.()
}

// `entries` keyed by `key` for O(1) lookup.
const byKey = computed(() => {
  const out = new Map<string, SettingEntry>()
  for (const e of entries.value) out.set(e.key, e)
  return out
})

async function refresh(): Promise<void> {
  const generation = cacheGeneration
  const requested = ++revision
  try {
    const result = await invoke<SettingEntry[]>('list_settings')
    if (generation === cacheGeneration && requested > appliedRefresh) {
      appliedRefresh = requested
      entries.value = result.map(entry => {
        if ((lastWrite.get(entry.key) ?? 0) <= requested) return entry
        return byKey.value.get(entry.key) ?? entry
      })
      refreshError.value = null
    }
  } catch (err) {
    if (generation === cacheGeneration && requested > appliedRefresh) {
      refreshError.value = err instanceof Error ? err.message : String(err)
    }
    throw err
  }
}

function initialize(): Promise<void> {
  if (initialization) return initialization
  if (ready.value) return Promise.resolve()
  const generation = cacheGeneration
  loading.value = true
  initialization = (async () => {
    try {
      // Events and asynchronously installed listeners belong to one cache
      // generation. A late event from the old profile cannot refresh the next.
      if (!unlisten) {
        const release = await listen<{ key: string | null }>('settings-changed', async () => {
          if (generation !== cacheGeneration) return
          try {
            await refresh()
          } catch {
            // Preserve last-known-good entries for this profile on transient
            // refresh failures; `refreshError` records the failure for retry.
          }
        })
        if (generation !== cacheGeneration) {
          release()
          return
        }
        unlisten = release
      }
      await refresh()
      if (generation === cacheGeneration) ready.value = true
    } finally {
      if (generation === cacheGeneration) {
        loading.value = false
        initialization = null
      }
    }
  })()
  return initialization
}

async function setSetting(
  key: string,
  value: string,
  options?: SettingWriteOptions,
): Promise<void> {
  const generation = cacheGeneration
  const payload: Record<string, unknown> = { key, value }
  if (options?.fromRawEditor !== undefined) {
    payload.fromRawEditor = options.fromRawEditor
  }
  if (options?.confirmedRelaxation !== undefined) {
    payload.confirmedRelaxation = options.confirmedRelaxation
  }
  await invoke('set_setting', payload)
  if (generation !== cacheGeneration) return
  // Optimistic local update so callers see the new value immediately.
  lastWrite.set(key, ++revision)
  const found = entries.value.find((e) => e.key === key)
  if (found) {
    found.current_value = value
    found.is_default = false
  }
}

async function resetSetting(
  key: string,
  options?: SettingWriteOptions,
): Promise<void> {
  const generation = cacheGeneration
  const payload: Record<string, unknown> = { key }
  if (options?.fromRawEditor !== undefined) {
    payload.fromRawEditor = options.fromRawEditor
  }
  if (options?.confirmedRelaxation !== undefined) {
    payload.confirmedRelaxation = options.confirmedRelaxation
  }
  const syncedDefault = await invoke<boolean>('reset_setting', payload)
  if (generation !== cacheGeneration) return
  lastWrite.set(key, ++revision)
  const found = entries.value.find((e) => e.key === key)
  if (found) {
    found.current_value = found.default_value
    found.is_default = !syncedDefault
  }
}

async function resetSettingsBulk(
  keys: string[],
  options?: BulkResetOptions,
): Promise<BulkResetOutcome> {
  const generation = cacheGeneration
  const payload: Record<string, unknown> = { keys }
  if (options?.includeProtected !== undefined) {
    payload.includeProtected = options.includeProtected
  }
  if (options?.confirmedRelaxation !== undefined) {
    payload.confirmedRelaxation = options.confirmedRelaxation
  }
  const outcome = await invoke<BulkResetOutcome>('reset_settings_bulk', payload)
  if (generation !== cacheGeneration) return outcome
  const resetSet = new Set(outcome.reset_keys)
  const persistedDefaults = new Set(
    outcome.undo_snapshot?.filter(entry => entry.reset_updated_at).map(entry => entry.key),
  )
  for (const entry of entries.value) {
    if (resetSet.has(entry.key)) {
      lastWrite.set(entry.key, ++revision)
      entry.current_value = entry.default_value
      entry.is_default = !persistedDefaults.has(entry.key)
    }
  }
  return outcome
}

async function undoSettingsBulkReset(
  profileId: string,
  snapshot: BulkResetSnapshotItem[],
): Promise<BulkUndoOutcome> {
  const generation = cacheGeneration
  const outcome = await invoke<BulkUndoOutcome>('undo_settings_bulk_reset', {
    profileId,
    snapshot,
  })
  if (generation !== cacheGeneration) return outcome
  if (outcome.applied) {
    const bySnapKey = new Map(snapshot.map((item) => [item.key, item.previous_value]))
    const restoredSet = new Set(outcome.restored_keys)
    for (const entry of entries.value) {
      if (restoredSet.has(entry.key)) {
        const prev = bySnapKey.get(entry.key)
        if (prev !== undefined) {
          lastWrite.set(entry.key, ++revision)
          entry.current_value = prev
          entry.is_default = false
        }
      }
    }
  }
  return outcome
}

// ── Type coercion helpers ───────────────────────────────────────

function decode(entry: SettingEntry): unknown {
  switch (entry.kind) {
    case 'bool':
      return entry.current_value === 'true' || entry.current_value === '1'
    case 'int':
      return Number.parseInt(entry.current_value, 10)
    case 'float':
      return Number.parseFloat(entry.current_value)
    case 'json':
      try {
        return JSON.parse(entry.current_value)
      } catch {
        return null
      }
    default:
      return entry.current_value
  }
}

function encode(value: unknown, kind: SettingKind): string {
  switch (kind) {
    case 'bool':
      return value ? 'true' : 'false'
    case 'int':
    case 'float':
      return String(value)
    case 'json':
      return JSON.stringify(value)
    default:
      return String(value ?? '')
  }
}

export function useSettings() {
  return {
    entries: readonly(entries),
    byKey,
    ready: readonly(ready),
    loading: readonly(loading),
    refreshError: readonly(refreshError),
    cacheGeneration: readonly(cacheGenerationRef),
    initialize,
    refresh,
    setSetting,
    resetSetting,
    resetSettingsBulk,
    undoSettingsBulkReset,
  }
}

/**
 * Two-way reactive ref for a single setting key.
 *
 * Reads the current value (coerced to its declared type) and writes
 * back to the backend on mutation. The ref tracks `settings-changed`
 * events automatically, so sync deliveries from another device
 * propagate without manual refresh.
 *
 * @example
 *   const theme = useSetting<string>('ui.theme')
 *   theme.value = 'dark'  // persists + emits settings-changed
 */
export function useSetting<T>(key: string): {
  value: T | null
  ref: import('vue').Ref<T | null>
  set: (v: T) => Promise<void>
  reset: () => Promise<void>
} {
  const local = ref<T | null>(null) as import('vue').Ref<T | null>

  const sync = () => {
    const entry = byKey.value.get(key)
    if (!entry) {
      local.value = null
      return
    }
    local.value = decode(entry) as T
  }

  // Auto-update on registry changes.
  watch(() => byKey.value.get(key)?.current_value, sync, { immediate: true, flush: 'sync' })

  async function set(v: T) {
    const generation = cacheGeneration
    const entry = byKey.value.get(key)
    if (!entry) {
      console.warn(`[useSetting] unknown key: ${key}`)
      return
    }
    await setSetting(key, encode(v, entry.kind))
    if (generation === cacheGeneration) local.value = v
  }

  async function reset() {
    await resetSetting(key)
    sync()
  }

  return {
    get value(): T | null {
      return local.value
    },
    set value(v: T | null) {
      if (v === null) {
        void reset()
      } else {
        void set(v)
      }
    },
    ref: local,
    set,
    reset,
  }
}
