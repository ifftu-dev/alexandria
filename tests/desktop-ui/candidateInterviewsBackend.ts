import type { HeldPanelSeat, HiringRecord, OrgCheck, OrgInterview, OrgOffer } from '@/types'
import type { SettingEntry } from '@/composables/useSettings'

const CLOUD = 'https://cloud.example'
const acme: OrgCheck = { domain: 'acme.example', name: 'Acme Hiring', verified: true, problem: null }

/**
 * The candidate's hiring over a fake host, for the Interviews page inside the
 * app layout: an accepted interview whose room is open, two invitations, an
 * offer, a panel seat and an earlier answer. `empty` gives none of them.
 * Nothing here contacts Cloud or opens a room; unknown commands are recorded
 * in `unexpected` and answered with an empty list or null. `theme` is the
 * profile's theme setting, which the app layout applies.
 */
export function candidateInterviewsBackend(options: { empty?: boolean, theme?: 'light' | 'dark' } = {}) {
  const now = Math.floor(Date.now() / 1000)
  const invitation = (id: string, role: string): OrgInterview => ({
    directory_url: CLOUD,
    invite: {
      id, audience: 'a', nonce: 'n', organization: 'Acme', subject_did: 'did:key:z6MkMe', role_label: role,
      message: 'We would like to talk about the role and your recent assessment.', mode: 'alexandria',
      proposed_slots: [now + 86_400, now + 2 * 86_400, now + 3 * 86_400], meeting_url: null, run_id: null,
      created_at: now - 3600, expires_at: now + 7 * 86_400, integrity_check: true,
    },
    orgProof: null,
    org: acme,
  })
  const invitations = options.empty ? [] : [invitation('inv-1', 'Backend engineer'), invitation('inv-2', 'Platform engineer')]
  const offers: OrgOffer[] = options.empty ? [] : [{
    directory_url: CLOUD,
    offer: {
      id: 'off-1', audience: 'a', nonce: 'n', organization: 'Acme', subject_did: 'did:key:z6MkMe', interview_id: 'int-0',
      role_label: 'Data engineer', terms: 'Full time, hybrid, Bengaluru.', start_date: '2027-01-04',
      created_at: now - 7200, expires_at: now + 5 * 86_400,
    },
    orgProof: null,
    org: acme,
  }]
  const history: HiringRecord[] = options.empty ? [] : [
    {
      id: 'int-next', kind: 'interview', directory_url: CLOUD, organization: 'Globex Corporation', role_label: 'Site reliability engineer',
      decision: 'accept', chosen_slot: now + 5 * 60, meeting_url: null, responded_at: '2026-12-01T10:00:00Z',
      payload_json: JSON.stringify({ response: { decision: 'accept', invite: { mode: 'alexandria' } } }),
    },
    {
      id: 'int-old', kind: 'interview', directory_url: CLOUD, organization: 'Initech', role_label: 'Analyst',
      decision: 'decline', chosen_slot: null, meeting_url: null, responded_at: '2026-11-20T10:00:00Z',
      payload_json: JSON.stringify({ response: { decision: 'decline', decline_reason: 'no_time_works', note: 'Mornings' } }),
    },
  ]
  const seats: HeldPanelSeat[] = options.empty ? [] : [{
    session_id: 'seat-1', organization: 'Umbrella', title: 'Engineering Manager · Demo Learner', status: 'ready',
    created_at: '2026-12-01T09:00:00Z', ended_at: null, scorecard_sent_at: null,
  }]

  const entry = (key: string, kind: SettingEntry['kind'], value: string): SettingEntry => ({
    key, scope: 'sync', category: '', label: key, description: '', kind, default_value: value, current_value: value, is_default: true,
  })
  // The app layout applies the profile's theme, so the fixture's theme is that setting.
  const settings: SettingEntry[] = [
    entry('ui.sidebar_collapsed', 'bool', 'false'), entry('ui.sidebar_sections', 'json', '{}'),
    entry('ui.theme', 'string', options.theme ?? 'light'),
  ]

  const answers: Record<string, unknown> = {
    get_incompatible_profile_data: null, get_profile_cleanup_required: false, list_profiles: [],
    get_active_profile_id: 'profile-candidate', get_profile_session_token: 'session-candidate',
    get_account_status: { roles: ['learner'], activation_state: 'active', is_minor: false },
    p2p_status: { is_running: false, peer_id: null, listening_addresses: [], connected_peers: 0, subscribed_topics: [], nat_status: 'unknown', relay_addresses: [] },
    hydrate_catalog_courses: 0, notifications_unread_count: 0,
    hiring_interviews: { items: invitations, problems: [] },
    hiring_offers: { items: offers, problems: [] },
    hiring_history: history,
    interview_panel_seats: seats,
  }
  const unexpected: string[] = []
  let nextCallback = 1

  async function invoke(command: string, args?: Record<string, unknown>): Promise<unknown> {
    switch (command) {
      case 'plugin:event|listen': return (args as { handler: number }).handler
      case 'plugin:event|unlisten': return null
      case 'list_settings': return structuredClone(settings)
      case 'set_setting': return null
    }
    if (command in answers) return structuredClone(answers[command])
    unexpected.push(command)
    return command.startsWith('list_') || command.endsWith('_list') ? [] : null
  }

  return {
    invoke,
    transformCallback: () => nextCallback++,
    unregisterCallback: () => {},
    unregisterListener: () => {},
    unexpected,
  }
}
