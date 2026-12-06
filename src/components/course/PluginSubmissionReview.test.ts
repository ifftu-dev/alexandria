import { flushPromises, mount } from '@vue/test-utils'
import { expect, it, vi } from 'vitest'
import { i18n } from '@/i18n'
import PluginSubmissionReview from './PluginSubmissionReview.vue'

const { invoke } = vi.hoisted(() => ({ invoke: vi.fn() }))
vi.mock('@/composables/useLocalApi', () => ({ useLocalApi: () => ({ invoke }) }))
vi.mock('vue-router', () => ({ useRouter: () => ({ push: vi.fn() }) }))

it.each(['1.2.0', null])('uses the fallback when the installed reviewer cannot verify the submission version %s', async version => {
  invoke.mockClear()
  invoke.mockImplementation(async cmd => {
    switch (cmd) {
      case 'irl_get_submission': return { id: 'one', course_id: 'music', learner_did: 'learner', status: 'pending',
        plugin_id: 'cadence', plugin_version: version, submission_json: '{"comment":"My recording"}', skills_json: '[]' }
      case 'course_staff_my_capabilities': return { can_release_grades: true }
      case 'course_staff_list_my_courses': return []
      case 'course_staff_get_list': return null
      case 'plugin_list': return [{ plugin_id: 'cadence', plugin_cid: 'newer-major', enabled: true, version: '2.0.0' }]
      case 'plugin_get_manifest': return { capabilities: ['instructor_review'] }
      case 'plugin_resolve': return null
    }
    throw Error(cmd)
  })
  const wrapper = mount(PluginSubmissionReview, { props: { submissionId: 'one' },
    global: { plugins: [i18n], stubs: { PluginHost: true } } })
  await flushPromises()
  expect(wrapper.text()).toContain('My recording')
  expect(wrapper.findComponent({ name: 'PluginHost' }).exists()).toBe(false)
  if (version) expect(invoke).toHaveBeenCalledWith('plugin_resolve', { pluginId: 'cadence', minVersion: version })
  else expect(invoke).not.toHaveBeenCalledWith('plugin_resolve', expect.anything())
  wrapper.unmount()
})
