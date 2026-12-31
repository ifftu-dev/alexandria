import { flushPromises, mount } from '@vue/test-utils'
import { beforeEach, describe, expect, it, vi } from 'vitest'
import { ref } from 'vue'
import GuardianRequests from './GuardianRequests.vue'
import type { GuardianWardRequest } from '@/types'

// The translation stub prints the key with its parameters, so a test can see
// which sentence was chosen and whose name went into it.
vi.mock('vue-i18n', () => ({
  useI18n: () => ({
    t: (key: string, params?: Record<string, unknown>) => (params ? `${key}${JSON.stringify(params)}` : key),
    locale: { value: 'en' },
  }),
}))
const state = vi.hoisted(() => ({ answer: vi.fn(), syncNow: vi.fn() }))
const requests = ref<GuardianWardRequest[]>([])
vi.mock('@/composables/useGuardianApprovals', () => ({
  useGuardianApprovals: () => ({
    fromChildren: requests,
    answer: state.answer,
    refreshFromChildren: vi.fn(async () => requests.value),
  }),
}))
vi.mock('@/composables/useGuardian', () => ({ useGuardian: () => ({ syncNow: state.syncNow }) }))
vi.mock('@/composables/useMotion', () => ({ useSettleIn: () => () => {} }))

function request(over: Partial<GuardianWardRequest>): GuardianWardRequest {
  return {
    id: 'r', link_id: 'link-1', ward_name: 'Arjun', kind: 'ai_connection',
    payload: { kind: 'ai_connection', connection_name: 'Study helper', endpoint: 'https://api.example-ai.com/v1', model: 'helper-large' },
    status: 'pending', by_other: false, by_name: null, requested_at: '2026-12-04T10:02:00Z', expires_at: null,
    received_at: '2026-12-04T10:03:00Z', decided_at: null, delivered: false, ...over,
  }
}

const destination = request({
  id: 'r-dest', kind: 'record_destination',
  payload: { kind: 'record_destination', endpoint: 'https://lrs.example.org/xapi/', location: 'remote', course_titles: ['Algebra I', 'Intro to Python'], include_interactions: false, identifier: 'pairwise', actor_name: 'z6Mk' },
})
const grant = request({
  id: 'r-grant', kind: 'org_grant', expires_at: '2026-12-11T09:00:00Z',
  payload: {
    kind: 'org_grant', organisation: 'Northwind Academy', domain: 'northwind.example', purpose: 'Admissions',
    skills: [{ name: 'Linear equations', bloom_level: 'apply' }], keep_in_sync: true,
    records: { course_titles: ['Algebra I'], include_interactions: true, identifier: 'proposed', proposed_home_page: 'https://sis.northwind.example' },
  },
})

const mountIt = () =>
  mount(GuardianRequests, {
    props: { linkId: 'link-1', wardName: 'Arjun' },
    global: { mocks: { $t: (key: string) => key }, stubs: { teleport: true } },
  })

beforeEach(() => {
  state.answer.mockReset().mockResolvedValue(undefined)
  state.syncNow.mockReset().mockResolvedValue(0)
  requests.value = []
})

