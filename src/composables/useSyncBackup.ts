import type { PairedDevice } from './usePairedWorkspaces'
import { useWorkspace } from './useWorkspace'
import { computed, ref } from 'vue'
import { useLocalApi } from '@/composables/useLocalApi'
import { useP2P } from '@/composables/useP2P'
import { useProfiles } from '@/composables/useProfiles'
import { useSetting, useSettings } from '@/composables/useSettings'
import type { DeviceInfo, SyncHistoryEntry, SyncStatus } from '@/types'
import {
  DEFAULT_SYNC_CATEGORY_POLICY,
  type BackupExportResult,
  type BackupInspectResult,
  type BackupRestoreResult,
  type RestoredHoldReleaseApproval,
  type RestoredLocalHoldEntry,
  type SyncCategoryId,
  type SyncCategoryPolicy,
  type SyncConflict,
  type SyncConflictChoice,
  type SyncConflictStrategy,
  type SyncResultWithOutcomes,
} from '@/types/syncBackup'

interface InspectedSnapshot {
  bundleJson: string
  passphrase: string
  profileId: string | null
}

function collectSettledErrors(results: PromiseSettledResult<unknown>[]): string | null {
  const messages = results
    .filter((r): r is PromiseRejectedResult => r.status === 'rejected')
    .map((r) => String(r.reason))
  return messages.length > 0 ? messages.join('; ') : null
}

