import { flushPromises, mount } from '@vue/test-utils'
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import { createI18n } from 'vue-i18n'
import interviews from '@/locales/en/interviews.json'
import organisations from '@/locales/en/organisations.json'
import type { HeldPanelSeat, HiringRecord, OrgCheck, OrgInterview, OrgOffer } from '@/types'

const mocks = vi.hoisted(() => ({ invoke: vi.fn(), push: vi.fn(), query: {} as Record<string, string> }))
vi.mock('@/composables/useLocalApi', () => ({ useLocalApi: () => ({ invoke: mocks.invoke }) }))
vi.mock('vue-router', () => ({ useRouter: () => ({ push: mocks.push }), useRoute: () => ({ query: mocks.query }) }))

const CLOUD = 'https://cloud.example'
const NOW = 1_900_000_000
const verified: OrgCheck = { domain: 'acme.example', name: 'Acme Hiring', verified: true, problem: null }

function invitation(id = 'inv-1'): OrgInterview {
  return {
    directory_url: CLOUD,
    invite: {
      id, audience: 'a', nonce: 'n', organization: 'Acme', subject_did: 'did:peer:4zQmMe', role_label: 'Junior engineer',
      message: 'Let us talk.', mode: 'alexandria', proposed_slots: [NOW + 86_400, NOW + 2 * 86_400], meeting_url: null,
      run_id: null, created_at: NOW - 100, expires_at: NOW + 7 * 86_400,
    },
    orgProof: null,
    org: verified,
  }
}

function offer(): OrgOffer {
  return {
    directory_url: CLOUD,
    offer: {
      id: 'off-1', audience: 'a', nonce: 'n', organization: 'Acme', subject_did: 'did:peer:4zQmMe', interview_id: 'int-0',
      role_label: 'Senior engineer', terms: 'Full time, Bengaluru.', start_date: '2027-01-04', created_at: NOW - 50, expires_at: NOW + 86_400,
    },
    orgProof: null,
    org: verified,
  }
}

function accepted(id: string, slot: number, mode = 'alexandria'): HiringRecord {
  return {
    id, kind: 'interview', directory_url: CLOUD, organization: 'Globex', role_label: `Role ${id}`, decision: 'accept',
    chosen_slot: slot, meeting_url: null, responded_at: '2026-12-01T10:00:00Z',
    payload_json: JSON.stringify({ response: { decision: 'accept', invite: { mode } } }),
  }
}

function askedForOtherTimes(id: string): HiringRecord {
  return {
    id, kind: 'interview', directory_url: CLOUD, organization: 'Initech', role_label: 'Analyst', decision: 'decline',
    chosen_slot: null, meeting_url: null, responded_at: '2026-11-20T10:00:00Z',
    payload_json: JSON.stringify({ response: { decision: 'decline', decline_reason: 'no_time_works', note: 'Mornings' } }),
  }
}

const seat: HeldPanelSeat = {
  session_id: 'seat-1', organization: 'Umbrella', title: 'Engineering Manager · Demo Learner', status: 'ready',
  created_at: '2026-12-01T09:00:00Z', ended_at: null, scorecard_sent_at: null,
}

interface Backend {
  invitations?: OrgInterview[]
  offers?: OrgOffer[]
  history?: HiringRecord[]
  seats?: HeldPanelSeat[]
}

function arm(data: Backend) {
  mocks.invoke.mockImplementation(async (command: string) => {
    switch (command) {
      case 'hiring_interviews': return { items: data.invitations ?? [], problems: [] }
      case 'hiring_offers': return { items: data.offers ?? [], problems: [] }
      case 'hiring_history': return data.history ?? []
      case 'interview_panel_seats': return data.seats ?? []
      case 'hiring_interview_respond': return { received: true, status: 'declined' }
      case 'hiring_offer_respond': return { received: true, status: 'accepted' }
      default: throw new Error(`unexpected ${command}`)
    }
  })
}

/** A fresh page and composable per test: the composable is a module singleton. */
async function mountPage() {
  vi.resetModules()
  const { default: Mine } = await import('./Mine.vue')
  const i18n = createI18n({ legacy: false, locale: 'en', messages: { en: { interviews, organisations } } })
  const wrapper = mount(Mine, { global: { plugins: [i18n], stubs: { teleport: true } } })
  await flushPromises()
  return wrapper
}

