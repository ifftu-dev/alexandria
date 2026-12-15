import { beforeEach, describe, expect, it, vi } from 'vitest'
import { computed, ref } from 'vue'
import { SettingKeyUnregisteredError } from '@/domain/pluginAutomationSettingsKeys'
import {
  collectRevocableGrants,
  effectivePermissionScope,
  isPluginBlockedBySafeMode,
  summarizePluginPermissions,
} from '@/domain/pluginSafeMode'
import type { InstalledPlugin, PluginPermissionRecord } from '@/types'

const mocks = vi.hoisted(() => ({
  invoke: vi.fn(),
  byKey: null as ReturnType<typeof ref<Map<string, unknown>>> | null,
  safeModeRef: null as ReturnType<typeof ref<boolean | null>> | null,
  persistentRef: null as ReturnType<typeof ref<boolean | null>> | null,
  setSafeMode: vi.fn(),
  setPersistent: vi.fn(),
  activeProfileId: null as ReturnType<typeof ref<string | null>> | null,
  isLockBlocked: null as ReturnType<typeof ref<boolean>> | null,
  profileLockedCallbacks: new Set<() => void>(),
}))

vi.mock('@/composables/useLocalApi', () => ({
  useLocalApi: () => ({ invoke: mocks.invoke }),
}))

vi.mock('@/composables/useProfiles', () => ({
  useProfiles: () => {
    if (!mocks.activeProfileId) mocks.activeProfileId = ref<string | null>('profile-a')
    if (!mocks.isLockBlocked) mocks.isLockBlocked = ref(false)
    return {
      activeProfileId: computed(() => mocks.activeProfileId!.value),
      isLockBlocked: computed(() => mocks.isLockBlocked!.value),
    }
  },
  onProfileLocked: (cb: () => void) => {
    mocks.profileLockedCallbacks.add(cb)
    return () => mocks.profileLockedCallbacks.delete(cb)
  },
}))

vi.mock('@/composables/useSettings', () => ({
  useSettings: () => {
    if (!mocks.byKey) mocks.byKey = ref(new Map<string, unknown>())
    return {
      byKey: computed(() => mocks.byKey!.value),
    }
  },
  useSetting: (key: string) => {
    if (key === 'plugins.safe_mode') {
      mocks.safeModeRef = ref<boolean | null>(null)
      mocks.setSafeMode.mockImplementation(async (v: boolean) => {
        mocks.safeModeRef!.value = v
      })
      return { ref: mocks.safeModeRef, set: mocks.setSafeMode }
    }
    mocks.persistentRef = ref<boolean | null>(null)
    mocks.setPersistent.mockImplementation(async (v: boolean) => {
      mocks.persistentRef!.value = v
    })
    return { ref: mocks.persistentRef, set: mocks.setPersistent }
  },
}))

import { usePluginSafeMode } from './usePluginSafeMode'

function makePlugin(overrides: Partial<InstalledPlugin>): InstalledPlugin {
  return {
    plugin_cid: 'cid-1',
    plugin_id: 'did:peer:4#demo',
    name: 'Demo',
    version: '1.0.0',
    author_did: 'did:peer:4#author',
    install_path: '/plugins/cid-1',
    source: 'p2p',
    manifest_json: '{}',
    enabled: true,
    installed_at: '2026-12-01T00:00:00Z',
    ...overrides,
  }
}

function makePermission(overrides: Partial<PluginPermissionRecord>): PluginPermissionRecord {
  return {
    plugin_id: 'did:peer:4#demo',
    capability: 'microphone',
    scope: 'always',
    granted_at: '2026-12-01T00:00:00Z',
    granted_until: null,
    ...overrides,
  }
}

describe('pluginSafeMode domain policy', () => {
  it('blocks community plugins when safe mode is enabled and allows built-in plugins', () => {
    expect(isPluginBlockedBySafeMode({ source: 'p2p' }, true)).toBe(true)
    expect(isPluginBlockedBySafeMode({ source: 'local_file' }, true)).toBe(true)
    expect(isPluginBlockedBySafeMode({ source: 'builtin' }, true)).toBe(false)
    expect(isPluginBlockedBySafeMode({ source: 'p2p' }, false)).toBe(false)
  })

  it('downgrades persistent always grants to session when persistent grants are disallowed', () => {
    expect(effectivePermissionScope('always', false)).toBe('session')
    expect(effectivePermissionScope('session', false)).toBe('session')
    expect(effectivePermissionScope('once', false)).toBe('once')
    expect(effectivePermissionScope('always', true)).toBe('always')
  })

  it('deduplicates revocable grants across multiple installed versions of the same plugin', () => {
    const p1 = makePlugin({ plugin_cid: 'cid-v1', plugin_id: 'did:peer:4#shared' })
    const p2 = makePlugin({ plugin_cid: 'cid-v2', plugin_id: 'did:peer:4#shared', version: '2.0.0' })
    const perms = {
      'cid-v1': [makePermission({ plugin_id: 'did:peer:4#shared', capability: 'camera' })],
      'cid-v2': [
        makePermission({ plugin_id: 'did:peer:4#shared', capability: 'camera' }),
        makePermission({ plugin_id: 'did:peer:4#shared', capability: 'microphone' }),
      ],
    }
    const grants = collectRevocableGrants([p1, p2], perms)
    expect(grants).toEqual([
      { pluginId: 'did:peer:4#shared', capability: 'camera' },
      { pluginId: 'did:peer:4#shared', capability: 'microphone' },
    ])
    expect(summarizePluginPermissions([p1, p2], perms)).toEqual({
      totalPlugins: 2,
      communityPlugins: 2,
      activeGrants: 2,
    })
  })
})

