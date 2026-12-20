import { flushPromises, mount } from '@vue/test-utils'
import { beforeEach, describe, expect, it, vi } from 'vitest'
import { computed, ref } from 'vue'
import OrgAccess from './OrgAccess.vue'
import type { GrantView, GuardianGrantRequest } from '@/types'

const mocks = vi.hoisted(() => ({ invoke: vi.fn() }))
vi.mock('@/composables/useLocalApi', () => ({ useLocalApi: () => ({ invoke: mocks.invoke }) }))
vi.mock('vue-i18n', () => ({
  useI18n: () => ({
    t: (key: string, params?: Record<string, unknown>) => (params?.guardian ? `${key}${JSON.stringify(params)}` : key),
    locale: { value: 'en' },
  }),
}))

const guardian = vi.hoisted(() => ({ cancel: vi.fn(), dismiss: vi.fn(), refreshGrants: vi.fn() }))
const grantRequests = ref<GuardianGrantRequest[]>([])
vi.mock('@/composables/useGuardianApprovals', () => ({
  useGuardianApprovals: () => ({
    grantRequests, grantsSent: ref(0), cancel: guardian.cancel, dismiss: guardian.dismiss, refreshGrants: guardian.refreshGrants,
  }),
  useSupervision: () => ({ supervised: computed(() => true), severalGuardians: computed(() => false), guardianName: computed(() => 'Priya') }),
}))

function ask(over: Partial<GuardianGrantRequest>): GuardianGrantRequest {
  return {
    id: 'ask-1', change: 'grant', access_request_id: 'req-1', grant_id: 'g-1',
    payload: { organisation: 'Acme Hiring', domain: 'acme.example', purpose: 'p', skills: [], keep_in_sync: false, records: null },
    status: 'approved', decided_by_name: 'Priya', note: null, requested_at: '2026-12-04T10:00:00Z',
    expires_at: null, decided_at: '2026-12-04T11:00:00Z', state: 'done', last_error: null, ...over,
  }
}

const CLOUD = 'http://127.0.0.1:8787'

function grant(over: Partial<GrantView> = {}): GrantView {
  return {
    grantId: 'g-1', cloudUrl: CLOUD, orgId: 'org-acme', orgDomain: 'acme.example', orgName: 'Acme Hiring', purpose: 'Backend engineer shortlist',
    skills: [{ skillId: 'skill_big_o', name: 'Big-O Analysis', hasEvidence: true, bloomLevel: 3, level: 4 }],
    sync: false, grantedAt: 1_900_000_000, syncedAt: 1_900_000_000, syncError: null, revokedAt: null,
    lastViewedAt: '2026-10-10T09:00:00Z', viewCount: 3, records: null, allowedBy: null, withdrawnBy: null, withdrawnAt: null, ...over,
  }
}

/** A record-only share: two courses with responses, under an identifier made for Acme. */
function recordShare(): GrantView {
  return grant({
    grantId: 'g-rec', skills: [], syncedAt: null,
    records: {
      courses: [{ id: 'c-safety', title: 'Warehouse safety' }, { id: 'c-forklift', title: 'Forklift basics' }],
      include_interactions: true, identifier: 'pairwise', actor_name: 'z6MkPairwiseForAcme',
      status: { queued: 0, failed: 0, sent: 5, last_error: null, next_attempt_at: null, last_sent_at: '2026-11-20T09:01:00.000Z' },
    },
  })
}

