import type {
  Application, ApplicationDetail, ApplicationForm, ApplicationShare, ApplicationSharePreview, EmployerViewPreview, FeedbackCriterion, HiringMessage,
  InterviewFeedback, InterviewRound, InterviewSchedule, LearningPlan, SkillInfo, VerifiableCredential,
} from '@/types'

// Applications for the shell fixture, on top of `?opportunities=filled`.
// `?applications=` picks a scenario: `ready` (recovery phrase backed up,
// nothing applied yet), `backup` (phrase not backed up), `pending` (an
// application whose withdrawal Cloud has not confirmed) and `withdrawn`
// (one Cloud confirmed). Sent applications: `due` (interviewed, feedback
// due), `overdue` (feedback past its deadline), `feedback` (signed feedback
// received, with things to learn), `strengths` (feedback where every asked
// skill was met) and `noshow` (a booked interview whose start has passed).
// `noshow-pending` (a no-show report Cloud has not confirmed yet),
// `noshow-recorded` (Cloud answered that the interview already has a no-show)
// and `feedback-unconfirmed` (feedback signed with a key nothing ties to the
// organisation).
// The learner holds credentials for some of the founding engineer opening's
// asked skills.

type Invoke = (command: string, args?: Record<string, unknown>) => Promise<unknown>
const SCENARIOS = ['ready', 'backup', 'pending', 'withdrawn', 'due', 'overdue', 'feedback', 'strengths', 'noshow', 'noshow-pending', 'noshow-recorded', 'feedback-unconfirmed'] as const
export type ApplicationsScenario = typeof SCENARIOS[number]
const SENT = new Set<string>(['due', 'overdue', 'feedback', 'strengths', 'noshow', 'noshow-pending', 'noshow-recorded', 'feedback-unconfirmed'])
const NO_SHOW = new Set<string>(['noshow', 'noshow-pending', 'noshow-recorded'])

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

const criterion = (skill_id: string, asked: number, shown: number | null, evidence: string): FeedbackCriterion => ({
  skill_id, asked_level: asked, shown_level: shown, evidence,
  result: shown === null ? 'not_shown' : shown >= asked ? 'met' : 'partly',
})
const CRITERIA: Record<string, FeedbackCriterion[]> = {
  feedback: [
    criterion('rust', 3, 3, 'Walked through ownership in the sync loop clearly and fixed the borrow error without help.'),
    criterion('vue', 3, 2, 'Built the form; state handling between components needed prompting.'),
    criterion('testing', 3, null, 'We ran out of time before the testing exercise.'),
    criterion('sql', 2, 4, 'Wrote the reporting query and explained the index it would need.'),
  ],
  strengths: [
    criterion('rust', 3, 4, 'Explained the trade-offs between channels and shared state with examples.'),
    criterion('sql', 2, 3, 'Wrote the reporting query and explained the index it would need.'),
  ],
}

function feedbackFor(scenario: string): InterviewFeedback | null {
  if (!SENT.has(scenario)) return null
  const base: InterviewFeedback = {
    application_id: 'app-founding', state: 'due', due_at: days(3), working_days: 5, country: 'IN', sent_at: null, criteria: [],
    signature: 'none', signed_by: null, signed_domain: null, plan_made_at: null,
  }
  if (NO_SHOW.has(scenario)) return { ...base, state: 'not_owed', due_at: null }
  if (scenario === 'feedback-unconfirmed') return { ...base, state: 'sent', due_at: days(-1), sent_at: days(-2), criteria: CRITERIA.feedback!, signature: 'unconfirmed' }
  if (scenario === 'overdue') return { ...base, state: 'overdue', due_at: days(-2) }
  if (scenario === 'feedback' || scenario === 'strengths') {
    return { ...base, state: 'sent', due_at: days(-1), sent_at: days(-2), criteria: CRITERIA[scenario]!, signature: 'verified', signed_by: 'Alexandria', signed_domain: 'alexandria.example' }
  }
  return base
}

function messagesFor(scenario: string): HiringMessage[] {
  const m = (id: string, kind: HiringMessage['kind'], code: string | null, title: string, at: string, body = ''): HiringMessage =>
    ({ id, application_id: 'app-founding', kind, code, title, body, at, received_at: at, read_at: null })
  const out = [
    m('m1', 'milestone', 'submitted', 'Application submitted', days(-9)),
    m('m2', 'stage_changed', 'review', 'Under review', days(-8)),
    m('m3', 'notice', 'pay', 'Pay range updated', days(-7), 'The pay range for this opening now reads ₹28–34 L a year.'),
    m('m4', 'stage_changed', 'interview', 'Interview', days(-6)),
    m('m5', 'interview_offered', null, 'Skills interview', days(-6)),
  ]
  if (scenario === 'overdue') out.push(m('m6', 'feedback_overdue', null, 'Feedback overdue', days(-2)))
  if (scenario === 'feedback' || scenario === 'strengths' || scenario === 'feedback-unconfirmed') out.push(m('m6', 'feedback_sent', null, 'Interview feedback', days(-2)))
  return out.reverse()
}

