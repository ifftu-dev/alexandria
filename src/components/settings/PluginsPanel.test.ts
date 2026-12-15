import { flushPromises, mount } from '@vue/test-utils'
import { beforeEach, describe, expect, it, vi } from 'vitest'
import { computed, ref } from 'vue'
import { createI18n } from 'vue-i18n'
import en from '@/locales/en'
import type { InstalledPlugin, PluginManifest, PluginPermissionRecord } from '@/types'

const mocks = vi.hoisted(() => ({
  invoke: vi.fn(),
  push: vi.fn(),
  byKey: null as ReturnType<typeof ref<Map<string, unknown>>> | null,
  safeModeRef: null as ReturnType<typeof ref<boolean | null>> | null,
  persistentRef: null as ReturnType<typeof ref<boolean | null>> | null,
  setSafeMode: vi.fn(),
  setPersistent: vi.fn(),
}))

vi.mock('vue-router', () => ({
  useRouter: () => ({ push: mocks.push }),
}))

vi.mock('@/composables/useLocalApi', () => ({
  useLocalApi: () => ({ invoke: mocks.invoke }),
}))

vi.mock('@/composables/useDisplayNames', () => ({
  useDisplayNames: () => ({
    displayName: (did: string) => did,
    ensureNames: vi.fn(),
  }),
}))

vi.mock('@/composables/useSettings', () => ({
  useSettings: () => {
    if (!mocks.byKey) {
      mocks.byKey = ref(
        new Map<string, unknown>([
          ['plugins.safe_mode', { key: 'plugins.safe_mode' }],
          ['plugins.allow_persistent_grants', { key: 'plugins.allow_persistent_grants' }],
        ]),
      )
    }
    return { byKey: computed(() => mocks.byKey!.value) }
  },
  useSetting: (key: string) => {
    if (key === 'plugins.safe_mode') {
      mocks.safeModeRef = ref<boolean | null>(false)
      mocks.setSafeMode.mockImplementation(async (v: boolean) => {
        mocks.safeModeRef!.value = v
      })
      return {
        ref: mocks.safeModeRef,
        set: mocks.setSafeMode,
      }
    }
    mocks.persistentRef = ref<boolean | null>(true)
    mocks.setPersistent.mockImplementation(async (v: boolean) => {
      mocks.persistentRef!.value = v
    })
    return {
      ref: mocks.persistentRef,
      set: mocks.setPersistent,
    }
  },
}))

import PluginsPanel from './PluginsPanel.vue'

const COMMUNITY_PLUGIN: InstalledPlugin = {
  plugin_cid: 'cid-community',
  plugin_id: 'did:peer:4#community-quiz',
  name: 'Community Quiz',
  version: '1.2.0',
  author_did: 'did:peer:4#author',
  install_path: '/plugins/cid-community',
  source: 'p2p',
  manifest_json: '{}',
  enabled: true,
  installed_at: '2026-12-01T00:00:00Z',
}

const BUILTIN_PLUGIN: InstalledPlugin = {
  plugin_cid: 'cid-builtin',
  plugin_id: 'did:peer:4#mcq',
  name: 'Multiple Choice',
  version: '1.0.0',
  author_did: 'did:peer:4#alexandria',
  install_path: '/plugins/cid-builtin',
  source: 'builtin',
  manifest_json: '{}',
  enabled: true,
  installed_at: '2026-12-01T00:00:00Z',
}

const MANIFEST_STUB: PluginManifest = {
  id: 'did:peer:4#community-quiz',
  name: 'Community Quiz',
  version: '1.2.0',
  api_version: '1',
  host_min_version: '0.12.0',
  author_did: 'did:peer:4#author',
  kinds: ['interactive'],
  capabilities: ['microphone'],
  platforms: ['desktop'],
  dependencies: [],
  subject_tags: [],
  settings: [],
  entry: 'index.html',
  grader: null,
  content_schema_cid: null,
  submission_schema_cid: null,
  description: 'A community plugin',
  icon_path: null,
  donate_url: null,
  authoring: false,
}

const PERM_RECORD: PluginPermissionRecord = {
  plugin_id: COMMUNITY_PLUGIN.plugin_id,
  capability: 'microphone',
  scope: 'always',
  granted_at: '2026-12-01T00:00:00Z',
  granted_until: null,
}

