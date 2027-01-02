// The notebook page over its real components: finding a note, writing in it
// without losing anything, and reviewing questions in private.
import { flushPromises, mount, type VueWrapper } from '@vue/test-utils'
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import { ref } from 'vue'
import { createI18n } from 'vue-i18n'
import { createMemoryHistory, createRouter } from 'vue-router'
import common from '@/locales/en/common.json'
import learn from '@/locales/en/learn.json'
import notesText from '@/locales/en/notes.json'
import type { Note } from '@/types'

const api = vi.hoisted(() => vi.fn())
vi.mock('@/composables/useLocalApi', () => ({ useLocalApi: () => ({ invoke: api }) }))
vi.mock('@/composables/useGuardian', () => ({ useGuardian: () => ({ guardians: ref([]), loaded: ref(true), refreshLinks: vi.fn() }) }))
vi.mock('@/composables/useProfiles', () => ({ useProfiles: () => ({ activeProfile: ref(null) }), onProfileReady: vi.fn(), onProfileLocked: vi.fn() }))

const { refusedTexts } = await import('@/composables/useNoteDrafts')
const { default: LearnerNotebook } = await import('./LearnerNotebook.vue')

const note = (id: string, body: string, extra: Partial<Note> = {}): Note => ({
  id, title: null, heading: body, preview: '', body, course_id: null, course_title: null, source_course_id: null, source_course_title: null,
  element_id: null, element_title: null, origin: 'learner', anchor_kind: 'course', anchor_label: null, anchor_subscreen: null,
  video_timestamp_seconds: null, quote: null, pinned: false, conflict_of: null, trashed_at: null,
  created_at: '2026-01-01T00:00:00Z', updated_at: '2026-01-01T00:00:00Z', ...extra,
})

let store: Note[]
let answers: Record<string, (args: Record<string, never>) => unknown>
let wrapper: VueWrapper
const calls = (command: string) => api.mock.calls.filter(([c]) => c === command).map(([, args]) => args)

async function open(path = '/learning/notebook') {
  const i18n = createI18n({ legacy: false, locale: 'en', messages: { en: { common, learn, notes: notesText } } })
  const Blank = { render: () => null }
  const router = createRouter({ history: createMemoryHistory(), routes: [
    { path: '/learning/notebook', name: 'learner-notebook', component: Blank }, { path: '/learn/:id', name: 'learn', component: Blank },
  ] })
  await router.push(path)
  wrapper = mount(LearnerNotebook, { attachTo: document.body, global: { plugins: [i18n, router] } })
  await flushPromises()
  return router
}
const dialog = () => document.querySelector<HTMLElement>('[role="dialog"]')!
async function press(text: string) {
  const button = [...document.querySelectorAll('button')].find(b => b.textContent?.trim() === text)
  if (!button) throw new Error(`no button "${text}"`)
  button.click()
  await flushPromises()
}

beforeEach(() => {
  vi.useFakeTimers({ toFake: ['setTimeout', 'clearTimeout'] })
  refusedTexts.clear()
  store = [note('a', 'First'), note('b', 'Second')]
  answers = {
    notes_overview: () => ({ all: store.length, inbox: store.length, trash: 0, courses: [{ course_id: 'c1', title: 'Sorting', count: 0 }] }),
    notes_page: () => ({ notes: store, next_cursor: null }),
    note_get: ({ noteId }) => store.find(n => n.id === noteId),
    note_update: ({ noteId, title, body }) => Object.assign(store.find(n => n.id === noteId)!, { title, body, updated_at: '2026-01-02T00:00:00Z' }),
    notebook_questions: () => [],
  }
  api.mockReset().mockImplementation(async (command: string, args = {}) => structuredClone(await answers[command]?.(args as Record<string, never>) ?? null))
})
afterEach(() => {
  wrapper.unmount()
  vi.useRealTimers()
})

