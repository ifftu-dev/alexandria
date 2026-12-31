import { computed, readonly, ref } from 'vue'

import type {
  AccountRole,
  Avatar,
  CreateProfileResponse,
  Identity,
  ProfileSummary,
  ProfileUnlockMode,
  UnlockProfileResponse,
  WalletInfo,
} from '@/types'

import { useLocalApi } from './useLocalApi'
import { setProfileSessionToken } from './profileSession'
import { reportStartupStage } from './appStartup'
import { clearBiometricVaultPassword } from './useBiometricVault'
import { errorMessage } from '@/utils/errorMessage'

const { invoke } = useLocalApi()

// Module-level singleton state — mirrors the backend ProfileManager.
const profiles = ref<ProfileSummary[]>([])
const activeProfileId = ref<string | null>(null)
const activeWallet = ref<WalletInfo | null>(null)
const activeIdentity = ref<Identity | null>(null)
const loading = ref(false)
const initialized = ref(false)
// Why the backend refused the profile data on disk, while it still does.
const incompatibleData = ref<string | null>(null)
const lockState = ref<'idle' | 'locking' | 'failed'>('idle')
const lockError = ref<string | null>(null)
const isLockBlocked = computed(() => lockState.value !== 'idle')
let profileGeneration = 0
let activation: Promise<unknown> | null = null
let lockOperation: Promise<void> | null = null

function requireCurrentGeneration(generation: number): void {
  if (generation !== profileGeneration || isLockBlocked.value) {
    throw new Error('Profile activation was cancelled by locking')
  }
}

async function refreshSessionToken(generation: number): Promise<void> {
  const token = await invoke<string | null>('get_profile_session_token')
  requireCurrentGeneration(generation)
  if (!token) throw new Error('Profile session is not active')
  setProfileSessionToken(token)
}

function runActivation<T>(operation: (generation: number) => Promise<T>): Promise<T> {
  if (isLockBlocked.value) return Promise.reject(new Error('Finish locking before unlocking a profile'))
  if (activation) return Promise.reject(new Error('A profile is already being unlocked'))
  if (activeProfileId.value) return Promise.reject(new Error('Lock the current profile before opening another'))
  const generation = profileGeneration
  const result = operation(generation).catch(async (error: unknown) => {
    if (generation === profileGeneration && !isLockBlocked.value) {
      const cleanupRequired = await invoke<boolean>('get_profile_cleanup_required').catch(() => true)
      if (cleanupRequired && generation === profileGeneration && !isLockBlocked.value) {
        profileGeneration++
        setProfileSessionToken(null)
        activeProfileId.value = null
        activeWallet.value = null
        activeIdentity.value = null
        lockError.value = 'Profile cleanup did not finish'
        lockState.value = 'failed'
      }
    }
    throw error
  })
  const tracked = result.finally(() => { activation = null })
  activation = tracked
  return tracked
}

const activeProfile = computed<ProfileSummary | null>(() => {
  const id = activeProfileId.value
  if (!id) return null
  return profiles.value.find((p) => p.id === id) ?? null
})

const isUnlocked = computed(() => activeProfileId.value !== null)
const displayName = computed(
  () => activeIdentity.value?.display_name ?? activeProfile.value?.display_name ?? null,
)
const stakeAddress = computed(() => activeIdentity.value?.stake_address ?? null)

async function refreshProfiles(): Promise<void> {
  profiles.value = await invoke<ProfileSummary[]>('list_profiles')
}

async function refreshActiveIdentity(): Promise<void> {
  const generation = profileGeneration
  try {
    const identity = await invoke<Identity | null>('get_profile')
    if (generation === profileGeneration && !isLockBlocked.value) activeIdentity.value = identity
  } catch {
    if (generation === profileGeneration) activeIdentity.value = null
  }
}

async function refreshActiveWallet(): Promise<void> {
  const generation = profileGeneration
  try {
    const wallet = await invoke<WalletInfo | null>('get_wallet_info')
    if (generation === profileGeneration && !isLockBlocked.value) activeWallet.value = wallet
  } catch {
    if (generation === profileGeneration) activeWallet.value = null
  }
}

