import { flushPromises, mount } from '@vue/test-utils'
import { describe, it, expect, vi } from 'vitest'
import { ref } from 'vue'
import LearnerNotebook from './LearnerNotebook.vue'

const api = vi.hoisted(() => vi.fn())
vi.mock('@/composables/useLocalApi', () => ({ useLocalApi: () => ({ invoke: api }) }))
vi.mock('vue-router', () => ({ useRoute: () => ({ query: {} }) }))
vi.mock('vue-i18n', () => ({ useI18n: () => ({ t: (s: string) => s, locale: ref('en') }) }))
vi.mock('@/composables/useGuardian', () => ({ useGuardian: () => ({
  guardians: ref([]), loaded: ref(true), refreshLinks: vi.fn(),
}) }))
vi.mock('@/composables/useProfiles', () => ({
  useProfiles: () => ({ activeProfile: ref(null) }),
  onProfileReady: vi.fn(),
  onProfileLocked: vi.fn(),
}))
describe('my notebook', () => {
  it('reopens the saved lesson and retires a private question without sharing it', async () => {
    const question = { id: 'fern', course_id: 'plants', element_id: 'leaves', lesson_title: 'Leaves', question_text: 'How does the leaf unfold?' }
    let retired = false
    api.mockImplementation(async (cmd: string) => {
      if (cmd === 'notebook_review_question') retired = true
      if (cmd === 'notebook_questions') return retired ? [] : [question]
      return []
    })
    const wrapper = mount(LearnerNotebook, { global: {
      mocks: { $t: (s: string) => s }, stubs: { RouterLink: { name: 'RouterLink', props: ['to'], template: '<a><slot/></a>' }, NotebookTransparency: true },
    } })
    await flushPromises()
    expect(wrapper.text()).toContain(question.question_text)
    expect(wrapper.findComponent({ name: 'RouterLink' }).props('to')).toEqual({ name: 'learn', params: { id: 'plants' }, query: { element: 'leaves' } })
    await wrapper.findAll('button').find(b => b.text() === 'learn.notebook.retire')!.trigger('click')
    await flushPromises()
    expect(wrapper.text()).not.toContain(question.question_text)
    expect(api.mock.calls.some(([cmd]) => cmd === 'guardian_send_one_time_share')).toBe(false)
  })
})
