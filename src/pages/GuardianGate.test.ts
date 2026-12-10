import { flushPromises, mount } from '@vue/test-utils'
import { ref } from 'vue'
import { createI18n } from 'vue-i18n'
import { expect, it, vi } from 'vitest'
import GuardianGate from './GuardianGate.vue'
import guardian from '@/locales/en/guardian.json'
import learn from '@/locales/en/learn.json'
import common from '@/locales/en/common.json'
import onboarding from '@/locales/en/onboarding.json'

const invoke = vi.hoisted(() => vi.fn())
const start = vi.hoisted(() => vi.fn(async () => {}))
vi.mock('@/composables/useLocalApi', () => ({ useLocalApi: () => ({ invoke }) }))
vi.mock('@/composables/useProfiles', () => ({ useProfiles: () => ({ activeProfile: ref(null), lockProfile: vi.fn() }) }))
vi.mock('@/composables/useAccountStatus', () => ({ useAccountStatus: () => ({
  refreshAccountStatus: async () => ({ activation_state: 'pending_guardian' }),
}) }))
vi.mock('@/composables/useP2P', () => ({ useP2P: () => ({ start, startPolling: vi.fn() }) }))
vi.mock('vue-router', () => ({ useRouter: () => ({ replace: vi.fn() }) }))

it('requires a deliberate invite and a separate choice about the named adult and future updates', async () => {
  const offer = { id: 'offer-1', adult_name: 'Jo', adult_did: 'did:peer:4zQmjo', confirmed: false }
  let pending = [offer]
  invoke.mockImplementation(async cmd => {
    if (cmd === 'guardian_pending_offers') return { has_invite: true, offers: pending }
    if (cmd === 'guardian_decide_offer') pending = [{ ...offer, confirmed: true }]
    return 'invite-code'
  })
  const gate = mount(GuardianGate, { global: {
    plugins: [createI18n({ legacy: false, locale: 'en', messages: { en: { guardian, learn, common, onboarding } } })],
    stubs: { Starfield: true, RouterLink: true },
  } })
  await flushPromises()
  expect(start).toHaveBeenCalledOnce()
  expect(invoke).not.toHaveBeenCalledWith('guardian_create_invite')
  expect(gate.text()).toContain('Allow Jo to receive future learning updates?')
  expect(gate.text()).toContain('completed reading lesson')
  await gate.findAll('button').find(b => b.text() === 'Confirm')!.trigger('click')
  await flushPromises()
  expect(invoke).toHaveBeenCalledWith('guardian_decide_offer', { id: 'offer-1', accept: true })
  expect(gate.text()).not.toContain('Allow Jo')
  expect(gate.text()).toContain('Waiting for device')
  gate.unmount()
})

it('keeps a fresh activation gate offline until someone chooses pairing', async () => {
  start.mockClear()
  invoke.mockImplementation(async () => ({ has_invite: false, offers: [] }))
  const gate = mount(GuardianGate, { global: {
    plugins: [createI18n({ legacy: false, locale: 'en', messages: { en: { guardian, learn, common, onboarding } } })],
    stubs: { Starfield: true, RouterLink: true },
  } })
  await flushPromises()
  expect(start).not.toHaveBeenCalled()
  gate.unmount()
})
