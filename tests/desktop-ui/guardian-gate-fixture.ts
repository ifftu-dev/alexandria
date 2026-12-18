import type { Page } from '@playwright/test'

export type GateStatus = 'pending' | 'fail' | 'active'

/**
 * Boot the real app as a learner waiting for a guardian. `setGateStatus`
 * then decides what the next `get_account_status` answers: still waiting, a
 * failed read, or activated.
 */
export async function openGuardianGate(page: Page, { theme = 'light' as 'light' | 'dark' } = {}) {
  await page.setViewportSize({ width: 360, height: 780 })
  await page.emulateMedia({ colorScheme: theme })
  await page.addInitScript((theme) => {
    localStorage.setItem('alexandria.theme', theme)
    const profile = { id: 'river', display_name: 'River', color: '#774400', avatar: { kind: 'emoji', value: '🌱' } }
    const state = { status: 'pending' }
    const values: Record<string, unknown> = {
      list_profiles: [profile], get_active_profile_id: profile.id, get_profile_session_token: 'session',
      get_profile: { ...profile, stake_address: 'stake-river' }, get_wallet_info: { stake_address: 'stake-river' },
      list_settings: [{ key: 'ui.theme', current_value: theme, scope: 'device', kind: 'string' }],
      get_profile_cleanup_required: false, 'plugin:event|listen': 1,
      p2p_status: { is_running: false, connected_peers: 0, listening_addresses: [] },
      notifications_unread_count: 0, guardian_pending_offers: { has_invite: false, offers: [] },
    }
    Object.assign(window, {
      gateFixture: state,
      __TAURI_EVENT_PLUGIN_INTERNALS__: { unregisterListener: () => {} },
      __TAURI_INTERNALS__: {
        metadata: { currentWindow: { label: 'main' }, currentWebview: { label: 'main' } },
        transformCallback: () => 1, unregisterCallback: () => {},
        invoke: async (cmd: string) => {
          if (cmd === 'get_account_status') {
            if (state.status === 'fail') throw new Error('database is locked')
            return { roles: ['learner'], activation_state: state.status === 'active' ? 'active' : 'pending_guardian', is_minor: true }
          }
          return values[cmd] ?? (cmd.startsWith('list_') || cmd.endsWith('_list') ? [] : null)
        },
      },
    })
  }, theme)
  await page.goto('/')
  await page.waitForURL(/\/guardian-gate$/)
}

export async function setGateStatus(page: Page, status: GateStatus) {
  await page.evaluate((s) => { (window as unknown as { gateFixture: { status: string } }).gateFixture.status = s }, status)
}
