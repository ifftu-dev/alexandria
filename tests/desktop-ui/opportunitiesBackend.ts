import type {
  DirectoryPage, EmployerFacts, Goal, GroupProgress, KnownOrganisation, Opportunity, OpportunityDetail, OpportunityGap, OpportunityLinkCheck,
} from '@/types'

// Opportunities for the shell fixture. `?opportunities=` picks a scenario:
// `filled` (three openings, one closed, and a goal made from the first),
// `empty` (none yet), `failed` (the list cannot load), `gone` (opening an
// opening's link finds it withdrawn) and `offline` (its Cloud does not answer).
// The network Cloud is `https://cloud.fixture.test`; any other origin is foreign.

type Invoke = (command: string, args?: Record<string, unknown>) => Promise<unknown>
export type OpportunitiesScenario = 'filled' | 'empty' | 'failed' | 'gone' | 'offline'

const NETWORK_CLOUD = 'https://cloud.fixture.test'
const ORG = '7c0e8b5e-3f1a-4d2b-9a77-1f1e2d3c4b5a'
const days = (n: number) => new Date(Date.now() + n * 86_400_000).toISOString()

function opening(id: string, extra: Partial<Opportunity>): Opportunity {
  return {
    id, cloud_origin: NETWORK_CLOUD, org_id: ORG, listing_id: `${id}-listing`, version_id: `${id}-v1`, revision: 2,
    organisation: 'Alexandria', title: 'Founding engineer (Rust, Vue), remote', pay_range: '₹42–55 lakh a year, plus equity', pay_basis: null, pay: null,
    location: 'Remote, India', schedule: 'Full time', eligibility: 'Right to work in India.',
    responsibilities: 'Build the desktop and phone app with a small team: Rust for the node, Vue for the screens. Own features from design to release.',
    start_date: days(45), closes_at: days(26), effort_minutes: 170, native_requirements: 'Interviews need the Alexandria app', process: null,
    stages: [
      { key: 'apply', label: 'Apply', timing: 'async', expected_minutes: 20 },
      { key: 'skills', label: 'Skills interview', timing: 'live', expected_minutes: 60 },
      { key: 'pairing', label: 'Pairing exercise', timing: 'live', expected_minutes: 90 },
      { key: 'decision', label: 'Decision', timing: 'async', expected_minutes: null },
    ],
    groups: [
      { mode: 'all', minimum: 3, priority: 'essential', requirements: [{ skill_id: 'rust', min_bloom: 3 }, { skill_id: 'vue', min_bloom: 2 }, { skill_id: 'testing', min_bloom: 2 }] },
      { mode: 'at_least', minimum: 2, priority: 'preferred', requirements: [{ skill_id: 'p2p', min_bloom: 2 }, { skill_id: 'sql', min_bloom: 2 }, { skill_id: 'a11y', min_bloom: 1 }, { skill_id: 'tx.rust.tauri-mobile', min_bloom: 2 }] },
    ],
    notices: [{ id: 'n1', category: 'process', summary: 'Pairing exercise moved to stage 3.', details: '', effective_at: null, created_at: days(-10) }],
    domain: 'alexandria.example', verification_level: 'domain_verified', domain_checked_at: days(-1), domain_bound_at: days(-1), source: 'link',
    opened_at: days(-2), refreshed_at: days(-1), closed_at: null, ...extra,
  }
}

const OTHER_ORG = '2b9d4c11-5e6f-4a70-8b19-0c2d3e4f5a6b'
const CLOSED_ORG = '9a8b7c6d-5e4f-4321-8fed-cba987654321'
const openings: Opportunity[] = [
  opening('opp-founding', {}),
  opening('opp-platform', {
    org_id: OTHER_ORG, organisation: 'Kestrel Labs', title: 'Platform engineer', pay_range: '₹30–38 lakh a year', location: 'Bengaluru, hybrid',
    verification_level: 'entity_verified', domain: 'kestrel.example', notices: [], opened_at: days(-11),
  }),
  opening('opp-data', {
    org_id: CLOSED_ORG, cloud_origin: 'https://cloud.openshelf.example', organisation: 'Open Shelf Co-op', title: 'Data engineer', pay_range: '',
    pay_basis: 'equity_only', location: 'Remote', verification_level: 'unverified', domain: 'openshelf.example', domain_checked_at: null, domain_bound_at: null, notices: [],
    opened_at: days(-22), closed_at: days(-3), closes_at: days(-3),
  }),
]