async function initialize(): Promise<'incompatible' | 'onboarding' | 'picker' | 'ready'> {
  if (incompatibleData.value) return 'incompatible'
  if (initialized.value) {
    if (isUnlocked.value) return 'ready'
    return profiles.value.length === 0 ? 'onboarding' : 'picker'
  }

  loading.value = true
  const generation = profileGeneration
  try {
    reportStartupStage('profiles:incompatible')
    // A cold Android WebView can reach IPC before the app state is registered.
    // Retry only this read. Never continue startup without a successful check.
    for (const delay of [0, 100, 300, 700]) {
      if (delay) await new Promise(resolve => setTimeout(resolve, delay))
      requireCurrentGeneration(generation)
      let incompatible: string | null
      try {
        incompatible = await invoke<string | null>('get_incompatible_profile_data')
      } catch (error) {
        if (delay === 700) throw error
        continue
      }
      requireCurrentGeneration(generation)
      incompatibleData.value = incompatible
      break
    }
    if (incompatibleData.value) return 'incompatible'
    reportStartupStage('profiles:list')
    await refreshProfiles()
    reportStartupStage('profiles:cleanup')
    const cleanupRequired = await invoke<boolean>('get_profile_cleanup_required').catch(() => true)
    requireCurrentGeneration(generation)
    if (cleanupRequired) {
      activeProfileId.value = null
      setProfileSessionToken(null)
      activeWallet.value = null
      activeIdentity.value = null
      lockError.value = 'Profile cleanup did not finish'
      lockState.value = 'failed'
      initialized.value = true
      return 'picker'
    }
    reportStartupStage('profiles:active')
    const id = await invoke<string | null>('get_active_profile_id')
    requireCurrentGeneration(generation)
    activeProfileId.value = id
    if (id) {
      reportStartupStage('profiles:session')
      await refreshSessionToken(generation)
      reportStartupStage('profiles:identity')
      await Promise.all([refreshActiveIdentity(), refreshActiveWallet()])
    }
    requireCurrentGeneration(generation)
    initialized.value = true

    if (isUnlocked.value) return 'ready'
    return profiles.value.length === 0 ? 'onboarding' : 'picker'
  } finally {
    loading.value = false
  }
}

/**
 * Move the refused profile data aside so a fresh profile can be created.
 * Returns the directory it was moved to; nothing is deleted.
 */
async function moveIncompatibleDataAside(): Promise<string> {
  const movedTo = await invoke<string>('move_incompatible_profile_data')
  incompatibleData.value = null
  initialized.value = false
  return movedTo
}

async function createProfile(
  username: string,
  display_name: string,
  password: string,
  avatar?: Avatar,
  account?: { roles?: AccountRole[]; birthdate?: string },
): Promise<CreateProfileResponse> {
  return runActivation(async generation => {
    const result = await invoke<CreateProfileResponse>('create_profile', {
      username,
      displayName: display_name,
      networkId: 'preprod',
      password,
      avatar,
      roles: account?.roles,
      birthdate: account?.birthdate,
    })
    requireCurrentGeneration(generation)
    await refreshSessionToken(generation)
    activeProfileId.value = result.summary.id
    activeWallet.value = result.wallet
    activeIdentity.value = result.profile
    await refreshProfiles()
    requireCurrentGeneration(generation)
    await runProfileReadyCallbacks(generation)
    return result
  })
}

async function restoreProfileWithMnemonic(
  username: string,
  display_name: string,
  mnemonic: string,
  password: string,
  avatar?: Avatar,
  account?: { roles?: AccountRole[]; birthdate?: string },
): Promise<UnlockProfileResponse> {
  return runActivation(async generation => {
    const result = await invoke<UnlockProfileResponse>('restore_profile_with_mnemonic', {
      username,
      displayName: display_name,
      networkId: 'preprod',
      mnemonic,
      password,
      avatar,
      roles: account?.roles,
      birthdate: account?.birthdate,
    })
    requireCurrentGeneration(generation)
    await refreshSessionToken(generation)
    activeWallet.value = result.wallet
    activeIdentity.value = result.profile
    await refreshProfiles()
    const id = await invoke<string | null>('get_active_profile_id')
    requireCurrentGeneration(generation)
    activeProfileId.value = id
    await runProfileReadyCallbacks(generation)
    return result
  })
}

async function unlockProfile(id: string, password: string): Promise<UnlockProfileResponse> {
  return runActivation(async generation => {
    const result = await invoke<UnlockProfileResponse>('unlock_profile', { id, password })
    requireCurrentGeneration(generation)
    await refreshSessionToken(generation)
    activeProfileId.value = id
    activeWallet.value = result.wallet
    activeIdentity.value = result.profile
    await refreshProfiles()
    requireCurrentGeneration(generation)
    await runProfileReadyCallbacks(generation)
    return result
  })
}

function lockProfile(): Promise<void> {
  if (lockOperation) return lockOperation
  profileGeneration++
  lockState.value = 'locking'
  lockError.value = null
  activeProfileId.value = null
  activeWallet.value = null
  activeIdentity.value = null
  const pendingActivation = activation
  lockOperation = (async () => {
    try {
      // An in-flight activation may have opened backend resources. Wait for
      // it before teardown, but never let its late result restore the UI.
      if (pendingActivation) await pendingActivation.catch(() => undefined)
      await runProfileLockedCallbacks()
      setProfileSessionToken(null)
      await invoke('lock_profile')
      lockState.value = 'idle'
    } catch (error) {
      lockState.value = 'failed'
      lockError.value = errorMessage(error)
      throw error
    } finally {
      lockOperation = null
    }
  })()
  return lockOperation
}

