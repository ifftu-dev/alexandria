import { i18n } from '@/i18n'
import { flushPromises, mount } from '@vue/test-utils'
import { expect, it, vi } from 'vitest'
import AttemptReview from './AttemptReview.vue'

const mocks = vi.hoisted(() => ({ invoke: vi.fn(), push: vi.fn() }))
// Review commands go to the per-test mock; staff-name lookups find nobody.
vi.mock('@/composables/useLocalApi', () => ({ useLocalApi: () => ({
  invoke: (command: string, args?: unknown) => command.startsWith('irl_') ? mocks.invoke(command, args) : Promise.resolve(null),
}) }))
vi.mock('vue-router', () => ({ onBeforeRouteLeave: vi.fn(), useRouter: () => ({ push: mocks.push }) }))

it('restores the claimed evidence revision and submits the TA recommendation at the version they saw', async () => {
  const view = {
    reviewer_did: 'ta', actor_did: 'ta', learner_did: 'learner',
    capabilities: { can_manage_staff: false, can_release_grades: false },
    decision_version: 2, conflicted: false, decisions: [], conflict_ids: [], notes: [],
    attempt: {
      config: { prompt: 'Trace the wiring', rubric: [] }, review_state: 'claimed',
      revisions: [{ number: 1, files: [], comment: 'Original' }, { number: 2, files: [], comment: 'New' }],
    },
    draft: { revision: 1, base_version: 2, criterion: null, marks: {}, viewport: { offset: 10 },
      feedback: 'Good diagram', private_note: 'Ask another reviewer', manual_score: 0.8 },
  }
  mocks.invoke.mockImplementation(async cmd => cmd === 'irl_review_decide' ? { conflicted: false } : view)
  const wrapper = mount(AttemptReview, {
    props: { courseId: 'course', attemptId: 'attempt', claim: true },
    global: { plugins: [i18n] },
  })
  await flushPromises()
  expect(mocks.invoke).toHaveBeenCalledWith('irl_staff_review', {
    courseId: 'course', attemptId: 'attempt', action: { kind: 'claim' },
  })
  expect(wrapper.text()).toContain('Original')
  expect(wrapper.text()).not.toContain('Release grade')
  const [feedback, note] = wrapper.findAll('textarea')
  expect(note!.element.value).toBe('Ask another reviewer')
  await feedback!.setValue('Label the units')
  await flushPromises()
  expect(mocks.invoke).toHaveBeenCalledWith('irl_staff_review', expect.objectContaining({
    action: { kind: 'save_draft', draft: { ...view.draft, feedback: 'Label the units' } },
  }))
  await wrapper.findAll('button').find(button => button.text() === 'Recommend result')!.trigger('click')
  await flushPromises()
  expect(mocks.invoke).toHaveBeenCalledWith('irl_review_decide', {
    courseId: 'course', attemptId: 'attempt',
    request: { operation_id: expect.any(String), decision: { kind: 'recommend', score: 0.8 },
      draft: { ...view.draft, feedback: 'Label the units' } },
  })
  wrapper.unmount()
})

it('keeps an unmarked manual score blank and requires a new due date after cut-off', async () => {
  mocks.invoke.mockResolvedValue({
    actor_did: 'author', reviewer_did: 'author', learner_did: 'learner', capabilities: { can_release_grades: true },
    decision_version: 0, conflicted: false, conflict_ids: [], notes: [], decisions: [], draft: null,
    attempt: { config: { prompt: 'Identify the roots', rubric: [], cutoff_at: '2000-01-01' },
      revisions: [{ number: 1, files: [], comment: 'Roots' }] },
  })
  const wrapper = mount(AttemptReview, { props: { courseId: 'course', attemptId: 'one' }, global: { plugins: [i18n] } })
  await flushPromises()
  expect((wrapper.get('input[type="number"]').element as HTMLInputElement).value).toBe('')
  await wrapper.get('textarea').setValue('Label the root tips')
  const revise = wrapper.findAll('button').find(b => b.text() === 'Return for revision')!
  expect(revise.attributes('disabled')).toBeDefined()
  await wrapper.get('input[type="datetime-local"]').setValue('2099-01-01T12:00')
  expect(revise.attributes('disabled')).toBeUndefined()
})

