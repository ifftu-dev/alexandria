/**
 * Profile-isolated plugin safe mode and permission posture composable.
 *
 * Persists strictly through `useSetting` (`plugins.safe_mode`,
 * `plugins.allow_persistent_grants`). Never silently falls back to volatile
 * in-memory writes when a key is absent from the backend registry.
 */

import { computed, watch } from 'vue'
import { useLocalApi } from '@/composables/useLocalApi'
import { onProfileLocked, useProfiles } from '@/composables/useProfiles'
import { useSetting, useSettings } from '@/composables/useSettings'
import {
  PLUGIN_AUTOMATION_SETTING_KEYS,
  SettingKeyUnregisteredError,
} from '@/domain/pluginAutomationSettingsKeys'
import {
  collectRevocableGrants,
  effectivePermissionScope,
  isPluginBlockedBySafeMode,
  type RevocablePluginGrant,
} from '@/domain/pluginSafeMode'
import type { InstalledPlugin, PluginPermissionRecord, PluginPermissionScope } from '@/types'

const { invoke } = useLocalApi()
const { byKey } = useSettings()
const profiles = useProfiles()

let profileGeneration = 0
onProfileLocked(() => {
  profileGeneration += 1
})
watch(
  [profiles.activeProfileId, profiles.isLockBlocked],
  () => {
    profileGeneration += 1
  },
  { flush: 'sync' },
)

const safeModeSetting = useSetting<boolean>(PLUGIN_AUTOMATION_SETTING_KEYS.PLUGINS_SAFE_MODE)
const allowPersistentSetting = useSetting<boolean>(
  PLUGIN_AUTOMATION_SETTING_KEYS.PLUGINS_ALLOW_PERSISTENT_GRANTS,
)

const safeModeRegistered = computed(() =>
  byKey.value.has(PLUGIN_AUTOMATION_SETTING_KEYS.PLUGINS_SAFE_MODE),
)
const allowPersistentRegistered = computed(() =>
  byKey.value.has(PLUGIN_AUTOMATION_SETTING_KEYS.PLUGINS_ALLOW_PERSISTENT_GRANTS),
)
const persistenceAvailable = computed(
  () => safeModeRegistered.value && allowPersistentRegistered.value,
)

const safeMode = computed<boolean>(() => safeModeSetting.ref.value ?? false)

const allowPersistentGrants = computed<boolean>(() => allowPersistentSetting.ref.value ?? true)

async function setSafeMode(next: boolean): Promise<void> {
  if (!safeModeRegistered.value) {
    throw new SettingKeyUnregisteredError(PLUGIN_AUTOMATION_SETTING_KEYS.PLUGINS_SAFE_MODE)
  }
  const generation = profileGeneration
  const startProfileId = profiles.activeProfileId.value
  await safeModeSetting.set(next)
  if (generation !== profileGeneration || profiles.activeProfileId.value !== startProfileId) {
    throw new Error('Profile changed while updating plugin safe mode.')
  }
}

async function setAllowPersistentGrants(next: boolean): Promise<void> {
  if (!allowPersistentRegistered.value) {
    throw new SettingKeyUnregisteredError(
      PLUGIN_AUTOMATION_SETTING_KEYS.PLUGINS_ALLOW_PERSISTENT_GRANTS,
    )
  }
  const generation = profileGeneration
  const startProfileId = profiles.activeProfileId.value
  await allowPersistentSetting.set(next)
  if (generation !== profileGeneration || profiles.activeProfileId.value !== startProfileId) {
    throw new Error('Profile changed while updating persistent plugin permissions.')
  }
}

async function revokeGrants(grants: readonly RevocablePluginGrant[]): Promise<number> {
  const generation = profileGeneration
  const startProfileId = profiles.activeProfileId.value
  let revoked = 0
  for (const grant of grants) {
    if (
      generation !== profileGeneration ||
      profiles.activeProfileId.value !== startProfileId ||
      profiles.isLockBlocked.value
    ) {
      break
    }
    await invoke('plugin_revoke_capability', {
      pluginId: grant.pluginId,
      capability: grant.capability,
    })
    if (
      generation !== profileGeneration ||
      profiles.activeProfileId.value !== startProfileId ||
      profiles.isLockBlocked.value
    ) {
      break
    }
    revoked += 1
  }
  return revoked
}

async function revokeAllPermissions(
  plugins: readonly Pick<InstalledPlugin, 'plugin_cid' | 'plugin_id'>[],
  permissionsByCid: Readonly<Record<string, readonly PluginPermissionRecord[] | undefined>>,
): Promise<number> {
  const grants = collectRevocableGrants(plugins, permissionsByCid)
  return revokeGrants(grants)
}

export function usePluginSafeMode() {
  return {
    safeMode,
    allowPersistentGrants,
    persistenceAvailable,
    setSafeMode,
    setAllowPersistentGrants,
    isPluginBlocked: (plugin: Pick<InstalledPlugin, 'source'>) =>
      isPluginBlockedBySafeMode(plugin, safeMode.value),
    resolveGrantScope: (requested: PluginPermissionScope) =>
      effectivePermissionScope(requested, allowPersistentGrants.value),
    revokeGrants,
    revokeAllPermissions,
  }
}
