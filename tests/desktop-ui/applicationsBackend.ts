import type {
  Application, ApplicationDetail, ApplicationForm, ApplicationShare, ApplicationSharePreview, EmployerViewPreview, SkillInfo, VerifiableCredential,
} from '@/types'

// Applications for the shell fixture, on top of `?opportunities=filled`.
// `?applications=` picks a scenario: `ready` (recovery phrase backed up,
// nothing applied yet), `backup` (phrase not backed up), `pending` (an
// application whose withdrawal Cloud has not confirmed) and `withdrawn`
// (one Cloud confirmed). The learner holds credentials for some of the
// founding engineer opening's asked skills.

type Invoke = (command: string, args?: Record<string, unknown>) => Promise<unknown>
export type ApplicationsScenario = 'ready' | 'backup' | 'pending' | 'withdrawn'

const DID = 'did:fixture:applicant'
const ACADEMY = 'did:fixture:academy'
const BACKED_UP = 'security.recovery_phrase_backed_up'
const days = (n: number) => new Date(Date.now() + n * 86_400_000).toISOString()

const SKILLS: Array<[string, string]> = [
  ['rust', 'Rust systems programming'], ['vue', 'Vue 3 front end'], ['testing', 'Automated testing'], ['sql', 'SQL'], ['pm', 'Project planning'],
]
// skill, Bloom rank held, credential type
const HELD: Array<[string, number, string]> = [
  ['rust', 3, 'AssessmentCredential'], ['vue', 1, 'FormalCredential'], ['sql', 4, 'AssessmentCredential'], ['pm', 2, 'AttestationCredential'],
]

const credentials: VerifiableCredential[] = HELD.map(([skillId, level, type], i) => ({
  '@context': [], id: `vc-${skillId}`, type: ['VerifiableCredential', type], issuer: ACADEMY,
  validFrom: days(-60 - i * 9),
  credentialSubject: { id: DID, skillId, level, score: 0.6 + level * 0.07 },
  proof: [{ type: '', cryptosuite: '', created: '', verificationMethod: '', proofPurpose: '', proofValue: '' }],
}))

const skillInfo = ([id, name]: [string, string]): SkillInfo => ({
  id, name, description: null, subject_id: null, subject_name: null, subject_field_id: null, subject_field_name: null,
  bloom_level: 'apply', prerequisite_count: 0, dependent_count: 0, created_at: null,
})

const QUESTIONS = [
  { id: 'why', label: 'Why this role?', kind: 'text', required: true, when: null },
  { id: 'relocate', label: 'Could you work from Bengaluru one week a quarter?', kind: 'yesNo', required: false, when: null },
]
const STAGES = [
  { key: 'submitted', label: 'Submitted' }, { key: 'skills', label: 'Skills interview' }, { key: 'pairing', label: 'Pairing exercise' }, { key: 'decision', label: 'Decision' },
]

function application(state: Application['state']): Application {
  return {
    id: 'app-founding', opportunity_id: 'opp-founding', cloud_origin: 'https://cloud.fixture.test', org_id: '7c0e8b5e-3f1a-4d2b-9a77-1f1e2d3c4b5a',
    listing_id: 'opp-founding-listing', version_id: 'v-2', organisation: 'Alexandria', title: 'Founding engineer (Rust, Vue), remote', state,
    public_stage: state === 'draft' ? null : 'skills', public_stage_label: state === 'draft' ? null : 'Skills interview', receipt_id: state === 'draft' ? null : 'K7QF-2MXD-9RTA',
    share_days: 30, created_at: days(-6), submitted_at: state === 'draft' ? null : days(-6),
    withdraw_requested_at: state === 'withdraw_pending' || state === 'withdrawn' ? days(-1) : null,
    withdrawn_at: state === 'withdrawn' ? days(-1) : null, last_synced_at: days(-1),
  }
}

