import { flushPromises, mount } from '@vue/test-utils'
import { beforeEach, describe, expect, it, vi } from 'vitest'
import { createI18n } from 'vue-i18n'
import interviews from '@/locales/en/interviews.json'

const mocks = vi.hoisted(() => ({ invoke: vi.fn(), push: vi.fn() }))
vi.mock('@/composables/useLocalApi', () => ({ useLocalApi: () => ({ invoke: mocks.invoke }) }))
vi.mock('vue-router', () => ({ useRouter: () => ({ push: mocks.push }), useRoute: () => ({ query: {} }) }))

function session(id: string, title: string, status: string) {
  return {
    id, title, status, objective: null, role_assessment_id: null, tutoring_session_id: null,
    duration_minutes: 45, retention_days: 30, record_audio: false, record_video: false, sentinel_enabled: true,
    integrity_session_id: null, summary: null, conclusion: null, created_at: '2026-12-01T09:00:00Z',
    started_at: status === 'live' || status === 'completed' ? '2026-12-02T10:00:00Z' : null,
    ended_at: status === 'completed' ? '2026-12-02T10:45:00Z' : null, expires_at: '2027-01-01T00:00:00Z',
  }
}

const sessions = [
  session('draft-1', 'Frontend draft', 'draft'),
  session('ready-1', 'Backend ready', 'ready'),
  session('live-1', 'Design live', 'live'),
  session('done-1', 'Data done', 'completed'),
]

function bundle(id: string) {
  const s = sessions.find(item => item.id === id)!
  return {
    session: s,
    participants: [{ id: `${id}-c`, session_id: id, display_name: `Candidate ${id}`, role: 'candidate' }],
    criteria: [
      { id: `${id}-a`, session_id: id, label: 'Communication', position: 0, status: 'covered', notes: null },
      { id: `${id}-b`, session_id: id, label: 'Depth', position: 1, status: 'not_covered', notes: null },
    ],
    transcript: [], notes: [], followups: [],
  }
}

/** The list resolves when `release` is called, so the loading state can be seen. */
function arm(list: typeof sessions, assessments: Array<{ id: string, role_title: string, status: string, job_description?: string | null }> = []) {
  let release: () => void = () => undefined
  const ready = new Promise<void>(resolve => { release = resolve })
  mocks.invoke.mockImplementation(async (command: string, args?: Record<string, unknown>) => {
    if (command === 'interview_purge_expired') return 0
    if (command === 'interview_list') { await ready; return list }
    if (command === 'interview_get') return bundle(String(args?.id))
    if (command === 'list_role_assessments') return assessments
    if (command === 'interview_delete') return undefined
    throw new Error(command)
  })
  return release
}

/** A fresh page and composable state per test: the interview list is a module singleton. */
async function mountIndex(indexOverrides: Record<string, unknown> = {}) {
  vi.resetModules()
  const { default: Index } = await import('./Index.vue')
  const messages = {
    en: {
      interviews: {
        ...interviews,
        index: { ...interviews.index, ...indexOverrides },
      },
    },
  }
  return mount(Index, {
    attachTo: document.body,
    global: {
      plugins: [createI18n({ legacy: false, locale: 'en', messages, missingWarn: false, fallbackWarn: false })],
      stubs: { teleport: true },
    },
  })
}

const rowTitles = (wrapper: Awaited<ReturnType<typeof mountIndex>>) =>
  wrapper.findAll('[data-testid=interview-row] h3').map(item => item.text())

beforeEach(() => { mocks.invoke.mockReset(); mocks.push.mockReset() })