const facts: EmployerFacts = {
  org_id: ORG, window_days: 365, minimum_sample: 5, response_hours_median: 46, responded: 31, feedback_due: 20, feedback_on_time: 18,
  feedback_late: 2, feedback_overdue: 0, interviews_held: 24, employer_no_shows: 0, fetched_at: days(-1),
}
const thinFacts: EmployerFacts = { ...facts, org_id: OTHER_ORG, response_hours_median: null, responded: 2, feedback_due: 1, feedback_on_time: 1, feedback_late: 0, interviews_held: 2 }

const names: Record<string, string> = {
  rust: 'Rust systems programming', vue: 'Vue 3 front end', testing: 'Automated testing', p2p: 'Peer-to-peer networking', sql: 'SQL', a11y: 'Web accessibility',
}
const cred = (id: string, credential_type: string, level: number) => ({ id, credential_type, level })
const gapGroups: GroupProgress[] = [
  { mode: 'all', priority: 'essential', minimum: 3, total: 3, met: 2, rows: [
    { skill_id: 'rust', skill_name: names.rust!, min_bloom: 3, held_bloom: 3, state: 'met', credentials: [cred('c-rust', 'AssessmentCredential', 3)] },
    { skill_id: 'vue', skill_name: names.vue!, min_bloom: 2, held_bloom: 1, state: 'below', credentials: [cred('c-vue', 'FormalCredential', 1)] },
    { skill_id: 'testing', skill_name: names.testing!, min_bloom: 2, held_bloom: 2, state: 'met', credentials: [cred('c-test', 'FormalCredential', 2)] },
  ] },
  { mode: 'at_least', priority: 'preferred', minimum: 2, total: 4, met: 1, rows: [
    { skill_id: 'p2p', skill_name: names.p2p!, min_bloom: 2, held_bloom: null, state: 'missing', credentials: [] },
    { skill_id: 'sql', skill_name: names.sql!, min_bloom: 2, held_bloom: 4, state: 'met', credentials: [cred('c-sql', 'AssessmentCredential', 4)] },
    { skill_id: 'a11y', skill_name: names.a11y!, min_bloom: 1, held_bloom: 0, state: 'below', credentials: [cred('c-a11y', 'FormalCredential', 0)] },
    { skill_id: 'tx.rust.tauri-mobile', skill_name: null, min_bloom: 2, held_bloom: null, state: 'unknown_skill', credentials: [] },
  ] },
]

const directory = [
  { listing_id: 'opp-founding-listing', organisation: 'Alexandria', title: 'Founding engineer (Rust, Vue), remote', effort_minutes: 170, closes_at: days(26), location: 'Remote, India', opportunity_id: 'opp-founding' },
  { listing_id: 'designer', organisation: 'Alexandria', title: 'Product designer, Bengaluru', effort_minutes: 120, closes_at: days(42), location: 'Bengaluru', opportunity_id: null },
  { listing_id: 'content', organisation: 'Alexandria', title: 'Learning content lead, remote', effort_minutes: 90, closes_at: days(50), location: null, opportunity_id: null },
]

export const OPPORTUNITY_FIXTURE = { networkCloud: NETWORK_CLOUD, org: ORG, foreignCloud: 'https://jobs.elsewhere.example', listing: 'opp-new-listing' }

/** The goal made from the first opening, for `filled`. */
export function opportunityGoal(): Goal {
  const o = openings[0]!
  return {
    id: 'goal-opening', label: `${o.title} · ${o.organisation}`, goal_skill_ids: ['rust', 'vue', 'testing', 'p2p', 'sql', 'a11y', 'tx.rust.tauri-mobile'],
    created_at: days(-2), kind: 'opportunity', source_key: `${o.cloud_origin}/${o.listing_id}`, resolution_provenance: 'opportunity',
  }
}

