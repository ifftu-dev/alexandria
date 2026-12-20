import type { GrantView, GrantsView } from '@/types'

// Organisations for the shell fixture, on top of `?opportunities=filled`.
// `?organisations=` picks a scenario: `off` (organisations turned off on this
// device, so openings say nothing is read from Cloud) and `granted` (one
// access grant to the founding engineer opening's organisation, whose
// openings this device has read, so Settings → Organisations links to them).

type Invoke = (command: string, args?: Record<string, unknown>) => Promise<unknown>
const SCENARIOS = ['off', 'granted'] as const
export type OrganisationsScenario = typeof SCENARIOS[number]

const ENABLED = 'organisations.enabled'
const CLOUD = 'https://cloud.fixture.test'
const hoursAgo = (n: number) => Math.floor(Date.now() / 1000) - n * 3600

const grant: GrantView = {
  grantId: 'grant-alexandria', cloudUrl: CLOUD, orgId: '7c0e8b5e-3f1a-4d2b-9a77-1f1e2d3c4b5a', orgDomain: 'alexandria.example', orgName: 'Alexandria',
  purpose: 'Hiring for the founding engineer opening',
  skills: [
    { skillId: 'rust', name: 'Rust systems programming', hasEvidence: true, bloomLevel: 3, level: 4 },
    { skillId: 'sql', name: 'SQL', hasEvidence: true, bloomLevel: 4, level: 4 },
  ],
  sync: false, grantedAt: hoursAgo(50), syncedAt: hoursAgo(50), syncError: null, revokedAt: null,
  expiresAt: hoursAgo(-24 * 28), lastViewedAt: new Date(Date.now() - 5 * 3600_000).toISOString(), viewCount: 2,
  records: null, allowedBy: null, withdrawnBy: null, withdrawnAt: null,
}

export function isOrganisationsScenario(value: string | null): value is OrganisationsScenario {
  return SCENARIOS.includes(value as OrganisationsScenario)
}

export function withOrganisations(inner: Invoke, scenario: string | null): Invoke {
  if (!isOrganisationsScenario(scenario)) return inner
  let enabled = scenario !== 'off'
  return async (command, args) => {
    switch (command) {
      case 'list_settings': {
        const entries = (await inner(command, args) as { key: string }[] | undefined) ?? []
        return [...entries.filter((e) => e.key !== ENABLED), {
          key: ENABLED, scope: 'sync', category: 'organisations', label: ENABLED, description: '', kind: 'bool',
          default_value: 'true', current_value: String(enabled), is_default: enabled,
        }]
      }
      case 'set_setting':
        if (args?.key === ENABLED) { enabled = args.value === 'true'; return null }
        return inner(command, args)
      case 'org_cloud': return CLOUD
      case 'org_grants': {
        const view: GrantsView = { grants: scenario === 'granted' ? [structuredClone(grant)] : [], problems: [] }
        return view
      }
      // Nothing else waits on Cloud in these scenarios.
      case 'fetch_visibility': case 'fetch_access_log': case 'org_access_requests': case 'exchange_requests':
      case 'assessment_requests':
        return { items: [], problems: [] }
      case 'record_destinations': case 'record_destination_requests': case 'guardian_my_requests': case 'org_guardian_grants': return []
      default: return inner(command, args)
    }
  }
}
