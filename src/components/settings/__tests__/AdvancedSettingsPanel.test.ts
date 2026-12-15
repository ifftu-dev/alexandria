import { beforeEach, describe, expect, it, vi } from 'vitest'
import { mount } from '@vue/test-utils'
import { nextTick, ref } from 'vue'
import type { BulkResetOutcome, BulkUndoOutcome, SettingEntry } from '@/composables/useSettings'

const mocks = vi.hoisted(() => ({
  invoke: vi.fn<(command: string, args?: Record<string, unknown>) => Promise<unknown>>(),
  listen: vi.fn<(event: string, callback: () => Promise<void>) => Promise<() => void>>(),
  isInstructorMode: { value: false },
  isInstructor: { value: false },
  isParent: { value: false },
}))

vi.mock('@/composables/useLocalApi', () => ({ useLocalApi: () => ({ invoke: mocks.invoke }) }))
vi.mock('@tauri-apps/api/event', () => ({ listen: mocks.listen }))
vi.mock('@/composables/useMode', () => ({
  useMode: () => ({ isInstructorMode: ref(mocks.isInstructorMode.value) }),
}))
vi.mock('@/composables/useAccountStatus', () => ({
  useAccountStatus: () => ({
    isInstructor: ref(mocks.isInstructor.value),
    isParent: ref(mocks.isParent.value),
  }),
}))
vi.mock('vue-i18n', () => ({
  useI18n: () => ({
    t: (key: string, params?: Record<string, unknown>) =>
      params ? `${key}:${JSON.stringify(params)}` : key,
  }),
}))

function buildEntries(): SettingEntry[] {
  return [
    {
      key: 'settings.view_tier',
      scope: 'device',
      category: 'Settings',
      label: 'Detail level',
      description: 'Settings view tier',
      kind: 'string',
      default_value: 'essentials',
      current_value: 'essentials',
      is_default: true,
      policy: {
        sensitivity: 'standard',
        sync_category: null,
        backup_eligibility: 'excluded',
        reset_policy: 'allow_bulk',
        raw_editor: 'editable',
        role_visibility: 'all',
        log_policy: 'full',
        policy_control: false,
        ipc_mutable: true,
        dedicated_section: null,
      },
    },
    {
      key: 'ui.theme',
      scope: 'sync',
      category: 'Appearance',
      label: 'Theme',
      description: 'App color theme',
      kind: 'string',
      default_value: 'system',
      current_value: 'dark',
      is_default: false,
      policy: {
        sensitivity: 'standard',
        sync_category: 'appearance',
        backup_eligibility: 'eligible',
        reset_policy: 'allow_bulk',
        raw_editor: 'editable',
        role_visibility: 'all',
        log_policy: 'full',
        policy_control: false,
        ipc_mutable: true,
        dedicated_section: null,
      },
    },
    {
      key: 'ai.local_only',
      scope: 'sync',
      category: 'AI',
      label: 'Local models only',
      description: 'Keep AI inference local',
      kind: 'bool',
      default_value: 'false',
      current_value: 'true',
      is_default: false,
      policy: {
        sensitivity: 'privacy_or_security',
        sync_category: 'chat',
        backup_eligibility: 'excluded',
        reset_policy: 'protected',
        raw_editor: 'dedicated_panel_only',
        role_visibility: 'all',
        log_policy: 'full',
        policy_control: false,
        ipc_mutable: true,
        dedicated_section: 'assistants',
      },
    },
    {
      key: 'privacy.credential_stopped_ids',
      scope: 'sync',
      category: 'Privacy',
      label: 'Stopped credentials',
      description: 'Credentials excluded from sharing',
      kind: 'json',
      default_value: '[]',
      current_value: '["cred-1"]',
      is_default: false,
      policy: {
        sensitivity: 'privacy_or_security',
        sync_category: 'privacy',
        backup_eligibility: 'excluded',
        reset_policy: 'protected',
        raw_editor: 'dedicated_panel_only',
        role_visibility: 'all',
        log_policy: 'key_only',
        policy_control: false,
        ipc_mutable: true,
        dedicated_section: 'security',
      },
    },
    {
      key: 'cardano.chain_api_key',
      scope: 'device',
      category: 'Cardano',
      label: 'Chain API key',
      description: 'Blockfrost API token',
      kind: 'string',
      default_value: '',
      current_value: 'secret-token-123',
      is_default: false,
      policy: {
        sensitivity: 'secret',
        sync_category: null,
        backup_eligibility: 'excluded',
        reset_policy: 'protected',
        raw_editor: 'editable',
        role_visibility: 'all',
        log_policy: 'redacted',
        policy_control: false,
        ipc_mutable: true,
        dedicated_section: null,
      },
    },
    {
      key: 'sync.pending_conflicts',
      scope: 'device',
      category: 'Sync',
      label: 'Pending sync conflicts',
      description: 'Internal conflict queue',
      kind: 'json',
      default_value: '[]',
      current_value: '[{"key":"ui.theme"}]',
      is_default: false,
      policy: {
        sensitivity: 'internal',
        sync_category: null,
        backup_eligibility: 'excluded',
        reset_policy: 'forbidden',
        raw_editor: 'hidden',
        role_visibility: 'all',
        log_policy: 'redacted',
        policy_control: true,
        ipc_mutable: false,
        dedicated_section: null,
      },
    },
  ]
}

