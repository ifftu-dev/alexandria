import { flushPromises, mount } from '@vue/test-utils'
import { beforeEach, describe, expect, it, vi } from 'vitest'
import { ref } from 'vue'
import { createI18n } from 'vue-i18n'
import en from '@/locales/en'
import Sync from '../Sync.vue'
import type { BackupExportResult, BackupInspectResult, BackupRestoreResult, SyncConflict } from '@/types/syncBackup'

const mocks = vi.hoisted(() => ({
  invoke: vi.fn(),
  p2pRunning: true,
  routerPush: vi.fn(),
  settingsRefresh: vi.fn(async () => undefined),
  autoSyncValue: true as boolean | null,
  autoSyncSet: vi.fn(async () => undefined),
}))

vi.mock('vue-router', () => ({
  useRouter: () => ({ push: mocks.routerPush }),
}))

vi.mock('@/composables/useLocalApi', () => ({
  useLocalApi: () => ({ invoke: mocks.invoke }),
}))

vi.mock('@/composables/useP2P', () => ({
  useP2P: () => ({
    status: ref({ is_running: mocks.p2pRunning }),
    refreshStatus: vi.fn(async () => undefined),
  }),
}))

vi.mock('@/composables/useSettings', () => ({
  useSettings: () => ({ refresh: mocks.settingsRefresh }),
  useSetting: () => ({
    get value() {
      return mocks.autoSyncValue
    },
    ref: ref(mocks.autoSyncValue),
    set: mocks.autoSyncSet,
    reset: vi.fn(async () => undefined),
  }),
}))

const sampleConflict: SyncConflict = {
  key: 'ui.theme',
  category: 'appearance',
  label: 'Theme',
  local_value: 'dark',
  local_updated_at: '2026-12-15T01:00:00Z',
  remote_value: 'light',
  remote_updated_at: '2026-12-15T02:00:00Z',
  peer_id: '12D3KooWPeer',
  detected_at: '2026-12-15T02:01:00Z',
}

const sampleExport: BackupExportResult = {
  bundle_json: '{"format":"alexandria-preference-backup","version":1}',
  created_at: '2026-12-15T03:00:00Z',
  included_categories: ['appearance', 'chat'],
  setting_count: 5,
  excluded_classes: ['grants', 'secrets', 'device_layouts'],
  cipher: 'aes-256-gcm',
  kdf: 'argon2id',
}

const sampleInspect: BackupInspectResult = {
  verified: true,
  format_version: 1,
  created_at: '2026-12-15T03:00:00Z',
  cipher: 'aes-256-gcm',
  kdf: 'argon2id',
  excluded_classes: ['grants', 'secrets', 'device_layouts'],
  categories: [
    { category: 'appearance', total: 2, changed: 1, unchanged: 1, rejected: 0 },
  ],
  diffs: [
    {
      key: 'ui.theme',
      category: 'appearance',
      label: 'Theme',
      current_value: 'system',
      backup_value: 'dark',
      default_value: 'system',
      status: 'changed',
      reject_reason: null,
    },
    {
      key: 'cardano.chain_api_key',
      category: null,
      label: 'cardano.chain_api_key',
      current_value: '',
      backup_value: 'secret',
      default_value: '',
      status: 'rejected',
      reject_reason: 'secrets are excluded from preference backups',
    },
  ],
  changed_count: 1,
  unchanged_count: 0,
  rejected_count: 1,
}

const sampleRestore: BackupRestoreResult = {
  applied_keys: ['ui.theme'],
  skipped_keys: [],
  rejected_keys: [],
}