export function withApplications(inner: Invoke, scenario: string | null): Invoke {
  if (!SCENARIOS.some((s) => s === scenario) || !scenario) return inner
  let backedUp = scenario !== 'backup'
  let app: Application | null = scenario === 'pending' ? application('withdraw_pending') : scenario === 'withdrawn' ? application('withdrawn')
    : SENT.has(scenario) ? { ...application('submitted'), public_stage: 'decision', public_stage_label: 'Decision', submitted_at: days(-9) } : null
  let feedback = feedbackFor(scenario)
  const messages = messagesFor(scenario)
  // The interview took place two days ago (or, for `noshow`, an hour ago and nobody came).
  const interviewAt = NO_SHOW.has(scenario) ? new Date(Date.now() - 3_600_000).toISOString() : days(-4)
  let rounds: InterviewRound[] = SENT.has(scenario)
    ? [{ round_id: 'r-skills', title: 'Skills interview', status: NO_SHOW.has(scenario) ? 'booked' : 'completed', starts_at: interviewAt, duration_minutes: 60,
      no_show: scenario === 'noshow-pending' ? 'pending' : scenario === 'noshow-recorded' ? 'already_recorded' : null, no_show_reported_at: null }]
    : []
  const schedule = (): InterviewSchedule => ({
    application_id: 'app-founding', cloud_origin: 'https://cloud.fixture.test', organisation: 'Alexandria',
    rounds: rounds.map((r) => ({
      round_id: r.round_id, revision: 2, title: r.title, zone: 'Asia/Kolkata', duration_minutes: r.duration_minutes, status: r.status,
      booked_slot_id: 'slot-1', interview_id: NO_SHOW.has(scenario) ? 'iv-skills' : null,
      slots: [{ round_id: r.round_id, slot_id: 'slot-1', starts_at: r.starts_at!, ends_at: new Date(new Date(r.starts_at!).getTime() + 3_600_000).toISOString(), zone: 'Asia/Kolkata', state: 'booked' }],
    })),
  })
  const plan = (): LearningPlan => ({
    application_id: 'app-founding', opportunity_id: 'opp-founding', plan_made_at: feedback?.plan_made_at ?? null,
    proposals: (feedback?.criteria ?? []).map((c) => ({ skill_id: c.skill_id, result: c.result, asked_level: c.asked_level, shown_level: c.shown_level, action: c.result === 'met' ? 'strength' : 'learn' })),
  })
  let form: ApplicationForm = { display_name: 'Asha Rao', email: 'asha@example.org', summary: '', answers: { why: 'I build Rust and Vue apps and want to work on learning tools.' }, referral_confirmed: false }
  let shares: ApplicationShare[] = app && SENT.has(scenario) ? [
    { id: 's-rust', application_id: app.id, credential_id: 'vc-rust', phase: 'shared', decision: 'accepted', expires_at: days(21), created_at: days(-9), revoked_at: null },
    { id: 's-sql', application_id: app.id, credential_id: 'vc-sql', phase: 'shared', decision: 'accepted', expires_at: days(21), created_at: days(-9), revoked_at: null },
  ] : app ? [
    { id: 's-rust', application_id: app.id, credential_id: 'vc-rust', phase: scenario === 'pending' ? 'revoke_pending' : 'revoked', decision: 'accepted', expires_at: days(24), created_at: days(-6), revoked_at: scenario === 'withdrawn' ? days(-1) : null },
    { id: 's-sql', application_id: app.id, credential_id: 'vc-sql', phase: scenario === 'pending' ? 'revoke_pending' : 'revoked', decision: 'accepted', expires_at: days(24), created_at: days(-6), revoked_at: scenario === 'withdrawn' ? days(-1) : null },
  ] : []
  const events = () => app && app.state !== 'draft' ? [
    { label: 'Submitted', detail: null, at: days(-6) },
    { label: 'Moved to Skills interview', detail: 'The panel is reading your evidence.', at: days(-3) },
  ] : []
  const detail = (): ApplicationDetail => ({
    application: structuredClone(app!), shares: structuredClone(shares), form: structuredClone(form), questions: QUESTIONS, events: events(), stages: STAGES,
    messages: structuredClone(messages), feedback: structuredClone(feedback), rounds: structuredClone(rounds),
  })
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
      case 'application_messages_read': return null
      case 'application_learning_plan': requireApp(); return plan()
      case 'application_learning_plan_made':
        requireApp()
        if (feedback) feedback = { ...feedback, plan_made_at: days(0) }
        return null
      case 'application_report_no_show':
        requireApp()
        rounds = rounds.map((r) => (r.round_id === args?.roundId ? { ...r, no_show: 'reported' as const, no_show_reported_at: days(0) } : r))
        return detail()
      case 'interview_schedule': requireApp(); return schedule()
      case 'application_share_revoke':
        shares = shares.map((s) => (s.id === args?.shareId ? { ...s, phase: 'revoke_pending' } : s))
        return structuredClone(shares.find((s) => s.id === args?.shareId))
      default: return inner(command, args)
    }
  }
}
