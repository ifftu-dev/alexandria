import { flushPromises, mount } from '@vue/test-utils'
import { ref } from 'vue'
import { createI18n } from 'vue-i18n'
import { beforeEach, describe, expect, it, vi } from 'vitest'
import GuardianGate from './GuardianGate.vue'
import guardian from '@/locales/en/guardian.json'
import learn from '@/locales/en/learn.json'
import common from '@/locales/en/common.json'
import onboarding from '@/locales/en/onboarding.json'

const invoke = vi.hoisted(() => vi.fn())
const start = vi.hoisted(() => vi.fn(async () => {}))
vi.mock('@/composables/useLocalApi', () => ({ useLocalApi: () => ({ invoke }) }))
vi.mock('@/composables/useProfiles', () => ({ useProfiles: () => ({ activeProfile: ref(null), lockProfile: vi.fn() }) }))
const accountStatus = vi.hoisted(() => vi.fn(async (): Promise<{ activation_state: string } | null> => ({ activation_state: 'pending_guardian' })))
const replace = vi.hoisted(() => vi.fn())
vi.mock('@/composables/useAccountStatus', () => ({ useAccountStatus: () => ({
  refreshAccountStatus: accountStatus,
}) }))
vi.mock('@/composables/useP2P', () => ({ useP2P: () => ({ start, startPolling: vi.fn() }) }))
vi.mock('vue-router', () => ({ useRouter: () => ({ replace }) }))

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

describe('Check activation', () => {
  type Offer = { id: string; adult_name: string; adult_did: string; confirmed: boolean }
  let offers: Offer[] = []
  beforeEach(() => {
    offers = []
    replace.mockClear()
    accountStatus.mockReset().mockResolvedValue({ activation_state: 'pending_guardian' })
    invoke.mockImplementation(async cmd => cmd === 'guardian_pending_offers' ? { has_invite: true, offers } : 'invite-code')
  })
  function mountGate() {
    return mount(GuardianGate, { global: {
      plugins: [createI18n({ legacy: false, locale: 'en', messages: { en: { guardian, learn, common, onboarding } } })],
      stubs: { Starfield: true, RouterLink: true },
    } })
  }
  async function check(gate: ReturnType<typeof mountGate>) {
    await gate.findAll('button').find(b => b.text() === 'Check activation')!.trigger('click')
    await flushPromises()
    return gate.get('[data-testid="guardian-check-result"]')
  }

  it('opens Home once the guardian has activated the account', async () => {
    const gate = mountGate()
    await flushPromises()
    accountStatus.mockResolvedValue({ activation_state: 'active' })
    const result = await check(gate)
    expect(replace).toHaveBeenCalledWith('/home')
    expect(result.text()).toBe('')
    gate.unmount()
  })

  it('says the account is still waiting, with when it was checked, and what the learner can do', async () => {
    const gate = mountGate()
    await flushPromises()
    let result = await check(gate)
    expect(replace).not.toHaveBeenCalled()
    expect(result.attributes('aria-live')).toBe('polite')
    expect(result.text()).toContain("Not activated yet. Your guardian hasn't linked from their device yet.")
    expect(result.text()).toMatch(/Last checked at \S/)

    offers = [{ id: 'offer-2', adult_name: 'Sam', adult_did: 'did:key:sam', confirmed: false }]
    result = await check(gate)
    expect(gate.text()).toContain('Allow Sam to receive future learning updates?')
    expect(result.text()).toContain('confirm it above to finish')

    offers = [{ ...offers[0]!, confirmed: true }]
    result = await check(gate)
    expect(result.text()).toContain("You've confirmed; your guardian's device will finish the link shortly.")
    gate.unmount()
  })

  it('says so when the check itself fails', async () => {
    const gate = mountGate()
    await flushPromises()
    accountStatus.mockResolvedValue(null)
    let result = await check(gate)
    expect(replace).not.toHaveBeenCalled()
    expect(result.attributes('aria-live')).toBe('assertive')
    expect(result.text()).toBe("Couldn't check activation. Check your connection and try again.")

    accountStatus.mockRejectedValue(new Error('backend gone'))
    result = await check(gate)
    expect(result.text()).toBe("Couldn't check activation. Check your connection and try again.")
    gate.unmount()
  })

  it('speaks to the learner, not the adult, under the heading and the code', async () => {
    const gate = mountGate()
    await flushPromises()
    expect(gate.text()).toContain("You'll see their name first and choose whether to share future learning updates with them.")
    expect(gate.text()).toContain('Share it only with your parent or guardian.')
    expect(gate.text()).not.toContain('The learner reviews')
    gate.unmount()
  })
})