function setupDefaultInvoke(overrides: Record<string, unknown> = {}) {
  mocks.invoke.mockImplementation(async (cmd: string, args?: Record<string, unknown>) => {
    if (cmd in overrides) {
      const val = overrides[cmd]
      return typeof val === 'function' ? (val as (a?: Record<string, unknown>) => unknown)(args) : val
    }
    switch (cmd) {
      case 'sync_status':
        return {
          device_count: 1,
          queue_length: 2,
          auto_sync: true,
          last_sync: '2026-12-15 01:00:00',
          devices: [
            {
              device_id: 'dev-remote',
              device_name: 'Phone',
              last_synced: '2026-12-15 01:00:00',
              tables_synced: 4,
              is_online: false,
            },
          ],
        }
      case 'sync_get_device_info':
        return {
          id: 'dev-local',
          device_name: 'Work Laptop',
          platform: 'macos',
          first_seen: '2026-12-01 00:00:00',
          last_synced: null,
          is_local: true,
          peer_id: '12D3KooWLocal',
        }
      case 'sync_list_devices':
        return []
      case 'sync_history':
        return []
      case 'sync_get_category_policy':
        return {
          appearance: true,
          input: true,
          learning: true,
          notifications: true,
          chat: true,
          guardian: true,
          integrity: true,
          privacy: true,
        }
      case 'sync_set_category_policy':
        return args?.policy
      case 'sync_get_conflict_strategy':
        return 'manual'
      case 'sync_set_conflict_strategy':
        return args?.strategy
      case 'sync_list_conflicts':
        return [sampleConflict]
      case 'sync_resolve_conflict':
        return []
      case 'sync_now':
        return {
          rows_sent: 2,
          rows_received: 1,
          rows_merged: 1,
          table_stats: [],
          duration_ms: 42,
          conflicts_detected: 0,
          peer_outcomes: [
            {
              device_id: 'dev-remote',
              device_name: 'Phone',
              peer_id: '12D3KooWPeer',
              status: 'offline',
              rows_sent: 0,
              rows_received: 0,
              rows_merged: 0,
              conflicts_detected: 0,
              error: 'DialFailure',
            },
          ],
        }
      case 'sync_export_preference_backup':
        return sampleExport
      case 'sync_inspect_preference_backup':
        return sampleInspect
      case 'sync_restore_preference_backup':
        return sampleRestore
      default:
        return null
    }
  })
}

function renderSync() {
  return mount(Sync, {
    global: {
      plugins: [createI18n({ legacy: false, locale: 'en', messages: { en } })],
      stubs: { Teleport: true },
    },
  })
}

beforeEach(() => {
  mocks.invoke.mockReset()
  mocks.routerPush.mockReset()
  mocks.settingsRefresh.mockClear()
  mocks.p2pRunning = true
  setupDefaultInvoke()
})