export function withApplications(inner: Invoke, scenario: string | null): Invoke {
  if (scenario !== 'ready' && scenario !== 'backup' && scenario !== 'pending' && scenario !== 'withdrawn') return inner
  let backedUp = scenario !== 'backup'
  let app: Application | null = scenario === 'pending' ? application('withdraw_pending') : scenario === 'withdrawn' ? application('withdrawn') : null
  let form: ApplicationForm = { display_name: 'Asha Rao', email: 'asha@example.org', summary: '', answers: { why: 'I build Rust and Vue apps and want to work on learning tools.' }, referral_confirmed: false }
  let shares: ApplicationShare[] = app ? [
    { id: 's-rust', application_id: app.id, credential_id: 'vc-rust', phase: scenario === 'pending' ? 'revoke_pending' : 'revoked', decision: 'accepted', expires_at: days(24), created_at: days(-6), revoked_at: scenario === 'withdrawn' ? days(-1) : null },
    { id: 's-sql', application_id: app.id, credential_id: 'vc-sql', phase: scenario === 'pending' ? 'revoke_pending' : 'revoked', decision: 'accepted', expires_at: days(24), created_at: days(-6), revoked_at: scenario === 'withdrawn' ? days(-1) : null },
  ] : []
  const events = () => app && app.state !== 'draft' ? [
    { label: 'Submitted', detail: null, at: days(-6) },
    { label: 'Moved to Skills interview', detail: 'The panel is reading your evidence.', at: days(-3) },
  ] : []
  const detail = (): ApplicationDetail => ({ application: structuredClone(app!), shares: structuredClone(shares), form: structuredClone(form), questions: QUESTIONS, events: events(), stages: STAGES })
  const requireApp = () => { if (!app) throw new Error('application_unavailable'); return app }
  return async (command, args) => {
    switch (command) {
      case 'get_local_did': return DID
      case 'list_credentials': return structuredClone(credentials)
      case 'list_derived_states': return []
      case 'recompute_all': return 0
      case 'list_credential_anchors': return []
      case 'list_skills': return [...(await inner(command, args) as SkillInfo[] ?? []), ...SKILLS.map(skillInfo)]
      case 'list_settings': {
        const entries = (await inner(command, args) as { key: string }[] | undefined) ?? []
        return [...entries.filter((e) => e.key !== BACKED_UP), {
          key: BACKED_UP, scope: 'device', category: 'security', label: BACKED_UP, description: '', kind: 'bool',
          default_value: 'false', current_value: String(backedUp), is_default: !backedUp,
        }]
      }
      case 'set_setting':
        if (args?.key === BACKED_UP) { backedUp = args.value === 'true'; return null }
        return inner(command, args)
      case 'org_grants': return { grants: [] }
      case 'application_list': return app ? [structuredClone(app)] : []
      case 'application_start':
        if (!backedUp) throw new Error('recovery_phrase_not_backed_up')
        app ??= application('draft')
        return detail()
      case 'application_get': requireApp(); return detail()
      case 'application_sync': requireApp(); return detail()
      case 'application_save': requireApp(); form = structuredClone(args?.form as ApplicationForm); return detail()
      case 'application_share_preview': {
        const preview: ApplicationSharePreview = { credential_id: String(args?.credentialId), decision: 'accepted', acceptable: true, fields: ['types', 'issuer', 'validFrom'] }
        return preview
      }
      case 'application_share_stage': {
        const a = requireApp()
        const share: ApplicationShare = { id: `s-${String(args?.credentialId)}`, application_id: a.id, credential_id: String(args?.credentialId), phase: 'staged', decision: 'accepted', expires_at: null, created_at: days(0), revoked_at: null }
        shares = [...shares.filter((s) => s.credential_id !== share.credential_id), share]
        return share
      }
      case 'application_share_unstage': shares = shares.filter((s) => s.id !== args?.shareId); return null
      case 'application_employer_view': {
        const view: EmployerViewPreview = {
          display_name: form.display_name, email: form.email, summary: form.summary,
          answers: QUESTIONS.filter((q) => form.answers[q.id]).map((q) => ({ label: q.label, answer: form.answers[q.id]! })),
          shares: shares.filter((s) => s.phase === 'staged'), share_days: 30, blind_by_default: true,
        }
        return view
      }
      case 'application_submit': {
        const a = requireApp()
        app = { ...a, state: 'submitted', receipt_id: 'K7QF-2MXD-9RTA', submitted_at: days(0), public_stage: 'submitted', public_stage_label: 'Submitted' }
        shares = shares.map((s) => ({ ...s, phase: 'shared', expires_at: days(30) }))
        return structuredClone(app)
      }
      case 'application_withdraw': {
        const a = requireApp()
        app = { ...a, state: 'withdraw_pending', withdraw_requested_at: days(0) }
        shares = shares.map((s) => (s.phase === 'shared' ? { ...s, phase: 'revoke_pending' } : s))
        return structuredClone(app)
      }
      case 'application_share_revoke':
        shares = shares.map((s) => (s.id === args?.shareId ? { ...s, phase: 'revoke_pending' } : s))
        return structuredClone(shares.find((s) => s.id === args?.shareId))
      default: return inner(command, args)
    }
  }
}