export function useSyncBackup() {
  const { invoke } = useLocalApi()
  const { status: p2pStatus, refreshStatus: refreshP2pStatus } = useP2P()
  const { activeProfileId } = useProfiles()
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
  const partialSyncError = ref<string | null>(null)
  const syncResult = ref<SyncResultWithOutcomes | null>(null)

  // Per-profile category policy, conflicts & durable restored holds
  const categoryPolicy = ref<SyncCategoryPolicy>({ ...DEFAULT_SYNC_CATEGORY_POLICY })
  const categoryPolicyLoaded = ref(false)
  const policySaving = ref(false)
  const policyError = ref<string | null>(null)

  const conflictStrategy = ref<SyncConflictStrategy>('manual')
  const conflictStrategyLoaded = ref(false)
  const strategyError = ref<string | null>(null)
  const conflicts = ref<SyncConflict[]>([])
  const conflictSaving = ref(false)
  const conflictError = ref<string | null>(null)
  const conflictStale = ref(false)

  const restoredHolds = ref<RestoredLocalHoldEntry[]>([])
  const releasingHolds = ref(false)
  const holdError = ref<string | null>(null)
  const holdStale = ref(false)
  const lastReleasedCount = ref<number | null>(null)

  const replicationSuspended = computed(
    () =>
      !categoryPolicyLoaded.value ||
      !conflictStrategyLoaded.value ||
      Boolean(policyError.value) ||
      Boolean(strategyError.value),
  )

  // Backup export & selective restore
  const exportingBackup = ref(false)
  const exportError = ref<string | null>(null)
  const exportedBackup = ref<BackupExportResult | null>(null)

  const inspectingBackup = ref(false)
  const inspectError = ref<string | null>(null)
  const inspectedBackup = ref<BackupInspectResult | null>(null)
  const inspectedSnapshot = ref<InspectedSnapshot | null>(null)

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

  function invalidateBackupPreview(): void {
    inspectedBackup.value = null
    inspectedSnapshot.value = null
    inspectError.value = null
    restoreResult.value = null
    restoreError.value = null
  }

  function resetProfileScopedTransientState(): void {
    invalidateBackupPreview()
    exportedBackup.value = null
    exportError.value = null
    syncResult.value = null
    syncError.value = null
    partialSyncError.value = null
    lastReleasedCount.value = null
    holdError.value = null
    holdStale.value = false
    conflictError.value = null
    conflictStale.value = false
    policyError.value = null
    strategyError.value = null
    categoryPolicyLoaded.value = false
    conflictStrategyLoaded.value = false
  }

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

  /** Re-read which devices are online and when they last synced. */
  async function refreshStatus(): Promise<void> {
    const profile = activeProfileId.value
    const fresh = await invoke<SyncStatus>('sync_status').catch(() => null)
    if (fresh && activeProfileId.value === profile) status.value = fresh
  }

  async function refreshPoliciesConflictsAndHolds(): Promise<void> {
    const [polRes, stratRes, confRes, holdRes] = await Promise.allSettled([
      invoke<SyncCategoryPolicy>('sync_get_category_policy'),
      invoke<SyncConflictStrategy>('sync_get_conflict_strategy'),
      invoke<SyncConflict[]>('sync_list_conflicts'),
      invoke<RestoredLocalHoldEntry[]>('sync_list_restored_holds'),
    ])

    if (polRes.status === 'fulfilled') {
      categoryPolicy.value = polRes.value
      categoryPolicyLoaded.value = true
      policyError.value = null
    } else {
      categoryPolicyLoaded.value = false
      policyError.value = String(polRes.reason)
    }

    if (stratRes.status === 'fulfilled') {
      conflictStrategy.value = stratRes.value
      conflictStrategyLoaded.value = true
      strategyError.value = null
    } else {
      conflictStrategyLoaded.value = false
      strategyError.value = String(stratRes.reason)
    }

    if (confRes.status === 'fulfilled') {
      conflicts.value = confRes.value
      conflictError.value = null
    } else {
      conflictError.value = String(confRes.reason)
    }

    if (holdRes.status === 'fulfilled') {
      restoredHolds.value = holdRes.value
      holdError.value = null
    } else {
      holdError.value = String(holdRes.reason)
    }
  }

  async function loadAll(): Promise<void> {
    loading.value = true
    loadError.value = null
    partialSyncError.value = null
    try {
      const settled = await Promise.allSettled([
        refreshCore(),
        refreshP2pStatus(),
        refreshPoliciesConflictsAndHolds(),
      ])
      if (settled[0]?.status === 'rejected') {
        loadError.value = String(settled[0].reason)
      } else {
        const extraError = collectSettledErrors(settled.slice(1))
        if (extraError) partialSyncError.value = extraError
      }
    } finally {
      loading.value = false
    }
  }

  async function syncNow(): Promise<SyncResultWithOutcomes | null> {
    syncing.value = true
    syncError.value = null
    partialSyncError.value = null
    syncResult.value = null
    try {
      const result = await invoke<SyncResultWithOutcomes>('sync_now')
      syncResult.value = result
      const postRefresh = await Promise.allSettled([
        refreshCore(),
        refreshPoliciesConflictsAndHolds(),
        refreshSettings(),
      ])
      partialSyncError.value = collectSettledErrors(postRefresh)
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
    partialSyncError.value = null
    try {
      await invoke('sync_set_auto', { enabled })
      const followups: Promise<unknown>[] = [
        invoke<SyncStatus>('sync_status').then((s) => {
          status.value = s
        }),
      ]
      if (autoSyncSetting.value !== null) {
        followups.push(autoSyncSetting.set(enabled))
      }
      const settled = await Promise.allSettled(followups)
      const err = collectSettledErrors(settled)
      if (err) partialSyncError.value = err
    } catch (e) {
      syncError.value = String(e)
    }
  }

  async function renameLocalDevice(name: string): Promise<boolean> {
    const trimmed = name.trim()
    if (!trimmed) return false
    syncError.value = null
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
    syncError.value = null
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
    return invoke<string>('pairing_generate_code', { workspaces: useWorkspace().extras.value })
  }

  async function acceptPairingCode(code: string): Promise<SyncResultWithOutcomes & { device: PairedDevice }> {
    partialSyncError.value = null
    const res = await invoke<SyncResultWithOutcomes & { device: PairedDevice }>('pairing_accept_code', { code, workspaces: useWorkspace().extras.value })
    syncResult.value = res
    const postRefresh = await Promise.allSettled([
      refreshCore(),
      refreshPoliciesConflictsAndHolds(),
      refreshSettings(),
    ])
    partialSyncError.value = collectSettledErrors(postRefresh)
    return res
  }

  async function toggleCategory(category: SyncCategoryId, enabled: boolean): Promise<void> {
    if (!categoryPolicyLoaded.value) return
    const previous = { ...categoryPolicy.value }
    const next: SyncCategoryPolicy = { ...previous, [category]: enabled }
    policySaving.value = true
    policyError.value = null
    try {
      categoryPolicy.value = await invoke<SyncCategoryPolicy>('sync_set_category_policy', {
        policy: next,
      })
      categoryPolicyLoaded.value = true
    } catch (e) {
      categoryPolicy.value = previous
      policyError.value = String(e)
    } finally {
      policySaving.value = false
    }
  }

  async function recoverCategoryPolicy(policy: SyncCategoryPolicy): Promise<boolean> {
    policySaving.value = true
    policyError.value = null
    try {
      categoryPolicy.value = await invoke<SyncCategoryPolicy>('sync_set_category_policy', {
        policy,
      })
      categoryPolicyLoaded.value = true
      await refreshPoliciesConflictsAndHolds()
      return true
    } catch (e) {
      policyError.value = String(e)
      return false
    } finally {
      policySaving.value = false
    }
  }

  async function updateConflictStrategy(strategy: SyncConflictStrategy): Promise<void> {
    if (!conflictStrategyLoaded.value) return
    const previous = conflictStrategy.value
    conflictSaving.value = true
    strategyError.value = null
    try {
      conflictStrategy.value = await invoke<SyncConflictStrategy>('sync_set_conflict_strategy', {
        strategy,
      })
      conflictStrategyLoaded.value = true
    } catch (e) {
      conflictStrategy.value = previous
      strategyError.value = String(e)
    } finally {
      conflictSaving.value = false
    }
  }

  async function recoverConflictStrategy(strategy: SyncConflictStrategy): Promise<boolean> {
    conflictSaving.value = true
    strategyError.value = null
    try {
      conflictStrategy.value = await invoke<SyncConflictStrategy>('sync_set_conflict_strategy', {
        strategy,
      })
      conflictStrategyLoaded.value = true
      await refreshPoliciesConflictsAndHolds()
      return true
    } catch (e) {
      strategyError.value = String(e)
      return false
    } finally {
      conflictSaving.value = false
    }
  }

  async function resolveConflict(
    conflict: SyncConflict,
    choice: SyncConflictChoice,
  ): Promise<boolean> {
    conflictSaving.value = true
    conflictError.value = null
    conflictStale.value = false
    try {
      conflicts.value = await invoke<SyncConflict[]>('sync_resolve_conflict', {
        key: conflict.key,
        choice,
        expectedLocalValue: conflict.local_value,
        expectedRemoteValue: conflict.remote_value,
        expectedRevision: conflict.review_revision,
      })
      await refreshPoliciesConflictsAndHolds()
      if (choice === 'apply_remote') {
        await refreshSettings()
      }
      return true
    } catch (e) {
      const msg = String(e)
      if (msg.includes('stale conflict review')) {
        await refreshPoliciesConflictsAndHolds()
        conflictStale.value = true
      }
      conflictError.value = msg
      return false
    } finally {
      conflictSaving.value = false
    }
  }

  async function releaseRestoredHolds(approvals: RestoredHoldReleaseApproval[]): Promise<boolean> {
    if (approvals.length === 0) return false
    releasingHolds.value = true
    holdError.value = null
    holdStale.value = false
    lastReleasedCount.value = null
    const beforeCount = restoredHolds.value.length
    try {
      const remaining = await invoke<RestoredLocalHoldEntry[]>('sync_release_restored_holds', {
        approvals,
      })
      restoredHolds.value = remaining
      lastReleasedCount.value = Math.max(0, beforeCount - remaining.length)
      return true
    } catch (e) {
      const msg = String(e)
      if (msg.includes('stale hold release')) {
        await refreshPoliciesConflictsAndHolds()
        holdStale.value = true
      }
      holdError.value = msg
      return false
    } finally {
      releasingHolds.value = false
    }
  }

  async function refreshReviewState(): Promise<void> {
    holdError.value = null
    conflictError.value = null
    holdStale.value = false
    conflictStale.value = false
    await refreshPoliciesConflictsAndHolds()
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
    inspectedSnapshot.value = null
    restoreResult.value = null
    restoreError.value = null
    const profileId = activeProfileId.value
    try {
      const result = await invoke<BackupInspectResult>('sync_inspect_preference_backup', {
        bundleJson,
        passphrase,
      })
      // Discard if active profile switched while decryption was in flight.
      if (activeProfileId.value !== profileId) {
        return null
      }
      inspectedBackup.value = result
      inspectedSnapshot.value = { bundleJson, passphrase, profileId }
      return result
    } catch (e) {
      inspectError.value = String(e)
      return null
    } finally {
      inspectingBackup.value = false
    }
  }

  function isBackupPreviewCurrent(bundleJson: string, passphrase: string): boolean {
    const snap = inspectedSnapshot.value
    if (!snap || !inspectedBackup.value) return false
    return (
      snap.bundleJson === bundleJson &&
      snap.passphrase === passphrase &&
      snap.profileId === activeProfileId.value
    )
  }

  async function restorePreferenceBackup(
    bundleJson: string,
    passphrase: string,
    selectedKeys: string[],
  ): Promise<BackupRestoreResult | null> {
    if (!isBackupPreviewCurrent(bundleJson, passphrase)) {
      restoreError.value = 'stale_preview'
      return null
    }
    restoringBackup.value = true
    restoreError.value = null
    restoreResult.value = null
    const profileId = activeProfileId.value
    try {
      const result = await invoke<BackupRestoreResult>('sync_restore_preference_backup', {
        bundleJson,
        passphrase,
        selectedKeys,
      })
      if (activeProfileId.value !== profileId) {
        return null
      }
      restoreResult.value = result
      const postRefresh = await Promise.allSettled([
        refreshPoliciesConflictsAndHolds(),
        result.applied_keys.length > 0 ? refreshSettings() : Promise.resolve(),
      ])
      const err = collectSettledErrors(postRefresh)
      if (err) restoreError.value = err
      return result
    } catch (e) {
      restoreError.value = String(e)
      return null
    } finally {
      restoringBackup.value = false
    }
  }

  return {
    activeProfileId,
    status,
    device,
    devices,
    history,
    loading,
    loadError,
    syncing,
    syncError,
    partialSyncError,
    syncResult,
    isNodeRunning,
    isAutoSync,
    offlinePeerCount,
    categoryPolicy,
    categoryPolicyLoaded,
    policySaving,
    policyError,
    conflictStrategy,
    conflictStrategyLoaded,
    strategyError,
    conflicts,
    conflictSaving,
    conflictError,
    conflictStale,
    restoredHolds,
    releasingHolds,
    holdError,
    holdStale,
    lastReleasedCount,
    replicationSuspended,
    exportingBackup,
    exportError,
    exportedBackup,
    inspectingBackup,
    inspectError,
    inspectedBackup,
    restoringBackup,
    restoreError,
    restoreResult,
    invalidateBackupPreview,
    resetProfileScopedTransientState,
    isBackupPreviewCurrent,
    loadAll,
    refreshStatus,
    syncNow,
    setAutoSync,
    renameLocalDevice,
    removeDevice,
    generatePairingCode,
    acceptPairingCode,
    toggleCategory,
    recoverCategoryPolicy,
    updateConflictStrategy,
    recoverConflictStrategy,
    resolveConflict,
    releaseRestoredHolds,
    refreshReviewState,
    exportPreferenceBackup,
    inspectPreferenceBackup,
    restorePreferenceBackup,
  }
}