function render() {
  return mount(PluginsPanel, {
    global: {
      plugins: [createI18n({ legacy: false, locale: 'en', messages: { en } })],
      stubs: {
        Teleport: true,
      },
    },
  })
}

describe('PluginsPanel safe mode and permission controls', () => {
  let perms: PluginPermissionRecord[]

  beforeEach(() => {
    if (mocks.safeModeRef) mocks.safeModeRef.value = false
    if (mocks.persistentRef) mocks.persistentRef.value = true
    mocks.setSafeMode.mockImplementation(async (v: boolean) => {
      mocks.safeModeRef!.value = v
    })
    mocks.setPersistent.mockImplementation(async (v: boolean) => {
      mocks.persistentRef!.value = v
    })
    mocks.invoke.mockReset()
    mocks.push.mockReset()
    perms = [PERM_RECORD]

    mocks.invoke.mockImplementation(async (cmd: string, args?: Record<string, unknown>) => {
      switch (cmd) {
        case 'plugin_list':
          return [COMMUNITY_PLUGIN, BUILTIN_PLUGIN]
        case 'plugin_get_manifest':
          return MANIFEST_STUB
        case 'plugin_list_permissions':
          return args?.pluginId === COMMUNITY_PLUGIN.plugin_id ? [...perms] : []
        case 'plugin_revoke_capability':
          perms = perms.filter((p) => p.capability !== args?.capability)
          return undefined
        case 'irl_list_pending':
        case 'irl_list_my_submissions':
          return []
        default:
          return null
      }
    })
  })

  it('toggles safe mode on, shows banner, and marks community plugins as paused', async () => {
    const wrapper = render()
    await flushPromises()

    expect(wrapper.find('[data-testid=safe-mode-banner]').exists()).toBe(false)
    expect(wrapper.find('[data-testid=plugin-safe-mode-paused]').exists()).toBe(false)

    await wrapper.get('[data-testid=safe-mode-switch]').trigger('click')
    await flushPromises()

    expect(wrapper.find('[data-testid=safe-mode-banner]').exists()).toBe(true)
    expect(wrapper.find('[data-testid=safe-mode-badge]').exists()).toBe(true)
    // Only the community plugin carries the paused-by-safe-mode badge.
    expect(wrapper.findAll('[data-testid=plugin-safe-mode-paused]')).toHaveLength(1)
  })

  it('revokes all granted permissions via plugin_revoke_capability after confirmation', async () => {
    const wrapper = render()
    await flushPromises()

    expect(wrapper.get('[data-testid=plugin-permission-summary]').text()).toContain('1 active permission')

    await wrapper.get('[data-testid=revoke-all-permissions]').trigger('click')
    await flushPromises()

    const confirmButtons = wrapper.findAll('button').filter((b) => b.text().includes('Revoke all permissions'))
    await confirmButtons[confirmButtons.length - 1]!.trigger('click')
    await flushPromises()

    expect(mocks.invoke).toHaveBeenCalledWith('plugin_revoke_capability', {
      pluginId: COMMUNITY_PLUGIN.plugin_id,
      capability: 'microphone',
    })
    expect(wrapper.get('[data-testid=plugin-permission-summary]').text()).toContain('0 active permission')
  })

  it('reports failed safety setting writes without flipping state', async () => {
    mocks.setSafeMode.mockRejectedValueOnce(new Error('settings write failed'))
    mocks.setPersistent.mockRejectedValueOnce(new Error('persistent write failed'))

    const wrapper = render()
    await flushPromises()

    await wrapper.get('[data-testid=safe-mode-switch]').trigger('click')
    await flushPromises()

    expect(wrapper.find('[data-testid=safe-mode-banner]').exists()).toBe(false)
    expect(wrapper.get('[data-testid=plugin-safety-error]').text()).toContain('settings write failed')

    await wrapper.get('[data-testid=persistent-grants-switch]').trigger('click')
    await flushPromises()

    expect(mocks.persistentRef!.value).toBe(true)
    expect(wrapper.get('[data-testid=plugin-safety-error]').text()).toContain('persistent write failed')
  })
})
