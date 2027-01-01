import type { CouncilCitableCourse, CouncilReport, CouncilReportAction, CouncilReportCan, CouncilReportOptions, CouncilReportPair, CourseCopying } from '@/types'

// Copying reports for the council fixture: Sana says Leo's course copies
// theirs. One report stands in each stage, and acting on it moves it on.

const H = 3600
const THEIRS = [
  ['Insertion sort works the way most people sort a hand of cards: take one, and slide it left until it fits.', 'Try it now with five cards and count how many times you move one.', 'It is quick for short lists and for lists that are almost in order already.'],
  ['Merge sort splits the list in half, sorts each half, and zips the two back together.', 'Splitting costs nothing. All the work happens in the zip.'],
]
const MINE = [
  ['Most of us already know a sorting method: the one we use on a hand of cards.', 'Insertion sort works the way most people sort a hand of cards: take one, and slide it left until it fits.', 'It is quick for short lists, and for lists that are almost in order already.'],
  ['Merge sort splits the list in half, sorts each half, and zips the two back together.', 'Splitting is free. The zip does all the work.'],
]
const STATEMENT = 'Two of my lessons appear almost word for word. My licence, CC BY, asks for credit and there is none.'
const REPLY = 'I worked from old class notes and did not realise where these passages came from. I think a hand of cards is a common way to explain it.'

