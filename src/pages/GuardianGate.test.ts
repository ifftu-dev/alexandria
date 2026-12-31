import { flushPromises, mount } from '@vue/test-utils'
import { ref } from 'vue'
import { createI18n } from 'vue-i18n'
import { afterEach, beforeEach, expect, it, vi } from 'vitest'
import GuardianGate from './GuardianGate.vue'
import type { GuardianActivation } from '@/types'
import guardian from '@/locales/en/guardian.json'
import learn from '@/locales/en/learn.json'
import common from '@/locales/en/common.json'
import onboarding from '@/locales/en/onboarding.json'

const invoke = vi.hoisted(() => vi.fn())
const start = vi.hoisted(() => vi.fn(async () => {}))
vi.mock('@/composables/useLocalApi', () => ({ useLocalApi: () => ({ invoke }) }))
const profileActivated = vi.hoisted(() => vi.fn(async () => undefined))
vi.mock('@/composables/useProfiles', () => ({
  useProfiles: () => ({ activeProfile: ref(null), activeIdentity: ref(null), lockProfile: vi.fn(), profileActivated }),
  onProfileLocked: vi.fn(),
  onProfileReady: vi.fn(),
}))
vi.mock('@tauri-apps/api/event', () => ({ listen: vi.fn(async () => () => {}) }))
const accountStatus = vi.hoisted(() => vi.fn(async (): Promise<{ activation_state: string } | null> => ({ activation_state: 'pending_guardian' })))
const replace = vi.hoisted(() => vi.fn())
vi.mock('@/composables/useAccountStatus', () => ({ useAccountStatus: () => ({
  refreshAccountStatus: accountStatus,
}) }))
vi.mock('@/composables/useP2P', () => ({ useP2P: () => ({ start, startPolling: vi.fn() }) }))
vi.mock('vue-router', () => ({ useRouter: () => ({ replace }) }))

function entry(over: Partial<GuardianActivation>): GuardianActivation {
  return {
    id: 'invite-1', side: 'child', step: 'code', other_name: null, presence: 'never', other_seen_at: null,
    next_retry_at: null, pictures: [], code: 'alexandria-guardian:abc', expires_at: '2026-12-26T10:00:00Z',
    offer_id: null, answered: false, ...over,
  }
}

let entries: GuardianActivation[] = []
beforeEach(() => {
  entries = []
  start.mockClear()
  replace.mockClear()
  profileActivated.mockClear()
  accountStatus.mockReset().mockResolvedValue({ activation_state: 'pending_guardian' })
  invoke.mockReset().mockImplementation(async (cmd: string) => {
    if (cmd === 'guardian_activation_list') return entries
    if (cmd === 'guardian_create_invite') {
      entries = [entry({})]
      return 'alexandria-guardian:abc'
    }
    if (cmd === 'guardian_decide_offer') {
      entries = entries.map(e => ({ ...e, step: 'finishing', answered: true }))
      return null
    }
    return null
  })
})
afterEach(() => vi.useRealTimers())

function mountGate() {
  return mount(GuardianGate, { global: {
    plugins: [createI18n({ legacy: false, locale: 'en', messages: { en: { guardian, learn, common, onboarding } } })],
    stubs: { Starfield: true, RouterLink: true, ProfileAvatar: true },
  } })
}

it('keeps a fresh gate offline until the learner asks for a code', async () => {
  const gate = mountGate()
  await flushPromises()
  expect(start).not.toHaveBeenCalled()
  expect(invoke).not.toHaveBeenCalledWith('guardian_create_invite')
  expect(gate.text()).toContain('Link a guardian to start learning')
  expect(gate.text()).not.toContain('Check activation')

  await gate.findAll('button').find(b => b.text() === 'Show my code')!.trigger('click')
  await flushPromises()
  expect(start).toHaveBeenCalledOnce()
  expect(invoke).toHaveBeenCalledWith('guardian_create_invite')
  expect(gate.text()).toContain('Give this code to your guardian')
  expect(gate.get('code').text()).toBe('alexandria-guardian:abc')
  gate.unmount()
})

it('asks the learner to compare pictures and say yes, then waits for the adult device', async () => {
  entries = [entry({ id: 'h1', step: 'confirm', other_name: 'Jo', presence: 'open', offer_id: 'offer-1', code: null,
    pictures: ['fox', 'moon', 'apple'] })]
  const gate = mountGate()
  await flushPromises()
  expect(start).toHaveBeenCalledOnce()
  expect(gate.text()).toContain('Is Jo your guardian?')
  expect(gate.text()).toContain('Fox')
  expect(gate.text()).toContain('Open now')

  await gate.findAll('button').find(b => b.text() === 'Yes, Jo is my guardian')!.trigger('click')
  await flushPromises()
  expect(invoke).toHaveBeenCalledWith('guardian_decide_offer', { id: 'offer-1', accept: true })
  expect(gate.text()).toContain('Linking you with Jo')
  gate.unmount()
})

it('names an unnamed adult neutrally, never by an identifier', async () => {
  entries = [entry({ id: 'h2', step: 'confirm', offer_id: 'offer-2', code: null, pictures: ['owl', 'key', 'bee'] })]
  const gate = mountGate()
  await flushPromises()
  expect(gate.text()).toContain('Is this your guardian?')
  expect(gate.text()).not.toContain('did:')
  gate.unmount()
})

it('opens Home once the account is active', async () => {
  accountStatus.mockResolvedValue({ activation_state: 'active' })
  const gate = mountGate()
  await flushPromises()
  expect(replace).toHaveBeenCalledWith('/home')
  gate.unmount()
})

it('shows the linked state for a moment before taking the learner in', async () => {
  vi.useFakeTimers()
  entries = [entry({ id: 'h3', step: 'linked', other_name: 'Jo', code: null, presence: 'open' })]
  accountStatus.mockResolvedValue({ activation_state: 'active' })
  const gate = mountGate()
  await flushPromises()
  expect(gate.text()).toContain("You're linked with Jo")
  expect(replace).not.toHaveBeenCalled()
  await vi.advanceTimersByTimeAsync(3100)
  expect(replace).toHaveBeenCalledWith('/home')
  gate.unmount()
})
