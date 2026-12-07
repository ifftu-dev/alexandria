import { flushPromises, mount } from '@vue/test-utils'
import { createI18n } from 'vue-i18n'
import { expect, it, vi } from 'vitest'
import en from '@/locales/en'
import Contacts from './Contacts.vue'

const { invoke } = vi.hoisted(() => ({ invoke: vi.fn() }))
vi.mock('@/composables/useLocalApi', () => ({ useLocalApi: () => ({ invoke }) }))

function mountSettings() {
  return mount(Contacts, { global: {
    plugins: [createI18n({ legacy: false, locale: 'en', messages: { en } })],
  } })
}

it('keeps provisioning unavailable on an unconfigured network', async () => {
  invoke.mockImplementation(async (command) => command === 'safety_settings'
    ? { domains: [], endpoint: {} } : [])
  const page = mountSettings()
  await flushPromises()
  expect(page.find('form').exists()).toBe(false)
  expect(page.text()).toContain(en.guardian.safety.noOrg)
  page.unmount()
})

it('passes the signed appointment through the settings form and opens an addressed request explicitly', async () => {
  const endpoint = { did: 'did:example:recipient', peer: 'fixture-peer', addresses: [] }
  invoke.mockImplementation(async (command) => {
    if (command === 'safety_settings') return { domains: ['school.example'], endpoint }
    if (command === 'safety_inbox') return [{ route: 'org:fixture:1', id: 'fixture-item', sender: 'learner', received_at: 'today', seen: false }]
    if (command === 'safety_read') return 'private fixture words'
  })
  const page = mountSettings()
  await flushPromises()
  expect(page.get<HTMLTextAreaElement>('textarea[readonly]').element.value).toBe(JSON.stringify(endpoint))
  const form = page.get('form')
  await form.get('textarea').setValue('signed fixture')
  await form.trigger('submit')
  await flushPromises()
  expect(invoke).toHaveBeenCalledWith('safety_install_appointment', { code: 'signed fixture' })
  expect(page.text()).not.toContain('private fixture words')
  await page.get('li button').trigger('click')
  await flushPromises()
  expect(invoke).toHaveBeenCalledWith('safety_read', { route: 'org:fixture:1', id: 'fixture-item' })
  expect(page.text()).toContain('private fixture words')
  page.unmount()
})

it('issues and withdraws the selected learner appointment through organisation settings', async () => {
  const endpoint = { did: 'did:example:issuer', peer: 'issuer-peer', addresses: [] }
  const learner = { ...endpoint, peer: 'learner-peer' }
  const recipient = { ...endpoint, peer: 'recipient-peer' }
  invoke.mockImplementation(async (command) => {
    if (command === 'safety_inbox') return []
    if (command === 'safety_settings') return { domains: ['school.example'], endpoint }
    if (command === 'safety_issue_appointment') return 'signed fixture'
  })
  const page = mountSettings()
  await flushPromises()
  const form = page.get('details form')
  const [child, contact] = form.findAll('textarea')
  await child!.setValue(JSON.stringify(learner))
  await contact!.setValue(JSON.stringify(recipient))
  await form.get('input').setValue('Fixture Listener')
  await form.trigger('submit')
  await flushPromises()
  const decision = { domain: 'school.example', learner, recipient, recipientName: 'Fixture Listener' }
  expect(invoke).toHaveBeenCalledWith('safety_issue_appointment', { ...decision, enabled: true })
  expect(page.get<HTMLTextAreaElement>('details textarea[readonly]').element.value).toBe('signed fixture')
  await form.get('button[type="button"]').trigger('click')
  await flushPromises()
  expect(invoke).toHaveBeenCalledWith('safety_issue_appointment', { ...decision, enabled: false })
  page.unmount()
})
