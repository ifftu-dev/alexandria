import type { DemoBallot, DemoGovernanceView, DemoPerson, DemoProposal, DemoProposalDraft, DiscussionItem, PersonRef, SubjectFieldInfo } from '@/types'

// Discussions and the demo council for the shell fixture. `community=filled`
// gives a full discussion feed, `community=empty` gives nothing at all; the
// demo council is always available and follows the backend's rules (seat
// holders vote once, only members propose, 3 of 5 "for" votes pass).

type Invoke = (command: string, args?: Record<string, unknown>) => Promise<unknown>

const now = Math.floor(Date.now() / 1000)
const H = 3600
const person = (did: string, display_name: string | null, username: string | null): PersonRef => ({ did, display_name, username })
const people = {
  amara: person('did:fixture:amara', 'Amara Okafor', 'amara'),
  mateo: person('did:fixture:mateo', 'Mateo Álvarez', 'mateo'),
  mei: person('did:fixture:mei', 'Mei Lin', 'meilin'),
  priya: person('did:fixture:priya', 'Priya Raghavan', 'priya'),
  ravi: person('did:fixture:ravi', null, 'ravi_k'),
  unnamed: person('did:fixture:unnamed', null, null),
  me: person('did:fixture:learner', 'Motion learner', null),
}
const field = (id: string, name: string, icon_emoji: string, atlas_slot: number): SubjectFieldInfo => ({
  id, name, description: null, icon_emoji, atlas_slot, subject_count: 4, skill_count: 40, created_at: null })
const fields = [
  field('cs', 'Computer Science', '💻', 0), field('math', 'Mathematics', '📐', 1), field('design', 'Design', '🎨', 2),
  field('sec', 'Cybersecurity', '🔐', 3), field('lang', 'Languages', '🗣️', 4),
]
function item(id: string, thread: string, parent: string | null, topic: string, author: PersonRef, ageHours: number, body: string, score: number, extra: Partial<DiscussionItem> = {}): DiscussionItem {
  return { id, thread_id: thread, parent_id: parent, subject_field_id: topic, author_did: author.did ?? '', author, content: null, body,
    created_at: now - Math.round(ageHours * H), edited: false, deleted: false, score, my_vote: 0, comment_count: 0, reported: false,
    credential_proof_ids: ['urn:uuid:fixture-credential'], ...extra }
}
function post(id: string, topic: string, author: PersonRef, ageHours: number, title: string, body: string, score: number, comments: number, url: string | null = null, my_vote = 0): DiscussionItem {
  return item(id, id, null, topic, author, ageHours, body, score, { comment_count: comments, my_vote,
    content: { title, body, post_kind: url ? 'link' : 'text', url, video_cid: null, thumbnail_cid: null } })
}
const posts: DiscussionItem[] = [
  post('t-sort', 'cs', people.amara, 3, 'Which sort for nearly sorted data?', 'I keep reading that insertion sort wins when the input is almost sorted. Is that still true at a million items, or does Timsort make the question moot?', 24, 6, null, 1),
  post('t-visualgo', 'cs', people.mateo, 5, 'Animated data structures, step by step', 'This site animates every operation on heaps, AVL trees and graphs. It helped me finally see why rotations work.', 18, 3, 'https://visualgo.net/en/heap'),
  post('t-graph', 'math', people.mei, 8, 'Study group: graph theory week', 'Planning three evening sessions next week on trees, colouring and matchings. Bring one problem you are stuck on.', 15, 0),
  post('t-bcrypt', 'sec', people.priya, 26, 'Is bcrypt still fine for a hobby project?', 'Or should I start with Argon2id? My host only has 512 MB of memory, which worries me for Argon2.', 9, 0),
  post('t-wire', 'design', people.ravi, 50, 'Feedback wanted: my first wireframes', 'Three screens for a library app: search, a book page, and checkout. Be honest, I want to learn.', 3, 0),
  post('t-heaps', 'cs', people.unnamed, 74, 'Heaps in practice: where do you actually use them?', 'Beyond priority queues in Dijkstra, I rarely reach for a heap. What are real uses you have shipped?', 6, 0),
  post('t-merge', 'cs', people.me, 98, 'My notes on merge sort', 'A one-page summary of merge sort with a worked example and the recurrence. Corrections welcome.', 2, 1),
]
const comments: DiscussionItem[] = [
  item('c1', 't-sort', 't-sort', 'cs', people.mateo, 2.5, 'Insertion sort is O(n + d) where d is the number of inversions, so on nearly sorted input it is close to linear. Timsort exploits the same idea with runs.', 11),
  item('c2', 't-sort', 'c1', 'cs', people.amara, 2.2, 'That inversion count framing is the part I was missing. Thanks!', 4),
  item('c3', 't-sort', 'c2', 'cs', people.mei, 1.8, 'There is a nice proof in CLRS problem 2-4 if you want to see why.', 3),
  item('c4', 't-sort', 't-sort', 'cs', people.priya, 2, 'At a million items, cache behaviour matters as much as the comparisons. Measure before you choose.', 7),
  item('c5', 't-sort', 'c4', 'cs', people.ravi, 1.2, 'Agreed. I benchmarked both last month: Timsort won by a wide margin.', 2),
  item('c6', 't-sort', 't-sort', 'cs', people.unnamed, 0.6, 'Shell sort is another option if you want something simple in place.', 1),
  item('v1', 't-visualgo', 't-visualgo', 'cs', people.mei, 4, 'The graph traversal page is great for teaching BFS vs DFS side by side.', 6),
  item('v2', 't-visualgo', 'v1', 'cs', people.mateo, 3.5, 'Yes! I use it with the Graph search course.', 2),
  item('v3', 't-visualgo', 't-visualgo', 'cs', people.priya, 1, 'Bookmarked. Is there anything similar for tries?', 1),
  item('m1', 't-merge', 't-merge', 'cs', people.mei, 20, 'Nice summary. The recurrence diagram helps.', 2),
]

