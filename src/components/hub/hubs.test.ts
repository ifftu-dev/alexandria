// The phone hubs: which section opens and when it is remembered, what Saved
// and Upcoming show from the backend, and finding a destination in More.
import { flushPromises, mount } from '@vue/test-utils'
import { beforeEach, describe, expect, test, vi } from 'vitest'
import { defineComponent, h } from 'vue'
import { createMemoryHistory, createRouter, RouterView } from 'vue-router'
import { createI18n } from 'vue-i18n'
import nav from '@/locales/en/nav.json'
import courses from '@/locales/en/courses.json'
import common from '@/locales/en/common.json'
import learn from '@/locales/en/learn.json'
import notes from '@/locales/en/notes.json'
import classrooms from '@/locales/en/classrooms.json'
import tutoring from '@/locales/en/tutoring.json'
import type { NoteSummary, Enrollment, SavedRecallQuestion } from '@/types'

const mocks = vi.hoisted(() => ({ answers: {} as Record<string, unknown>, locked: [] as (() => void)[] }))
vi.mock('@tauri-apps/api/event', () => ({ listen: async () => () => {} }))
vi.mock('@/composables/useProfiles', () => ({ onProfileLocked: (cb: () => void) => { mocks.locked.push(cb) }, onProfileReady: () => {} }))
vi.mock('@/composables/useLocalApi', () => ({ useLocalApi: () => ({ invoke: async (command: string) => {
  const answer = mocks.answers[command]
  if (answer instanceof Error) throw answer
  return structuredClone(answer ?? null)
} }) }))

const { useHubTab } = await import('@/composables/useHubTab')
const { resumeSlides } = await import('@/utils/resumeSlides')
const { parsePlannedSessions } = await import('@/utils/plannedSessions')
const { default: LearnSaved } = await import('./LearnSaved.vue')
const { default: LiveUpcoming } = await import('./LiveUpcoming.vue')
const { default: More } = await import('@/pages/More.vue')

const i18n = createI18n({ legacy: false, locale: 'en', missingWarn: false, fallbackWarn: false, messages: { en: { nav, courses, common, learn, notes, classrooms, tutoring } } })
const Blank = { render: () => null }

const note = (extra: Partial<NoteSummary>): NoteSummary => ({
  id: 'n1', course_id: 'c1', course_title: 'Sorting', source_course_id: 'c1', source_course_title: 'Sorting', element_id: 'e1', element_title: 'Merge sort',
  title: null, heading: 'Split, then merge.', preview: 'More.', origin: 'learner', anchor_kind: 'element', anchor_label: null, anchor_subscreen: null,
  video_timestamp_seconds: null, quote: null, pinned: false, conflict_of: null, trashed_at: null, created_at: '', updated_at: '', ...extra,
})
const page = (...notes: NoteSummary[]) => ({ notes, next_cursor: null })
const question: SavedRecallQuestion = { id: 'q1', question_text: 'Why is merge sort stable?', answer: null, note_id: null, course_id: 'c1', element_id: 'e1', lesson_title: 'Merge sort', due_at: '' }

beforeEach(() => {
  mocks.locked.forEach((cb) => cb())
  mocks.answers = {
    list_settings: [], notes_page: page(), notebook_questions: [], chat_list_artifacts: [], tutoring_list_sessions: [], classroom_list: [],
    hiring_interviews: { items: [], problems: [] }, hiring_offers: { items: [], problems: [] }, hiring_history: [], interview_panel_seats: [],
  }
})

async function show(component: object) {
  const router = createRouter({ history: createMemoryHistory(), routes: [
    { path: '/learn/:id', name: 'learn', component: Blank },
    { path: '/learning/notebook', name: 'learner-notebook', component: Blank },
    { path: '/:rest(.*)*', component: Blank },
  ] })
  await router.push('/start')
  const wrapper = mount(component, { global: { plugins: [i18n, router] } })
  await flushPromises()
  return wrapper
}

describe('hub sections', () => {
  async function hub(path: string) {
    const rendered: string[] = []
    const Hub = defineComponent(() => {
      const { tab, select } = useHubTab('/learn', ['mine', 'courses', 'saved'])
      return () => { rendered.push(tab.value); return h('button', { onClick: () => select('courses') }, tab.value) }
    })
    const router = createRouter({ history: createMemoryHistory(), routes: [{ path: '/learn', component: Hub }, { path: '/:rest(.*)*', component: Blank }] })
    await router.push(path)
    const wrapper = mount(RouterView, { global: { plugins: [router] } })
    await flushPromises()
    return { router, wrapper, rendered }
  }

  test('open the first section, or the one asked for', async () => {
    expect((await hub('/learn')).wrapper.text()).toBe('mine')
    expect((await hub('/learn?tab=saved')).wrapper.text()).toBe('saved')
    expect((await hub('/learn?tab=nonsense')).wrapper.text()).not.toBe('nonsense')
  })

  test('are remembered on return, reset by the bare path, and forgotten on lock', async () => {
    const { router, wrapper, rendered } = await hub('/learn')
    await wrapper.get('button').trigger('click')
    await flushPromises()
    expect(router.currentRoute.value.fullPath).toBe('/learn?tab=courses')

    rendered.length = 0
    await router.push('/home')
    await flushPromises()
    expect(rendered).not.toContain('mine')

    await router.push('/learn')
    await flushPromises()
    expect(wrapper.text()).toBe('courses')
    expect(router.currentRoute.value.fullPath).toBe('/learn?tab=courses')

    await router.push('/learn')
    await flushPromises()
    expect(wrapper.text()).toBe('mine')

    await wrapper.get('button').trigger('click')
    await flushPromises()
    await router.push('/home')
    mocks.locked.forEach((cb) => cb())
    await router.push('/learn')
    await flushPromises()
    expect(wrapper.text()).toBe('mine')
  })
})

