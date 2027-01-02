import { flushPromises, mount } from '@vue/test-utils'
import { beforeEach, describe, expect, it, vi } from 'vitest'
import { ref } from 'vue'
import { createI18n } from 'vue-i18n'
import en from '@/locales/en'
import fr from '@/locales/fr'
import Sync from '../Sync.vue'
import type {
  BackupExportResult,
  BackupInspectResult,
  BackupRestoreResult,
  RestoredLocalHoldEntry,
  SyncConflict,
} from '@/types/syncBackup'

const activeProfileIdRef = ref<string | null>('profile-a')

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

vi.mock('@/composables/useProfiles', () => ({
  useProfiles: () => ({
    activeProfileId: activeProfileIdRef,
  }),
  onProfileReady: () => () => {},
  onProfileLocked: () => () => {},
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
  review_revision: 'conflict-rev-1',
  relaxes_restriction: false,
}

const sampleHold: RestoredLocalHoldEntry = {
  key: 'ui.theme',
  category: 'appearance',
  label: 'Theme',
  restored_value: 'dark',
  held_at: '2026-12-15T03:05:00Z',
  hold_revision: 'hold-rev-1',
  current_value: 'dark',
  is_default: false,
  review_revision: 'review-rev-1',
}

const sampleExport: BackupExportResult = {
  bundle_json: '{"format":"alexandria-preference-backup","version":1}',
  created_at: '2026-12-15T03:00:00Z',
  included_categories: ['appearance', 'chat'],
  setting_count: 5,
  excluded_classes: ['grants', 'secrets', 'device_layouts', 'consent_and_sharing', 'sync_policy'],
  cipher: 'aes-256-gcm',
  kdf: 'argon2id',
}

const sampleInspect: BackupInspectResult = {
  verified: true,
  format_version: 1,
  created_at: '2026-12-15T03:00:00Z',
  cipher: 'aes-256-gcm',
  kdf: 'argon2id',
  excluded_classes: ['grants', 'secrets', 'device_layouts', 'consent_and_sharing', 'sync_policy'],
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
  held_keys: ['ui.theme'],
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
      case 'sync_list_restored_holds':
        return [sampleHold]
      case 'sync_release_restored_holds':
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

function renderSync(locale: 'en' | 'fr' = 'en') {
  return mount(Sync, {
    global: {
      plugins: [createI18n({ legacy: false, locale, messages: { en, fr } })],
      stubs: { Teleport: true },
    },
  })
}

beforeEach(() => {
  activeProfileIdRef.value = 'profile-a'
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

    expect(wrapper.text()).toContain(en.dashboard.sync.categories.heading)
    expect(wrapper.text()).toContain(en.dashboard.sync.categories.neverSynced)

    const appearanceSwitch = wrapper.find('button[role="switch"][aria-label="Appearance & media"]')
    expect(appearanceSwitch.exists()).toBe(true)
    await appearanceSwitch.trigger('click')
    await flushPromises()

    expect(mocks.invoke).toHaveBeenCalledWith('sync_set_category_policy', {
      policy: expect.objectContaining({ appearance: false, learning: true }),
    })

    const syncBtn = wrapper.findAll('button').find((b) => b.text().includes(en.dashboard.sync.syncNow))
    expect(syncBtn).toBeDefined()
    await syncBtn!.trigger('click')
    await flushPromises()

    expect(wrapper.text()).toContain('1 paired device could not be reached')
    expect(wrapper.text()).toContain('DialFailure')
  })

  it('shows locally-held restored preferences and requires explicit confirmation to release them', async () => {
    const wrapper = renderSync()
    await flushPromises()

    expect(wrapper.text()).toContain('Restored preferences held locally (1)')
    expect(wrapper.text()).toContain('ui.theme = dark')

    const releaseBtn = wrapper.findAll('button').find((b) => b.text() === 'Release to sync')
    expect(releaseBtn).toBeDefined()
    await releaseBtn!.trigger('click')
    await flushPromises()

    // Not released yet before explicit confirmation
    expect(mocks.invoke).not.toHaveBeenCalledWith('sync_release_restored_holds', expect.anything())

    const confirmButtons = wrapper.findAll('button').filter((b) => b.text() === 'Release to sync')
    const dialogConfirm = confirmButtons[confirmButtons.length - 1]
    expect(dialogConfirm).toBeDefined()
    await dialogConfirm!.trigger('click')
    await flushPromises()

    expect(mocks.invoke).toHaveBeenCalledWith('sync_release_restored_holds', {
      approvals: [
        {
          key: 'ui.theme',
          expected_value: 'dark',
          expected_revision: 'review-rev-1',
        },
      ],
    })
    expect(wrapper.text()).toContain('Released 1 preferences for cross-device sync.')
  })

  it('shows pending conflicts and resolves them via backend command', async () => {
    const wrapper = renderSync()
    await flushPromises()

    expect(wrapper.text()).toContain('Pending conflicts (1)')
    const applyRemoteBtn = wrapper.findAll('button').find((b) => b.text() === 'Apply remote')
    expect(applyRemoteBtn).toBeDefined()
    await applyRemoteBtn!.trigger('click')
    await flushPromises()

    expect(mocks.invoke).toHaveBeenCalledWith('sync_resolve_conflict', {
      key: 'ui.theme',
      choice: 'apply_remote',
      expectedLocalValue: 'dark',
      expectedRemoteValue: 'light',
      expectedRevision: 'conflict-rev-1',
    })
    expect(mocks.settingsRefresh).toHaveBeenCalled()
  })

  it('suspends replication with explicit safe recovery UI when policy or strategy is malformed', async () => {
    let policyRecovered = false
    let strategyRecovered = false
    setupDefaultInvoke({
      sync_get_category_policy: () => {
        if (!policyRecovered) {
          return Promise.reject(new Error('corrupt sync category policy: expected JSON object'))
        }
        return {
          appearance: false,
          input: false,
          learning: false,
          notifications: false,
          chat: false,
          guardian: false,
          integrity: false,
          privacy: false,
        }
      },
      sync_set_category_policy: (args?: Record<string, unknown>) => {
        policyRecovered = true
        return args?.policy
      },
      sync_get_conflict_strategy: () => {
        if (!strategyRecovered) {
          return Promise.reject(new Error("corrupt sync conflict strategy: 'bogus'"))
        }
        return 'manual'
      },
      sync_set_conflict_strategy: (args?: Record<string, unknown>) => {
        strategyRecovered = true
        return args?.strategy
      },
    })

    const wrapper = renderSync()
    await flushPromises()

    expect(wrapper.text()).toContain(en.dashboard.sync.suspended.title)
    const syncBtn = wrapper.findAll('button').find((b) => b.text().includes(en.dashboard.sync.syncNow))
    expect(syncBtn?.attributes('disabled')).toBeDefined()

    const pauseAllBtn = wrapper
      .findAll('button')
      .find((b) => b.text().includes(en.dashboard.sync.suspended.pauseAllCategories))
    expect(pauseAllBtn).toBeDefined()
    await pauseAllBtn!.trigger('click')
    await flushPromises()

    expect(mocks.invoke).toHaveBeenCalledWith('sync_set_category_policy', {
      policy: {
        appearance: false,
        input: false,
        learning: false,
        notifications: false,
        chat: false,
        guardian: false,
        integrity: false,
        privacy: false,
      },
    })

    const setManualBtn = wrapper
      .findAll('button')
      .find((b) => b.text().includes(en.dashboard.sync.suspended.setManualConflicts))
    expect(setManualBtn).toBeDefined()
    await setManualBtn!.trigger('click')
    await flushPromises()

    expect(mocks.invoke).toHaveBeenCalledWith('sync_set_conflict_strategy', {
      strategy: 'manual',
    })
    expect(wrapper.text()).not.toContain(en.dashboard.sync.suspended.title)
    expect(syncBtn?.attributes('disabled')).toBeUndefined()
  })

  it('refreshes and requires re-review on stale hold release or stale conflict replacement', async () => {
    let holdListCalls = 0
    let conflictListCalls = 0
    setupDefaultInvoke({
      sync_list_restored_holds: () => {
        holdListCalls += 1
        if (holdListCalls === 1) return [sampleHold]
        return [
          {
            ...sampleHold,
            current_value: 'light',
            review_revision: 'review-rev-2',
          },
        ]
      },
      sync_release_restored_holds: () =>
        Promise.reject(
          new Error(
            "stale hold release: 'ui.theme' value changed since you reviewed it; refresh and re-review before releasing",
          ),
        ),
      sync_list_conflicts: () => {
        conflictListCalls += 1
        if (conflictListCalls === 1) {
          return [{ ...sampleConflict, relaxes_restriction: true }]
        }
        return [
          {
            ...sampleConflict,
            remote_value: 'system',
            review_revision: 'conflict-rev-2',
            relaxes_restriction: true,
          },
        ]
      },
      sync_resolve_conflict: () =>
        Promise.reject(
          new Error(
            "stale conflict review for 'ui.theme': conflict changed since you reviewed it; refresh and re-review",
          ),
        ),
    })

    const wrapper = renderSync()
    await flushPromises()

    expect(wrapper.text()).toContain(en.dashboard.sync.conflicts.relaxesRestrictionBadge)

    // Attempt stale hold release -> refused and refreshed to show new value 'light'.
    const releaseBtn = wrapper.findAll('button').find((b) => b.text() === 'Release to sync')
    await releaseBtn!.trigger('click')
    await flushPromises()
    const confirmButtons = wrapper.findAll('button').filter((b) => b.text() === 'Release to sync')
    await confirmButtons[confirmButtons.length - 1]!.trigger('click')
    await flushPromises()

    expect(wrapper.text()).toContain(en.dashboard.sync.holds.staleNotice)
    expect(wrapper.text()).toContain('ui.theme = light')
    expect(wrapper.text()).toContain(en.dashboard.sync.holds.changedSinceRestore)

    // Attempt stale conflict resolve -> refused and refreshed to show new remote value 'system'.
    const applyRemoteBtn = wrapper.findAll('button').find((b) => b.text() === 'Apply remote')
    await applyRemoteBtn!.trigger('click')
    await flushPromises()

    expect(wrapper.text()).toContain(en.dashboard.sync.conflicts.staleNotice)
    expect(wrapper.text()).toContain('system')
  })

  it('supports encrypted backup export, verify/diff, selective local restore, and invalidates stale previews', async () => {
    const wrapper = renderSync()
    await flushPromises()

    const backupTab = wrapper
      .findAll('button[role="tab"]')
      .find((b) => b.text().includes('Preference backup'))
    expect(backupTab).toBeDefined()
    await backupTab!.trigger('click')
    await flushPromises()

    expect(wrapper.text()).toContain('consent/sharing toggles, and sync policy are excluded')

    const passwordInputs = wrapper.findAll('input[type="password"]')
    await passwordInputs[0]!.setValue('correct-horse-battery')
    await passwordInputs[1]!.setValue('correct-horse-battery')
    const exportBtn = wrapper
      .findAll('button')
      .find((b) => b.text().includes('Create encrypted backup'))
    await exportBtn!.trigger('click')
    await flushPromises()

    expect(mocks.invoke).toHaveBeenCalledWith(
      'sync_export_preference_backup',
      expect.objectContaining({ passphrase: 'correct-horse-battery' }),
    )

    // Verify backup
    const textarea = wrapper.find('textarea')
    await textarea.setValue(sampleExport.bundle_json)
    await passwordInputs[2]!.setValue('correct-horse-battery')
    const verifyBtn = wrapper
      .findAll('button')
      .find((b) => b.text().includes('Verify & inspect diff'))
    await verifyBtn!.trigger('click')
    await flushPromises()

    expect(wrapper.text()).toContain('Verified (aes-256-gcm · argon2id)')
    const rejectedCheckbox = wrapper.find('input[type="checkbox"][aria-label="cardano.chain_api_key"]')
    expect(rejectedCheckbox.attributes('disabled')).toBeDefined()

    // Changing passphrase invalidates the prior preview and selection immediately
    await passwordInputs[2]!.setValue('different-passphrase')
    await flushPromises()
    expect(wrapper.text()).not.toContain('Verified (aes-256-gcm · argon2id)')

    // Re-verify and confirm selective restore
    await passwordInputs[2]!.setValue('correct-horse-battery')
    await verifyBtn!.trigger('click')
    await flushPromises()

    const restoreBtn = wrapper
      .findAll('button')
      .find((b) => b.text().includes('Restore selected (1)'))
    expect(restoreBtn).toBeDefined()
    await restoreBtn!.trigger('click')
    await flushPromises()

    const confirmBtn = wrapper.findAll('button').find((b) => b.text() === 'Apply locally')
    expect(confirmBtn).toBeDefined()
    await confirmBtn!.trigger('click')
    await flushPromises()

    expect(mocks.invoke).toHaveBeenCalledWith('sync_restore_preference_backup', {
      bundleJson: sampleExport.bundle_json,
      passphrase: 'correct-horse-battery',
      selectedKeys: ['ui.theme'],
    })
    expect(wrapper.text()).toContain('Restored 1 preferences locally (1 held for sync review, 0 skipped).')
  })

  it('invalidates preview on profile switch and surfaces partial sync refresh failures', async () => {
    mocks.settingsRefresh.mockRejectedValueOnce(new Error('settings refresh unavailable'))
    const wrapper = renderSync()
    await flushPromises()

    const syncBtn = wrapper.findAll('button').find((b) => b.text().includes(en.dashboard.sync.syncNow))
    await syncBtn!.trigger('click')
    await flushPromises()

    expect(wrapper.text()).toContain('refreshing local state partially failed')
    expect(wrapper.text()).toContain('settings refresh unavailable')

    // Switch to backup tab, verify, then switch active profile
    const backupTab = wrapper
      .findAll('button[role="tab"]')
      .find((b) => b.text().includes('Preference backup'))
    await backupTab!.trigger('click')
    await flushPromises()

    await wrapper.find('textarea').setValue(sampleExport.bundle_json)
    const passwordInputs = wrapper.findAll('input[type="password"]')
    await passwordInputs[2]!.setValue('correct-horse-battery')
    const verifyBtn = wrapper
      .findAll('button')
      .find((b) => b.text().includes('Verify & inspect diff'))
    await verifyBtn!.trigger('click')
    await flushPromises()
    expect(wrapper.text()).toContain('Verified (aes-256-gcm · argon2id)')

    activeProfileIdRef.value = 'profile-b'
    await flushPromises()
    expect(wrapper.text()).not.toContain('Verified (aes-256-gcm · argon2id)')
  })

  it('keeps account recovery clearly separate and renders translated French catalog', async () => {
    const wrapper = renderSync('fr')
    await flushPromises()

    const recoveryTab = wrapper
      .findAll('button[role="tab"]')
      .find((b) => b.text().includes(fr.dashboard.sync.tabs.recovery))
    expect(recoveryTab).toBeDefined()
    await recoveryTab!.trigger('click')
    await flushPromises()

    expect(wrapper.text()).toContain(fr.dashboard.sync.recovery.heading)
    const openBtn = wrapper
      .findAll('button')
      .find((b) => b.text().includes(fr.dashboard.sync.recovery.openSecuritySettings))
    expect(openBtn).toBeDefined()
    await openBtn!.trigger('click')
    expect(mocks.routerPush).toHaveBeenCalledWith('/settings/security')
  })

  it('shows a paired device coming online and syncing while the page is open', async () => {
    vi.useFakeTimers()
    try {
      let online = false
      let reads = 0
      setupDefaultInvoke({
        sync_status: () => {
          reads += 1
          return {
            device_count: 1,
            queue_length: 0,
            auto_sync: true,
            last_sync: null,
            devices: [
              {
                device_id: 'dev-remote',
                device_name: 'Phone',
                last_synced: online ? '2026-12-15T01:00:00Z' : null,
                tables_synced: 0,
                is_online: online,
              },
            ],
          }
        },
      })
      const wrapper = renderSync()
      await flushPromises()
      expect(wrapper.text()).toContain(en.common.status.offline)

      online = true
      await vi.advanceTimersByTimeAsync(10_000)
      await flushPromises()
      expect(wrapper.text()).toContain(en.dashboard.sync.device.online)
      expect(wrapper.text()).not.toContain(en.common.status.offline)

      wrapper.unmount()
      const readsWhenLeft = reads
      await vi.advanceTimersByTimeAsync(60_000)
      expect(reads).toBe(readsWhenLeft)
    } finally {
      vi.useRealTimers()
    }
  })
})
