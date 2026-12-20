import { flushPromises, mount } from '@vue/test-utils'
import { beforeEach, expect, it, vi } from 'vitest'
import ApplicationTracker from './ApplicationTracker.vue'

const invoke = vi.hoisted(() => vi.fn())
vi.mock('@/composables/useLocalApi', () => ({ useLocalApi: () => ({ invoke }) }))
vi.mock('vue-i18n', () => ({ useI18n: () => ({ t: (key: string) => key }) }))

const cloudUrl = 'https://cloud.example'
const link = cloudUrl + '/apply/resume#resume=private'
const draft = {
  organisation: 'Example', title: 'Systems Engineer', currentStage: { key: 'draft', label: 'Draft' },
  plannedStages: [{ label: 'Interview', timing: 'May', accommodations: 'Text' }],
  events: [{ label: 'Saved', at: '2026-01-01T12:00:00Z', detail: 'Pending submission' }],
}
const create = () => mount(ApplicationTracker, { props: { cloudUrl } })
async function open(wrapper: ReturnType<typeof create>) {
  await wrapper.get('input').setValue(link)
  await wrapper.get('form').trigger('submit')
  await flushPromises()
}
beforeEach(() => invoke.mockReset())

it('reads only after a deliberate submit, with no wallet read for submitted applications', async () => {
  const wrapper = create()
  expect(invoke).not.toHaveBeenCalled()
  invoke.mockResolvedValueOnce({ ...draft, currentStage: { key: 'review', label: 'Under review' } })
  await open(wrapper)
  expect(invoke).toHaveBeenCalledExactlyOnceWith('application_timeline', { directoryUrl: cloudUrl, link })
  expect(wrapper.text()).toContain('Under review')
  expect(wrapper.text()).toContain('Pending submission')
  expect(wrapper.text()).toContain('Interview')
  expect(wrapper.html()).not.toContain(link)
  expect(wrapper.find('fieldset').exists()).toBe(false)
  await wrapper.setProps({ cloudUrl: 'https://other.example' })
  expect(wrapper.text()).not.toContain('Systems Engineer')
  expect(wrapper.get('input').element.value).toBe('')
})

it('previews one local credential and requires consent, reuses the key on retry and removes the staged item', async () => {
  const wrapper = create()
  invoke.mockResolvedValueOnce(draft)
  await open(wrapper)
  invoke.mockResolvedValueOnce([{ id: 'one', issuer: 'issuer', issued: '2026' }])
  await wrapper.get('fieldset button').trigger('click')
  await flushPromises()
  expect(wrapper.get('select').element.value).toBe('')
  invoke.mockResolvedValueOnce('{"proof":"exact"}')
  await wrapper.get('select').setValue('one')
  await flushPromises()
  expect(invoke).toHaveBeenLastCalledWith('application_preview', { id: 'one' })
  expect(wrapper.get('pre').text()).toBe('{"proof":"exact"}')
  expect(wrapper.get('fieldset button').attributes('disabled')).toBeDefined()
  await wrapper.get('[type=checkbox]').setValue(true)
  await wrapper.get('[type=number]').setValue('3')
  expect(wrapper.get('[type=checkbox]').element).toHaveProperty('checked', false)
  await wrapper.get('[type=checkbox]').setValue(true)
  invoke.mockRejectedValueOnce(new Error(link))
  await wrapper.get('fieldset button').trigger('click')
  await flushPromises()
  expect(wrapper.get('[role=alert]').text()).not.toContain(link)
  const request = invoke.mock.calls[invoke.mock.calls.length - 1]?.[1]
  expect(request.change).toEqual({ action: 'stage', id: 'one', credential: '{"proof":"exact"}', confirmed: true, shareDays: 3 })
  invoke.mockResolvedValueOnce('receipt')
  await wrapper.get('fieldset button').trigger('click')
  await flushPromises()
  expect(invoke).toHaveBeenLastCalledWith('application_disclosure', request)
  expect(wrapper.text()).not.toContain('exact')
  invoke.mockResolvedValueOnce('receipt')
  await wrapper.get('fieldset button').trigger('click')
  await flushPromises()
  expect(invoke.mock.calls[invoke.mock.calls.length - 1]?.[1].change).toEqual({ action: 'remove', id: 'receipt' })
  expect(invoke.mock.calls[invoke.mock.calls.length - 1]?.[1].requestKey).not.toBe(request.requestKey)
})

it('discards results after clearing the link', async () => {
  const wrapper = create()
  let finish!: (value: typeof draft) => void
  invoke.mockReturnValueOnce(new Promise(resolve => { finish = resolve }))
  await open(wrapper)
  await wrapper.get('details > button').trigger('click')
  finish(draft)
  await flushPromises()
  expect(wrapper.text()).not.toContain(draft.title)
})