function arm(grants: GrantView[]) {
  mocks.invoke.mockImplementation(async (command: string, args?: Record<string, unknown>) => {
    switch (command) {
      case 'org_grants': return { grants, problems: [] }
      case 'fetch_visibility': return { items: [{ directory: 'Alexandria Cloud', organisationId: 'org-9', institution: 'City College', visibleToAdministrators: false }], problems: [] }
      case 'fetch_access_log': return { items: [], problems: [] }
      case 'record_access_log': return [{
        seq: 1, at: '2026-11-20T09:01:00.000Z', recipient_id: 'd-1', recipient_kind: 'destination',
        recipient_name: 'https://lrs.example.org/xapi/', action: 'send',
        scope: { course_ids: ['c-1'], include_interactions: false }, record_count: 4,
        identifier: 'z6MkMadeForThisStore', accepted: true, detail: null,
      }]
      // The follow-up commands answer from the local record: no view counts.
      case 'org_grant_set_sync': return { ...grant(), sync: args!.sync as boolean, lastViewedAt: null, viewCount: null }
      case 'org_grant_revoke': return { ...grant(), revokedAt: 1_900_100_000, lastViewedAt: null, viewCount: null }
      case 'org_grant_narrow_records': return {
        ...recordShare(), lastViewedAt: null, viewCount: null,
        records: { ...recordShare().records!, courses: [{ id: 'c-safety', title: 'Warehouse safety' }], include_interactions: false },
      }
      case 'org_sync_now': return { sent: 1, unchanged: 2, failed: [] }
      case 'set_visibility': return null
      default: throw new Error(command)
    }
  })
}

const mountAccess = () =>
  mount(OrgAccess, {
    props: { cloudUrl: CLOUD },
    global: {
      mocks: { $t: (key: string) => key },
      stubs: { teleport: true, RouterLink: { props: ['to'], template: '<a :href="to"><slot /></a>' } },
    },
  })

const button = (wrapper: ReturnType<typeof mount>, text: string) =>
  wrapper.findAll('button').find((b) => b.text() === text)!

beforeEach(() => {
  mocks.invoke.mockReset()
  guardian.cancel.mockReset().mockResolvedValue(undefined)
  guardian.dismiss.mockReset().mockResolvedValue(undefined)
  guardian.refreshGrants.mockReset().mockResolvedValue([])
  grantRequests.value = []
})