describe('GuardianRequests', () => {
  it('shows each kind waiting as a card with Allow and Don\'t allow', async () => {
    requests.value = [request({ id: 'r-ai' }), destination, grant, request({ id: 'other', link_id: 'link-2' })]
    const wrapper = mountIt(); await flushPromises()
    const text = wrapper.text()
    expect(text).toContain('guardian.requests.waiting{"count":3}')
    expect(wrapper.findAll('[data-testid=guardian-request-allow]')).toHaveLength(3)
    expect(text).toContain('guardian.requests.ask.ai_connection')
    expect(text).toContain('guardian.requests.promiseAi')
    expect(text).toContain('guardian.requests.dest.internet')
    expect(text).toContain('guardian.requests.courses{"courses":"Algebra I, Intro to Python"}')
    expect(text).toContain('guardian.requests.identifier.pairwise')
    expect(text).toContain('guardian.requests.dest.cannotRecall')
    expect(text).toContain('guardian.requests.ask.org_grant{"org":"Northwind Academy"}')
    expect(text).toContain('guardian.requests.grant.sync')
    expect(text).toContain('guardian.requests.identifier.proposed{"org":"Northwind Academy","homePage":"https://sis.northwind.example"}')
    expect(text).toContain('guardian.requests.grant.knows{"org":"Northwind Academy","ward":"Arjun"}')
    expect(text).toContain('guardian.requests.grant.expires')

    await wrapper.findAll('[data-testid=guardian-request-decline]')[1]!.trigger('click')
    await flushPromises()
    expect(state.answer).toHaveBeenCalledWith(expect.objectContaining({ id: 'r-dest' }), 'decline')
    expect(state.syncNow).toHaveBeenCalled()
  })

  it('shows an application with the opening and everything the employer will receive', async () => {
    requests.value = [request({
      id: 'r-app', kind: 'application', expires_at: '2026-12-31T00:00:00Z',
      payload: {
        kind: 'application', title: 'Engineer', organisation: 'Example Org', domain: 'example.org', verification_level: 'domain_verified',
        pay_range: '500 a week', pay_basis: null, opening_version: 'v-1', display_name: 'Arjun', email: 'arjun@example.org', summary: 'I build bridges.',
        answers: [{ label: 'Why this role?', answer: 'Because' }],
        credentials: [
          { credential_id: 'c-1', name: 'Rust', issuer: 'did:key:z', decision: 'accepted' },
          { credential_id: 'c-2', name: 'Go', issuer: 'did:key:z', decision: 'pending' },
        ], share_days: 14, content_digest: 'd',
      },
    })]
    const wrapper = mountIt(); await flushPromises()
    const text = wrapper.text()
    for (const part of [
      'guardian.requests.ask.application{"org":"Example Org"}', 'Engineer', 'example.org', 'opportunities.verification.domain_verified', '500 a week',
      'arjun@example.org', 'Why this role?', 'Because', 'applications.apply.credentialsHeading{"count":2,"days":14}', 'guardian.requests.grant.expires',
      'applications.apply.summaryLabel', 'I build bridges.',
    ]) expect(text).toContain(part)
    const lines = wrapper.findAll('[data-testid=guardian-application-answers] dd').map((d) => [d.text(), d.attributes('dir')])
    expect(lines).toContainEqual(['arjun@example.org', 'ltr'])
    expect(lines).toContainEqual(['Because', 'auto'])
    const credentials = wrapper.findAll('[data-testid=guardian-application-credential]').map((c) => c.text())
    expect(credentials).toEqual([
      expect.stringMatching(/^Rust.*credentials\.share\.verdict\.valid$/),
      expect.stringMatching(/^Go.*credentials\.share\.verdict\.cantConfirm$/),
    ])
    await wrapper.get('[data-testid=guardian-request-allow]').trigger('click')
    expect(state.answer).toHaveBeenCalledWith(expect.objectContaining({ id: 'r-app' }), 'allow')
  })

  it('collapses answered requests to one line naming who answered, with Withdraw only on allowed ones', async () => {
    requests.value = [
      request({ id: 'mine', status: 'approved', decided_at: '2026-12-04T11:00:00Z' }),
      { ...destination, id: 'other-guardian', status: 'approved', by_other: true, by_name: 'Sam', delivered: true, decided_at: '2026-12-04T10:59:00Z' },
      request({ id: 'no', status: 'declined', delivered: true, decided_at: '2026-12-04T10:58:00Z' }),
      { ...grant, id: 'cancelled', status: 'cancelled', decided_at: '2026-12-04T10:57:00Z' },
      request({ id: 'gone', status: 'withdrawn', by_other: true, by_name: 'Sam', decided_at: '2026-12-04T10:56:00Z' }),
      { ...grant, id: 'late', status: 'expired', decided_at: '2026-12-04T10:55:00Z' },
    ]
    const wrapper = mountIt(); await flushPromises()
    const text = wrapper.text()
    expect(wrapper.findAll('[data-testid=guardian-request-allow]')).toHaveLength(0)
    expect(text).toContain('guardian.requests.status.allowed{"title":"guardian.requests.item.ai_connection{\\"name\\":\\"Study helper\\"}"')
    expect(text).toContain('guardian.requests.notDelivered{"ward":"Arjun"}')
    expect(text).toContain('guardian.requests.status.allowedBy')
    expect(text).toContain('"guardian":"Sam"')
    expect(text).toContain('guardian.requests.status.declined')
    expect(text).toContain('guardian.requests.status.cancelled')
    expect(text).toContain('guardian.requests.status.withdrawnBy')
    expect(text).toContain('guardian.requests.status.expired')
    // A decline is final: no way to allow it from here.
    expect(wrapper.findAll('[data-testid=guardian-request-withdraw]')).toHaveLength(2)
  })

  it('shows no level for a skill that has no evidence yet', async () => {
    requests.value = [{
      ...grant,
      payload: { kind: 'org_grant', organisation: 'Northwind Academy', domain: 'northwind.example', purpose: 'Admissions', keep_in_sync: false, records: null, skills: [{ name: 'Linear equations', bloom_level: '' }] },
    }]
    const wrapper = mountIt(); await flushPromises()
    expect(wrapper.text()).toContain('Linear equations')
    expect(wrapper.text()).not.toContain('common.bloom.')
  })

  it('asks before withdrawing, and says what withdrawing does for that kind', async () => {
    requests.value = [{ ...grant, status: 'approved', delivered: true }]
    const wrapper = mountIt(); await flushPromises()
    await wrapper.get('[data-testid=guardian-request-withdraw]').trigger('click')
    expect(state.answer).not.toHaveBeenCalled()
    const dialog = wrapper.get('[role=dialog]')
    expect(dialog.text()).toContain('guardian.requests.withdrawTitle.org_grant{"org":"Northwind Academy"}')
    expect(dialog.text()).toContain('guardian.requests.withdrawMessage.org_grant{"ward":"Arjun","org":"Northwind Academy"}')
    const confirm = dialog.findAll('button').find((b) => b.text() === 'guardian.requests.withdrawConfirm')!
    await confirm.trigger('click'); await flushPromises()
    expect(state.answer).toHaveBeenCalledWith(expect.objectContaining({ id: 'r-grant' }), 'withdraw')
  })

  it('scrolls to the request it was opened for and focuses it once', async () => {
    const scroll = vi.fn()
    Element.prototype.scrollIntoView = scroll
    const wrapper = mount(GuardianRequests, {
      props: { linkId: 'link-1', wardName: 'Arjun', focusRequest: 'r-dest' }, attachTo: document.body,
      global: { mocks: { $t: (key: string) => key }, stubs: { teleport: true } },
    })
    await flushPromises()
    expect(scroll).not.toHaveBeenCalled()

    requests.value = [request({ id: 'r-ai' }), destination]
    await flushPromises()
    expect(scroll).toHaveBeenCalledTimes(1)
    expect(document.activeElement).toBe(wrapper.findAll('[data-guardian-request]')[1]!.element)

    requests.value = [...requests.value]
    await flushPromises()
    expect(scroll).toHaveBeenCalledTimes(1)
    wrapper.unmount()
  })
})