describe('the interviewer\'s list', () => {
  it('groups interviews as Upcoming, In progress and Completed by status', async () => {
    arm(sessions)()
    const wrapper = await mountIndex(); await flushPromises()
    const tabs = wrapper.findAll('[role=tab]')
    expect(tabs.map(tab => tab.text())).toEqual(['Upcoming 2', 'In progress 1', 'Completed 1'])

    await tabs[0]!.trigger('click')
    expect(rowTitles(wrapper)).toEqual(['Frontend draft', 'Backend ready'])
    await tabs[1]!.trigger('click')
    expect(rowTitles(wrapper)).toEqual(['Design live'])
    await tabs[2]!.trigger('click')
    expect(rowTitles(wrapper)).toEqual(['Data done'])
    wrapper.unmount()
  })

  it('says each row\'s status in words and offers one action that names what it does', async () => {
    arm(sessions)()
    const wrapper = await mountIndex(); await flushPromises()
    const seen: Record<string, { status: string, buttons: string[] }> = {}
    for (const tab of wrapper.findAll('[role=tab]')) {
      await tab.trigger('click')
      for (const row of wrapper.findAll('[data-testid=interview-row]')) {
        seen[row.get('h3').text()] = {
          status: row.get('[data-testid=interview-status]').text(),
          buttons: row.findAll('button').map(button => button.attributes('aria-label') ?? button.text()),
        }
      }
    }
    expect(seen).toEqual({
      'Frontend draft': { status: 'Draft', buttons: ['Open plan', 'Delete Frontend draft'] },
      'Backend ready': { status: 'Ready to start', buttons: ['Open plan', 'Delete Backend ready'] },
      'Design live': { status: 'In progress', buttons: ['Rejoin call', 'Delete Design live'] },
      'Data done': { status: 'Completed', buttons: ['Open review', 'Delete Data done'] },
    })

    await wrapper.get('[data-testid=interview-row] button').trigger('click')
    expect(mocks.push).toHaveBeenCalledWith('/interviews/done-1/review')
    wrapper.unmount()
  })

  it('shows a skeleton while the list loads, then the empty state when there are none', async () => {
    const release = arm([])
    const wrapper = await mountIndex(); await flushPromises()
    expect(wrapper.find('[role=status]').attributes('aria-label')).toBe('Loading interviews')
    expect(wrapper.text()).not.toContain('No interviews yet')

    release(); await flushPromises()
    expect(wrapper.find('[role=status]').exists()).toBe(false)
    expect(wrapper.text()).toContain('No interviews yet')
    expect(wrapper.find('[role=tablist]').exists()).toBe(false)
    wrapper.unmount()
  })

  it('names each row\'s candidate and how much of the plan the interview covered', async () => {
    arm(sessions)()
    const wrapper = await mountIndex(); await flushPromises()
    const tabs = wrapper.findAll('[role=tab]')
    await tabs[0]!.trigger('click')
    const upcoming = wrapper.get('[data-testid=interview-row]').text()
    expect(upcoming).toContain('Candidate draft-1')
    expect(upcoming).toContain('2 criteria')
    await tabs[2]!.trigger('click')
    const completed = wrapper.get('[data-testid=interview-row]').text()
    expect(completed).toContain('Candidate done-1')
    expect(completed).toContain('1 of 2 criteria covered')
    wrapper.unmount()
  })

  it('shows a segment empty state when the selected segment has no interviews', async () => {
    arm([session('done-1', 'Data done', 'completed')])()
    const wrapper = await mountIndex(); await flushPromises()
    expect(wrapper.findAll('[data-testid=interview-row]')).toHaveLength(0)
    expect(wrapper.text()).toContain('No upcoming interviews')

    const tabs = wrapper.findAll('[role=tab]')
    await tabs[1]!.trigger('click')
    expect(wrapper.text()).toContain('No interviews in progress')

    await tabs[2]!.trigger('click')
    expect(rowTitles(wrapper)).toEqual(['Data done'])
    wrapper.unmount()
  })

  it('loads default criteria and assessment title from the locale catalog', async () => {
    arm(sessions, [{ id: 'role-1', role_title: 'Systems engineer', status: 'published', job_description: 'Distributed systems' }])()
    const wrapper = await mountIndex({
      defaultCriteria: 'Clarity\nSystems thinking',
      defaultAssessmentTitle: 'Entretien {role}',
    })
    await flushPromises()

    await wrapper.get('header button').trigger('click')
    await flushPromises()
    const textareas = wrapper.findAll('textarea')
    expect((textareas[1]!.element as HTMLTextAreaElement).value).toBe('Clarity\nSystems thinking')

    await wrapper.get('select').setValue('role-1')
    await flushPromises()
    const titleInput = wrapper.findAll('input')[0]!.element as HTMLInputElement
    expect(titleInput.value).toBe('Entretien Systems engineer')
    wrapper.unmount()
  })

  it('deletes an interview from its named delete button after confirmation', async () => {
    arm(sessions)()
    const wrapper = await mountIndex(); await flushPromises()
    await wrapper.get('button[aria-label="Delete Frontend draft"]').trigger('click')
    await flushPromises()
    const confirm = wrapper.findAll('button').find(button => button.text() === 'Delete local data')
    expect(confirm).toBeDefined()
    await confirm!.trigger('click')
    await flushPromises()

    expect(mocks.invoke).toHaveBeenCalledWith('interview_delete', { id: 'draft-1' })
    expect(rowTitles(wrapper)).toEqual(['Backend ready'])
    wrapper.unmount()
  })
})
