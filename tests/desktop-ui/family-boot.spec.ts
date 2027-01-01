import { expect, test } from '@playwright/test'
import { familyPlannerFixture } from './familyPlannerFixture'

for (const width of [390, 1200]) {
  for (const pending of [false, true]) {
    test(`normal boot opens the ${pending ? 'learner confirmation gate' : 'saved guardian planner'} at ${width}px`, async ({ page }) => {
      await page.setViewportSize({ width, height: 850 })
      await page.addInitScript(({ pending, week }) => {
        const profile = { id: 'family', display_name: pending ? 'River' : 'Sam', color: '#774400', avatar: { kind: 'emoji', value: '🌱' } }
        let answered = false
        const values: Record<string, unknown> = {
          list_profiles: [profile], get_active_profile_id: profile.id, get_profile_session_token: 'session',
          get_profile: { ...profile, stake_address: 'stake-family' }, get_wallet_info: { stake_address: 'stake-family' },
          get_account_status: { roles: pending ? ['learner'] : ['learner','parent'], activation_state: pending ? 'pending_guardian' : 'active', is_minor: pending },
          list_settings: [{ key: 'guardian.start_screen', current_value: 'planner', scope: 'sync', kind: 'string' },
            { key: 'workspace.added', current_value: pending ? '[]' : '["family"]', scope: 'device', kind: 'json' },
            { key: 'workspace.current', current_value: pending ? 'learn' : 'family', scope: 'device', kind: 'string' }],
          family_planner_week: week, get_profile_cleanup_required: false, 'plugin:event|listen': 1,
          p2p_status: { is_running: false, connected_peers: 0, listening_addresses: [] },
          notifications_unread_count: 0, guardian_list_links: [], guardian_list_local_notebooks: [], guardian_list_requests: [], guardian_my_requests: [],
        }
        Object.assign(window, {
          __TAURI_EVENT_PLUGIN_INTERNALS__: { unregisterListener: () => {} },
          __TAURI_INTERNALS__: {
            metadata: { currentWindow: { label: 'main' }, currentWebview: { label: 'main' } },
            transformCallback: () => 1, unregisterCallback: () => {},
            invoke: async (cmd: string, args: Record<string, unknown> = {}) => {
              if (cmd === 'guardian_activation_list') return pending ? [{ id: 'sam-invite', side: 'child', step: answered ? 'finishing' : 'confirm',
                other_name: 'Sam', presence: 'open', other_seen_at: null, next_retry_at: null, pictures: ['owl', 'kite', 'pear'], code: null,
                expires_at: null, offer_id: 'sam-offer', answered }] : []
              if (cmd === 'guardian_decide_offer') { answered = args.id === 'sam-offer' && args.accept === true; return null }
              return values[cmd] ?? (cmd.startsWith('list_') || cmd.endsWith('_list') ? [] : null)
            },
          },
        })
      }, { pending, week: familyPlannerFixture() })
      await page.goto('/')
      if (pending) {
        await expect(page).toHaveURL(/\/guardian-gate$/)
        await expect(page.getByRole('heading', { name: 'Is Sam your guardian?' })).toBeVisible()
        await expect(page.getByText('Saying yes shares your name and learning updates with Sam.')).toBeVisible()
        await page.getByText('What Sam will see').click()
        await expect(page.getByText(/They can see updates such as a completed reading lesson/).last()).toBeVisible()
        await page.getByRole('button', { name: 'Yes, Sam is my guardian' }).click()
        await expect(page.getByRole('heading', { name: 'Linking you with Sam…' })).toBeVisible()
      } else {
        await expect(page).toHaveURL(/\/guardian$/)
        await expect(page.getByRole('tab', { name: 'Week planner' })).toHaveAttribute('aria-selected', 'true')
        await expect(page.getByRole('heading', { name: '15 min this week' })).toBeVisible()
      }
    })
  }
}