const buttonIn = (root: { findAll: (s: string) => Array<{ text: () => string }> }, name: string) =>
  root.findAll('button').find((b) => b.text() === name)

beforeEach(() => {
  vi.useFakeTimers({ toFake: ['Date'] })
  vi.setSystemTime(NOW * 1000)
  mocks.invoke.mockReset()
  mocks.push.mockReset()
  mocks.query = {}
})
afterEach(() => vi.useRealTimers())

describe('the candidate Interviews page', () => {
  it('shows the next interview as a hero with its countdown and no Join before the room opens', async () => {
    arm({ history: [accepted('later', NOW + 3 * 86_400), accepted('soon', NOW + 2 * 3600 + 15 * 60)] })
    const wrapper = await mountPage()
    const hero = wrapper.get('[data-testid=next-interview]')
    expect(hero.text()).toContain('Role soon')
    expect(hero.text()).toContain('Globex')
    expect(hero.text()).toContain('Opens in 2 h')
    expect(buttonIn(hero, 'Join interview')).toBeUndefined()
  })

  it('offers Join once the room is open and opens its lobby', async () => {
    arm({ history: [accepted('now', NOW + 10 * 60)] })
    const wrapper = await mountPage()
    const hero = wrapper.get('[data-testid=next-interview]')
    const join = hero.findAll('button').find((b) => b.text() === 'Join interview')
    expect(join).toBeDefined()
    await join!.trigger('click')
    expect(mocks.push).toHaveBeenCalledWith({ path: '/interview-room/now', query: { cloud: CLOUD } })
  })

  it('renders invitations, offers, panel seats and history from the backend', async () => {
    arm({
      invitations: [invitation()],
      offers: [offer()],
      seats: [seat],
      history: [askedForOtherTimes('old-1')],
    })
    const wrapper = await mountPage()
    expect(wrapper.findAll('[data-testid=invitation-card]')).toHaveLength(1)
    expect(wrapper.get('[data-testid=offer-card]').text()).toContain('Senior engineer')

    const seatRow = wrapper.get('[data-testid=panel-seat]')
    expect(seatRow.text()).toContain('Umbrella')
    expect(seatRow.text()).toContain('Engineering Manager · Demo Learner')
    await seatRow.get('button').trigger('click')
    expect(mocks.push).toHaveBeenCalledWith('/panel/seat-1')

    const history = wrapper.get('[data-testid=history-row]')
    expect(history.text()).toContain('Initech')
    expect(history.text()).toContain('You asked for other times')
    expect(wrapper.find('[data-testid=interviews-empty]').exists()).toBe(false)
  })

  it('sends "None of these work" with its reason and note', async () => {
    const item = invitation()
    arm({ invitations: [item] })
    const wrapper = await mountPage()
    const card = wrapper.get('[data-testid=invitation-card]')
    await card.findAll('button').find((b) => b.text() === 'None of these work')!.trigger('click')
    await card.get('textarea[required]').setValue('Any weekday after 16:00')
    await card.findAll('button').find((b) => b.text() === 'Ask for other times')!.trigger('click')
    await flushPromises()
    expect(mocks.invoke).toHaveBeenCalledWith('hiring_interview_respond', {
      directoryUrl: CLOUD, invite: item.invite, orgProof: null, decision: 'decline', chosenSlot: null,
      note: 'Any weekday after 16:00', declineReason: 'no_time_works',
    })
  })

  it('marks the invitation a notification opened', async () => {
    mocks.query = { invite: 'inv-2' }
    arm({ invitations: [invitation('inv-1'), invitation('inv-2')] })
    const wrapper = await mountPage()
    const cards = wrapper.findAll('[data-testid=invitation-card]')
    expect(cards[1]!.classes()).toContain('ring-2')
    expect(cards[0]!.classes()).not.toContain('ring-2')
  })

  it('says so when there is nothing', async () => {
    arm({})
    const wrapper = await mountPage()
    expect(wrapper.find('[data-testid=interviews-empty]').exists()).toBe(true)
    expect(wrapper.find('[data-testid=next-interview]').exists()).toBe(false)
  })
})
