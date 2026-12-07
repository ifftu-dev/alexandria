import { expect, test } from '@playwright/test'
import { familyPlannerFixture } from './familyPlannerFixture'

for (const width of [390, 1200]) {
  for (const pending of [false, true]) {
    test(`normal boot opens the ${pending ? 'learner confirmation gate' : 'saved guardian planner'} at ${width}px`, async ({ page }) => {
      await page.setViewportSize({ width, height: 850 })
      await page.addInitScript(({ pending, week }) => {
        const profile = { id: 'family', display_name: pending ? 'River' : 'Sam', color: '#774400', avatar: { kind: 'emoji', value: '🌱' } }
        let confirmed = false
        const values: Record<string, unknown> = {
          list_profiles: [profile], get_active_profile_id: profile.id, get_profile_session_token: 'session',
          get_profile: { ...profile, stake_address: 'stake-family' }, get_wallet_info: { stake_address: 'stake-family' },
          get_account_status: { roles: pending ? ['learner'] : ['learner','parent'], activation_state: pending ? 'pending_guardian' : 'active', is_minor: pending },
          list_settings: [{ key: 'guardian.start_screen', current_value: 'planner', scope: 'sync', kind: 'string' }],
          family_planner_week: week, get_profile_cleanup_required: false, 'plugin:event|listen': 1,
          p2p_status: { is_running: false, connected_peers: 0, listening_addresses: [] },
          notifications_unread_count: 0, guardian_list_links: [], guardian_list_local_notebooks: [],
        }
        Object.assign(window, {
          __TAURI_EVENT_PLUGIN_INTERNALS__: { unregisterListener: () => {} },
          __TAURI_INTERNALS__: {
            metadata: { currentWindow: { label: 'main' }, currentWebview: { label: 'main' } },
            transformCallback: () => 1, unregisterCallback: () => {},
            invoke: async (cmd: string, args: Record<string, unknown> = {}) => {
              if (cmd === 'guardian_pending_offers') return { has_invite: true, offers: [{ id: 'sam-offer', adult_name: 'Sam', adult_did: 'did:key:sam', confirmed }] }
              if (cmd === 'guardian_decide_offer') { confirmed = args.id === 'sam-offer' && args.accept === true; return null }
              return values[cmd] ?? (cmd.startsWith('list_') || cmd.endsWith('_list') ? [] : null)
            },
          },
        })
      }, { pending, week: familyPlannerFixture() })
      await page.goto('/')
      if (pending) {
        await expect(page).toHaveURL(/\/guardian-gate$/)
        await expect(page.getByRole('heading', { name: 'Allow Sam to receive future learning updates?' })).toBeVisible()
        await expect(page.getByText(/They can see updates such as a completed reading lesson/).last()).toBeVisible()
        await page.getByRole('button', { name: 'Confirm', exact: true }).click()
        await expect(page.getByRole('status').filter({ hasText: 'Waiting for device' })).toBeVisible()
      } else {
        await expect(page).toHaveURL(/\/guardian$/)
        await expect(page.getByRole('tab', { name: 'Week planner' })).toHaveAttribute('aria-selected', 'true')
        await expect(page.getByRole('heading', { name: '15 min this week' })).toBeVisible()
      }
    })
  }
}