function governance() {
  const demo = (id: string, display_name: string | null, username: string | null, seat: number | null, days: number, is_you = false): DemoPerson =>
    ({ id, display_name, username, is_you, seat, joined_at: now - days * 86400 })
  const folks: DemoPerson[] = [
    demo('demo-amara', 'Amara Okafor', 'amara', 1, 18), demo('demo-mateo', 'Mateo Álvarez', 'mateo', 2, 18),
    demo('demo-mei', 'Mei Lin', 'meilin', 3, 17), demo('demo-priya', 'Priya Raghavan', 'priya', 4, 16),
    demo('demo-you', null, null, 5, 11, true), demo('demo-ravi', null, 'ravi_k', null, 11), demo('demo-unnamed', null, null, null, 9),
  ]
  const ballots = new Map<string, Map<string, { ballot: DemoBallot, at: number }>>()
  const cast = (p: string, who: string, ballot: DemoBallot, at: number) => {
    if (!ballots.has(p)) ballots.set(p, new Map())
    ballots.get(p)!.set(who, { ballot, at })
  }
  const scripted: [string, DemoBallot, number][] = [['demo-amara', 'for', 2], ['demo-mateo', 'for', 5], ['demo-mei', 'against', 9], ['demo-priya', 'abstain', 20], ['demo-ravi', 'for', 12]]
  type Row = Omit<DemoProposal, 'status' | 'votes' | 'tally'> & { outcome: 'passed' | 'rejected' | null }
  let rows: Row[] = []
  const comment = (id: string, parent: string | null, author: string, hours: number, body: string) => ({ id, parent_id: parent, author_id: author, body, created_at: now + hours * H })
  function seed() {
    ballots.clear()
    rows = [
      { id: 'demo-p-ownership', kind: 'taxonomy', change: { adds: 'skill', name: 'Ownership and Borrowing', field: 'Computer Science', field_icon: '💻', subject: 'Programming Languages', prerequisite: 'Rust Programming' },
        summary: 'Ownership is where most learners get stuck in Rust. A separate skill lets courses teach and assess it on its own.', proposer_id: 'demo-mateo',
        created_at: now - 80 * H, voting_opens_at: now - 32 * H, voting_closes_at: now + 40 * H, outcome: null,
        comments: [comment('c1', null, 'demo-mei', -70, 'Should this sit under Rust Programming, or be a general memory-safety skill?'),
          comment('c2', 'c1', 'demo-mateo', -66, 'Rust first. A general memory-safety skill could be its own proposal, so this one stays small.'),
          comment('c3', null, 'demo-ravi', -40, 'As a learner: yes please. The borrow checker took me weeks.'),
          comment('c4', null, 'demo-priya', -26, 'Rust Programming as the prerequisite makes sense.')] },
      { id: 'demo-p-bigo', kind: 'pass_mark', change: { assessment: 'Big-O & complexity', field_icon: '💻', from_percent: 70, to_percent: 80 },
        summary: 'Learners can pass the current check without the questions on recursion. 80% matches the other algorithm checks.', proposer_id: 'demo-priya',
        created_at: now - 20 * H, voting_opens_at: now + 28 * H, voting_closes_at: now + 100 * H, outcome: null,
        comments: [comment('c5', null, 'demo-amara', -10, 'Could we see how many recent attempts would fail at 80% first?'), comment('c6', null, 'demo-unnamed', -6, '80% feels fair if the practice set covers recursion too.')] },
      { id: 'demo-p-compilers', kind: 'taxonomy', change: { adds: 'subject', name: 'Compilers', field: 'Computer Science', field_icon: '💻' },
        summary: 'Three courses already teach parsing and code generation, with nowhere to file their skills.', proposer_id: 'demo-amara',
        created_at: now - 300 * H, voting_opens_at: now - 252 * H, voting_closes_at: now - 180 * H, outcome: 'passed',
        comments: [comment('c7', null, 'demo-mei', -290, 'Long overdue. Happy to review the first course.')] },
      { id: 'demo-p-javascript', kind: 'pass_mark', change: { assessment: 'JavaScript fundamentals', field_icon: '🌐', from_percent: 70, to_percent: 50 },
        summary: 'Make the first JavaScript check easier for beginners.', proposer_id: 'demo-mei',
        created_at: now - 260 * H, voting_opens_at: now - 212 * H, voting_closes_at: now - 140 * H, outcome: 'rejected', comments: [] },
    ]
    cast('demo-p-ownership', 'demo-amara', 'for', now - 30 * H); cast('demo-p-ownership', 'demo-mateo', 'for', now - 29 * H); cast('demo-p-ownership', 'demo-mei', 'against', now - 20 * H)
    for (const [who, b, after] of scripted) cast('demo-p-bigo', who, b, now + (28 + after) * H)
    for (const who of ['demo-amara', 'demo-mateo', 'demo-mei', 'demo-priya', 'demo-you', 'demo-ravi']) cast('demo-p-compilers', who, 'for', now - 250 * H)
    for (const [who, b] of [['demo-amara', 'against'], ['demo-mateo', 'against'], ['demo-mei', 'for'], ['demo-priya', 'against'], ['demo-you', 'abstain'], ['demo-ravi', 'abstain']] as const) cast('demo-p-javascript', who, b, now - 210 * H)
  }
  seed()
  const seats = () => folks.filter(p => p.seat !== null).sort((a, b) => a.seat! - b.seat!)
  const me = () => folks.find(p => p.is_you)!
  function project(row: Row, at: number): DemoProposal {
    const votes = seats().map(s => { const v = ballots.get(row.id)?.get(s.id); return v && v.at <= Math.min(at, row.voting_closes_at) ? { person_id: s.id, ballot: v.ballot, cast_at: v.at } : { person_id: s.id, ballot: null, cast_at: null } })
    const tally = { yes: votes.filter(v => v.ballot === 'for').length, no: votes.filter(v => v.ballot === 'against').length, abstain: votes.filter(v => v.ballot === 'abstain').length, pending: votes.filter(v => !v.ballot).length }
    const status = row.outcome ?? (at < row.voting_opens_at ? 'discussion' : 'voting')
    return { ...row, status, votes, tally, comments: row.comments.filter(c => c.created_at <= at) }
  }
  const t = () => Math.floor(Date.now() / 1000)
  const settle = () => { for (const row of rows) if (!row.outcome && row.voting_closes_at <= t()) row.outcome = project(row, row.voting_closes_at).tally.yes >= 3 ? 'passed' : 'rejected' }
  const refuse = (code: string) => { throw new Error(`demo_governance.${code}`) }
  const member = () => me().seat !== null || refuse('not_member')
  const find = (id: unknown) => rows.find(r => r.id === id) ?? refuse('not_found') as never
  return async (command: string, args?: Record<string, unknown>): Promise<unknown> => {
    settle()
    switch (command) {
      case 'demo_governance_view': {
        const view: DemoGovernanceView = { active: true, network_id: 'preprod', member: me().seat !== null, seats: 5, needed: 3, discussion_hours: 48, voting_hours: 72,
          people: structuredClone(folks), proposals: rows.map(r => project(r, t())).sort((a, b) => b.created_at - a.created_at), now: t() }
        return view
      }
      case 'demo_governance_vote': {
        member(); const row = find(args?.proposalId)
        if (project(row, t()).status !== 'voting') refuse('not_voting')
        if (ballots.get(row.id)?.has('demo-you')) refuse('already_voted')
        cast(row.id, 'demo-you', args?.ballot as DemoBallot, t()); return null
      }
      case 'demo_governance_comment': {
        const row = find(args?.proposalId)
        if (row.outcome) refuse('closed')
        const id = `c-${Math.random().toString(36).slice(2)}`
        row.comments.push({ id, parent_id: (args?.parentId as string | null) ?? null, author_id: 'demo-you', body: String(args?.body), created_at: t() })
        return id
      }
      case 'demo_governance_propose': {
        member(); const draft = args?.draft as DemoProposalDraft
        const id = `demo-p-${rows.length + 1}`
        const change = draft.kind === 'pass_mark'
          ? { assessment: 'Big-O & complexity', field_icon: '💻', from_percent: 70, to_percent: draft.to_percent ?? 70 }
          : { adds: draft.adds ?? 'skill', name: draft.name ?? '', field: 'Computer Science', field_icon: '💻', subject: draft.adds === 'subject' ? null : 'Programming Languages', prerequisite: draft.prerequisite_id ? 'Memory Management' : null }
        rows.unshift({ id, kind: draft.kind, change, summary: draft.summary, proposer_id: 'demo-you', created_at: t(), voting_opens_at: t() + 48 * H, voting_closes_at: t() + 120 * H, outcome: null, comments: [] })
        for (const [who, b, after] of scripted) cast(id, who, b, t() + (48 + after) * H)
        return id
      }
      case 'demo_governance_advance': {
        member(); const row = find(args?.proposalId)
        if (t() < row.voting_opens_at) {
          row.voting_opens_at = t(); row.voting_closes_at = t() + 72 * H
          for (const v of ballots.get(row.id)?.values() ?? []) v.at = Math.min(v.at, t())
        } else { row.voting_closes_at = t(); settle() }
        return null
      }
      case 'demo_governance_set_member': {
        const you = me(); const ravi = folks.find(p => p.id === 'demo-ravi')!
        if (args?.member) { ravi.seat = null; you.seat = 5 } else { you.seat = null; ravi.seat = 5 }
        return null
      }
      case 'demo_governance_clear': rows = []; return null
      case 'demo_governance_reset': seed(); return null
      case 'demo_governance_assessments': return [
        { bank_id: 'qb_bigo', label: 'Big-O & complexity', skill_name: 'Big-O Notation', field_icon: '💻', pass_percent: 70, recent_scores: [0.6, 0.7, 0.8, 0.9, 1, 0.75, 0.65, 0.85] },
        { bank_id: 'qb_js', label: 'JavaScript fundamentals', skill_name: 'JavaScript', field_icon: '🌐', pass_percent: 70, recent_scores: [] },
      ]
    }
    return undefined
  }
}