export function reportBackend(you: string) {
  const now = Math.floor(Date.now() / 1000)
  const lessons = (text: string[][]) => text.map((paragraphs, i) => ({ id: `lesson-${i}`, title: ['Insertion sort', 'Merge sort'][i]!, paragraphs }))
  const theirs: CouncilCitableCourse = { id: 'course-graphs', cid: 'cid-graphs', title: 'Sorting for Beginners', published_at: now - 19 * 24 * H, lessons: lessons(THEIRS) }
  const mine: CouncilCitableCourse = { id: 'course-sorting', cid: 'cid-sorting', title: 'Algorithms, Step by Step', published_at: now - 58 * 24 * H, lessons: lessons(MINE) }
  const match = (p: CouncilReportPair) => {
    const [a, b] = [theirs.lessons.find(l => l.id === p.lesson_id)!, mine.lessons.find(l => l.id === p.source_lesson_id)!]
    return { lesson: a.title, paragraph: p.paragraph + 1, text: a.paragraphs[p.paragraph]!, source_lesson: b.title, source_paragraph: p.source_paragraph + 1, source_text: b.paragraphs[p.source_paragraph]! }
  }
  const pair = (lesson: number, paragraph: number, source_paragraph: number): CouncilReportPair => ({ lesson_id: `lesson-${lesson}`, paragraph, source_lesson_id: `lesson-${lesson}`, source_paragraph })
  const report = (id: string, extra: Partial<CouncilReport>): CouncilReport => ({
    id, stage: 'review', deadline: now + 48 * H, created_at: now - H, public: false,
    course: { id: theirs.id, title: theirs.title, author_id: 'leo', published_at: theirs.published_at },
    source: { id: mine.id, title: mine.title, author_id: 'sana', published_at: mine.published_at },
    matches: [pair(0, 0, 1), pair(1, 0, 0), pair(0, 2, 2)].map(match), statement: STATEMENT, reply: REPLY, fix_id: null, fixed_at: null,
    reviews: [], own_review: null, ruling: null, split: false, appeal: null, appeal_until: null, fix_accepted: null, fixed_lessons: [], removed_lessons: [], can: [], ...extra,
  })
  const signed = (...who: string[]) => ['amara', 'mei', 'ravi'].map(person_id => ({ person_id, signed: who.includes(person_id), finding: null, reason: null }))
  const reviews: CouncilReport['reviews'] = [
    { person_id: 'amara', signed: true, finding: 'copied', reason: 'The merge sort sentence is identical, and “zips” is not a common way to put it.' },
    { person_id: 'mei', signed: true, finding: 'copied', reason: 'Three passages match in order. That is more than a shared example.' },
    { person_id: 'priya', signed: true, finding: 'credit', reason: 'Most of the course is Leo’s own work. A credit line would settle it.' },
  ]
  const ruled = { public: true, deadline: null, ruling: { finding: 'copied' as const, agreed: 2, at: now - H }, reviews, appeal_until: now + 14 * 24 * H }
  const as = (roles: Record<string, CouncilReportCan[]>) => roles[you] ?? []
  const between = you === 'leo' || you === 'sana'
  const rows = [
    ...between ? [
      report('r-reply', { stage: 'reply', deadline: now + 13 * 24 * H, reply: null, can: as({ leo: ['reply'], sana: ['withdraw'] }) }),
      report('r-answer', { stage: 'reply', deadline: now + 12 * 24 * H, can: as({ sana: ['ask', 'withdraw'] }) }),
    ] : [],
    report('r-review', { reviews: signed('amara'), can: as({ ravi: ['review', 'step_aside', 'move_on'], leo: ['move_on'], sana: ['move_on'] }) }),
    report('r-appeal', { ...ruled, stage: 'appeal', deadline: now + 20 * H, can: as({ ravi: ['decide', 'step_aside', 'move_on'] }),
      appeal: { reason: 'My 2019 class notes have the same sentences.', at: now - H, panel: ['mateo', 'ravi'].map(person_id => ({ person_id, signed: false })), overturned: null } }),
    report('r-ruled', { ...ruled, stage: 'ruled', can: as({ leo: ['appeal'] }) }),
    report('r-check', { ...ruled, stage: 'ruled', reviews: reviews.map(r => (r.person_id === 'priya' ? { ...r, person_id: 'ravi' } : r)), fix_id: 'fix-1', fixed_at: now - 600, removed_lessons: ['Merging two piles'], can: as({ ravi: ['check'] }),
      fixed_lessons: lessons([['We sort a hand of cards one card at a time. (Adapted from “Algorithms, Step by Step” by Sana Malik.)', ...THEIRS[0]!.slice(1)]]) }),
    report('r-split', { stage: 'no_ruling', deadline: null, split: true, reviews: reviews.map((r, i) => ({ ...r, finding: (['copied', 'credit', 'not_copied'] as const)[i]! })) }),
  ]

  function act(r: CouncilReport, action: CouncilReportAction) {
    if (!r.can.includes(action.type)) throw new Error('council.closed')
    switch (action.type) {
      case 'reply': r.reply = action.text; r.can = []; return
      case 'withdraw': r.stage = 'withdrawn'; r.can = []; r.deadline = null; return
      case 'ask': r.stage = 'review'; r.can = []; r.reviews = signed(); return
      case 'review': r.own_review = { finding: action.finding, reason: action.reason }; r.reviews = signed('amara', 'ravi'); r.can = ['move_on']; return
      case 'step_aside': r.can = []; r.reviews = r.reviews.map(x => (x.person_id === 'ravi' ? { ...x, person_id: 'priya' } : x)); return
      case 'appeal': r.stage = 'appeal'; r.can = []; r.deadline = now + 20 * H; r.appeal = { reason: action.reason, at: now, panel: ['mateo', 'ravi'].map(person_id => ({ person_id, signed: false })), overturned: null }; return
      case 'decide': r.appeal!.panel[1]!.signed = true; r.can = []; if (!action.overturn) { r.appeal!.overturned = false; r.stage = 'ruled' } return
      case 'check': r.fix_accepted = action.ok; r.can = []; return
      case 'move_on': r.stage = 'no_ruling'; r.can = []; return
    }
  }

  return {
    list: () => structuredClone(rows),
    course(id: string): CourseCopying | undefined {
      if (id !== theirs.id) return undefined
      if (you === 'sana') return { can_report: true, report: null, ruling: null }
      if (you === 'leo') return { can_report: false, report: { council_id: 'cs', report_id: 'r-reply' }, ruling: null }
      return { can_report: false, report: null, ruling: { council_id: 'cs', report_id: 'r-ruled', council: 'Computer Science', at: now - H, source_id: mine.id, source_title: mine.title, source_author: 'Sana Malik', blocks_you: true } }
    },
    run(command: string, args: Record<string, unknown>) {
      if (command === 'council_report_options') return { council_id: 'cs', reply_secs: 14 * 24 * H, author_name: 'Leo Fischer', course: theirs, own: [mine], paused_until: null } satisfies CouncilReportOptions
      if (command === 'council_report') {
        rows.unshift(report('r-new', { stage: 'reply', deadline: now + 14 * 24 * H, reply: null, created_at: now, statement: String(args.statement), matches: (args.matches as CouncilReportPair[]).map(match), can: ['withdraw'] }))
        return 'r-new'
      }
      const row = rows.find(r => r.id === args.reportId)
      if (!row) throw new Error('council.not_found')
      return act(row, args.action as CouncilReportAction)
    },
  }
}