it('distinguishes a queued grade from a learner acknowledgement and keeps both conflicting drafts visible', async () => {
  const view = {
    actor_did: 'owner', reviewer_did: 'owner', learner_did: 'learner', capabilities: { can_release_grades: true, can_manage_staff: true },
    decision_version: 1, conflicted: false, decisions: [], notes: [], conflict_ids: [],
    attempt: { config: { prompt: 'Trace the roots', rubric: [] }, revisions: [{ number: 1, files: [] }] },
    draft: { base_version: 1, revision: 1, manual_score: 1, marks: {}, criterion: null, viewport: {}, feedback: 'Excellent', private_note: '' },
  }
  mocks.invoke.mockImplementation(async command => command === 'irl_review_decide' ? { delivery: 'queued', conflicted: false } : view)
  const mountReview = () => mount(AttemptReview, { props: { courseId: 'botany', attemptId: 'one' }, global: { plugins: [i18n] } })
  const wrapper = mountReview()
  await flushPromises()
  await wrapper.findAll('button').find(b => b.text() === 'Release grade')!.trigger('click')
  await flushPromises()
  expect(wrapper.text()).toContain('Saved on this device. Waiting for the course inbox.')
  expect(wrapper.text()).not.toContain('Acknowledged by the learner')
  expect(wrapper.findAll('button').some(button => button.text() === 'Release grade')).toBe(false)
  wrapper.unmount()

  mocks.invoke.mockResolvedValue({ ...view, delivery: 'queued' })
  const queued = mountReview()
  await flushPromises()
  expect(queued.text()).toContain('Waiting for the course inbox')
  expect(queued.findAll('button').some(button => button.text() === 'Escalate to course author')).toBe(false)
  queued.unmount()

  const decisions = ['Use a ruler', 'Scale is correct'].map((feedback, i) => ({ reviewer_did: 'reviewer-' + i, request: {
    operation_id: 'decision-' + i, decision: { kind: 'release', score: i }, draft: { ...view.draft, feedback },
  } }))
  mocks.invoke.mockResolvedValue({ ...view, conflicted: true, decisions, conflict_ids: ['decision-0', 'decision-1'] })
  const conflict = mountReview()
  await flushPromises()
  for (const item of decisions) expect(conflict.text()).toContain(item.request.draft.feedback)
  await conflict.get('input').setValue('Compared the original scale')
  await conflict.findAll('button').filter(b => b.text() === 'Resolve using this decision')[1]!.trigger('click')
  await flushPromises()
  expect(mocks.invoke).toHaveBeenCalledWith('irl_staff_review', { courseId: 'botany', attemptId: 'one',
    action: { kind: 'resolve', operation_id: 'decision-1', version: 1, reason: 'Compared the original scale' } })
})

it.each([
  ['queued', 'Saved on this device. Waiting for the course inbox.'],
  ['saved', 'Decision saved by the course inbox.'],
  ['delivered', 'Acknowledged by the learner.'],
  ['rejected', 'The course inbox rejected this decision.'],
  ['conflict', 'Conflicting decisions are waiting for the course author.'],
] as const)('shows the %s transport receipt even if conflict details cannot be loaded', async (delivery, message) => {
  const view = {
    delivery: null, actor_did: 'author', reviewer_did: 'author', learner_did: 'learner',
    capabilities: { can_release_grades: true, can_manage_staff: true }, decision_version: 3, conflicted: false,
    decisions: [], notes: [], conflict_ids: [],
    draft: { base_version: 3, revision: 1, manual_score: 0.85, marks: {}, criterion: null, viewport: {}, feedback: 'Well observed', private_note: '' },
    attempt: { config: { prompt: 'Describe your observation', rubric: [] }, revisions: [{ number: 1, files: [] }] },
  }
  mocks.invoke.mockReset()
  mocks.invoke.mockResolvedValueOnce(view)
    .mockResolvedValueOnce({ version: 4, conflicted: delivery === 'conflict', delivery })
    .mockRejectedValueOnce(Error('Course inbox offline'))
  const wrapper = mount(AttemptReview, { props: { courseId: 'course', attemptId: 'one' }, global: { plugins: [i18n] } })
  await flushPromises()
  expect(wrapper.find('aside').exists()).toBe(false)
  await wrapper.findAll('button').find(b => b.text() === 'Release grade')!.trigger('click')
  await flushPromises()
  expect(wrapper.get('aside').text()).toContain(message)
  if (delivery === 'conflict') expect(wrapper.text()).toContain('Course inbox offline')
  wrapper.unmount()
})
