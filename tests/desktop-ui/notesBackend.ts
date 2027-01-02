import type { CreateNoteRequest, Note, NotesRequest, RecallRating, SavedRecallQuestion, SaveQuestionRequest } from '@/types'

type Invoke = (command: string, args?: Record<string, unknown>) => Promise<unknown>

const PAGE = 50
const COURSES: Record<string, string> = { 'course-sorting': 'Sorting algorithms', 'course-graphs': 'Graph theory' }
const MERGE = `Take the left item first when the keys are equal. That keeps tied items in their original order.

## A tie at the finish line

Two runners both finish in $24$ minutes. A **stable sort** keeps that order.

- [x] Split
- [ ] Merge

![A diagram](https://example.org/remote.png)`

/**
 * The notebook over a store in the page: `?notes=empty|many|paused|versions`.
 * Without it there are three notes, one of them in the Inbox.
 */
export function withNotes(base: Invoke, scenario: string | null): Invoke {
  const ago = (minutes: number) => new Date(Date.now() - minutes * 60_000).toISOString()
  let count = 0
  const note = (extra: Partial<Note>): Note => ({
    id: `note-${++count}`, title: null, heading: '', preview: '', body: '', course_id: null, course_title: null,
    source_course_id: null, source_course_title: null, element_id: null, element_title: null, origin: 'learner', anchor_kind: 'element',
    anchor_label: null, anchor_subscreen: null, video_timestamp_seconds: null, quote: null, pinned: false, conflict_of: null,
    trashed_at: null, created_at: ago(900), updated_at: ago(count * 9), ...extra,
  })
  const lesson = { course_id: 'course-sorting', source_course_id: 'course-sorting', element_id: 'reading-1', element_title: 'Insertion sort' }
  let notes: Note[] = scenario === 'empty' ? [] : [
    note({ ...lesson, title: 'Why merge sort is stable', body: MERGE, pinned: true }),
    note({ ...lesson, body: 'Insertion sort keeps the left side sorted.' }),
    note({ body: 'Find a smaller example\nTry just three cards.' }),
  ]
  if (scenario === 'many') for (let i = 1; i <= 120; i++) notes.push(note({ course_id: 'course-graphs', body: `Graph note ${i}\nA queue visits each layer in order.` }))
  if (scenario === 'versions') notes.push(note({ ...lesson, title: 'Why merge sort is stable', body: 'Use <= so the earlier runner wins a tie.', conflict_of: 'note-1' }))
  let questions: SavedRecallQuestion[] = scenario === 'empty' ? [] : [{
    id: 'recall-1', question_text: 'Why is merge sort stable?', answer: 'Ties keep their order.', note_id: 'note-1',
    course_id: 'course-sorting', element_id: 'reading-1', lesson_title: 'Merge sort', due_at: ago(60),
  }]

  const plain = (body: string) => body.replace(/^[#>\s-]+/gm, '').replace(/\*\*/g, '')
  const shown = (n: Note, query = ''): Note => {
    const lines = plain(n.body).split('\n').filter(Boolean)
    const found = query ? plain(n.body).toLowerCase().indexOf(query.toLowerCase()) : -1
    const rest = lines.slice(n.title ? 0 : 1).join(' ')
    const text = plain(n.body)
    return {
      ...n, heading: n.title ?? lines[0] ?? '', course_title: n.course_id ? COURSES[n.course_id] ?? null : null,
      source_course_title: n.source_course_id ? COURSES[n.source_course_id] ?? null : null,
      preview: found < 0 ? rest.slice(0, 160)
        : `${text.slice(Math.max(0, found - 20), found)}\u0002${text.slice(found, found + query.length)}\u0003${text.slice(found + query.length, found + 90)}`,
    }
  }
  const one = (id: unknown) => {
    const found = notes.find(n => n.id === id)
    if (!found) throw 'not_found: no such note'
    return found
  }
  const change = (id: unknown, extra: Partial<Note>) => shown(Object.assign(one(id), extra))

  function page({ filter, order, query, cursor }: NotesRequest) {
    const q = query.trim().toLowerCase()
    const all = notes.filter(n => (filter.kind === 'trash') === !!n.trashed_at
      && (filter.kind !== 'inbox' || !n.course_id) && (filter.kind !== 'course' || n.course_id === filter.course_id)
      && (!q || `${n.title} ${n.body}`.toLowerCase().includes(q)))
      .sort((a, b) => Number(b.pinned) - Number(a.pinned) || (order === 'title' ? shown(a).heading.localeCompare(shown(b).heading) : b.updated_at.localeCompare(a.updated_at)))
    const from = Number(cursor ?? 0)
    return { notes: all.slice(from, from + PAGE).map(n => shown(n, q)), next_cursor: all.length > from + PAGE ? String(from + PAGE) : null }
  }

  const answers: Record<string, (args: Record<string, unknown>) => unknown> = {
    notes_overview: () => {
      const kept = notes.filter(n => !n.trashed_at)
      return { all: kept.length, inbox: kept.filter(n => !n.course_id).length, trash: notes.length - kept.length,
        courses: Object.entries(COURSES).map(([course_id, title]) => ({ course_id, title, count: kept.filter(n => n.course_id === course_id).length })) }
    },
    notes_page: ({ req }) => page(req as NotesRequest),
    notes_for_course: ({ courseId }) => notes.filter(n => !n.trashed_at && [n.course_id, n.source_course_id].includes(courseId as string)).map(n => shown(n)),
    note_get: ({ noteId }) => shown(one(noteId)),
    note_create: ({ req }) => {
      const r = req as CreateNoteRequest
      const made = note({ ...r as Partial<Note>, body: r.body, course_id: r.course_id ?? null, element_title: r.element_id ? 'Insertion sort' : null, updated_at: new Date().toISOString() })
      notes.unshift(made)
      return shown(made)
    },
    note_update: ({ noteId, title, body }) => change(noteId, { title: title as string | null, body: body as string, updated_at: new Date().toISOString() }),
    note_file: ({ noteId, courseId }) => change(noteId, { course_id: courseId as string | null }),
    note_pin: ({ noteId, pinned }) => change(noteId, { pinned: pinned as boolean }),
    note_trash: ({ noteId }) => void change(noteId, { trashed_at: new Date().toISOString() }),
    note_restore: ({ noteId }) => change(noteId, { trashed_at: null }),
    note_delete_forever: ({ noteId }) => { notes = notes.filter(n => n.id !== noteId); return null },
    notes_empty_trash: () => { notes = notes.filter(n => !n.trashed_at); return null },
    note_resolve: ({ noteId, choice }) => {
      const other = one(noteId)
      const original = one(other.conflict_of)
      other.conflict_of = null
      if (choice === 'keep_both') return shown(other)
      if (choice === 'keep_other') original.body = other.body
      other.trashed_at = new Date().toISOString()
      return shown(original)
    },
    notes_export: () => true,
    notebook_questions: () => questions,
    notebook_save_question: ({ req }) => {
      const r = req as SaveQuestionRequest
      questions = [...questions, { id: `recall-${questions.length + 1}`, question_text: r.question, answer: r.answer ?? null, note_id: r.note_id ?? null,
        course_id: r.course_id ?? '', element_id: r.element_id ?? '', lesson_title: '', due_at: new Date(Date.now() - 1000).toISOString() }]
      return null
    },
    notebook_review_question: ({ id, rating }) => {
      questions = (rating as RecallRating) === 'retire' ? questions.filter(q => q.id !== id)
        : questions.map(q => q.id === id ? { ...q, due_at: new Date(Date.now() + 86_400_000).toISOString() } : q)
      return null
    },
  }

  return async (command, args) => {
    const answer = answers[command]
    if (!answer) return base(command, args)
    if (scenario === 'paused') throw 'assessment_active: finish your assessment first'
    return structuredClone(answer(args ?? {}) ?? null)
  }
}