export function withCommunity(base: Invoke, feed: string | null): Invoke {
  const council = governance()
  return async (command, args) => {
    if (command.startsWith('demo_governance_')) return council(command, args)
    if (!feed) return base(command, args)
    switch (command) {
      case 'list_subject_fields': return structuredClone(fields)
      case 'list_subjects': return [{ id: 'sub_lang', name: 'Programming Languages', description: null, subject_field_id: 'cs', subject_field_name: 'Computer Science', skill_count: 6, created_at: null }]
      case 'list_skills': return [{ id: 'skill_memory', name: 'Memory Management', description: null, subject_id: 'sub_lang', subject_name: 'Programming Languages', subject_field_id: 'cs', subject_field_name: 'Computer Science', bloom_level: 'apply' }]
      case 'discussion_access': return { actor_did: people.me.did, eligible_fields: fields.map(f => f.id), governed_fields: fields.map(f => f.id) }
      case 'list_opinions': return []
      case 'get_opinion': return null
      case 'list_discussions': {
        if (feed === 'empty') return []
        if (args?.threadId) {
          const id = String(args.threadId)
          return structuredClone([...posts.filter(p => p.id === id), ...comments.filter(c => c.thread_id === id)])
        }
        const rows = posts.filter(p => !args?.subjectFieldId || p.subject_field_id === args.subjectFieldId)
        const sorted = args?.sort === 'top' ? [...rows].sort((a, b) => b.score - a.score) : args?.sort === 'discussed' ? [...rows].sort((a, b) => b.comment_count - a.comment_count) : rows
        return structuredClone(Number(args?.offset ?? 0) > 0 ? [] : sorted)
      }
    }
    return base(command, args)
  }
}
