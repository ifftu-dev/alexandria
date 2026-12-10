import { flushPromises, mount } from '@vue/test-utils'
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import { createI18n } from 'vue-i18n'
import interviews from '@/locales/en/interviews.json'
import organisations from '@/locales/en/organisations.json'
import type { HiringRecord, OrgInterview } from '@/types'

const mocks = vi.hoisted(() => ({ invoke: vi.fn(), push: vi.fn() }))
vi.mock('@/composables/useLocalApi', () => ({ useLocalApi: () => ({ invoke: mocks.invoke }) }))
vi.mock('vue-router', () => ({ useRouter: () => ({ push: mocks.push }) }))

const NOW = 1_900_000_000
const CLOUD = 'https://cloud.example'

const invitation: OrgInterview = {
  directory_url: CLOUD,
  invite: {
    id: 'inv-1', audience: 'a', nonce: 'n', organization: 'Acme', subject_did: 'did:peer:4zQmMe', role_label: 'Junior engineer',
    message: '', mode: 'alexandria', proposed_slots: [NOW + 86_400], meeting_url: null, run_id: null,
    created_at: NOW - 100, expires_at: NOW + 86_400,
  },
  orgProof: null,
  org: { domain: 'acme.example', name: 'Acme Hiring', verified: true, problem: null },
}

function accepted(slot: number): HiringRecord {
  return {
    id: 'int-1', kind: 'interview', directory_url: CLOUD, organization: 'Globex', role_label: 'Platform engineer',
    decision: 'accept', chosen_slot: slot, meeting_url: null, responded_at: '2026-12-01T10:00:00Z',
    payload_json: JSON.stringify({ response: { invite: { mode: 'alexandria' } } }),
  }
}

function arm(invitations: OrgInterview[], history: HiringRecord[]) {
  mocks.invoke.mockImplementation(async (command: string) => {
    switch (command) {
      case 'hiring_interviews': return { items: invitations, problems: [] }
      case 'hiring_offers': return { items: [], problems: [] }
      case 'hiring_history': return history
      case 'interview_panel_seats': return []
      default: throw new Error(command)
    }
  })
}

async function mountCard() {
  vi.resetModules()
  const { default: HomeInterviewCard } = await import('./HomeInterviewCard.vue')
  const i18n = createI18n({ legacy: false, locale: 'en', messages: { en: { interviews, organisations } } })
  const wrapper = mount(HomeInterviewCard, { global: { plugins: [i18n] } })
  await flushPromises()
  return wrapper
}

beforeEach(() => {
  vi.useFakeTimers({ toFake: ['Date'] })
  vi.setSystemTime(NOW * 1000)
  mocks.invoke.mockReset()
  mocks.push.mockReset()
})
afterEach(() => vi.useRealTimers())

describe('the Home interview card', () => {
  it('is absent with no invitation and no interview ahead', async () => {
    const past = accepted(NOW - 86_400)
    arm([], [past, { ...past, id: 'd', decision: 'decline', chosen_slot: null }])
    const wrapper = await mountCard()
    expect(wrapper.find('[data-testid=home-interviews]').exists()).toBe(false)
  })

  it('shows the next interview with its countdown and Join', async () => {
    arm([], [accepted(NOW + 5 * 60)])
    const wrapper = await mountCard()
    const card = wrapper.get('[data-testid=home-interviews]')
    expect(card.text()).toContain('Platform engineer')
    expect(card.text()).toContain('Open now')
    const join = card.findAll('button').find((b) => b.text() === 'Join interview')
    await join!.trigger('click')
    expect(mocks.push).toHaveBeenCalledWith({ path: '/interview-room/int-1', query: { cloud: CLOUD } })
  })

  it('shows a waiting invitation and opens the Interviews page', async () => {
    arm([invitation], [])
    const wrapper = await mountCard()
    const card = wrapper.get('[data-testid=home-interviews]')
    expect(card.text()).toContain('1 invitation waiting')
    await card.findAll('button').find((b) => b.text() === 'Open Interviews')!.trigger('click')
    expect(mocks.push).toHaveBeenCalledWith('/my-interviews')
  })
})