describe('OrgAccess', () => {
  it('links a grant to its organisation\'s openings only when an opened listing is from the same Cloud organisation', async () => {
    arm([
      grant(),
      // Same domain, but the Cloud names another organisation: no link.
      grant({ grantId: 'g-2', orgId: 'org-imposter' }),
      // Same organisation id, on another Cloud: no link.
      grant({ grantId: 'g-3', orgId: 'org-other', orgDomain: 'other.example', orgName: 'Other' }),
      // The Cloud did not answer: no id, no link.
      grant({ grantId: 'g-4', orgId: null }),
    ])
    const base = mocks.invoke.getMockImplementation()!
    mocks.invoke.mockImplementation(async (command: string, args?: Record<string, unknown>) => command === 'opportunity_known_organisations'
      ? [
          { cloud_origin: CLOUD, org_id: 'org-acme', name: 'Acme', verification_level: 'domain_verified', domain: 'Acme.example' },
          { cloud_origin: 'https://elsewhere.example', org_id: 'org-other', name: 'Other', verification_level: 'domain_verified', domain: 'other.example' },
        ]
      : base(command, args))
    const wrapper = mountAccess()
    await flushPromises()
    const links = wrapper.findAll('[data-testid=grant-openings]')
    expect(links).toHaveLength(1)
    expect(links[0]!.attributes('href')).toContain('/settings/organisations/org-acme/openings')
  })

  it('retires expiring grants without a page refresh', async () => {
    vi.useFakeTimers()
    try {
      arm([grant({ expiresAt: Math.floor(Date.now() / 1000) + 2 })])
      const wrapper = mountAccess(); await flushPromises()
      expect(wrapper.get('[data-testid=grant]').text()).toContain('organisations.access.expiresOn')
      await vi.advanceTimersByTimeAsync(2100)
      expect(wrapper.find('[data-testid=grant]').exists()).toBe(false)
      expect(wrapper.get('[data-testid=expired]').text()).toContain('organisations.access.expiredOn')
      wrapper.unmount()
    } finally {
      vi.useRealTimers()
    }
  })

  it('shows what each organisation can see, when it looked, and the sync state', async () => {
    arm([grant(), grant({ grantId: 'g-2', orgName: 'Beta Labs', syncError: 'offline', viewCount: 0, lastViewedAt: null })])
    const wrapper = mountAccess(); await flushPromises()
    const cards = wrapper.findAll('[data-testid=grant]')
    expect(cards).toHaveLength(2)
    expect(cards[0]!.text()).toContain('Big-O Analysis')
    expect(cards[0]!.text()).toContain('organisations.access.viewed')
    expect(cards[0]!.text()).toContain('organisations.access.updated')
    expect(cards[1]!.text()).toContain('organisations.access.syncFailed')
    expect(cards[1]!.text()).toContain('organisations.access.notViewed')
  })

  it('shows a record share and narrows it to fewer courses without responses', async () => {
    arm([recordShare()])
    const wrapper = mountAccess(); await flushPromises()
    const records = wrapper.find('[data-testid=grant-records]')
    expect(records.text()).toContain('Warehouse safety, Forklift basics')
    expect(records.text()).toContain('organisations.records.withResponses')
    expect(wrapper.find('[data-testid=narrow-apply]').attributes('disabled')).toBeDefined()

    await wrapper.find('[data-testid=narrow-course-c-forklift]').setValue(false)
    await wrapper.find('[data-testid=narrow-interactions]').setValue(false)
    await wrapper.find('[data-testid=narrow-apply]').trigger('click'); await flushPromises()
    expect(mocks.invoke).toHaveBeenCalledWith('org_grant_narrow_records', {
      grantId: 'g-rec', courseIds: ['c-safety'], includeInteractions: false,
    })
    const after = wrapper.find('[data-testid=grant-records]').text()
    expect(after).not.toContain('Forklift basics')
    expect(after).not.toContain('organisations.records.withResponses')
  })

  it('turns keeping up to date on through org_grant_set_sync and shows what came back', async () => {
    arm([grant()])
    const wrapper = mountAccess(); await flushPromises()
    const toggle = wrapper.find('[data-testid=grant] [role=switch]')
    expect(toggle.attributes('aria-checked')).toBe('false')
    await toggle.trigger('click'); await flushPromises()
    expect(mocks.invoke).toHaveBeenCalledWith('org_grant_set_sync', { grantId: 'g-1', sync: true })
    expect(wrapper.find('[data-testid=grant] [role=switch]').attributes('aria-checked')).toBe('true')
    // Cloud's view count survives an answer that did not carry one.
    expect(wrapper.find('[data-testid=grant]').text()).toContain('organisations.access.viewed')
  })

  it('stops sharing only after confirming, then lists the grant as no longer shared', async () => {
    arm([grant()])
    const wrapper = mountAccess(); await flushPromises()
    await button(wrapper, 'organisations.access.stop').trigger('click')
    expect(mocks.invoke).not.toHaveBeenCalledWith('org_grant_revoke', expect.anything())
    expect(wrapper.text()).toContain('organisations.access.stopMessage')

    const confirm = wrapper.find('[role=dialog]').findAll('button').find((b) => b.text() === 'organisations.access.stop')!
    await confirm.trigger('click'); await flushPromises()
    expect(mocks.invoke).toHaveBeenCalledWith('org_grant_revoke', { grantId: 'g-1' })
    expect(wrapper.find('[data-testid=grant]').exists()).toBe(false)
    expect(wrapper.find('[data-testid=revoked]').text()).toContain('Acme Hiring')
    expect(wrapper.text()).toContain('organisations.access.empty')
  })

  it('cancelling the confirmation revokes nothing', async () => {
    arm([grant()])
    const wrapper = mountAccess(); await flushPromises()
    await button(wrapper, 'organisations.access.stop').trigger('click')
    await button(wrapper, 'common.actions.cancel').trigger('click'); await flushPromises()
    expect(mocks.invoke).not.toHaveBeenCalledWith('org_grant_revoke', expect.anything())
    expect(wrapper.findAll('[data-testid=grant]')).toHaveLength(1)
  })

  it('collapses revoked grants into a separate list', async () => {
    arm([grant(), grant({ grantId: 'g-old', orgName: 'Old Co', revokedAt: 1_890_000_000 })])
    const wrapper = mountAccess(); await flushPromises()
    expect(wrapper.findAll('[data-testid=grant]')).toHaveLength(1)
    expect(wrapper.find('[data-testid=revoked] summary').text()).toBe('organisations.access.revokedHeading')
    expect(wrapper.find('[data-testid=revoked]').text()).toContain('Old Co')
  })

  it('syncs on request and reports the outcome', async () => {
    arm([grant()])
    const wrapper = mountAccess(); await flushPromises()
    await button(wrapper, 'organisations.access.syncNow').trigger('click'); await flushPromises()
    expect(mocks.invoke).toHaveBeenCalledWith('org_sync_now')
    expect(wrapper.text()).toContain('organisations.access.syncReport')
  })

  it('sends a visibility change to the Cloud it came from', async () => {
    arm([])
    const wrapper = mountAccess(); await flushPromises()
    await button(wrapper, 'organisations.access.visibility.allow').trigger('click'); await flushPromises()
    expect(mocks.invoke).toHaveBeenCalledWith('set_visibility', { directoryUrl: CLOUD, organisationId: 'org-9', visible: true })
  })

  it('lists what this device sent beside who has looked', async () => {
    arm([])
    const wrapper = mountAccess(); await flushPromises()
    const sends = wrapper.findAll('[data-testid=record-send-entry]')
    expect(sends).toHaveLength(1)
    expect(sends[0]!.text()).toContain('organisations.records.log.sent')
  })

  it('names the guardian who allowed a grant', async () => {
    arm([grant({ allowedBy: 'Priya' })])
    const wrapper = mountAccess(); await flushPromises()
    expect(wrapper.get('[data-testid=grant-allowed-by]').text()).toContain('organisations.access.allowedBy{"guardian":"Priya"')
  })

  it('moves a grant a guardian withdrew out of the list at once, with a notice until dismissed', async () => {
    arm([grant({ withdrawnBy: 'Priya', withdrawnAt: '2026-12-04T12:00:00Z' })])
    grantRequests.value = [ask({ status: 'withdrawn', state: 'withdrawing' })]
    const wrapper = mountAccess(); await flushPromises()
    // Not yet revoked at the organisation, but no longer shown as shared.
    expect(wrapper.findAll('[data-testid=grant]')).toHaveLength(0)
    expect(wrapper.get('[data-testid=revoked]').text()).toContain('organisations.access.withdrawnOn{"guardian":"Priya"')
    const notice = wrapper.get('[data-testid=grant-withdrawn]')
    expect(notice.text()).toContain('organisations.access.withdrawnNotice{"guardian":"Priya","org":"Acme Hiring"}')
    await notice.get('button').trigger('click'); await flushPromises()
    expect(guardian.dismiss).toHaveBeenCalledWith('ask-1')
  })

  it('waits for a guardian before keeping a grant up to date, and can take the request back', async () => {
    arm([grant()])
    const wrapper = mountAccess(); await flushPromises()
    grantRequests.value = [ask({ id: 'ask-sync', change: 'keep_in_sync', status: 'pending', state: 'waiting', decided_by_name: null })]
    await wrapper.vm.$nextTick()
    const waiting = wrapper.get('[data-testid=grant-sync-waiting]')
    expect(waiting.text()).toContain('organisations.access.syncWaiting{"guardian":"Priya"}')
    expect(wrapper.get('[data-testid=grant] [role=switch]').attributes('disabled')).toBeDefined()
    await waiting.get('button').trigger('click'); await flushPromises()
    expect(guardian.cancel).toHaveBeenCalledWith('ask-sync')
    expect(guardian.dismiss).toHaveBeenCalledWith('ask-sync')
  })
})