describe('usePluginSafeMode composable', () => {
  beforeEach(() => {
    mocks.invoke.mockReset()
    mocks.setSafeMode.mockClear()
    mocks.setPersistent.mockClear()
    if (!mocks.byKey) mocks.byKey = ref(new Map<string, unknown>())
    mocks.byKey.value = new Map()
    if (mocks.safeModeRef) mocks.safeModeRef.value = null
    if (mocks.persistentRef) mocks.persistentRef.value = null
    if (mocks.activeProfileId) mocks.activeProfileId.value = 'profile-a'
    if (mocks.isLockBlocked) mocks.isLockBlocked.value = false
    mocks.setSafeMode.mockImplementation(async (v: boolean) => {
      mocks.safeModeRef!.value = v
    })
    mocks.setPersistent.mockImplementation(async (v: boolean) => {
      mocks.persistentRef!.value = v
    })
  })

  it('refuses silent fallback writes when keys are unregistered and persists when registered', async () => {
    const state = usePluginSafeMode()
    expect(state.safeMode.value).toBe(false)
    expect(state.persistenceAvailable.value).toBe(false)

    await expect(state.setSafeMode(true)).rejects.toBeInstanceOf(SettingKeyUnregisteredError)
    await expect(state.setAllowPersistentGrants(false)).rejects.toBeInstanceOf(
      SettingKeyUnregisteredError,
    )
    expect(state.safeMode.value).toBe(false)

    mocks.byKey!.value = new Map([
      ['plugins.safe_mode', { key: 'plugins.safe_mode' }],
      ['plugins.allow_persistent_grants', { key: 'plugins.allow_persistent_grants' }],
    ])
    expect(state.persistenceAvailable.value).toBe(true)

    await state.setSafeMode(true)
    expect(mocks.setSafeMode).toHaveBeenCalledWith(true)
    expect(state.safeMode.value).toBe(true)
    expect(state.isPluginBlocked({ source: 'p2p' })).toBe(true)
    expect(state.isPluginBlocked({ source: 'builtin' })).toBe(false)
  })

  it('revokes every unique granted capability through plugin_revoke_capability IPC', async () => {
    mocks.invoke.mockResolvedValue(undefined)
    const state = usePluginSafeMode()
    const plugins = [
      makePlugin({ plugin_cid: 'cid-a', plugin_id: 'did:peer:4#a' }),
      makePlugin({ plugin_cid: 'cid-b', plugin_id: 'did:peer:4#b', source: 'builtin' }),
    ]
    const perms = {
      'cid-a': [makePermission({ plugin_id: 'did:peer:4#a', capability: 'microphone' })],
      'cid-b': [makePermission({ plugin_id: 'did:peer:4#b', capability: 'camera' })],
    }

    const count = await state.revokeAllPermissions(plugins, perms)
    expect(count).toBe(2)
    expect(mocks.invoke).toHaveBeenNthCalledWith(1, 'plugin_revoke_capability', {
      pluginId: 'did:peer:4#a',
      capability: 'microphone',
    })
    expect(mocks.invoke).toHaveBeenNthCalledWith(2, 'plugin_revoke_capability', {
      pluginId: 'did:peer:4#b',
      capability: 'camera',
    })
  })

  it('propagates failed persistence writes without mutating state', async () => {
    mocks.byKey!.value = new Map([
      ['plugins.safe_mode', { key: 'plugins.safe_mode' }],
      ['plugins.allow_persistent_grants', { key: 'plugins.allow_persistent_grants' }],
    ])
    mocks.setSafeMode.mockRejectedValueOnce(new Error('disk full'))
    mocks.setPersistent.mockRejectedValueOnce(new Error('db locked'))

    const state = usePluginSafeMode()
    await expect(state.setSafeMode(true)).rejects.toThrow('disk full')
    expect(state.safeMode.value).toBe(false)

    await expect(state.setAllowPersistentGrants(false)).rejects.toThrow('db locked')
    expect(state.allowPersistentGrants.value).toBe(true)
  })

  it('aborts bulk permission revocation when the profile locks or switches mid-batch', async () => {
    mocks.invoke.mockImplementationOnce(async () => {
      for (const cb of mocks.profileLockedCallbacks) cb()
      mocks.activeProfileId!.value = 'profile-b'
      return undefined
    })

    const state = usePluginSafeMode()
    const plugins = [
      makePlugin({ plugin_cid: 'cid-a', plugin_id: 'did:peer:4#a' }),
      makePlugin({ plugin_cid: 'cid-b', plugin_id: 'did:peer:4#b' }),
    ]
    const perms = {
      'cid-a': [makePermission({ plugin_id: 'did:peer:4#a', capability: 'microphone' })],
      'cid-b': [makePermission({ plugin_id: 'did:peer:4#b', capability: 'camera' })],
    }

    const count = await state.revokeAllPermissions(plugins, perms)
    expect(count).toBe(0)
    expect(mocks.invoke).toHaveBeenCalledTimes(1)
  })
})