// ── onProfileReady hook ─────────────────────────────────────────
//
// Other singletons (settings store, theme, keyboard shortcuts,
// sentinel flags) need to re-hydrate from the per-profile DB the
// moment a profile becomes active. They register here so the
// lifecycle commands fan out without coupling useProfiles to those
// modules.

type ProfileReadyCallback = () => void | Promise<void>
const profileReadyCallbacks = new Set<ProfileReadyCallback>()
const profileLockedCallbacks = new Set<ProfileReadyCallback>()

export function onProfileReady(cb: ProfileReadyCallback): () => void {
  profileReadyCallbacks.add(cb)
  return () => profileReadyCallbacks.delete(cb)
}

export function onProfileLocked(cb: ProfileReadyCallback): () => void {
  profileLockedCallbacks.add(cb)
  return () => profileLockedCallbacks.delete(cb)
}

async function runProfileReadyCallbacks(generation: number): Promise<void> {
  for (const cb of profileReadyCallbacks) {
    requireCurrentGeneration(generation)
    try {
      await cb()
    } catch {
      console.warn('[useProfiles] warning code=profile_ready_callback_failed')
    }
  }
  requireCurrentGeneration(generation)
}

/**
 * Run the ready hooks again once a guardian activates the open profile: most
 * of what they load was refused while it waited.
 */
async function profileActivated(): Promise<void> {
  if (isUnlocked.value) await runProfileReadyCallbacks(profileGeneration)
}

async function runProfileLockedCallbacks(): Promise<void> {
  let failed = false
  for (const cb of profileLockedCallbacks) {
    try {
      await cb()
    } catch {
      console.warn('[useProfiles] warning code=profile_locked_callback_failed')
      failed = true
    }
  }
  if (failed) throw new Error('Profile cleanup did not finish')
}

async function createLocalChildProfile(displayName: string, birthdate: string, password: string) {
  const summary = await invoke<ProfileSummary>('create_local_child_profile', { displayName, birthdate, password })
  await refreshProfiles()
  return summary
}

async function completeProfileHandover(currentPassword: string, unlockMode: ProfileUnlockMode, newPassword: string,
  reviews: { link_id: string; previous_status: string; decision: 'keep' | 'pause' }[]) {
  const generation = profileGeneration
  const id = activeProfileId.value
  try {
    await invoke('complete_profile_handover', { currentPassword, unlockMode, newPassword, reviews })
  } catch (error) {
    // Validation failures keep the assisted session. If commit succeeded and
    // the reply or teardown failed, reconcile against the actual picker state.
    const [active, cleanup] = await Promise.all([
      invoke<string | null>('get_active_profile_id'),
      invoke<boolean>('get_profile_cleanup_required'),
    ])
    requireCurrentGeneration(generation)
    if (active !== null && (!cleanup || active !== id)) throw error
    await lockProfile()
    await refreshProfiles()
    if (!profiles.value.some(p => p.id === id && p.management_mode === 'self_managed' && p.unlock_mode === unlockMode)) throw error
    return
  }
  requireCurrentGeneration(generation)
  await lockProfile()
  await refreshProfiles()
}

async function renameProfile(id: string, display_name: string): Promise<ProfileSummary> {
  const summary = await invoke<ProfileSummary>('rename_profile', {
    id,
    displayName: display_name,
  })
  await refreshProfiles()
  return summary
}

async function setProfileAvatar(id: string, avatar: Avatar): Promise<ProfileSummary> {
  const summary = await invoke<ProfileSummary>('set_profile_avatar', { id, avatar })
  await refreshProfiles()
  return summary
}

async function deleteProfile(id: string, password: string): Promise<void> {
  const deletingActive = activeProfileId.value === id
  await invoke('delete_profile', { id, password })
  await clearBiometricVaultPassword(id).catch(() => undefined)
  if (deletingActive) {
    profileGeneration++
    activeProfileId.value = null
    activeWallet.value = null
    activeIdentity.value = null
    setProfileSessionToken(null)
    await runProfileLockedCallbacks().catch(() => undefined)
  }
  await refreshProfiles()
}

export function useProfiles() {
  return {
    profiles: readonly(profiles),
    activeProfile,
    activeProfileId: readonly(activeProfileId),
    activeWallet: readonly(activeWallet),
    activeIdentity: readonly(activeIdentity),
    loading: readonly(loading),
    initialized: readonly(initialized),
    incompatibleData: readonly(incompatibleData),
    lockState: readonly(lockState),
    lockError: readonly(lockError),
    isLockBlocked,

    isUnlocked,
    displayName,
    stakeAddress,

    initialize,
    moveIncompatibleDataAside,
    refreshProfiles,
    refreshActiveIdentity,
    refreshActiveWallet,
    createProfile,
    createLocalChildProfile,
    completeProfileHandover,
    restoreProfileWithMnemonic,
    unlockProfile,
    lockProfile,
    profileActivated,
    renameProfile,
    setProfileAvatar,
    deleteProfile,
  }
}
