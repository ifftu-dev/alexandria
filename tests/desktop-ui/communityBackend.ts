import { councilBackend } from './councilBackend'
import type { CourseOverlap, DiscussionItem, LessonMatch, PersonRef, SubjectFieldInfo } from '@/types'

// Discussions for the shell fixture, plus the councils of `councilBackend`.
// `community=filled` gives a full discussion feed, `community=empty` gives
// nothing at all.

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

/** `?overlap=1`: most of Graph search is also in another course. `failed`: the passages cannot be read. */
function overlapOf(command: string, courseId: string): CourseOverlap | LessonMatch[] | null {
  const kind = new URLSearchParams(location.search).get('overlap')
  if (command === 'course_overlap') return kind && courseId === 'course-graphs'
    ? { other_id: 'course-beginners', other_title: 'Graphs for beginners', other_author: 'Sana Malik', first_seen: Date.UTC(2026, 11, 28, 12) / 1000, other_first_seen: Date.UTC(2026, 10, 12, 12) / 1000 }
    : null
  if (kind === 'failed') throw new Error('matches_unavailable')
  const passage = 'Breadth-first search visits every vertex one step away before any vertex two steps away. A queue keeps the order: the vertex that has waited longest is always the next to leave.'
  return [{
    lesson_id: 'lesson-bfs', lesson_title: 'Breadth-first search', course_id: 'course-beginners', course_title: 'Graphs for beginners',
    credit: { kind: 'course', title: 'Visiting a graph', authors: 'Sana Malik', licence: 'cc-by', use: 'quoted', ref: { course_id: 'course-beginners', course_title: 'Graphs for beginners', document: 'cd'.repeat(32), lesson_id: 'lesson-visit' } },
    credited: false, passages: [{ ours: { before: '', passage, after: ' Mark each vertex as you add it.' }, theirs: { before: 'In one line: ', passage, after: '' } }], total: 2, letters: 148,
  }]
}

export function withCommunity(base: Invoke, feed: string | null, viewer: string | null, reports = false): Invoke {
  const council = councilBackend((viewer ?? 'member') as Parameters<typeof councilBackend>[0], reports)
  return async (command, args) => {
    if (command.startsWith('council_')) return council(command, args)
    if (command.startsWith('course_overlap')) return overlapOf(command, String(args?.courseId))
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
