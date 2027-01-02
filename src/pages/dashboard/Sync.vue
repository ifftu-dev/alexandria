<script setup lang="ts">
import { formatDateTime } from '@/utils/formatDateTime'
import { computed, onMounted, onUnmounted, ref, watch } from 'vue'
import { listen } from '@tauri-apps/api/event'
import { useRouter } from 'vue-router'
import { useI18n } from 'vue-i18n'
import {
  AppAlert,
  AppBadge,
  AppButton,
  AppInput,
  AppSwitch,
  AppTabs,
  AppTextarea,
  ConfirmDialog,
  EmptyState,
} from '@/components/ui'
import PairedWorkspaces from '@/components/workspaces/PairedWorkspaces.vue'
import { pairedOffer, type PairedDevice, type PairedOffer } from '@/composables/usePairedWorkspaces'
import { usePlatform } from '@/composables/usePlatform'
import { useWorkspace } from '@/composables/useWorkspace'
import { useSyncBackup } from '@/composables/useSyncBackup'
import {
  ALL_OFF_SYNC_CATEGORY_POLICY,
  SYNC_CATEGORY_IDS,
  SYNC_CONFLICT_STRATEGIES,
  type BackupSettingDiff,
  type RestoredHoldReleaseApproval,
  type RestoredLocalHoldEntry,
  type SyncCategoryId,
  type SyncConflictStrategy,
} from '@/types/syncBackup'

const router = useRouter()
const { t } = useI18n()

const {
  activeProfileId,
  status,
  device,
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
} = useSyncBackup()

// --- Tabs ---
type SyncTabKey = 'sync' | 'backup' | 'recovery'
const activeTab = ref<SyncTabKey>('sync')
const syncBadgeCount = computed(() => conflicts.value.length + restoredHolds.value.length)
const tabs = computed(() => [
  { key: 'sync', label: t('dashboard.sync.tabs.sync'), count: syncBadgeCount.value || undefined },
  {
    key: 'backup',
    label: t('dashboard.sync.tabs.backup'),
    count: restoredHolds.value.length || undefined,
  },
  { key: 'recovery', label: t('dashboard.sync.tabs.recovery') },
])

// --- Stats ---
const deviceCount = computed(() => status.value?.device_count ?? 0)
const queueLength = computed(() => status.value?.queue_length ?? 0)

// --- Local device rename ---
const editingDeviceName = ref(false)
const deviceNameInput = ref('')
const savingDeviceName = ref(false)

function startRenameDevice() {
  deviceNameInput.value = device.value?.device_name ?? ''
  editingDeviceName.value = true
}

async function saveDeviceName() {
  savingDeviceName.value = true
  try {
    const ok = await renameLocalDevice(deviceNameInput.value)
    if (ok) editingDeviceName.value = false
  } finally {
    savingDeviceName.value = false
  }
}

// --- Remove paired device ---
const pendingRemoveDevice = ref<{ id: string; name: string } | null>(null)
const removingDevice = ref(false)

function askRemoveDevice(deviceId: string, deviceName: string | null) {
  pendingRemoveDevice.value = { id: deviceId, name: deviceName ?? deviceId }
}

async function confirmRemoveDevice() {
  if (!pendingRemoveDevice.value) return
  removingDevice.value = true
  try {
    await removeDevice(pendingRemoveDevice.value.id)
    pendingRemoveDevice.value = null
  } finally {
    removingDevice.value = false
  }
}

// --- Device pairing ---
const { added: addedWorkspaces } = useWorkspace()
const { isMobilePlatform } = usePlatform()
const workspaceOffer = ref<PairedOffer | null>(null)
function offerWorkspaces(peer: PairedDevice) {
  workspaceOffer.value = pairedOffer(peer, addedWorkspaces.value, isMobilePlatform)
}
// The device that made the code hears about the other one here.
let stopPaired: (() => void) | undefined
let left = false
// Devices come and go, and sync in the background, while the page is open.
const STATUS_REFRESH_MS = 10_000
let statusTimer: ReturnType<typeof setInterval> | undefined
onMounted(async () => {
  statusTimer = setInterval(() => void refreshStatus(), STATUS_REFRESH_MS)
  const stop = await listen<PairedDevice>('device-paired', ({ payload }) => {
    generatedCode.value = null
    offerWorkspaces(payload)
    void loadAll()
  }).catch(() => undefined)
  if (left) stop?.()
  else stopPaired = stop
})
onUnmounted(() => {
  left = true
  clearInterval(statusTimer)
  stopPaired?.()
})
const generatedCode = ref<string | null>(null)
const generatingCode = ref(false)
const codeInput = ref('')
const accepting = ref(false)
const pairingError = ref<string | null>(null)
const copiedCode = ref(false)

async function handleGenerateCode() {
  generatingCode.value = true
  pairingError.value = null
  try {
    generatedCode.value = await generatePairingCode()
  } catch (e) {
    pairingError.value = String(e)
  } finally {
    generatingCode.value = false
  }
}

async function handleCopyCode() {
  if (!generatedCode.value) return
  await navigator.clipboard.writeText(generatedCode.value)
  copiedCode.value = true
  setTimeout(() => {
    copiedCode.value = false
  }, 1500)
}

async function handleAcceptCode() {
  const code = codeInput.value.trim()
  if (!code) return
  accepting.value = true
  pairingError.value = null
  try {
    const { device: peer } = await acceptPairingCode(code)
    codeInput.value = ''
    offerWorkspaces(peer)
  } catch (e) {
    pairingError.value = String(e)
  } finally {
    accepting.value = false
  }
}

// --- Durable restored local holds review & explicit release ---
const selectedHoldKeys = ref<string[]>([])
const pendingReleaseApprovals = ref<RestoredHoldReleaseApproval[] | null>(null)

function toHoldApproval(hold: RestoredLocalHoldEntry): RestoredHoldReleaseApproval {
  return {
    key: hold.key,
    expected_value: hold.current_value,
    expected_revision: hold.review_revision,
  }
}

watch(restoredHolds, (next) => {
  const valid = new Set(next.map((h) => h.key))
  selectedHoldKeys.value = selectedHoldKeys.value.filter((k) => valid.has(k))
  // If holds refreshed while a release confirmation dialog was open, cancel it
  // so the user must re-review the updated values and revisions.
  pendingReleaseApprovals.value = null
})

function toggleHoldKey(key: string) {
  if (selectedHoldKeys.value.includes(key)) {
    selectedHoldKeys.value = selectedHoldKeys.value.filter((k) => k !== key)
  } else {
    selectedHoldKeys.value = [...selectedHoldKeys.value, key]
  }
}

function selectAllHeldKeys() {
  selectedHoldKeys.value = restoredHolds.value.map((h) => h.key)
}

function clearHoldSelection() {
  selectedHoldKeys.value = []
}

function askReleaseKeys(keys: string[]) {
  if (keys.length === 0) return
  const byKey = new Map(restoredHolds.value.map((h) => [h.key, h]))
  const approvals: RestoredHoldReleaseApproval[] = []
  for (const key of keys) {
    const hold = byKey.get(key)
    if (hold) approvals.push(toHoldApproval(hold))
  }
  if (approvals.length === 0) return
  pendingReleaseApprovals.value = approvals
}