describe('the notebook', () => {
  it('shows the first note, and another when it is chosen', async () => {
    const router = await open()
    expect(router.currentRoute.value.query.note).toBe('a')
    expect(wrapper.get('[data-testid="note-paper"]').text()).toBe('First')
    await wrapper.findAll('[data-testid="note-row"]')[1]!.trigger('click')
    await flushPromises()
    expect(wrapper.get('[data-testid="note-paper"]').text()).toBe('Second')
  })

  it('saves typing by itself, from the version it was opened at', async () => {
    await open()
    await wrapper.get('[data-testid="note-write"]').trigger('click')
    const source = wrapper.get('[data-testid="note-source"]')
    await source.setValue('First, longer')
    expect(calls('note_update')).toEqual([])
    await vi.advanceTimersByTimeAsync(600)
    expect(calls('note_update')).toEqual([{ noteId: 'a', title: null, body: 'First, longer', base: '2026-01-01T00:00:00Z' }])
    await source.setValue('First, longer still')
    await vi.advanceTimersByTimeAsync(600)
    expect(calls('note_update')[1]).toMatchObject({ base: '2026-01-02T00:00:00Z' })
  })

  it('never saves over its own earlier save when several are asked for at once', async () => {
    await open()
    await wrapper.get('[data-testid="note-write"]').trigger('click')
    const source = wrapper.get('[data-testid="note-source"]')
    let finish = () => {}
    const store = answers.note_update!
    answers.note_update = (args) => new Promise((done) => { finish = () => done(store(args)) })
    await source.setValue('One')
    await source.trigger('blur')
    await source.setValue('One, two')
    void source.trigger('blur')
    void source.trigger('blur')
    await vi.advanceTimersByTimeAsync(600)
    answers.note_update = store
    finish()
    await flushPromises()
    expect(calls('note_update')).toMatchObject([
      { body: 'One', base: '2026-01-01T00:00:00Z' },
      { body: 'One, two', base: '2026-01-02T00:00:00Z' },
    ])
  })

  it('saves what was just typed when another note is opened', async () => {
    await open()
    await wrapper.get('[data-testid="note-write"]').trigger('click')
    await wrapper.get('[data-testid="note-source"]').setValue('Almost lost')
    await wrapper.findAll('[data-testid="note-row"]')[1]!.trigger('click')
    await flushPromises()
    expect(calls('note_update')).toMatchObject([{ noteId: 'a', body: 'Almost lost' }])
  })

  it('keeps typing that could not be saved, and says so', async () => {
    await open()
    answers.note_update = () => { throw 'assessment_item: no' }
    await wrapper.get('[data-testid="note-write"]').trigger('click')
    await wrapper.get('[data-testid="note-source"]').setValue('A question from the bank')
    await vi.advanceTimersByTimeAsync(600)
    expect(wrapper.get('[role="alert"]').text()).toBe(notesText.errors.assessmentItem)
    expect((wrapper.get('[data-testid="note-source"]').element as HTMLTextAreaElement).value).toBe('A question from the bank')
  })

  it('still has refused typing after another note was opened', async () => {
    await open()
    const save = answers.note_update!
    answers.note_update = () => { throw 'storage_error: no' }
    await wrapper.get('[data-testid="note-write"]').trigger('click')
    await wrapper.get('[data-testid="note-source"]').setValue('Not lost')
    await wrapper.findAll('[data-testid="note-row"]')[1]!.trigger('click')
    await flushPromises()
    answers.note_update = save
    await wrapper.findAll('[data-testid="note-row"]')[0]!.trigger('click')
    await flushPromises()
    expect((wrapper.get('[data-testid="note-source"]').element as HTMLTextAreaElement).value).toBe('Not lost')
    expect(store[0]!.body).toBe('Not lost')
  })

  it('leaves the text as typed when the window is returned to', async () => {
    await open()
    const save = answers.note_update!
    answers.note_update = args => save({ ...args, body: String(args.body).trimEnd() as never })
    await wrapper.get('[data-testid="note-write"]').trigger('click')
    await wrapper.get('[data-testid="note-source"]').setValue('- one\n')
    await vi.advanceTimersByTimeAsync(600)
    window.dispatchEvent(new Event('focus'))
    await flushPromises()
    expect((wrapper.get('[data-testid="note-source"]').element as HTMLTextAreaElement).value).toBe('- one\n')
  })

  it('keeps the open note while a search is typed quickly', async () => {
    const router = await open('/learning/notebook?note=b')
    const search = wrapper.get('input[type="search"]')
    await search.setValue('a')
    await search.setValue('ab')
    await vi.advanceTimersByTimeAsync(600)
    await flushPromises()
    expect(router.currentRoute.value.query.note).toBe('b')
  })

  it('starts a note with nothing but its text', async () => {
    answers.note_create = () => { const made = note('c', 'An idea'); store.unshift(made); return made }
    const router = await open()
    await press('New note')
    const box = dialog().querySelector('textarea')!
    box.value = 'An idea'
    box.dispatchEvent(new Event('input'))
    await flushPromises()
    await press('Save note')
    expect(calls('note_create')).toMatchObject([{ req: { body: 'An idea', course_id: null } }])
    expect(router.currentRoute.value.query.note).toBe('c')
  })

  it('closes during an assessment, showing no note', async () => {
    answers.notes_overview = () => { throw 'assessment_active: no' }
    await open()
    expect(wrapper.find('[data-testid="notes-paused"]').exists()).toBe(true)
    expect(wrapper.text()).not.toContain('First')
  })

  it('asks a due question before showing its answer, and shares nothing', async () => {
    let questions = [{ id: 'fern', course_id: 'plants', element_id: 'leaves', lesson_title: 'Leaves', question_text: 'How does the leaf unfold?', answer: 'From the centre.', note_id: null, due_at: '2026-01-01T00:00:00Z' }]
    answers.notebook_questions = () => questions
    answers.notebook_review_question = () => { questions = [] }
    await open()
    await press('Review · 1')
    expect(dialog().textContent).toContain('How does the leaf unfold?')
    expect(dialog().textContent).not.toContain('From the centre.')
    await press('Show answer')
    expect(dialog().textContent).toContain('From the centre.')
    await press('Stop asking')
    expect(calls('notebook_review_question')).toEqual([{ id: 'fern', rating: 'retire' }])
    expect(dialog().textContent).toContain('Review complete')
    expect(api.mock.calls.some(([command]) => String(command).startsWith('guardian_send'))).toBe(false)
  })
})
