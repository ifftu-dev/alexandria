import { flushPromises, mount } from '@vue/test-utils'
import { createI18n } from 'vue-i18n'
import { expect, it, vi } from 'vitest'
import en from '@/locales/en'
import Help from './Help.vue'
const { invoke } = vi.hoisted(() => ({ invoke: vi.fn() }))
vi.mock('@/composables/useLocalApi', () => ({ useLocalApi: () => ({ invoke }) }))
function mountHelp() {
  return mount(Help, { global: { plugins: [createI18n({ legacy: false, locale: 'en', messages: { en } })], stubs: { RouterLink: true } } })
}
it('offers outside help before asking for words when no contact can receive them', async () => {
  invoke.mockResolvedValue({ contacts: [], requests: [] })
  const page = mountHelp()
  await flushPromises()
  expect(page.find('textarea').exists()).toBe(false)
  expect(page.get('a[href^="https://"]').text()).toContain('helpline')
  expect(page.text()).toContain('no verified contact')
  await page.get('a[href^="https://"]').trigger('click')
  expect(invoke).toHaveBeenCalledWith('safety_help_refresh', { action: { kind: 'open_help_directory' } })
  page.unmount()
})

it('previews exactly the words and one named recipient before queuing the request', async () => {
  const data = { contacts: [
    { id: 'independent', name: 'Fixture listener', kind: 'verified_independent' },
    { id: 'family', name: 'Fixture adult', kind: 'family' },
  ], requests: [] }
  invoke.mockReset().mockResolvedValue(data)
  const page = mountHelp()
  await flushPromises()
  expect(page.find('textarea').exists()).toBe(false)
  await page.get('select').setValue('independent')
  await page.get('textarea').setValue('Please talk with me')
  await page.get('form').trigger('submit')
  expect(page.text()).toContain('Only Fixture listener')
  expect(page.text()).toContain('They may involve someone else')
  expect(page.text()).toContain('Please talk with me')
  expect(invoke.mock.calls.map(([command]) => command)).not.toContain('safety_help_send')
  await page.get('form').trigger('submit')
  await flushPromises()
  expect(invoke).toHaveBeenCalledWith('safety_help_send', { route: 'independent', words: 'Please talk with me' })
  page.unmount()
})

it('checks only the selected untested contact before opening a composer', async () => {
  const org = { id: 'org:1', name: 'Fixture listener', kind: 'verified_independent' }
  const family = { id: 'family:2', name: 'Fixture adult', kind: 'family' }
  const initial = { contacts: [], requests: [], untested: [family, org] }
  invoke.mockReset().mockImplementation(async (command: string, args?: { route?: string }) =>
    command === 'safety_help_refresh' && args?.route === org.id
      ? { ...initial, contacts: [org], untested: [family] } : initial)
  const page = mountHelp()
  await flushPromises()
  expect(page.find('textarea').exists()).toBe(false)
  expect(invoke).not.toHaveBeenCalledWith('safety_help_refresh', { route: family.id })
  await page.findAll('li button').find(button => button.text().includes(org.name))!.trigger('click')
  await flushPromises()
  expect(invoke).toHaveBeenCalledWith('safety_help_refresh', { route: org.id })
  expect(invoke).not.toHaveBeenCalledWith('safety_help_refresh', { route: family.id })
  expect(page.find('textarea').exists()).toBe(true)
  page.unmount()
})

it('lets a new learner share their own code, import a signed appointment, and test the recipient before composing', async () => {
  const endpoint = { did: 'did:example:learner', peer: 'fixture-peer', addresses: [] }
  const initial = { contacts: [], requests: [], untested: [], can_provision: true, endpoint: null }
  const listener = { id: 'org:listener:1', kind: 'verified_independent', name: 'Fixture listener' }
  invoke.mockReset().mockImplementation(async (command, args) => {
    if (command === 'safety_help_view' && args?.includeEndpoint) return { ...initial, endpoint }
    if (args?.action?.kind === 'install_learner_appointment') return { ...initial, untested: [listener] }
    if (args?.route === listener.id) return { ...initial, contacts: [listener] }
    return initial
  })
  const page = mountHelp()
  await flushPromises()
  const setup = page.get('details')
  await setup.get('button[type="button"]').trigger('click')
  await flushPromises()
  expect(setup.get<HTMLTextAreaElement>('textarea[readonly]').element.value).toBe(JSON.stringify(endpoint))
  await setup.get('form textarea').setValue('signed fixture')
  await setup.get('form').trigger('submit')
  await flushPromises()
  expect(invoke).toHaveBeenCalledWith('safety_help_refresh', { action: { kind: 'install_learner_appointment', code: 'signed fixture' } })
  expect(page.find('select').exists()).toBe(false)
  await page.get('li button').trigger('click')
  await flushPromises()
  expect(page.get('select').element.value).toBe(listener.id)
  expect(invoke.mock.calls.every(([command]) => ['safety_help_view', 'safety_help_refresh'].includes(command))).toBe(true)
  page.unmount()
})