async function confirmReleaseHolds() {
  if (!pendingReleaseApprovals.value?.length) return
  const approvals = [...pendingReleaseApprovals.value]
  pendingReleaseApprovals.value = null
  await releaseRestoredHolds(approvals)
}

async function handleSafePauseAllCategories() {
  await recoverCategoryPolicy({ ...ALL_OFF_SYNC_CATEGORY_POLICY })
}

async function handleSafeManualConflictStrategy() {
  await recoverConflictStrategy('manual')
}

// --- Encrypted preference backup export ---
const exportCategories = ref<SyncCategoryId[]>([...SYNC_CATEGORY_IDS])
const exportPassphrase = ref('')
const exportPassphraseConfirm = ref('')
const exportValidationError = ref<string | null>(null)
const copiedBundle = ref(false)

function toggleExportCategory(category: SyncCategoryId) {
  if (exportCategories.value.includes(category)) {
    exportCategories.value = exportCategories.value.filter((c) => c !== category)
  } else {
    exportCategories.value = [...exportCategories.value, category]
  }
}

async function handleExportBackup() {
  exportValidationError.value = null
  if (exportPassphrase.value.length < 8) {
    exportValidationError.value = t('dashboard.sync.backup.passphraseShort')
    return
  }
  if (exportPassphrase.value !== exportPassphraseConfirm.value) {
    exportValidationError.value = t('dashboard.sync.backup.passphraseMismatch')
    return
  }
  const result = await exportPreferenceBackup(exportPassphrase.value, exportCategories.value)
  if (result) {
    exportPassphrase.value = ''
    exportPassphraseConfirm.value = ''
  }
}

function downloadExportedBackup() {
  if (!exportedBackup.value) return
  const blob = new Blob([exportedBackup.value.bundle_json], { type: 'application/json' })
  const url = URL.createObjectURL(blob)
  const link = document.createElement('a')
  const stamp = exportedBackup.value.created_at.replace(/[:.]/g, '-')
  link.href = url
  link.download = `alexandria-preferences-${stamp}.alexandria-prefs.json`
  link.click()
  URL.revokeObjectURL(url)
}

async function copyExportedBackup() {
  if (!exportedBackup.value) return
  await navigator.clipboard.writeText(exportedBackup.value.bundle_json)
  copiedBundle.value = true
  setTimeout(() => {
    copiedBundle.value = false
  }, 1500)
}

// --- Verify & selective restore ---
const restoreBundleJson = ref('')
const restorePassphrase = ref('')
const selectedRestoreKeys = ref<string[]>([])
const confirmRestoreOpen = ref(false)

const displayedRestoreError = computed(() => {
  if (!restoreError.value) return null
  if (restoreError.value === 'stale_preview') {
    return t('dashboard.sync.restore.stalePreviewError')
  }
  return restoreError.value
})

// Any change to bundle JSON or passphrase invalidates the prior preview and
// selection immediately so a stale restore can never happen.
watch([restoreBundleJson, restorePassphrase], () => {
  if (inspectedBackup.value || selectedRestoreKeys.value.length > 0 || confirmRestoreOpen.value) {
    invalidateBackupPreview()
    selectedRestoreKeys.value = []
    confirmRestoreOpen.value = false
  }
})

// Switching or locking the active profile invalidates all profile-scoped
// previews, selections, passphrases, and transient sync state.
watch(activeProfileId, (nextId, prevId) => {
  if (nextId === prevId) return
  resetProfileScopedTransientState()
  selectedRestoreKeys.value = []
  selectedHoldKeys.value = []
  confirmRestoreOpen.value = false
  pendingReleaseApprovals.value = null
  pendingRemoveDevice.value = null
  workspaceOffer.value = null
  restorePassphrase.value = ''
  exportPassphrase.value = ''
  exportPassphraseConfirm.value = ''
  generatedCode.value = null
  codeInput.value = ''
  pairingError.value = null
  if (nextId) {
    void loadAll()
  }
})

watch(inspectedBackup, (next) => {
  if (!next) {
    selectedRestoreKeys.value = []
    return
  }
  // Pre-select changed/added eligible keys so the user can review and trim.
  selectedRestoreKeys.value = next.diffs
    .filter((d) => d.status === 'changed' || d.status === 'added')
    .map((d) => d.key)
})

function onBackupFileSelected(event: Event) {
  const input = event.target as HTMLInputElement | null
  const file = input?.files?.[0]
  if (!file) return
  const reader = new FileReader()
  reader.onload = () => {
    if (typeof reader.result === 'string') {
      restoreBundleJson.value = reader.result
    }
  }
  reader.readAsText(file)
}

async function handleInspectBackup() {
  if (!restoreBundleJson.value.trim() || !restorePassphrase.value) return
  await inspectPreferenceBackup(restoreBundleJson.value, restorePassphrase.value)
}

function toggleRestoreKey(key: string) {
  if (selectedRestoreKeys.value.includes(key)) {
    selectedRestoreKeys.value = selectedRestoreKeys.value.filter((k) => k !== key)
  } else {
    selectedRestoreKeys.value = [...selectedRestoreKeys.value, key]
  }
}

function selectAllChangedKeys() {
  if (!inspectedBackup.value) return
  selectedRestoreKeys.value = inspectedBackup.value.diffs
    .filter((d) => d.status === 'changed' || d.status === 'added')
    .map((d) => d.key)
}

function clearRestoreSelection() {
  selectedRestoreKeys.value = []
}

function openRestoreConfirmation() {
  if (!isBackupPreviewCurrent(restoreBundleJson.value, restorePassphrase.value)) {
    restoreError.value = 'stale_preview'
    return
  }
  confirmRestoreOpen.value = true
}

async function confirmSelectiveRestore() {
  const result = await restorePreferenceBackup(
    restoreBundleJson.value,
    restorePassphrase.value,
    selectedRestoreKeys.value,
  )
  confirmRestoreOpen.value = false
  if (result) {
    // Re-inspect so the diff reflects updated local values without wiping restoreResult.
    const savedResult = result
    await inspectPreferenceBackup(restoreBundleJson.value, restorePassphrase.value)
    restoreResult.value = savedResult
  }
}

function diffStatusLabel(diff: BackupSettingDiff): string {
  switch (diff.status) {
    case 'changed':
      return t('dashboard.sync.restore.statusChanged')
    case 'added':
      return t('dashboard.sync.restore.statusAdded')
    case 'unchanged':
      return t('dashboard.sync.restore.statusUnchanged')
    case 'rejected':
      return t('dashboard.sync.restore.statusRejected')
  }
}

function diffBadgeVariant(
  diff: BackupSettingDiff,
): 'primary' | 'secondary' | 'success' | 'warning' | 'error' {
  switch (diff.status) {
    case 'changed':
      return 'warning'
    case 'added':
      return 'primary'
    case 'unchanged':
      return 'secondary'
    case 'rejected':
      return 'error'
  }
}

function openSecuritySettings() {
  void router.push('/settings/security')
}

onMounted(() => {
  void loadAll()
})
</script>

