import type { CouncilAssessment, CouncilBallot, CouncilComment, CouncilPerson, CouncilProposal, CouncilProposalDraft, CouncilView, CouncilsView, CourseCopying } from '@/types'
import { reportBackend } from './councilReports'

// Test councils for the shell fixture, following the backend's rules: seat
// holders vote once, only members propose, 3 of 5 "for" votes pass, and seat 1
// signs the result. `council=member` (the default) looks through seat 5,
// `signer` through seat 1, `author` through someone off the council, and
// `reporter` the other course author, and `none` is a device with no councils
// yet. `reports=1` adds a copying report in every stage.

type Viewer = 'member' | 'signer' | 'author' | 'reporter' | 'none'
type Row = Omit<CouncilProposal, 'status' | 'votes' | 'closed_at'> & { ballots: Map<string, { ballot: CouncilBallot, at: number }>, outcome: 'passed' | 'rejected' | null, closed_at: number | null }

const now = Math.floor(Date.now() / 1000)
const H = 3600
const MEMBERS = ['Amara Okafor', 'Mateo Álvarez', 'Mei Lin', 'Priya Raghavan', 'Ravi Kumar']
const id = (name: string) => name.replace(/ .*/, '').toLowerCase()

export function councilBackend(viewer: Viewer, withReports = false) {
  const you = viewer === 'signer' ? 'amara' : viewer === 'author' ? 'leo' : viewer === 'reporter' ? 'sana' : 'ravi'
  const seated = you !== 'leo' && you !== 'sana'
  const reports = withReports ? reportBackend(you) : null
  const people: CouncilPerson[] = [...MEMBERS, 'Leo Fischer', 'Sana Malik'].map((name, i) => ({ id: id(name), display_name: name, username: null, is_you: id(name) === you, seat: i < 5 ? i + 1 : null }))
  const comment = (key: string, parent: string | null, author: string, hours: number, body: string): CouncilComment => ({ id: key, parent_id: parent, author_id: author, body, created_at: now + hours * H })
  const votes = (at: number, cast: Record<string, CouncilBallot>) => new Map(Object.entries(cast).map(([who, ballot]) => [who, { ballot, at: now + at * H }]))
  const row = (key: string, change: CouncilProposal['change'], summary: string, proposer_id: string, created: number, opens: number, closes: number, extra: Partial<Row> = {}): Row =>
    ({ id: key, change, summary, proposer_id, created_at: now + created * H, voting_opens_at: now + opens * H, voting_closes_at: now + closes * H, closed_at: null, outcome: null, ballots: new Map(), comments: [], ...extra })
  const skill = (name: string, prerequisite?: string) => ({ adds: 'skill' as const, name, subject_id: 'sub_lang', subject: 'Programming Languages', ...(prerequisite ? { prerequisite_id: 'skill_memory', prerequisite } : {}) })
  const rows = {
    cs: [
      row('p-big-o', { adds: 'pass_mark', bank_id: 'qb_bigo', assessment: 'Big-O & complexity', from_percent: 70, to_percent: 80 },
        'Learners can pass the current check without the questions on recursion. 80% matches the other algorithm checks.', 'priya', -20, 28, 100,
        { comments: [comment('c5', null, 'amara', -10, 'Could we see how many recent attempts would fail at 80% first?')] }),
      row('p-ownership', skill('Ownership and Borrowing', 'Rust Programming'),
        'Ownership is where most learners get stuck in Rust. A separate skill lets courses teach and assess it on its own.', 'mateo', -80, -32, 40,
        { ballots: votes(-20, { amara: 'for', mateo: 'for', mei: 'against' }),
          comments: [comment('c1', null, 'mei', -70, 'Should this sit under Rust Programming, or be a general memory-safety skill?'), comment('c2', 'c1', 'mateo', -66, 'Rust first. A general memory-safety skill could be its own proposal, so this one stays small.'), comment('c3', null, 'leo', -40, 'My course would use this straight away.')] }),
      row('p-compilers', { adds: 'subject', name: 'Compilers' }, 'Three courses already teach parsing and code generation, with nowhere to file their skills.', 'amara', -300, -252, -180,
        { outcome: 'passed', closed_at: now - 250 * H, ballots: votes(-250, { amara: 'for', mateo: 'for', mei: 'for' }) }),
      row('p-javascript', { adds: 'pass_mark', bank_id: 'qb_js', assessment: 'JavaScript fundamentals', from_percent: 70, to_percent: 50 }, 'Make the first JavaScript check easier for beginners.', 'mei', -260, -212, -140,
        { outcome: 'rejected', closed_at: now - 210 * H, ballots: votes(-211, { amara: 'against', mateo: 'against', mei: 'for', priya: 'against' }) }),
    ],
    math: [
      row('p-bayes', skill('Bayesian Inference'), 'It gets taught on its own.', 'mei', -60, -12, 60, { ballots: votes(-6, { mateo: 'for', mei: 'for', priya: 'for' }) }),
    ],
    lang: [] as Row[],
  }
  const councils: (Omit<CouncilView, 'id' | 'proposals' | 'people' | 'reports'> & { id: keyof typeof rows })[] = ([['cs', 'Computer Science', '💻'], ['math', 'Mathematics', '📐'], ['lang', 'Languages', '🗣️']] as const).map(([key, name, icon]) => ({
    id: key, name, subject_field_id: key, field_icon: icon, following: seated, member: seated, short: key !== 'lang', needed: 3, discussion_secs: 48 * H, voting_secs: 72 * H, created_at: now - 400 * H,
  }))
  const known = viewer === 'none' ? [] : councils
  const t = () => Math.floor(Date.now() / 1000)
  const count = (r: Row, ballot: CouncilBallot) => [...r.ballots.values()].filter(v => v.ballot === ballot).length
  /** The outcome once no vote still to come can change it. */
  const certain = (r: Row) => count(r, 'for') >= 3 ? 'passed' : count(r, 'against') + count(r, 'abstain') > 2 || t() >= r.voting_closes_at ? 'rejected' : null
  function sign() {
    if (you !== 'amara') return
    for (const r of Object.values(rows).flat()) if (!r.outcome && t() >= r.voting_opens_at && certain(r)) { r.outcome = certain(r); r.closed_at = t() }
  }
  const project = ({ ballots, outcome, ...r }: Row): CouncilProposal => ({
    ...r,
    status: outcome ?? (t() < r.voting_opens_at ? 'discussion' : certain({ ballots, outcome, ...r }) ? 'counting' : 'voting'),
    votes: MEMBERS.map(id).map(who => ({ person_id: who, ballot: ballots.get(who)?.ballot ?? null, cast_at: ballots.get(who)?.at ?? null, counted: ballots.has(who) })),
  })
  const refuse = (code: string): never => { throw new Error(`council.${code}`) }

  return async (command: string, args: Record<string, unknown> = {}): Promise<unknown> => {
    sign()
    if (command === 'council_list') {
      const view: CouncilsView = { active: true, can_set_up: !known.length, now: t(), councils: known.map(c => ({ ...c, people: structuredClone(people), proposals: rows[c.id].map(project), reports: c.id === 'cs' ? reports?.list() ?? [] : [] })) }
      return view
    }
    if (command === 'council_course') return reports?.course(String(args.courseId)) ?? { can_report: false, report: null, ruling: null } satisfies CourseCopying
    if (command.startsWith('council_report') && reports) return reports.run(command, args)
    if (command === 'council_set_up') return void known.push(...councils)
    const council = known.find(c => c.id === args.councilId) ?? refuse('not_found')
    const find = () => rows[council.id].find(r => r.id === args.proposalId) ?? refuse('not_found')
    const member = () => council.member || refuse('not_member')
    switch (command) {
      case 'council_follow': council.following = Boolean(args.following); return
      case 'council_forget': known.splice(known.indexOf(council), 1); return
      case 'council_vote': {
        member(); const r = find()
        if (project(r).status !== 'voting') refuse('not_voting')
        if (r.ballots.has(you)) refuse('already_voted')
        r.ballots.set(you, { ballot: args.ballot as CouncilBallot, at: t() }); sign(); return r.id
      }
      case 'council_open_voting': { member(); const r = find(); r.voting_opens_at = t(); r.voting_closes_at = t() + council.voting_secs; return r.id }
      case 'council_comment': {
        const r = find()
        if (r.outcome) refuse('closed')
        r.comments.push({ id: `c-${r.comments.length}-${t()}`, parent_id: (args.parentId as string | null) ?? null, author_id: you, body: String(args.body), created_at: t() }); return
      }
      case 'council_propose': {
        member(); const draft = args.draft as CouncilProposalDraft
        const change: CouncilProposal['change'] = draft.adds === 'pass_mark' ? { adds: 'pass_mark', bank_id: draft.bank_id, assessment: 'Big-O & complexity', from_percent: 70, to_percent: draft.to_percent }
          : draft.adds === 'subject' ? draft : skill(draft.name, draft.prerequisite_id ? 'Memory Management' : undefined)
        const r = row(`p-new-${rows[council.id].length}`, change, String(args.summary), you, 0, 48, 120)
        rows[council.id].unshift(r); return r.id
      }
      case 'council_assessments': {
        const banks: CouncilAssessment[] = council.id !== 'cs' ? [] : [
          { bank_id: 'qb_bigo', label: 'Big-O & complexity', pass_percent: 70, recent_scores: [0.6, 0.7, 0.8, 0.9, 1, 0.75, 0.65, 0.85] },
          { bank_id: 'qb_js', label: 'JavaScript fundamentals', pass_percent: 70, recent_scores: [] },
        ]
        return banks
      }
    }
    return undefined
  }
}