describe('AdvancedSettingsPanel policy enforcement', () => {
  let store: SettingEntry[]

  beforeEach(() => {
    vi.resetModules()
    store = buildEntries()
    mocks.isInstructor.value = false
    mocks.isInstructorMode.value = false
    mocks.isParent.value = false
    mocks.listen.mockReset().mockResolvedValue(() => {})
    mocks.invoke.mockReset().mockImplementation(async (cmd, args) => {
      if (cmd === 'list_settings') return store.map((e) => ({ ...e }))
      if (cmd === 'set_setting' && args) {
        const found = store.find((e) => e.key === args.key)
        if (found) {
          found.current_value = String(args.value)
          found.is_default = false
        }
        return undefined
      }
      if (cmd === 'reset_settings_bulk' && args) {
        const keys = Array.isArray(args.keys) ? (args.keys as string[]) : []
        const reset_keys: string[] = []
        const undo_snapshot: BulkResetOutcome['undo_snapshot'] = []
        for (const key of keys) {
          const found = store.find((e) => e.key === key)
          if (found && !found.is_default) {
            undo_snapshot.push({
              key,
              previous_value: found.current_value,
              previous_updated_at: null,
            })
            found.current_value = found.default_value
            found.is_default = true
            reset_keys.push(key)
          }
        }
        const outcome: BulkResetOutcome = {
          profile_id: 'session-1',
          reset_keys,
          skipped_protected: [],
          skipped_forbidden: [],
          undo_snapshot,
        }
        return outcome
      }
      if (cmd === 'undo_settings_bulk_reset') {
        const outcome: BulkUndoOutcome = {
          applied: false,
          restored_keys: [],
          stale_keys: ['ui.theme'],
        }
        return outcome
      }
      return undefined
    })
  })

  it('prevents raw editor bypass for dedicated-panel-only settings, masks secrets, and requires confirmation to reset protected secrets', async () => {
    const { useSettings } = await import('@/composables/useSettings')
    await useSettings().initialize()

    const { default: AdvancedSettingsPanel } = await import('../AdvancedSettingsPanel.vue')
    const wrapper = mount(AdvancedSettingsPanel, {
      global: {
        mocks: {
          $t: (key: string) => key,
        },
        stubs: {
          AppModal: {
            props: ['open', 'title'],
            template: '<div v-if="open" data-testid="confirm-modal"><slot /></div>',
          },
        },
      },
    })

    await nextTick()
    // Switch to 'all' tier to inspect both essentials and advanced keys.
    await wrapper.get('[data-testid="settings-tier-all"]').trigger('click')
    await nextTick()

    // Hidden internal key is never rendered.
    expect(wrapper.find('[data-testid="setting-row-sync.pending_conflicts"]').exists()).toBe(false)

    // Dedicated-panel-only settings have no raw checkbox/input and no raw reset button.
    const aiRow = wrapper.get('[data-testid="setting-row-ai.local_only"]')
    expect(aiRow.find('input[type="checkbox"]').exists()).toBe(false)
    expect(aiRow.find('[data-testid="setting-reset-ai.local_only"]').exists()).toBe(false)
    expect(aiRow.find('[data-testid="setting-protected-badge-ai.local_only"]').exists()).toBe(true)

    // Clicking "Open panel" emits open-section with the dedicated section id.
    await aiRow.get('[data-testid="setting-open-panel-ai.local_only"]').trigger('click')
    expect(wrapper.emitted('open-section')).toEqual([['assistants']])

    // Secret key renders masked password input and requires explicit confirmation modal to reset.
    const secretRow = wrapper.get('[data-testid="setting-row-cardano.chain_api_key"]')
    const secretInput = secretRow.get('input')
    expect(secretInput.attributes('type')).toBe('password')

    await wrapper.get('[data-testid="setting-reset-cardano.chain_api_key"]').trigger('click')
    await nextTick()
    expect(wrapper.find('[data-testid="confirm-modal"]').exists()).toBe(true)
    expect(mocks.invoke).not.toHaveBeenCalledWith('reset_settings_bulk', expect.anything())

    await wrapper.get('[data-testid="settings-confirm-protected-reset"]').trigger('click')
    await nextTick()
    expect(mocks.invoke).toHaveBeenCalledWith('reset_settings_bulk', {
      keys: ['cardano.chain_api_key'],
      includeProtected: true,
      confirmedRelaxation: true,
    })
  })

  it('bulk reset only resets allow_bulk keys, clears undo on profile lock, and surfaces stale undo warning', async () => {
    const { useSettings, clearSettingsCache } = await import('@/composables/useSettings')
    const { useSettingsHub } = await import('@/composables/useSettingsHub')
    await useSettings().initialize()

    const hub = useSettingsHub()
    const outcome = await hub.resetWithUndo([
      'ui.theme',
      'ai.local_only',
      'privacy.credential_stopped_ids',
      'sync.pending_conflicts',
    ])

    expect(outcome?.reset_keys).toEqual(['ui.theme'])
    expect(hub.lastResetSkippedProtected.value).toEqual([
      'ai.local_only',
      'privacy.credential_stopped_ids',
    ])
    expect(hub.lastResetUndo.value).not.toBeNull()

    // Stale undo surfaces stale_keys cleanly.
    const undoOutcome = await hub.undoLastReset()
    expect(undoOutcome?.applied).toBe(false)
    expect(hub.lastUndoStaleKeys.value).toEqual(['ui.theme'])

    // Profile lock clears pending undo state immediately.
    await hub.resetWithUndo(['ui.theme'])
    clearSettingsCache()
    await nextTick()
    expect(hub.lastResetUndo.value).toBeNull()
    expect(hub.lastUndoStaleKeys.value).toEqual([])
  })
})