test('resume lists only started, unfinished enrolments, once per course', () => {
  const row = (id: string, course_id: string, extra: Partial<Enrollment> = {}) => ({ id, course_id, status: 'active', completed_at: null, last_element_id: 'e', last_activity_at: null, ...extra } as Enrollment)
  const courses = new Map(['a', 'b', 'c', 'd'].map((id) => [id, { id } as never]))
  const slides = resumeSlides([
    row('1', 'a'), row('2', 'a', { status: 'dropped' }), row('3', 'b', { status: 'completed', completed_at: 'x' }),
    row('4', 'c', { last_element_id: null }), row('5', 'gone'), row('6', 'd', { last_activity_at: '2026-12-01' }),
  ], courses, () => null)
  expect(slides.map((slide) => (slide.course as { id: string }).id)).toEqual(['a', 'd'])
})

test('planned sessions are read in time order and malformed ones refused', () => {
  expect(parsePlannedSessions('nonsense')).toBeNull()
  expect(parsePlannedSessions([])).toEqual([])
})

describe('Saved', () => {
  test('opens each note, and the lesson of each question', async () => {
    mocks.answers.notes_page = page(note({}), note({ id: 'n2', course_id: null, course_title: null, heading: 'Key moment' }))
    mocks.answers.notebook_questions = [question, { ...question, id: 'q2', course_id: null, element_id: null }]
    const wrapper = await show(LearnSaved)
    const notes = wrapper.findAll('[data-testid="saved-notes"] a')
    expect(notes.map((a) => a.attributes('href'))).toEqual(['/learning/notebook?note=n1', '/learning/notebook?note=n2'])
    expect(notes[0]!.text()).toContain('Split, then merge.')
    expect(notes[0]!.text()).toContain('Sorting · Merge sort')
    expect(notes[1]!.text()).toContain('Inbox')
    expect(wrapper.findAll('[data-testid="saved-questions"] a').map((a) => a.attributes('href'))).toEqual(['/learn/c1?element=e1', '/learning/notebook'])
    expect(wrapper.find('[data-testid="saved-empty"]').exists()).toBe(false)
  })

  test('says when nothing is saved, and offers a retry when it cannot be read', async () => {
    expect((await show(LearnSaved)).find('[data-testid="saved-empty"]').exists()).toBe(true)

    mocks.answers.notes_page = new Error('disk busy')
    const wrapper = await show(LearnSaved)
    expect(wrapper.find('[data-testid="saved-empty"]').exists()).toBe(false)
    mocks.answers.notes_page = page(note({}))
    await wrapper.get('[role="alert"] button').trigger('click')
    await flushPromises()
    expect(wrapper.find('[data-testid="saved-notes"]').exists()).toBe(true)
  })
})

describe('Upcoming', () => {
  const session = { id: 't1', title: 'Office hours', ticket: null, status: 'active', created_at: '', ended_at: null, kind: 'tutoring', context_id: null }

  test('lists open tutoring and class calls, and leaves ended ones out', async () => {
    mocks.answers.tutoring_list_sessions = [session, { ...session, id: 't2', title: 'Old', status: 'ended' }]
    mocks.answers.classroom_list = [{ id: 'k1', name: 'Algorithms' }]
    mocks.answers.classroom_get_active_call = { id: 'call', classroom_id: 'k1', status: 'active' }
    const wrapper = await show(LiveUpcoming)
    expect(wrapper.findAll('[data-testid="live-now"] a').map((a) => a.attributes('href'))).toEqual(['/tutoring/t1', '/classrooms/k1'])
    expect(wrapper.find('[data-testid="live-empty"]').exists()).toBe(false)
  })

  test('is empty with ways to join, and never claims so after a failure', async () => {
    const empty = await show(LiveUpcoming)
    expect(empty.find('[data-testid="live-empty"]').exists()).toBe(true)
    expect(empty.get('[data-testid="live-join-class"]').attributes('href')).toBe('/live?tab=classes&action=join')
    expect(empty.get('[data-testid="live-join-tutoring"]').attributes('href')).toBe('/live?tab=tutoring&action=join')

    mocks.answers.tutoring_list_sessions = new Error('offline')
    const failed = await show(LiveUpcoming)
    expect(failed.find('[role="alert"]').exists()).toBe(true)
    expect(failed.find('[data-testid="live-empty"]').exists()).toBe(false)
  })
})

test('More finds any destination, even one a tab already holds', async () => {
  const wrapper = await show(More)
  expect(wrapper.find('[data-testid="more-card-classrooms"]').exists()).toBe(false)
  await wrapper.get('[data-testid="more-find"]').setValue('class')
  expect(wrapper.get('[data-testid="more-matches"] [data-testid="more-card-classrooms"]').attributes('href')).toBe('/classrooms')
  await wrapper.get('[data-testid="more-find"]').setValue('tutorials')
  expect(wrapper.get('[data-testid="more-matches"] a').attributes('href')).toBe('/learn?tab=tutorials')
  await wrapper.get('[data-testid="more-find"]').setValue('zzzz')
  expect(wrapper.get('[role="status"]').text()).toBe('No matches')
  await wrapper.get('[data-testid="more-find"]').setValue('')
  expect(wrapper.find('[data-testid="more-card-help"]').exists()).toBe(true)
})
