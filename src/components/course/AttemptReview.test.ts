import { flushPromises, mount } from '@vue/test-utils'
import { expect, it, vi } from 'vitest'
import AttemptReview from './AttemptReview.vue'

const mocks = vi.hoisted(() => ({ invoke: vi.fn(), push: vi.fn() }))
vi.mock('@/composables/useLocalApi', () => ({ useLocalApi: () => ({ invoke: mocks.invoke }) }))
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
    props: { courseId: 'course', attemptId: 'attempt' },
    global: { mocks: { $t: (key: string) => key } },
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
