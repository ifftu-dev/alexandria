import type { Page } from '@playwright/test'
import type { GuardianActivation } from '../../src/types'

export type GateStatus = 'pending' | 'fail' | 'active'

/** A learner-side tracker entry, `step` and the rest filled in as given. */
export function childEntry(over: Partial<GuardianActivation> = {}): GuardianActivation {
  return {
    id: 'invite-hash', side: 'child', step: 'code', other_name: null, presence: 'never', other_seen_at: null,
    next_retry_at: null, pictures: [], code: 'alexandria-guardian:eyJ2IjoxfQ', expires_at: '2026-12-26T10:00:00Z',
    offer_id: null, answered: false, ...over,
  }
}

/**
 * Boot the real app as a learner waiting for a guardian, with `entries` as the
 * activation tracker's links. `setGateStatus` then decides what the next
 * `get_account_status` answers: still waiting, a failed read, or activated.
 * Showing a code adds one code entry; answering an offer moves it on.
 */
export async function openGuardianGate(page: Page, { theme = 'light' as 'light' | 'dark', width = 360, entries = [] as GuardianActivation[] } = {}) {
  await page.setViewportSize({ width, height: width < 600 ? 780 : 860 })
  await page.emulateMedia({ colorScheme: theme })
  const fresh = childEntry()
  await page.addInitScript(({ theme, entries, fresh }) => {
    localStorage.setItem('alexandria.theme', theme)
    const profile = { id: 'river', display_name: 'River', color: '#774400', avatar: { kind: 'emoji', value: '🌱' } }
    const state = { status: 'pending', entries, calls: [] as unknown[] }
    const values: Record<string, unknown> = {
      list_profiles: [profile], get_active_profile_id: profile.id, get_profile_session_token: 'session',
      get_profile: { ...profile, stake_address: 'stake-river' }, get_wallet_info: { stake_address: 'stake-river' },
      list_settings: [{ key: 'ui.theme', current_value: theme, scope: 'device', kind: 'string' }],
      get_profile_cleanup_required: false, 'plugin:event|listen': 1,
      p2p_status: { is_running: false, connected_peers: 0, listening_addresses: [] },
      notifications_unread_count: 0,
    }
    Object.assign(window, {
      gateFixture: state,
      __TAURI_EVENT_PLUGIN_INTERNALS__: { unregisterListener: () => {} },
      __TAURI_INTERNALS__: {
        metadata: { currentWindow: { label: 'main' }, currentWebview: { label: 'main' } },
        transformCallback: () => 1, unregisterCallback: () => {},
        invoke: async (cmd: string, args: Record<string, unknown> = {}) => {
          state.calls.push([cmd, args])
          if (cmd === 'guardian_activation_list') return state.entries
          if (cmd === 'guardian_create_invite') {
            state.entries = [fresh]
            return fresh.code
          }
          if (cmd === 'guardian_decide_offer') {
            state.entries = state.entries.map((e): GuardianActivation => (e.offer_id === args.id && args.accept === true ? { ...e, step: 'finishing', answered: true } : e))
            return null
          }
          if (cmd === 'get_account_status') {
            if (state.status === 'fail') throw new Error('database is locked')
            return { roles: ['learner'], activation_state: state.status === 'active' ? 'active' : 'pending_guardian', is_minor: true }
          }
          return values[cmd] ?? (cmd.startsWith('list_') || cmd.endsWith('_list') ? [] : null)
        },
      },
    })
  }, { theme, entries, fresh })
  await page.goto('/')
  await page.waitForURL(/\/guardian-gate$/)
}

export async function setGateStatus(page: Page, status: GateStatus) {
  await page.evaluate((s) => { (window as unknown as { gateFixture: { status: string } }).gateFixture.status = s }, status)
}