<template>
  <div class="pb-10">
    <PairedWorkspaces v-if="workspaceOffer" :offer="workspaceOffer" @close="workspaceOffer = null" />
    <!-- Skeleton loader -->
    <div v-if="loading" class="animate-pulse space-y-6">
      <div>
        <div class="h-8 w-56 rounded bg-muted" />
        <div class="mt-2 h-4 w-80 rounded bg-muted/60" />
      </div>
      <div class="grid grid-cols-2 gap-3 sm:gap-4 lg:grid-cols-4">
        <div v-for="i in 4" :key="i" class="rounded-lg border border-border p-5">
          <div class="h-3 w-16 rounded bg-muted/50" />
          <div class="mt-3 h-8 w-12 rounded bg-muted" />
        </div>
      </div>
      <div class="rounded-lg border border-border p-5 space-y-3">
        <div class="h-5 w-40 rounded bg-muted" />
        <div v-for="j in 3" :key="j" class="h-10 rounded bg-muted/30" />
      </div>
    </div>

    <!-- Loaded content -->
    <template v-else>
      <!-- Header -->
      <div >
        <div class="flex flex-col gap-4 sm:flex-row sm:items-start sm:justify-between">
          <div>
            <h1 class="page-title">
              {{ t('dashboard.sync.title') }}
            </h1>
            <p class="mt-1.5 text-sm text-muted-foreground">
              {{ t('dashboard.sync.subtitle') }}
            </p>
          </div>
          <AppButton
            v-if="activeTab === 'sync'"
            :loading="syncing"
            :disabled="!isNodeRunning || replicationSuspended"
            @click="syncNow"
          >
            {{ syncing ? t('dashboard.sync.syncing') : t('dashboard.sync.syncNow') }}
          </AppButton>
        </div>

        <div class="mt-6">
          <AppTabs
            :tabs="tabs"
            :model-value="activeTab"
            @update:model-value="activeTab = $event as SyncTabKey"
          />
        </div>
      </div>

      <!-- Load / partial errors -->
      <div v-if="loadError" class="mt-6">
        <AppAlert variant="error">{{ loadError }}</AppAlert>
      </div>
      <div v-if="partialSyncError" class="mt-4">
        <AppAlert variant="warning">
          {{ t('dashboard.sync.errors.partialSyncRefresh', { detail: partialSyncError }) }}
        </AppAlert>
      </div>

      <!-- ================================================================ -->
      <!-- TAB 1: SYNC & DEVICES                                            -->
      <!-- ================================================================ -->
      <section
        v-if="activeTab === 'sync'"
        role="tabpanel"
        class="mt-6 space-y-8"
      >
        <!-- Suspended replication banner (unreadable or malformed policy/strategy) -->
        <AppAlert v-if="replicationSuspended" variant="error">
          <p class="font-medium">{{ t('dashboard.sync.suspended.title') }}</p>
          <p class="mt-0.5 text-xs opacity-90">
            {{ t('dashboard.sync.suspended.body') }}
          </p>
          <p v-if="policyError" class="mt-1 font-mono text-[0.7rem] opacity-90">
            {{ policyError }}
          </p>
          <p v-if="strategyError" class="mt-1 font-mono text-[0.7rem] opacity-90">
            {{ strategyError }}
          </p>
          <div class="mt-3 flex flex-wrap gap-2">
            <AppButton
              v-if="!categoryPolicyLoaded || policyError"
              variant="outline"
              size="xs"
              :loading="policySaving"
              @click="handleSafePauseAllCategories"
            >
              {{ t('dashboard.sync.suspended.pauseAllCategories') }}
            </AppButton>
            <AppButton
              v-if="!conflictStrategyLoaded || strategyError"
              variant="outline"
              size="xs"
              :loading="conflictSaving"
              @click="handleSafeManualConflictStrategy"
            >
              {{ t('dashboard.sync.suspended.setManualConflicts') }}
            </AppButton>
            <AppButton
              variant="ghost"
              size="xs"
              @click="refreshReviewState"
            >
              {{ t('dashboard.sync.suspended.retry') }}
            </AppButton>
          </div>
        </AppAlert>

        <!-- Offline node notice -->
        <AppAlert v-if="!isNodeRunning" variant="warning">
          <p class="font-medium">{{ t('dashboard.sync.offline.nodeStoppedTitle') }}</p>
          <p class="mt-0.5 text-xs opacity-90">
            {{ t('dashboard.sync.offline.nodeStoppedBody') }}
          </p>
        </AppAlert>

        <AppAlert v-if="syncError" variant="error">{{ syncError }}</AppAlert>

        <!-- Stats grid -->
        <div class="grid grid-cols-2 gap-3 sm:gap-4 lg:grid-cols-4">
          <div class="rounded-lg border border-border bg-card p-4 sm:p-5">
            <p class="text-xs font-medium uppercase tracking-wider text-muted-foreground">
              {{ t('dashboard.sync.stats.devices') }}
            </p>
            <p class="mt-2 text-3xl font-bold tabular-nums text-foreground">
              {{ deviceCount }}
            </p>
          </div>

          <div class="rounded-lg border border-border bg-card p-4 sm:p-5">
            <p class="text-xs font-medium uppercase tracking-wider text-muted-foreground">
              {{ t('dashboard.sync.stats.queue') }}
            </p>
            <p class="mt-2 text-3xl font-bold tabular-nums text-foreground">
              {{ queueLength }}
              <span class="text-sm font-normal text-muted-foreground">
                {{ t('dashboard.sync.stats.pending') }}
              </span>
            </p>
          </div>

          <div class="rounded-lg border border-border bg-card p-4 sm:p-5">
            <p class="text-xs font-medium uppercase tracking-wider text-muted-foreground">
              {{ t('dashboard.sync.stats.autoSync') }}
            </p>
            <div class="mt-2 flex items-center gap-3">
              <AppSwitch
                :model-value="isAutoSync"
                :label="t('dashboard.sync.stats.autoSync')"
                @update:model-value="setAutoSync"
              />
              <span class="text-lg font-semibold text-foreground">
                {{ isAutoSync ? t('dashboard.sync.stats.on') : t('dashboard.sync.stats.off') }}
              </span>
            </div>
          </div>

          <div class="rounded-lg border border-border bg-card p-4 sm:p-5">
            <p class="text-xs font-medium uppercase tracking-wider text-muted-foreground">
              {{ t('dashboard.sync.stats.lastSync') }}
            </p>
            <p class="mt-2 text-sm font-semibold text-foreground break-words">
              {{ formatDateTime(status?.last_sync, $i18n.locale) || t('dashboard.sync.stats.never') }}
            </p>
          </div>
        </div>

        <!-- Sync result & per-peer offline/error outcomes -->
        <div v-if="syncResult" class="space-y-3">
          <AppAlert :variant="offlinePeerCount > 0 ? 'warning' : 'success'">
            <p class="font-medium">{{ t('dashboard.sync.result.title') }}</p>
            <p class="mt-0.5 text-xs">
              {{
                t('dashboard.sync.result.detail', {
                  merged: syncResult.rows_merged,
                  ms: syncResult.duration_ms,
                  sent: syncResult.rows_sent,
                  received: syncResult.rows_received,
                })
              }}
            </p>
            <p v-if="offlinePeerCount > 0" class="mt-1 text-xs">
              {{ t('dashboard.sync.offline.peersUnreachable', { count: offlinePeerCount }) }}
            </p>
          </AppAlert>

          <div
            v-if="syncResult.peer_outcomes?.length"
            class="grid gap-2 sm:grid-cols-2"
          >
            <div
              v-for="peer in syncResult.peer_outcomes"
              :key="peer.device_id"
              class="flex items-center justify-between gap-3 rounded-lg border border-border bg-card px-4 py-3 text-xs"
            >
              <div class="min-w-0">
                <p class="truncate font-medium text-foreground">
                  {{ peer.device_name ?? peer.device_id }}
                </p>
                <p v-if="peer.error" class="mt-0.5 truncate text-muted-foreground">
                  {{ peer.error }}
                </p>
              </div>
              <AppBadge
                :variant="
                  peer.status === 'synced'
                    ? 'success'
                    : peer.status === 'offline'
                      ? 'warning'
                      : 'error'
                "
              >
                {{
                  peer.status === 'synced'
                    ? t('dashboard.sync.offline.peerStatusSynced')
                    : peer.status === 'offline'
                      ? t('dashboard.sync.offline.peerStatusOffline')
                      : t('dashboard.sync.offline.peerStatusError')
                }}
              </AppBadge>
            </div>
          </div>
        </div>

        <!-- Durable restored preferences held locally pending explicit sync review -->
        <div
          v-if="restoredHolds.length > 0 || holdError || lastReleasedCount"
          class="rounded-lg border border-border bg-card p-5 space-y-4"
        >
          <div>
            <h2 class="text-sm font-semibold uppercase tracking-wider text-muted-foreground">
              {{ t('dashboard.sync.holds.heading', { count: restoredHolds.length }) }}
            </h2>
            <p class="mt-1 text-xs text-muted-foreground">
              {{ t('dashboard.sync.holds.subtitle') }}
            </p>
          </div>

          <AppAlert v-if="holdError" variant="error">
            <p>{{ holdStale ? t('dashboard.sync.holds.staleNotice') : holdError }}</p>
            <p v-if="holdStale" class="mt-0.5 font-mono text-[0.7rem] opacity-90">
              {{ holdError }}
            </p>
            <div class="mt-2">
              <AppButton variant="outline" size="xs" @click="refreshReviewState">
                {{ t('dashboard.sync.holds.refreshAction') }}
              </AppButton>
            </div>
          </AppAlert>
          <AppAlert v-if="lastReleasedCount" variant="success">
            {{ t('dashboard.sync.holds.releasedNotice', { count: lastReleasedCount }) }}
          </AppAlert>

          <template v-if="restoredHolds.length > 0">
            <div class="flex flex-wrap items-center gap-2">
              <AppButton variant="outline" size="xs" @click="selectAllHeldKeys">
                {{ t('dashboard.sync.holds.selectAll') }}
              </AppButton>
              <AppButton variant="ghost" size="xs" @click="clearHoldSelection">
                {{ t('dashboard.sync.holds.clearSelection') }}
              </AppButton>
              <AppButton
                variant="primary"
                size="xs"
                :loading="releasingHolds"
                :disabled="selectedHoldKeys.length === 0"
                @click="askReleaseKeys(selectedHoldKeys)"
              >
                {{
                  releasingHolds
                    ? t('dashboard.sync.holds.releasing')
                    : t('dashboard.sync.holds.releaseSelected', { count: selectedHoldKeys.length })
                }}
              </AppButton>
            </div>

            <div class="divide-y divide-border/50 rounded-lg border border-border bg-background">
              <div
                v-for="hold in restoredHolds"
                :key="hold.key"
                class="flex flex-col gap-3 p-3 text-xs sm:flex-row sm:items-center sm:justify-between"
              >
                <div class="flex items-start gap-3 min-w-0">
                  <input
                    type="checkbox"
                    :checked="selectedHoldKeys.includes(hold.key)"
                    :aria-label="hold.label"
                    class="mt-0.5 h-4 w-4 rounded border-border accent-primary"
                    @change="toggleHoldKey(hold.key)"
                  />
                  <div class="min-w-0">
                    <div class="flex flex-wrap items-center gap-2">
                      <span class="font-medium text-foreground">{{ hold.label }}</span>
                      <AppBadge variant="warning">{{ t('dashboard.sync.holds.badge') }}</AppBadge>
                      <AppBadge v-if="hold.is_default" variant="secondary">
                        {{ t('dashboard.sync.holds.resetToDefault') }}
                      </AppBadge>
                      <AppBadge
                        v-else-if="hold.current_value !== hold.restored_value"
                        variant="primary"
                      >
                        {{ t('dashboard.sync.holds.changedSinceRestore') }}
                      </AppBadge>
                    </div>
                    <p class="font-mono text-[0.7rem] text-foreground">
                      {{ t('dashboard.sync.holds.currentValue') }}: {{ hold.key }} = {{ hold.current_value }}
                    </p>
                    <p
                      v-if="hold.current_value !== hold.restored_value"
                      class="font-mono text-[0.7rem] text-muted-foreground"
                    >
                      {{ t('dashboard.sync.holds.restoredValue') }}: {{ hold.restored_value }}
                    </p>
                    <p class="text-[0.7rem] text-muted-foreground">
                      {{ t('dashboard.sync.holds.heldAt', { time: hold.held_at }) }}
                    </p>
                  </div>
                </div>
                <AppButton
                  variant="outline"
                  size="xs"
                  :disabled="releasingHolds"
                  @click="askReleaseKeys([hold.key])"
                >
                  {{ t('dashboard.sync.holds.releaseOne') }}
                </AppButton>
              </div>
            </div>
          </template>
        </div>

        <!-- Per-profile category sync controls -->
        <div class="rounded-lg border border-border bg-card p-5 space-y-4">
          <div>
            <h2 class="text-sm font-semibold uppercase tracking-wider text-muted-foreground">
              {{ t('dashboard.sync.categories.heading') }}
            </h2>
            <p class="mt-1 text-xs text-muted-foreground">
              {{ t('dashboard.sync.categories.subtitle') }}
            </p>
          </div>

          <AppAlert v-if="policyError" variant="warning">{{ policyError }}</AppAlert>

          <div class="divide-y divide-border/50">
            <div
              v-for="cat in SYNC_CATEGORY_IDS"
              :key="cat"
              class="flex items-center justify-between gap-4 py-3"
            >
              <div class="min-w-0">
                <p class="text-sm font-medium text-foreground">
                  {{ t(`dashboard.sync.categories.${cat}.label`) }}
                </p>
                <p class="text-xs text-muted-foreground">
                  {{ t(`dashboard.sync.categories.${cat}.desc`) }}
                </p>
              </div>
              <AppSwitch
                :model-value="categoryPolicy[cat]"
                :disabled="policySaving || !categoryPolicyLoaded"
                :label="t(`dashboard.sync.categories.${cat}.label`)"
                @update:model-value="toggleCategory(cat, $event)"
              />
            </div>
          </div>

          <p class="text-xs text-muted-foreground border-t border-border/50 pt-3">
            {{ t('dashboard.sync.categories.neverSynced') }}
          </p>
        </div>

        <!-- Conflict handling -->
        <div class="rounded-lg border border-border bg-card p-5 space-y-4">
          <div>
            <h2 class="text-sm font-semibold uppercase tracking-wider text-muted-foreground">
              {{ t('dashboard.sync.conflicts.heading') }}
            </h2>
            <p class="mt-1 text-xs text-muted-foreground">
              {{ t('dashboard.sync.conflicts.subtitle') }}
            </p>
          </div>

          <AppAlert v-if="strategyError" variant="error">{{ strategyError }}</AppAlert>
          <AppAlert v-if="conflictError" variant="warning">
            <p>{{ conflictStale ? t('dashboard.sync.conflicts.staleNotice') : conflictError }}</p>
            <p v-if="conflictStale" class="mt-0.5 font-mono text-[0.7rem] opacity-90">
              {{ conflictError }}
            </p>
            <div class="mt-2">
              <AppButton variant="outline" size="xs" @click="refreshReviewState">
                {{ t('dashboard.sync.conflicts.refreshAction') }}
              </AppButton>
            </div>
          </AppAlert>

          <div>
            <label
              for="sync-conflict-strategy"
              class="block text-xs font-medium text-muted-foreground mb-1.5"
            >
              {{ t('dashboard.sync.conflicts.strategyLabel') }}
            </label>
            <div
              id="sync-conflict-strategy"
              role="radiogroup"
              :aria-label="t('dashboard.sync.conflicts.strategyLabel')"
              class="grid gap-2 sm:grid-cols-2"
            >
              <button
                v-for="strat in SYNC_CONFLICT_STRATEGIES"
                :key="strat"
                type="button"
                role="radio"
                :aria-checked="conflictStrategyLoaded && conflictStrategy === strat"
                :disabled="conflictSaving || !conflictStrategyLoaded"
                class="pressable selection-indicator rounded-lg border p-3 text-left transition-colors duration-(--duration-base) focus:outline-none focus-visible:ring-2 focus-visible:ring-primary"
                :class="
                  conflictStrategyLoaded && conflictStrategy === strat
                    ? 'border-primary bg-primary/5'
                    : 'border-border bg-background hover:border-border/80'
                "
                @click="updateConflictStrategy(strat as SyncConflictStrategy)"
              >
                <p class="text-sm font-medium text-foreground">
                  {{ t(`dashboard.sync.conflicts.${strat}.label`) }}
                </p>
                <p class="mt-0.5 text-xs text-muted-foreground">
                  {{ t(`dashboard.sync.conflicts.${strat}.desc`) }}
                </p>
              </button>
            </div>
          </div>

          <!-- Pending conflicts list -->
          <div class="border-t border-border/50 pt-4 space-y-3">
            <h3 class="text-xs font-semibold uppercase tracking-wider text-muted-foreground">
              {{ t('dashboard.sync.conflicts.pendingHeading', { count: conflicts.length }) }}
            </h3>
            <p v-if="conflicts.length === 0" class="text-xs text-muted-foreground">
              {{ t('dashboard.sync.conflicts.none') }}
            </p>
            <div v-else class="space-y-3">
              <div
                v-for="conflict in conflicts"
                :key="conflict.key"
                class="rounded-lg border border-border bg-background p-4 space-y-3"
              >
                <div class="flex flex-wrap items-center justify-between gap-2">
                  <div>
                    <p class="text-sm font-medium text-foreground">{{ conflict.label }}</p>
                    <p class="font-mono text-xs text-muted-foreground">{{ conflict.key }}</p>
                  </div>
                  <div class="flex flex-wrap items-center gap-2">
                    <AppBadge v-if="conflict.relaxes_restriction" variant="error">
                      {{ t('dashboard.sync.conflicts.relaxesRestrictionBadge') }}
                    </AppBadge>
                    <AppBadge variant="warning">
                      {{ t(`dashboard.sync.categories.${conflict.category}.label`) }}
                    </AppBadge>
                  </div>
                </div>

                <div class="grid gap-3 sm:grid-cols-2 text-xs">
                  <div class="rounded-md border border-border bg-card p-3">
                    <p class="font-medium text-muted-foreground">
                      {{ t('dashboard.sync.conflicts.localValue') }}
                    </p>
                    <p class="mt-1 font-mono text-foreground break-all">
                      {{ conflict.local_value }}
                    </p>
                    <p class="mt-1 text-[0.7rem] text-muted-foreground">
                      {{ conflict.local_updated_at }}
                    </p>
                  </div>
                  <div class="rounded-md border border-border bg-card p-3">
                    <p class="font-medium text-muted-foreground">
                      {{ t('dashboard.sync.conflicts.remoteValue') }}
                    </p>
                    <p class="mt-1 font-mono text-foreground break-all">
                      {{ conflict.remote_value }}
                    </p>
                    <p class="mt-1 text-[0.7rem] text-muted-foreground">
                      {{ conflict.remote_updated_at }}
                    </p>
                  </div>
                </div>

                <div class="flex flex-wrap justify-end gap-2">
                  <AppButton
                    variant="outline"
                    size="sm"
                    :disabled="conflictSaving"
                    @click="resolveConflict(conflict, 'keep_local')"
                  >
                    {{ t('dashboard.sync.conflicts.keepLocalAction') }}
                  </AppButton>
                  <AppButton
                    variant="primary"
                    size="sm"
                    :disabled="conflictSaving"
                    @click="resolveConflict(conflict, 'apply_remote')"
                  >
                    {{ t('dashboard.sync.conflicts.applyRemoteAction') }}
                  </AppButton>
                </div>
              </div>
            </div>
          </div>
        </div>

        <!-- This device card -->
        <div class="rounded-lg border border-border bg-card p-5">
          <h2 class="text-sm font-semibold uppercase tracking-wider text-muted-foreground mb-4">
            {{ t('dashboard.sync.device.heading') }}
          </h2>

          <div class="divide-y divide-border/50">
            <div class="flex flex-col gap-2 py-2.5 sm:flex-row sm:items-center sm:justify-between">
              <span class="text-sm text-muted-foreground">{{ t('dashboard.sync.device.name') }}</span>
              <div v-if="editingDeviceName" class="flex flex-wrap items-center gap-2">
                <AppInput
                  v-model="deviceNameInput"
                  :placeholder="t('dashboard.sync.device.namePlaceholder')"
                />
                <AppButton size="sm" :loading="savingDeviceName" @click="saveDeviceName">
                  {{ t('dashboard.sync.device.saveName') }}
                </AppButton>
                <AppButton variant="ghost" size="sm" @click="editingDeviceName = false">
                  {{ t('common.actions.cancel') }}
                </AppButton>
              </div>
              <div v-else class="flex items-center gap-3">
                <span class="text-sm font-medium text-foreground">
                  {{ device?.device_name || t('dashboard.sync.device.unnamed') }}
                </span>
                <AppButton variant="outline" size="xs" @click="startRenameDevice">
                  {{ t('dashboard.sync.device.rename') }}
                </AppButton>
              </div>
            </div>

            <div class="flex items-center justify-between py-2.5">
              <span class="text-sm text-muted-foreground">{{ t('dashboard.sync.device.platform') }}</span>
              <span class="text-sm text-foreground">
                {{ device?.platform ?? t('dashboard.sync.device.unknown') }}
              </span>
            </div>

            <details class="py-2.5">
              <summary class="cursor-pointer text-sm text-muted-foreground">
                {{ t('common.advanced.toggle') }}
              </summary>
              <div class="mt-2 flex items-center justify-between gap-2">
                <span class="text-sm text-muted-foreground">{{ t('dashboard.sync.device.id') }}</span>
                <span class="font-mono text-xs text-foreground select-all break-all">
                  {{ device?.id ?? '…' }}
                </span>
              </div>
            </details>
          </div>
        </div>

        <!-- Pair a device -->
        <div>
          <h2 class="text-sm font-semibold uppercase tracking-wider text-muted-foreground mb-4">
            {{ t('dashboard.sync.pair.heading') }}
          </h2>
          <div class="grid gap-4 lg:grid-cols-2">
            <!-- Generate -->
            <div class="rounded-lg border border-border bg-card p-5">
              <p class="text-sm font-medium text-foreground">{{ t('dashboard.sync.pair.generateTitle') }}</p>
              <p class="mt-1 text-xs text-muted-foreground">
                {{ t('dashboard.sync.pair.generateBody') }}
              </p>
              <div class="mt-3">
                <AppButton
                  :loading="generatingCode"
                  :disabled="!isNodeRunning"
                  @click="handleGenerateCode"
                >
                  {{ generatingCode ? t('dashboard.sync.pair.generating') : t('dashboard.sync.pair.generate') }}
                </AppButton>
              </div>
              <div v-if="generatedCode" class="mt-3 flex items-center gap-2">
                <code class="flex-1 min-w-0 truncate rounded-md bg-muted/30 px-3 py-2 font-mono text-xs text-foreground select-all">
                  {{ generatedCode }}
                </code>
                <AppButton variant="outline" size="sm" @click="handleCopyCode">
                  {{ copiedCode ? t('common.actions.copied') : t('common.actions.copy') }}
                </AppButton>
              </div>
            </div>

            <!-- Accept -->
            <div class="rounded-lg border border-border bg-card p-5">
              <p class="text-sm font-medium text-foreground">{{ t('dashboard.sync.pair.enterTitle') }}</p>
              <p class="mt-1 text-xs text-muted-foreground">
                {{ t('dashboard.sync.pair.enterBody') }}
              </p>
              <div class="mt-3 flex flex-col gap-2 sm:flex-row sm:items-center">
                <div class="flex-1 min-w-0">
                  <AppInput
                    v-model="codeInput"
                    :placeholder="t('dashboard.sync.pair.codePlaceholder')"
                    @keyup.enter="handleAcceptCode"
                  />
                </div>
                <AppButton
                  :loading="accepting"
                  :disabled="!isNodeRunning || !codeInput.trim()"
                  @click="handleAcceptCode"
                >
                  {{ accepting ? t('dashboard.sync.pair.pairing') : t('dashboard.sync.pair.pair') }}
                </AppButton>
              </div>
            </div>
          </div>
          <AppAlert v-if="pairingError" variant="error" class="mt-3">
            {{ pairingError }}
          </AppAlert>
        </div>

        <!-- Paired devices -->
        <div>
          <h2 class="text-sm font-semibold uppercase tracking-wider text-muted-foreground mb-4">
            {{ t('dashboard.sync.paired.heading') }}
          </h2>

          <EmptyState illustration="network"
            v-if="!status?.devices?.length"
            :title="t('dashboard.sync.paired.emptyTitle')"
            :description="t('dashboard.sync.paired.emptyBody')"
          />

          <div v-else class="grid gap-3 sm:grid-cols-2">
            <div
              v-for="d in status.devices"
              :key="d.device_id"
              class="rounded-lg border border-border bg-card p-4"
            >
              <div class="flex items-start justify-between gap-3">
                <div class="min-w-0">
                  <p class="truncate text-sm font-medium text-foreground">
                    {{ d.device_name ?? d.device_id }}
                  </p>
                  <p class="mt-0.5 text-xs text-muted-foreground">
                    {{ t('dashboard.sync.paired.tables', { count: d.tables_synced }, d.tables_synced) }}
                    <template v-if="d.last_synced">
                      {{ t('dashboard.sync.paired.last', { time: formatDateTime(d.last_synced, $i18n.locale) }) }}
                    </template>
                  </p>
                </div>
                <div class="flex items-center gap-2 shrink-0">
                  <span class="flex items-center gap-1.5">
                    <span
                      class="h-2 w-2 rounded-full"
                      :class="d.is_online ? 'bg-emerald-500' : 'bg-muted-foreground/30'"
                    />
                    <span class="text-xs text-muted-foreground">
                      {{ d.is_online ? t('dashboard.sync.device.online') : t('common.status.offline') }}
                    </span>
                  </span>
                  <AppButton
                    variant="ghost"
                    size="xs"
                    @click="askRemoveDevice(d.device_id, d.device_name)"
                  >
                    {{ t('dashboard.sync.device.remove') }}
                  </AppButton>
                </div>
              </div>
            </div>
          </div>
        </div>

        <!-- Sync history -->
        <div>
          <h2 class="text-sm font-semibold uppercase tracking-wider text-muted-foreground mb-4">
            {{ t('dashboard.sync.history.heading') }}
          </h2>

          <EmptyState
            v-if="history.length === 0"
            :title="t('dashboard.sync.history.emptyTitle')"
            :description="t('dashboard.sync.history.emptyBody')"
          />

          <div v-else class="space-y-2">
            <div
              v-for="(entry, i) in history.slice(0, 20)"
              :key="i"
              class="rounded-lg bg-muted/15 px-4 py-3"
            >
              <div class="flex items-center justify-between gap-4">
                <div class="flex items-center gap-3 min-w-0">
                  <span class="text-sm font-semibold text-foreground truncate">
                    {{ entry.device_name ?? entry.device_id }}
                  </span>
                  <AppBadge variant="secondary">{{ entry.direction }}</AppBadge>
                </div>
                <div class="flex items-center gap-3 shrink-0 text-xs text-muted-foreground">
                  <span class="tabular-nums">{{ entry.rows_sent }}&uarr;</span>
                  <span class="tabular-nums">{{ entry.rows_received }}&darr;</span>
                  <span class="hidden sm:inline">&middot;</span>
                  <span class="hidden sm:inline">{{ entry.synced_at }}</span>
                </div>
              </div>
              <p class="mt-0.5 text-xs text-muted-foreground sm:hidden">
                {{ entry.synced_at }}
              </p>
            </div>
          </div>
        </div>
      </section>

      <!-- ================================================================ -->
      <!-- TAB 2: ENCRYPTED PREFERENCE BACKUP & SELECTIVE RESTORE           -->
      <!-- ================================================================ -->
      <section
        v-else-if="activeTab === 'backup'"
        role="tabpanel"
        class="mt-6 space-y-8"
      >
        <AppAlert variant="info">
          {{ t('dashboard.sync.backup.scopeAlert') }}
        </AppAlert>

        <!-- Durable local holds banner on backup tab -->
        <div
          v-if="restoredHolds.length > 0"
          class="rounded-lg border border-border bg-card p-5 space-y-3"
        >
          <div class="flex flex-wrap items-center justify-between gap-2">
            <div>
              <h2 class="text-sm font-semibold uppercase tracking-wider text-muted-foreground">
                {{ t('dashboard.sync.holds.heading', { count: restoredHolds.length }) }}
              </h2>
              <p class="mt-1 text-xs text-muted-foreground">
                {{ t('dashboard.sync.holds.subtitle') }}
              </p>
            </div>
            <AppButton
              variant="outline"
              size="sm"
              :loading="releasingHolds"
              @click="askReleaseKeys(restoredHolds.map((h) => h.key))"
            >
              {{ t('dashboard.sync.holds.releaseSelected', { count: restoredHolds.length }) }}
            </AppButton>
          </div>
          <AppAlert v-if="holdError" variant="error">
            <p>{{ holdStale ? t('dashboard.sync.holds.staleNotice') : holdError }}</p>
            <p v-if="holdStale" class="mt-0.5 font-mono text-[0.7rem] opacity-90">
              {{ holdError }}
            </p>
            <div class="mt-2">
              <AppButton variant="outline" size="xs" @click="refreshReviewState">
                {{ t('dashboard.sync.holds.refreshAction') }}
              </AppButton>
            </div>
          </AppAlert>
        </div>

        <!-- Export encrypted backup -->
        <div class="rounded-lg border border-border bg-card p-5 space-y-4">
          <div>
            <h2 class="text-sm font-semibold uppercase tracking-wider text-muted-foreground">
              {{ t('dashboard.sync.backup.exportHeading') }}
            </h2>
            <p class="mt-1 text-xs text-muted-foreground">
              {{ t('dashboard.sync.backup.subtitle') }}
            </p>
          </div>

          <!-- Category selection -->
          <div>
            <p class="text-xs font-medium text-muted-foreground mb-2">
              {{ t('dashboard.sync.backup.selectCategories') }}
            </p>
            <div class="grid gap-2 sm:grid-cols-2">
              <label
                v-for="cat in SYNC_CATEGORY_IDS"
                :key="cat"
                class="flex items-center gap-2.5 rounded-md border border-border bg-background px-3 py-2 text-sm cursor-pointer"
              >
                <input
                  type="checkbox"
                  :checked="exportCategories.includes(cat)"
                  class="h-4 w-4 rounded border-border accent-primary"
                  @change="toggleExportCategory(cat)"
                />
                <span class="text-foreground">
                  {{ t(`dashboard.sync.categories.${cat}.label`) }}
                </span>
              </label>
            </div>
          </div>

          <div class="grid gap-4 sm:grid-cols-2">
            <AppInput
              v-model="exportPassphrase"
              type="password"
              autocomplete="new-password"
              :label="t('dashboard.sync.backup.passphraseLabel')"
              :placeholder="t('dashboard.sync.backup.passphrasePlaceholder')"
            />
            <AppInput
              v-model="exportPassphraseConfirm"
              type="password"
              autocomplete="new-password"
              :label="t('dashboard.sync.backup.confirmPassphraseLabel')"
              :placeholder="t('dashboard.sync.backup.confirmPassphrasePlaceholder')"
            />
          </div>

          <AppAlert v-if="exportValidationError || exportError" variant="error">
            {{ exportValidationError ?? exportError }}
          </AppAlert>

          <div class="flex flex-wrap items-center gap-3">
            <AppButton
              :loading="exportingBackup"
              :disabled="exportCategories.length === 0"
              @click="handleExportBackup"
            >
              {{
                exportingBackup
                  ? t('dashboard.sync.backup.exporting')
                  : t('dashboard.sync.backup.exportAction')
              }}
            </AppButton>
          </div>

          <div v-if="exportedBackup" class="space-y-3 border-t border-border/50 pt-4">
            <AppAlert variant="success">
              {{
                t('dashboard.sync.backup.exportedSummary', {
                  count: exportedBackup.setting_count,
                  cipher: exportedBackup.cipher,
                  kdf: exportedBackup.kdf,
                  excluded: exportedBackup.excluded_classes.join(', '),
                })
              }}
            </AppAlert>
            <div class="flex flex-wrap gap-2">
              <AppButton variant="primary" size="sm" @click="downloadExportedBackup">
                {{ t('dashboard.sync.backup.downloadAction') }}
              </AppButton>
              <AppButton variant="outline" size="sm" @click="copyExportedBackup">
                {{ copiedBundle ? t('common.actions.copied') : t('dashboard.sync.backup.copyAction') }}
              </AppButton>
            </div>
          </div>
        </div>

        <!-- Verify & Selective Restore -->
        <div class="rounded-lg border border-border bg-card p-5 space-y-4">
          <div>
            <h2 class="text-sm font-semibold uppercase tracking-wider text-muted-foreground">
              {{ t('dashboard.sync.restore.heading') }}
            </h2>
            <p class="mt-1 text-xs text-muted-foreground">
              {{ t('dashboard.sync.restore.subtitle') }}
            </p>
          </div>

          <div class="flex flex-wrap items-center gap-3">
            <label class="btn btn-outline btn-sm cursor-pointer">
              {{ t('dashboard.sync.restore.loadFile') }}
              <input
                type="file"
                accept=".json,application/json"
                class="sr-only"
                @change="onBackupFileSelected"
              />
            </label>
          </div>

          <AppTextarea
            v-model="restoreBundleJson"
            :rows="5"
            :label="t('dashboard.sync.restore.bundleLabel')"
            :placeholder="t('dashboard.sync.restore.bundlePlaceholder')"
          />

          <div class="max-w-md">
            <AppInput
              v-model="restorePassphrase"
              type="password"
              autocomplete="current-password"
              :label="t('dashboard.sync.restore.passphraseLabel')"
              :placeholder="t('dashboard.sync.backup.passphrasePlaceholder')"
              @keyup.enter="handleInspectBackup"
            />
          </div>

          <AppAlert v-if="inspectError" variant="error">{{ inspectError }}</AppAlert>
          <AppAlert v-if="displayedRestoreError" variant="error">{{ displayedRestoreError }}</AppAlert>

          <AppButton
            :loading="inspectingBackup"
            :disabled="!restoreBundleJson.trim() || !restorePassphrase"
            @click="handleInspectBackup"
          >
            {{
              inspectingBackup
                ? t('dashboard.sync.restore.verifying')
                : t('dashboard.sync.restore.verifyAction')
            }}
          </AppButton>

          <!-- Verified diff preview -->
          <div v-if="inspectedBackup" class="space-y-4 border-t border-border/50 pt-4">
            <div class="flex flex-wrap items-center justify-between gap-2">
              <div class="flex flex-wrap items-center gap-2">
                <AppBadge variant="success">
                  {{
                    t('dashboard.sync.restore.verifiedBadge', {
                      cipher: inspectedBackup.cipher,
                      kdf: inspectedBackup.kdf,
                    })
                  }}
                </AppBadge>
                <span class="text-xs text-muted-foreground">
                  {{ t('dashboard.sync.restore.createdAt', { time: inspectedBackup.created_at }) }}
                </span>
              </div>
              <span class="text-xs text-muted-foreground">
                {{
                  t('dashboard.sync.restore.summary', {
                    changed: inspectedBackup.changed_count,
                    unchanged: inspectedBackup.unchanged_count,
                    rejected: inspectedBackup.rejected_count,
                  })
                }}
              </span>
            </div>

            <div class="flex flex-wrap items-center gap-2">
              <AppButton variant="outline" size="xs" @click="selectAllChangedKeys">
                {{ t('dashboard.sync.restore.selectChanged') }}
              </AppButton>
              <AppButton variant="ghost" size="xs" @click="clearRestoreSelection">
                {{ t('dashboard.sync.restore.selectNone') }}
              </AppButton>
            </div>

            <div class="divide-y divide-border/50 rounded-lg border border-border bg-background">
              <div
                v-for="diff in inspectedBackup.diffs"
                :key="diff.key"
                class="flex items-start gap-3 p-3 text-xs"
              >
                <input
                  type="checkbox"
                  :disabled="diff.status === 'rejected'"
                  :checked="selectedRestoreKeys.includes(diff.key)"
                  :aria-label="diff.label"
                  class="mt-0.5 h-4 w-4 rounded border-border accent-primary disabled:opacity-40"
                  @change="toggleRestoreKey(diff.key)"
                />
                <div class="min-w-0 flex-1 space-y-1">
                  <div class="flex flex-wrap items-center justify-between gap-2">
                    <span class="font-medium text-foreground">{{ diff.label }}</span>
                    <AppBadge :variant="diffBadgeVariant(diff)">
                      {{ diffStatusLabel(diff) }}
                    </AppBadge>
                  </div>
                  <p class="font-mono text-[0.7rem] text-muted-foreground">{{ diff.key }}</p>
                  <p v-if="diff.reject_reason" class="text-error">
                    {{ diff.reject_reason }}
                  </p>
                  <div v-else class="grid gap-2 sm:grid-cols-2 pt-1">
                    <div class="rounded bg-muted/20 px-2 py-1">
                      <span class="text-muted-foreground">
                        {{ t('dashboard.sync.restore.currentLabel') }}:
                      </span>
                      <span class="font-mono text-foreground break-all ml-1">
                        {{ diff.current_value }}
                      </span>
                    </div>
                    <div class="rounded bg-muted/20 px-2 py-1">
                      <span class="text-muted-foreground">
                        {{ t('dashboard.sync.restore.backupLabel') }}:
                      </span>
                      <span class="font-mono text-foreground break-all ml-1">
                        {{ diff.backup_value }}
                      </span>
                    </div>
                  </div>
                </div>
              </div>
            </div>

            <AppAlert
              v-if="restoreResult"
              :variant="restoreResult.rejected_keys.length > 0 ? 'warning' : 'success'"
            >
              {{
                restoreResult.rejected_keys.length > 0
                  ? t('dashboard.sync.restore.donePartialSummary', {
                      applied: restoreResult.applied_keys.length,
                      held: restoreResult.held_keys.length,
                      skipped: restoreResult.skipped_keys.length,
                      rejected: restoreResult.rejected_keys.length,
                    })
                  : t('dashboard.sync.restore.doneSummary', {
                      applied: restoreResult.applied_keys.length,
                      held: restoreResult.held_keys.length,
                      skipped: restoreResult.skipped_keys.length,
                    })
              }}
            </AppAlert>

            <AppButton
              variant="primary"
              :loading="restoringBackup"
              :disabled="selectedRestoreKeys.length === 0"
              @click="openRestoreConfirmation"
            >
              {{
                restoringBackup
                  ? t('dashboard.sync.restore.restoring')
                  : t('dashboard.sync.restore.restoreAction', { count: selectedRestoreKeys.length })
              }}
            </AppButton>
          </div>
        </div>
      </section>

      <!-- ================================================================ -->
      <!-- TAB 3: SEPARATE ACCOUNT RECOVERY                                 -->
      <!-- ================================================================ -->
      <section
        v-else
        role="tabpanel"
        class="mt-6 space-y-6"
      >
        <div class="rounded-lg border border-border bg-card p-6 space-y-4">
          <div>
            <h2 class="text-base font-semibold text-foreground">
              {{ t('dashboard.sync.recovery.heading') }}
            </h2>
            <p class="mt-1 text-sm text-muted-foreground">
              {{ t('dashboard.sync.recovery.subtitle') }}
            </p>
          </div>

          <div class="rounded-lg border border-border bg-background p-4 space-y-2 text-xs text-muted-foreground">
            <p class="font-semibold text-foreground">
              {{ t('dashboard.sync.recovery.boundaryTitle') }}
            </p>
            <p>{{ t('dashboard.sync.recovery.prefBackupCovers') }}</p>
            <p>{{ t('dashboard.sync.recovery.accountRecoveryCovers') }}</p>
          </div>

          <AppAlert variant="warning">
            {{ t('dashboard.sync.recovery.noCloudClaim') }}
          </AppAlert>

          <div>
            <AppButton variant="primary" @click="openSecuritySettings">
              {{ t('dashboard.sync.recovery.openSecuritySettings') }}
            </AppButton>
          </div>
        </div>
      </section>
    </template>

    <!-- Remove paired device confirmation -->
    <ConfirmDialog
      :open="pendingRemoveDevice !== null"
      :title="t('dashboard.sync.device.removeConfirmTitle')"
      :message="
        pendingRemoveDevice
          ? t('dashboard.sync.device.removeConfirmBody', { name: pendingRemoveDevice.name })
          : ''
      "
      :confirm-label="t('dashboard.sync.device.removeConfirmAction')"
      confirm-variant="danger"
      :loading="removingDevice"
      @confirm="confirmRemoveDevice"
      @cancel="pendingRemoveDevice = null"
    />

    <!-- Selective restore confirmation -->
    <ConfirmDialog
      :open="confirmRestoreOpen"
      :title="t('dashboard.sync.restore.confirmTitle')"
      :message="t('dashboard.sync.restore.confirmBody', { count: selectedRestoreKeys.length })"
      :confirm-label="t('dashboard.sync.restore.confirmAction')"
      :loading="restoringBackup"
      @confirm="confirmSelectiveRestore"
      @cancel="confirmRestoreOpen = false"
    />

    <!-- Explicit release of locally-held restored preferences -->
    <ConfirmDialog
      :open="pendingReleaseApprovals !== null"
      :title="t('dashboard.sync.holds.confirmTitle')"
      :message="
        pendingReleaseApprovals
          ? t('dashboard.sync.holds.confirmBody', { count: pendingReleaseApprovals.length })
          : ''
      "
      :confirm-label="t('dashboard.sync.holds.confirmAction')"
      :loading="releasingHolds"
      @confirm="confirmReleaseHolds"
      @cancel="pendingReleaseApprovals = null"
    />
  </div>
</template>