describe('Sync.vue (Track 16)', () => {
  it('renders category sync switches, updates policy, and shows offline peer outcomes', async () => {
    const wrapper = renderSync()
    await flushPromises()

    expect(wrapper.text()).toContain('Per-profile sync categories')
    expect(wrapper.text()).toContain('Never synced: vault keys, mnemonics, API keys')

    const appearanceSwitch = wrapper.find('button[role="switch"][aria-label="Appearance & media"]')
    expect(appearanceSwitch.exists()).toBe(true)
    await appearanceSwitch.trigger('click')
    await flushPromises()

    expect(mocks.invoke).toHaveBeenCalledWith('sync_set_category_policy', {
      policy: expect.objectContaining({ appearance: false, learning: true }),
    })

    // Trigger manual sync and verify offline peer badge is rendered
    const syncBtn = wrapper.findAll('button').find((b) => b.text().includes(en.dashboard.sync.syncNow))
    expect(syncBtn).toBeDefined()
    await syncBtn!.trigger('click')
    await flushPromises()

    expect(wrapper.text()).toContain('1 paired device could not be reached')
    expect(wrapper.text()).toContain('DialFailure')
  })

  it('shows pending conflicts and resolves them via backend command', async () => {
    const wrapper = renderSync()
    await flushPromises()

    expect(wrapper.text()).toContain('Pending conflicts (1)')
    expect(wrapper.text()).toContain('ui.theme')
    expect(wrapper.text()).toContain('dark')
    expect(wrapper.text()).toContain('light')

    const applyRemoteBtn = wrapper.findAll('button').find((b) => b.text() === 'Apply remote')
    expect(applyRemoteBtn).toBeDefined()
    await applyRemoteBtn!.trigger('click')
    await flushPromises()

    expect(mocks.invoke).toHaveBeenCalledWith('sync_resolve_conflict', {
      key: 'ui.theme',
      choice: 'apply_remote',
    })
    expect(mocks.settingsRefresh).toHaveBeenCalled()
  })

  it('supports encrypted backup export, verify/diff inspection, and selective restore', async () => {
    const wrapper = renderSync()
    await flushPromises()

    // Switch to Preference backup tab
    const backupTab = wrapper.findAll('button[role="tab"]').find((b) => b.text().includes('Preference backup'))
    expect(backupTab).toBeDefined()
    await backupTab!.trigger('click')
    await flushPromises()

    expect(wrapper.text()).toContain('grants, secrets (vault keys, mnemonics, API keys), and device layouts are excluded')

    // Fill export passphrases and export
    const passwordInputs = wrapper.findAll('input[type="password"]')
    await passwordInputs[0]!.setValue('correct-horse-battery')
    await passwordInputs[1]!.setValue('correct-horse-battery')
    const exportBtn = wrapper.findAll('button').find((b) => b.text().includes('Create encrypted backup'))
    await exportBtn!.trigger('click')
    await flushPromises()

    expect(mocks.invoke).toHaveBeenCalledWith(
      'sync_export_preference_backup',
      expect.objectContaining({ passphrase: 'correct-horse-battery' }),
    )
    expect(wrapper.text()).toContain('aes-256-gcm')
    expect(wrapper.text()).toContain('argon2id')

    // Inspect a backup bundle and verify rejected secret key cannot be selected
    const textarea = wrapper.find('textarea')
    await textarea.setValue(sampleExport.bundle_json)
    await passwordInputs[2]!.setValue('correct-horse-battery')
    const verifyBtn = wrapper.findAll('button').find((b) => b.text().includes('Verify & inspect diff'))
    await verifyBtn!.trigger('click')
    await flushPromises()

    expect(wrapper.text()).toContain('Verified (aes-256-gcm · argon2id)')
    expect(wrapper.text()).toContain('secrets are excluded from preference backups')

    const rejectedCheckbox = wrapper.find('input[type="checkbox"][aria-label="cardano.chain_api_key"]')
    expect(rejectedCheckbox.attributes('disabled')).toBeDefined()

    // Open restore confirmation and apply selected
    const restoreBtn = wrapper.findAll('button').find((b) => b.text().includes('Restore selected (1)'))
    expect(restoreBtn).toBeDefined()
    await restoreBtn!.trigger('click')
    await flushPromises()

    const confirmBtn = wrapper.findAll('button').find((b) => b.text() === 'Apply selected')
    expect(confirmBtn).toBeDefined()
    await confirmBtn!.trigger('click')
    await flushPromises()

    expect(mocks.invoke).toHaveBeenCalledWith('sync_restore_preference_backup', {
      bundleJson: sampleExport.bundle_json,
      passphrase: 'correct-horse-battery',
      selectedKeys: ['ui.theme'],
    })
  })

  it('keeps account recovery clearly separate and links to Security & Privacy settings', async () => {
    const wrapper = renderSync()
    await flushPromises()

    const recoveryTab = wrapper.findAll('button[role="tab"]').find((b) => b.text().includes('Account recovery'))
    expect(recoveryTab).toBeDefined()
    await recoveryTab!.trigger('click')
    await flushPromises()

    expect(wrapper.text()).toContain('Account recovery is separate')
    expect(wrapper.text()).toContain('24-word recovery phrase')
    expect(wrapper.text()).toContain('does not store your recovery phrase')

    const openBtn = wrapper.findAll('button').find((b) => b.text().includes('Open Security & Privacy settings'))
    expect(openBtn).toBeDefined()
    await openBtn!.trigger('click')
    expect(mocks.routerPush).toHaveBeenCalledWith('/settings/security')
  })
})
