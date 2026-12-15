import { computed, ref } from 'vue'
import { useLocalApi } from '@/composables/useLocalApi'
import { useP2P } from '@/composables/useP2P'
import { useSetting, useSettings } from '@/composables/useSettings'
import type { DeviceInfo, SyncHistoryEntry, SyncStatus } from '@/types'
import {
  DEFAULT_SYNC_CATEGORY_POLICY,
  type BackupExportResult,
  type BackupInspectResult,
  type BackupRestoreResult,
  type SyncCategoryId,
  type SyncCategoryPolicy,
  type SyncConflict,
  type SyncConflictChoice,
  type SyncConflictStrategy,
  type SyncResultWithOutcomes,
} from '@/types/syncBackup'

export function useSyncBackup() {
  const { invoke } = useLocalApi()
  const { status: p2pStatus, refreshStatus: refreshP2pStatus } = useP2P()
  const { refresh: refreshSettings } = useSettings()
  const autoSyncSetting = useSetting<boolean>('sync.auto')

  // Core sync state
  const status = ref<SyncStatus | null>(null)
  const device = ref<DeviceInfo | null>(null)
  const devices = ref<DeviceInfo[]>([])
  const history = ref<SyncHistoryEntry[]>([])
  const loading = ref(true)
  const loadError = ref<string | null>(null)

  const syncing = ref(false)
  const syncError = ref<string | null>(null)
  const syncResult = ref<SyncResultWithOutcomes | null>(null)

  // Per-profile category policy & conflicts
  const categoryPolicy = ref<SyncCategoryPolicy>({ ...DEFAULT_SYNC_CATEGORY_POLICY })
  const policySaving = ref(false)
  const policyError = ref<string | null>(null)

  const conflictStrategy = ref<SyncConflictStrategy>('lww')
  const conflicts = ref<SyncConflict[]>([])
  const conflictSaving = ref(false)
  const conflictError = ref<string | null>(null)

  // Backup export & selective restore
  const exportingBackup = ref(false)
  const exportError = ref<string | null>(null)
  const exportedBackup = ref<BackupExportResult | null>(null)

  const inspectingBackup = ref(false)
  const inspectError = ref<string | null>(null)
  const inspectedBackup = ref<BackupInspectResult | null>(null)

  const restoringBackup = ref(false)
  const restoreError = ref<string | null>(null)
  const restoreResult = ref<BackupRestoreResult | null>(null)

  const isNodeRunning = computed(() => p2pStatus.value?.is_running ?? false)
  const isAutoSync = computed(() => {
    if (status.value) return status.value.auto_sync
    return autoSyncSetting.value ?? false
  })
  const offlinePeerCount = computed(
    () => syncResult.value?.peer_outcomes?.filter((p) => p.status !== 'synced').length ?? 0,
  )

  async function refreshCore(): Promise<void> {
    const [s, d, list, h] = await Promise.all([
      invoke<SyncStatus>('sync_status'),
      invoke<DeviceInfo>('sync_get_device_info'),
      invoke<DeviceInfo[]>('sync_list_devices'),
      invoke<SyncHistoryEntry[]>('sync_history'),
    ])
    status.value = s
    device.value = d
    devices.value = list
    history.value = h
  }

  async function refreshPoliciesAndConflicts(): Promise<void> {
    const [polRes, stratRes, confRes] = await Promise.allSettled([
      invoke<SyncCategoryPolicy>('sync_get_category_policy'),
      invoke<SyncConflictStrategy>('sync_get_conflict_strategy'),
      invoke<SyncConflict[]>('sync_list_conflicts'),
    ])

    if (polRes.status === 'fulfilled') {
      categoryPolicy.value = polRes.value
      policyError.value = null
    } else {
      policyError.value = String(polRes.reason)
    }

    if (stratRes.status === 'fulfilled') {
      conflictStrategy.value = stratRes.value
      conflictError.value = null
    } else {
      conflictError.value = String(stratRes.reason)
    }

    if (confRes.status === 'fulfilled') {
      conflicts.value = confRes.value
    } else if (!conflictError.value) {
      conflictError.value = String(confRes.reason)
    }
  }

  async function loadAll(): Promise<void> {
    loading.value = true
    loadError.value = null
    try {
      await Promise.all([
        refreshCore(),
        refreshP2pStatus().catch(() => undefined),
        refreshPoliciesAndConflicts(),
      ])
    } catch (e) {
      loadError.value = String(e)
    } finally {
      loading.value = false
    }
  }

  async function syncNow(): Promise<SyncResultWithOutcomes | null> {
    syncing.value = true
    syncError.value = null
    syncResult.value = null
    try {
      const result = await invoke<SyncResultWithOutcomes>('sync_now')
      syncResult.value = result
      await Promise.all([refreshCore(), refreshPoliciesAndConflicts(), refreshSettings().catch(() => undefined)])
      return result
    } catch (e) {
      syncError.value = String(e)
      return null
    } finally {
      syncing.value = false
    }
  }

  async function setAutoSync(enabled: boolean): Promise<void> {
    syncError.value = null
    try {
      await invoke('sync_set_auto', { enabled })
      if (autoSyncSetting.value !== null) {
        await autoSyncSetting.set(enabled).catch(() => undefined)
      }
      status.value = await invoke<SyncStatus>('sync_status')
    } catch (e) {
      syncError.value = String(e)
    }
  }

  async function renameLocalDevice(name: string): Promise<boolean> {
    const trimmed = name.trim()
    if (!trimmed) return false
    try {
      await invoke('sync_set_device_name', { name: trimmed })
      await refreshCore()
      return true
    } catch (e) {
      syncError.value = String(e)
      return false
    }
  }

  async function removeDevice(deviceId: string): Promise<boolean> {
    try {
      await invoke('sync_remove_device', { deviceId })
      await refreshCore()
      return true
    } catch (e) {
      syncError.value = String(e)
      return false
    }
  }

  async function generatePairingCode(): Promise<string> {
    return invoke<string>('pairing_generate_code')
  }

  async function acceptPairingCode(code: string): Promise<SyncResultWithOutcomes> {
    const res = await invoke<SyncResultWithOutcomes>('pairing_accept_code', { code })
    syncResult.value = res
    await Promise.all([refreshCore(), refreshPoliciesAndConflicts(), refreshSettings().catch(() => undefined)])
    return res
  }

  async function toggleCategory(category: SyncCategoryId, enabled: boolean): Promise<void> {
    const previous = { ...categoryPolicy.value }
    const next: SyncCategoryPolicy = { ...previous, [category]: enabled }
    policySaving.value = true
    policyError.value = null
    try {
      categoryPolicy.value = await invoke<SyncCategoryPolicy>('sync_set_category_policy', {
        policy: next,
      })
    } catch (e) {
      categoryPolicy.value = previous
      policyError.value = String(e)
    } finally {
      policySaving.value = false
    }
  }

  async function updateConflictStrategy(strategy: SyncConflictStrategy): Promise<void> {
    const previous = conflictStrategy.value
    conflictSaving.value = true
    conflictError.value = null
    try {
      conflictStrategy.value = await invoke<SyncConflictStrategy>('sync_set_conflict_strategy', {
        strategy,
      })
    } catch (e) {
      conflictStrategy.value = previous
      conflictError.value = String(e)
    } finally {
      conflictSaving.value = false
    }
  }

  async function resolveConflict(key: string, choice: SyncConflictChoice): Promise<void> {
    conflictSaving.value = true
    conflictError.value = null
    try {
      conflicts.value = await invoke<SyncConflict[]>('sync_resolve_conflict', { key, choice })
      if (choice === 'apply_remote') {
        await refreshSettings().catch(() => undefined)
      }
    } catch (e) {
      conflictError.value = String(e)
    } finally {
      conflictSaving.value = false
    }
  }

  async function exportPreferenceBackup(
    passphrase: string,
    categories: SyncCategoryId[],
  ): Promise<BackupExportResult | null> {
    exportingBackup.value = true
    exportError.value = null
    exportedBackup.value = null
    try {
      const result = await invoke<BackupExportResult>('sync_export_preference_backup', {
        passphrase,
        categories,
      })
      exportedBackup.value = result
      return result
    } catch (e) {
      exportError.value = String(e)
      return null
    } finally {
      exportingBackup.value = false
    }
  }

  async function inspectPreferenceBackup(
    bundleJson: string,
    passphrase: string,
  ): Promise<BackupInspectResult | null> {
    inspectingBackup.value = true
    inspectError.value = null
    inspectedBackup.value = null
    restoreResult.value = null
    try {
      const result = await invoke<BackupInspectResult>('sync_inspect_preference_backup', {
        bundleJson,
        passphrase,
      })
      inspectedBackup.value = result
      return result
    } catch (e) {
      inspectError.value = String(e)
      return null
    } finally {
      inspectingBackup.value = false
    }
  }

  async function restorePreferenceBackup(
    bundleJson: string,
    passphrase: string,
    selectedKeys: string[],
  ): Promise<BackupRestoreResult | null> {
    restoringBackup.value = true
    restoreError.value = null
    restoreResult.value = null
    try {
      const result = await invoke<BackupRestoreResult>('sync_restore_preference_backup', {
        bundleJson,
        passphrase,
        selectedKeys,
      })
      restoreResult.value = result
      if (result.applied_keys.length > 0) {
        await refreshSettings().catch(() => undefined)
      }
      return result
    } catch (e) {
      restoreError.value = String(e)
      return null
    } finally {
      restoringBackup.value = false
    }
  }

  return {
    status,
    device,
    devices,
    history,
    loading,
    loadError,
    syncing,
    syncError,
    syncResult,
    isNodeRunning,
    isAutoSync,
    offlinePeerCount,
    categoryPolicy,
    policySaving,
    policyError,
    conflictStrategy,
    conflicts,
    conflictSaving,
    conflictError,
    exportingBackup,
    exportError,
    exportedBackup,
    inspectingBackup,
    inspectError,
    inspectedBackup,
    restoringBackup,
    restoreError,
    restoreResult,
    loadAll,
    syncNow,
    setAutoSync,
    renameLocalDevice,
    removeDevice,
    generatePairingCode,
    acceptPairingCode,
    toggleCategory,
    updateConflictStrategy,
    resolveConflict,
    exportPreferenceBackup,
    inspectPreferenceBackup,
    restorePreferenceBackup,
  }
}