export function withOpportunities(inner: Invoke, scenario: string | null): Invoke {
  if (scenario !== 'filled' && scenario !== 'empty' && scenario !== 'failed' && scenario !== 'gone' && scenario !== 'offline') return inner
  const list = scenario === 'filled' || scenario === 'gone' || scenario === 'offline' ? openings.map((o) => structuredClone(o)) : []
  const factsFor = (o: Opportunity) => (o.org_id === ORG ? facts : o.org_id === OTHER_ORG ? thinFacts : null)
  const detail = (o: Opportunity): OpportunityDetail => ({ opportunity: o, facts: factsFor(o) })
  const find = (id: unknown) => {
    const o = list.find((item) => item.id === id)
    if (!o) throw new Error('not_found: opportunity')
    return o
  }
  return async (command, args) => {
    switch (command) {
      case 'opportunity_list':
        if (scenario === 'failed') throw new Error('database is locked')
        return structuredClone(list)
      case 'opportunity_check_link': {
        const cloud = String(args?.cloud ?? '')
        const known = list.find((o) => o.cloud_origin === cloud && o.listing_id === args?.listing)
        const check: OpportunityLinkCheck = { cloud_origin: cloud, host: new URL(cloud).host, network_cloud: cloud === NETWORK_CLOUD, opportunity_id: known?.id ?? null }
        return check
      }
      case 'opportunity_open': {
        if (scenario === 'gone') throw new Error('not_available: listing')
        if (scenario === 'offline') throw new Error('unreachable: Cloud did not answer')
        const existing = list.find((o) => o.cloud_origin === args?.cloud && o.listing_id === args?.listing)
        if (existing) return detail(existing)
        const fresh = opening('opp-new', { cloud_origin: String(args?.cloud), listing_id: String(args?.listing), title: 'Backend engineer (Rust)', opened_at: new Date().toISOString(), source: args?.source === 'directory' ? 'directory' : 'link' })
        list.unshift(fresh)
        return detail(fresh)
      }
      case 'opportunity_get': return detail(find(args?.id))
      case 'opportunity_refresh': {
        const o = find(args?.id)
        if (scenario === 'offline') throw new Error('unreachable: Cloud did not answer')
        return detail(o)
      }
      case 'opportunity_remove': {
        const at = list.findIndex((o) => o.id === args?.id)
        if (at >= 0) list.splice(at, 1)
        return null
      }
      case 'opportunity_known_organisations': {
        const seen = new Map<string, KnownOrganisation>()
        for (const o of list) seen.set(`${o.cloud_origin} ${o.org_id}`, { cloud_origin: o.cloud_origin, org_id: o.org_id, name: o.organisation, verification_level: o.verification_level, domain: o.domain })
        return [...seen.values()]
      }
      case 'opportunity_directory': {
        if (scenario === 'offline') throw new Error('unreachable: Cloud did not answer')
        const page: DirectoryPage = { cloud_origin: String(args?.cloud ?? NETWORK_CLOUD), org_id: String(args?.org), items: scenario === 'empty' ? [] : directory, next_offset: null }
        return page
      }
      case 'opportunity_gap': {
        const o = find(args?.id)
        const gap: OpportunityGap = { opportunity_id: o.id, groups: o.id === 'opp-founding' ? structuredClone(gapGroups) : structuredClone(gapGroups).slice(0, 1) }
        return gap
      }
      case 'resolve_goal': {
        const input = args?.input as { kind?: string; opportunity_id?: string } | undefined
        if (input?.kind !== 'opportunity') return inner(command, args)
        const o = find(input.opportunity_id)
        return { label: `${o.title} · ${o.organisation}`, goal_skill_ids: o.groups.flatMap((g) => g.requirements.map((r) => r.skill_id)), suggestions: [], resolution_provenance: 'opportunity', taxonomy_version: null }
      }
      default: return inner(command, args)
    }
  }
}
