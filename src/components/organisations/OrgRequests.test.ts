import { flushPromises, mount } from '@vue/test-utils'
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import { computed, ref } from 'vue'
import OrgRequests from './OrgRequests.vue'
import type {
  AccessRequestItem,
  DeviceSupport,
  GuardianGrantRequest,
  HiringRecord,
  OrgCheck,
  OrgCredentialRequest,
  OrgInterview,
  OrgOffer,
  OrgProof,
  ShareableCredential,
} from '@/types'

const mocks = vi.hoisted(() => ({ invoke: vi.fn(), push: vi.fn() }))
vi.mock('@/composables/useLocalApi', () => ({ useLocalApi: () => ({ invoke: mocks.invoke }) }))
vi.mock('vue-i18n', () => ({ useI18n: () => ({ t: (key: string) => key, locale: { value: 'en' } }) }))
vi.mock('vue-router', () => ({ useRouter: () => ({ push: mocks.push }) }))

// Supervision and the guardian's grant requests, as the composable reports them.
const guardian = vi.hoisted(() => ({ cancel: vi.fn(), dismiss: vi.fn(), refreshGrants: vi.fn() }))
const supervision = { supervised: ref(false), several: ref(false), name: ref<string | null>(null) }
const grantRequests = ref<GuardianGrantRequest[]>([])
const grantsSent = ref(0)
vi.mock('@/composables/useGuardianApprovals', () => ({
  useGuardianApprovals: () => ({
    grantRequests, grantsSent, cancel: guardian.cancel, dismiss: guardian.dismiss, refreshGrants: guardian.refreshGrants,
  }),
  useSupervision: () => ({
    supervised: computed(() => supervision.supervised.value),
    severalGuardians: computed(() => supervision.several.value),
    guardianName: computed(() => supervision.name.value),
  }),
}))

const CLOUD = 'http://127.0.0.1:8787'
const proof: OrgProof = { domain: 'acme.example', verificationMethod: 'did:peer:4zQmOrg', created: '2026-10-12T00:00:00Z', jws: 'h..s' }
const verified: OrgCheck = { domain: 'acme.example', name: 'Acme Hiring', verified: true, problem: null }
const unverified: OrgCheck = { domain: 'acme.example', name: null, verified: false, problem: 'acme.example does not publish an organisation file (404)' }
const future = 1_950_000_000

function accessItem(id: string, org: OrgCheck = verified, created = 300): AccessRequestItem {
  return {
    directoryUrl: CLOUD,
    cloudOrgId: null,
    request: {
      id, audience: 'urn:alexandria:org:acme.example', nonce: 'n', organization: 'Totally Real Bank',
      subject_did: 'did:peer:4zQmMe', skill_ids: ['skill_big_o', 'skill_graphs'], purpose: 'Backend engineer shortlist',
      network_id: 'preprod', created_at: created, expires_at: future,
    },
    orgProof: proof,
    org,
    skills: [
      { skillId: 'skill_big_o', name: 'Big-O Analysis', hasEvidence: true, bloomLevel: 3, level: 4 },
      { skillId: 'skill_graphs', name: 'Graphs', hasEvidence: false, bloomLevel: null, level: null },
    ],
    records: null,
  }
}

/** An organisation asks for learning records from two courses, and no skills. */
function recordsItem(id: string): AccessRequestItem {
  const base = accessItem(id)
  return {
    ...base,
    request: {
      ...base.request,
      skill_ids: [],
      purpose: 'Mandatory safety training reporting',
      records: {
        course_ids: ['c-safety', 'c-forklift'],
        kinds: ['completion', 'interaction'],
        account: { home_page: 'https://hr.acme.example', name: 'E-1042' },
      },
    },
    skills: [],
    records: {
      courses: [{ id: 'c-safety', title: 'Warehouse safety' }, { id: 'c-forklift', title: 'Forklift basics' }],
      interactions_requested: true,
      pairwise_actor: 'z6MkPairwiseForAcme',
      real_did_actor: 'z6MkMe',
      proposed_account: { home_page: 'https://hr.acme.example', name: 'E-1042' },
    },
  }
}

function assessmentItem(org: OrgCheck = verified, created = 200): OrgCredentialRequest {
  return {
    directory_url: CLOUD,
    request: {
      id: 'cr-1', audience: 'a', nonce: 'n', organization: 'Acme', subject_did: 'did:peer:4zQmMe', skill_id: 'skill_big_o',
      network_id: 'preprod', taxonomy_digest: 'd', purpose: 'Screening', role_label: 'Backend engineer',
      require_new_assessment: true, created_at: created, expires_at: future,
    },
    orgProof: proof,
    org,
  }
}

function interviewItem(org: OrgCheck = verified, mode: OrgInterview['invite']['mode'] = 'video', created = 100): OrgInterview {
  return {
    directory_url: CLOUD,
    invite: {
      id: 'int-1', audience: 'a', nonce: 'n', organization: 'Acme', subject_did: 'did:peer:4zQmMe', role_label: 'Junior engineer',
      message: 'Let us talk.', mode, proposed_slots: [1_900_000_000, 1_900_100_000],
      meeting_url: mode === 'alexandria' ? null : 'https://meet.example/room', run_id: null, created_at: created, expires_at: future,
    },
    orgProof: proof,
    org,
  }
}

function offerItem(org: OrgCheck = verified): OrgOffer {
  return {
    directory_url: CLOUD,
    offer: {
      id: 'off-1', audience: 'a', nonce: 'n', organization: 'Acme', subject_did: 'did:peer:4zQmMe', interview_id: 'int-1',
      role_label: 'Junior engineer', terms: 'Full time, Bengaluru.', start_date: '2026-11-09', created_at: 50, expires_at: future,
    },
    orgProof: proof,
    org,
  }
}

interface Inbox {
  access?: AccessRequestItem[]
  assessments?: OrgCredentialRequest[]
  interviews?: OrgInterview[]
  offers?: OrgOffer[]
  history?: HiringRecord[]
  problems?: { directory: string; detail: string }[]
  credentials?: ShareableCredential[]
  device?: DeviceSupport
}

const shareable: ShareableCredential = {
  id: 'cred-1', issuer: 'did:peer:4zQmIssuer', issued_at: '2026-10-01T00:00:00Z',
  meets_policy: true, refusal_code: null, refusal: null,
}

function arm(inbox: Inbox) {
  const problems = inbox.problems ?? []
  mocks.invoke.mockImplementation(async (command: string) => {
    switch (command) {
      case 'org_access_requests': return { items: inbox.access ?? [], problems }
      case 'exchange_requests': return { items: inbox.assessments ?? [], problems }
      case 'hiring_interviews': return { items: inbox.interviews ?? [], problems }
      case 'hiring_offers': return { items: inbox.offers ?? [], problems }
      case 'hiring_history': return inbox.history ?? []
      case 'get_skill': return { skill: { name: 'Big-O Analysis' } }
      case 'org_grant': return supervision.supervised.value
        ? { outcome: 'asked', request: grantAsk('ar-asked') }
        : { outcome: 'granted', grant: { grantId: 'g-1', orgName: 'Acme Hiring', orgDomain: 'acme.example' } }
      case 'exchange_credentials': return inbox.credentials ?? [shareable]
      case 'integrity_device_support':
        if (inbox.device) return inbox.device
        throw new Error(command)
      case 'exchange_preview': return { type: ['VerifiablePresentation'] }
      case 'hiring_interview_respond':
      case 'hiring_offer_respond': return { received: true, status: 'accepted' }
      default: throw new Error(command)
    }
  })
}

/** A grant request a supervised learner made about access request `accessId`. */
function grantAsk(accessId: string, over: Partial<GuardianGrantRequest> = {}): GuardianGrantRequest {
  return {
    id: `ask-${accessId}`, change: 'grant', access_request_id: accessId, grant_id: null,
    payload: {
      organisation: 'Acme Hiring', domain: 'acme.example', purpose: 'Backend engineer shortlist',
      skills: [{ name: 'Big-O Analysis', bloom_level: 'apply' }], keep_in_sync: true,
      records: { course_titles: ['Warehouse safety'], include_interactions: true, identifier: 'pairwise', proposed_home_page: null },
    },
    status: 'pending', decided_by_name: null, note: null, requested_at: '2026-12-04T10:00:00Z',
    expires_at: '2026-12-11T09:00:00Z', decided_at: null, state: 'waiting', last_error: null, ...over,
  }
}

const button = (wrapper: ReturnType<typeof mount>, text: string) =>
  wrapper.findAll('button').find((b) => b.text() === text)!

beforeEach(() => {
  mocks.invoke.mockReset()
  mocks.push.mockReset()
  guardian.cancel.mockReset().mockResolvedValue(undefined)
  guardian.dismiss.mockReset().mockResolvedValue(undefined)
  guardian.refreshGrants.mockReset().mockImplementation(async () => grantRequests.value)
  supervision.supervised.value = false
  supervision.several.value = false
  supervision.name.value = null
  grantRequests.value = []
})
afterEach(() => { vi.useRealTimers() })

describe('OrgRequests', () => {
  it('merges access and assessment requests into one inbox, newest first, and leaves invitations and offers to the Interviews page', async () => {
    arm({ access: [accessItem('ar-1')], assessments: [assessmentItem()], interviews: [interviewItem()], offers: [offerItem()] })
    const wrapper = mount(OrgRequests); await flushPromises()
    const kinds = wrapper.findAll('article').map((a) => a.attributes('data-testid'))
    expect(kinds).toEqual(['request-access', 'request-assessment'])
    const asked = mocks.invoke.mock.calls.map((c) => c[0])
    for (const command of ['hiring_interviews', 'hiring_offers', 'hiring_history']) expect(asked).not.toContain(command)
    expect(wrapper.find('[data-testid=upcoming]').exists()).toBe(false)
    expect(wrapper.find('[data-testid=history]').exists()).toBe(false)
    expect(wrapper.text()).toContain('Acme Hiring')
    expect(wrapper.text()).toContain('organisations.badge.verified')
  })

  it('shows the panel disclosure before signing and passes the displayed duration', async () => {
    const item = accessItem('panel')
    item.grantTerms = { days: 14, authority: 'hiring_panel' }
    arm({ access: [item] })
    const wrapper = mount(OrgRequests); await flushPromises()
    expect(wrapper.get('[data-testid=grant-terms]').text()).toContain('organisations.requests.access.panelTerms')
    expect(mocks.invoke.mock.calls.some(([name]) => name === 'org_grant')).toBe(false)
    await button(wrapper, 'organisations.requests.access.share').trigger('click'); await flushPromises()
    expect(mocks.invoke).toHaveBeenCalledWith('org_grant', expect.objectContaining({ grantTerms: item.grantTerms }))
  })

  it('pre-ticks skills with evidence and shares exactly those, once or kept in sync', async () => {
    const item = accessItem('ar-2')
    arm({ access: [item] })
    const wrapper = mount(OrgRequests); await flushPromises()
    const boxes = wrapper.findAll('[data-testid=request-access] input[type=checkbox]')
    expect((boxes[0]!.element as HTMLInputElement).checked).toBe(true)
    expect(boxes[1]!.attributes('disabled')).toBeDefined()
    expect(wrapper.text()).toContain('organisations.requests.access.noEvidence')

    await button(wrapper, 'organisations.requests.access.share').trigger('click'); await flushPromises()
    expect(mocks.invoke).toHaveBeenCalledWith('org_grant', {
      directoryUrl: CLOUD, request: item.request, orgProof: proof, skillIds: ['skill_big_o'], sync: false, records: null,
    })
    expect(wrapper.emitted('shared')).toHaveLength(1)
    // Both panels refresh: this one asks again.
    expect(mocks.invoke.mock.calls.filter((c) => c[0] === 'org_access_requests')).toHaveLength(2)

    await button(wrapper, 'organisations.requests.access.shareSync').trigger('click'); await flushPromises()
    expect(mocks.invoke).toHaveBeenCalledWith('org_grant', expect.objectContaining({ sync: true, orgProof: proof }))
  })

  it('answers a record share through the same grant, narrowed, with no extra step', async () => {
    const item = recordsItem('ar-rec')
    arm({ access: [item] })
    const wrapper = mount(OrgRequests); await flushPromises()
    const consent = wrapper.find('[data-testid=request-access] [data-testid=record-consent]')
    expect(consent.exists()).toBe(true)
    expect(consent.text()).toContain('Warehouse safety')
    expect(consent.text()).toContain('organisations.records.share.undoStops')
    // No skills were asked for, so there is nothing to tick and no skill buttons.
    expect(wrapper.text()).not.toContain('organisations.requests.access.skillsHeading')
    expect(wrapper.text()).not.toContain('organisations.requests.access.shareSync')

    // One course only, responses left off, the organisation's proposed account.
    await consent.find('[data-testid=consent-course-c-forklift]').setValue(false)
    await consent.find('[data-testid=consent-identifier-proposed]').setValue(true)
    expect(consent.find('[data-testid=consent-actor]').text()).toBe('E-1042')
    await consent.find('[data-testid=consent-approve]').trigger('click'); await flushPromises()

    const grantCalls = mocks.invoke.mock.calls.filter((c) => c[0] === 'org_grant')
    expect(grantCalls).toEqual([[
      'org_grant',
      {
        directoryUrl: CLOUD, request: item.request, orgProof: proof, skillIds: [], sync: false,
        records: { course_ids: ['c-safety'], include_interactions: false, identifier: 'proposed' },
      },
    ]])
    // An unsupervised profile: the same consent path as any grant, no guardian asked.
    expect(guardian.cancel).not.toHaveBeenCalled()
    expect(wrapper.text()).not.toContain('organisations.records.consent.askNote')
    expect(wrapper.emitted('shared')).toHaveLength(1)
  })

  it('on a supervised profile asks the guardian instead of sharing, for skills, records or both', async () => {
    supervision.supervised.value = true
    supervision.name.value = 'Priya'
    arm({ access: [accessItem('ar-sk'), recordsItem('ar-rec')] })
    const wrapper = mount(OrgRequests); await flushPromises()
    const [skills, records] = wrapper.findAll('[data-testid=request-access]')
    // Skills only: two ask buttons, and the note that the organisation is not told.
    expect(skills!.get('[data-testid=grant-share]').text()).toBe('organisations.requests.access.ask')
    expect(skills!.get('[data-testid=grant-share-sync]').text()).toBe('organisations.requests.access.askSync')
    expect(skills!.get('[data-testid=grant-ask-note]').text()).toBe('organisations.requests.access.askNote')
    // Records: the consent screen's button asks.
    expect(records!.get('[data-testid=record-consent]').text()).toContain('organisations.records.consent.askNote')

    await skills!.get('[data-testid=grant-share-sync]').trigger('click'); await flushPromises()
    expect(mocks.invoke).toHaveBeenCalledWith('org_grant', expect.objectContaining({ sync: true, skillIds: ['skill_big_o'] }))
    expect(wrapper.text()).toContain('organisations.requests.access.asked')
    expect(wrapper.emitted('shared')).toBeUndefined()
    expect(guardian.refreshGrants).toHaveBeenCalled()
  })

  it('words the ask for several guardians', async () => {
    supervision.supervised.value = true
    supervision.several.value = true
    arm({ access: [accessItem('ar-sk')] })
    const wrapper = mount(OrgRequests); await flushPromises()
    expect(wrapper.get('[data-testid=grant-share]').text()).toBe('organisations.requests.access.askSeveral')
    expect(wrapper.get('[data-testid=grant-ask-note]').text()).toBe('organisations.requests.access.askNoteSeveral')
  })

  it('tells a supervised learner with no guardian to link one', async () => {
    supervision.supervised.value = true
    arm({ access: [accessItem('ar-sk')] })
    const base = mocks.invoke.getMockImplementation()!
    mocks.invoke.mockImplementation(async (command: string, args?: Record<string, unknown>) => {
      // Tauri rejects with the command's error string.
      if (command === 'org_grant') return Promise.reject('no_guardian: link a guardian first')
      return base(command, args)
    })
    const wrapper = mount(OrgRequests); await flushPromises()
    await wrapper.get('[data-testid=grant-share]').trigger('click'); await flushPromises()
    expect(wrapper.get('[data-testid=request-access] [role=alert]').text()).toBe('organisations.requests.guardian.noGuardian')
  })

  it('shows a waiting request with what was chosen and lets the learner cancel it', async () => {
    supervision.supervised.value = true
    supervision.name.value = 'Priya'
    grantRequests.value = [grantAsk('ar-w')]
    arm({ access: [accessItem('ar-w')] })
    const wrapper = mount(OrgRequests); await flushPromises()
    const card = wrapper.get('[data-testid=request-access]')
    expect(card.get('[data-testid=grant-waiting]').text()).toContain('organisations.requests.guardian.waiting')
    expect(card.text()).toContain('organisations.requests.guardian.chose')
    expect(card.text()).toContain('Big-O Analysis')
    expect(card.text()).toContain('organisations.requests.guardian.choseSync')
    expect(card.text()).toContain('organisations.requests.guardian.choseRecords')
    expect(card.text()).toContain('organisations.requests.guardian.identifier.pairwise')
    expect(card.text()).toContain('organisations.requests.expires')
    // Nothing to answer while it waits.
    expect(card.find('[data-testid=grant-share]').exists()).toBe(false)
    expect(card.find('input[type=checkbox]').exists()).toBe(false)

    await card.get('[data-testid=grant-cancel]').trigger('click'); await flushPromises()
    expect(guardian.cancel).toHaveBeenCalledWith('ask-ar-w')
    expect(guardian.dismiss).toHaveBeenCalledWith('ask-ar-w')
  })

  it('returns a request the guardian did not allow to the inbox, with a notice until dismissed', async () => {
    supervision.supervised.value = true
    supervision.name.value = 'Priya'
    grantRequests.value = [grantAsk('ar-d', { status: 'declined', state: 'closed', decided_by_name: 'Priya' })]
    arm({ access: [accessItem('ar-d')] })
    const wrapper = mount(OrgRequests); await flushPromises()
    const card = wrapper.get('[data-testid=request-access]')
    const notice = card.get('[data-testid=grant-declined]')
    expect(notice.text()).toContain('organisations.requests.guardian.declined')
    // Unanswered: the learner can choose again and ask again.
    expect(card.get('[data-testid=grant-share]').text()).toBe('organisations.requests.access.ask')
    await notice.get('button').trigger('click'); await flushPromises()
    expect(guardian.dismiss).toHaveBeenCalledWith('ask-ar-d')
  })

  it('says when an allowed grant is on its way, and why it is not there yet', async () => {
    supervision.supervised.value = true
    grantRequests.value = [grantAsk('ar-a', { status: 'approved', state: 'allowed', decided_by_name: 'Priya', last_error: 'offline' })]
    arm({ access: [accessItem('ar-a')] })
    const wrapper = mount(OrgRequests); await flushPromises()
    const allowed = wrapper.get('[data-testid=grant-allowed]')
    expect(allowed.text()).toContain('organisations.requests.guardian.allowedSending')
    expect(allowed.text()).toContain('organisations.requests.guardian.allowedFailed')
  })

  it('leaves a notice for a request that expired, before or after the guardian allowed it', async () => {
    supervision.supervised.value = true
    grantRequests.value = [
      grantAsk('ar-e1', { status: 'expired', state: 'closed' }),
      grantAsk('ar-e2', { status: 'approved', state: 'lapsed', decided_by_name: 'Priya' }),
    ]
    arm({})
    const wrapper = mount(OrgRequests); await flushPromises()
    const cards = wrapper.findAll('[data-testid=grant-expired]')
    expect(cards.map((c) => c.text().includes('organisations.requests.guardian.expiredAfterAllow'))).toEqual([false, true])
    expect(cards[0]!.text()).toContain('organisations.requests.guardian.expired')
    expect(wrapper.text()).not.toContain('organisations.requests.empty')
    await cards[1]!.get('button').trigger('click'); await flushPromises()
    expect(guardian.dismiss).toHaveBeenCalledWith('ask-ar-e2')
  })

  it('cannot share once nothing is ticked', async () => {
    arm({ access: [accessItem('ar-3')] })
    const wrapper = mount(OrgRequests); await flushPromises()
    await wrapper.find('[data-testid=request-access] input[type=checkbox]').trigger('change')
    expect(button(wrapper, 'organisations.requests.access.share').attributes('disabled')).toBeDefined()
  })

  it('disables every answer to an unverified sender and never shows its claimed name', async () => {
    arm({
      access: [accessItem('ar-4', unverified)], assessments: [assessmentItem(unverified)],
    })
    const wrapper = mount(OrgRequests); await flushPromises()
    expect(wrapper.findAll('[data-testid=org-badge-unverified]')).toHaveLength(2)
    expect(wrapper.text()).toContain('organisations.badge.unverified')
    expect(wrapper.text()).not.toContain('Totally Real Bank')
    for (const label of [
      'organisations.requests.access.share', 'organisations.requests.access.shareSync',
      'organisations.requests.assessment.assess', 'organisations.requests.assessment.choose',
    ]) {
      expect(button(wrapper, label).attributes('disabled'), label).toBeDefined()
    }
    // Hiding locally is not an answer, so it stays available.
    expect(button(wrapper, 'organisations.requests.access.notNow').attributes('disabled')).toBeUndefined()
  })

  it('previews a credential share with the organisation proof and sends it to the same Cloud', async () => {
    const item = assessmentItem()
    arm({ assessments: [item] })
    const wrapper = mount(OrgRequests); await flushPromises()
    expect(wrapper.text()).toContain('organisations.requests.assessment.skill')
    expect(mocks.invoke).toHaveBeenCalledWith('get_skill', { skillId: 'skill_big_o' })

    await button(wrapper, 'organisations.requests.assessment.choose').trigger('click'); await flushPromises()
    await wrapper.find('[data-testid=credential-picker] select').setValue('cred-1')
    await button(wrapper, 'organisations.requests.assessment.preview').trigger('click'); await flushPromises()
    expect(mocks.invoke).toHaveBeenCalledWith('exchange_preview', { request: item.request, orgProof: proof, credentialId: 'cred-1' })
    expect(wrapper.text()).toContain('organisations.requests.assessment.disclosure')
  })

  it('lists the request policy in plain words and says when this device has no camera', async () => {
    const item = assessmentItem()
    item.request.issuance_policy = {
      require_clean: true, min_integrity: 0.8, max_critical: 0, max_warning: 2,
      required_assurance_level: 'local', min_trust_profile: 'full', min_verification_rung: 'process', probe_policy: 'reseed',
    }
    arm({ assessments: [item], device: { platform_attestation: false, companion_phone: true, android_attestation: false, verified_device: false } })
    const enumerateDevices = vi.fn().mockResolvedValue([{ kind: 'audioinput' }])
    vi.stubGlobal('navigator', { mediaDevices: { enumerateDevices } })
    try {
      const wrapper = mount(OrgRequests); await flushPromises()
      const policy = wrapper.find('[data-testid=request-policy]')
      expect(policy.findAll('li').map((li) => li.attributes('data-testid'))).toEqual([
        'requirement-passMark', 'requirement-clean', 'requirement-minIntegrity', 'requirement-maxCritical', 'requirement-maxWarning',
        'requirement-assurance', 'requirement-floor', 'requirement-rung', 'requirement-probes',
      ])
      expect(policy.find('[data-testid=requirement-maxCritical]').text()).toBe('organisations.requests.assessment.policy.noCritical')
      expect(policy.find('[data-testid=floor-blocker-camera]').exists()).toBe(true)
      // Desktop: a paired phone does not lend the desktop its attestation.
      expect(policy.find('[data-testid=floor-blocker-attestation]').text()).toBe('organisations.requests.assessment.policy.noAttestation')
    } finally {
      vi.unstubAllGlobals()
    }
  })

  it('says a request requiring a verified device is taken on an iPhone, not this computer', async () => {
    const item = assessmentItem()
    item.request.issuance_policy = { required_assurance_level: 'device_attested' }
    arm({ assessments: [item], device: { platform_attestation: false, companion_phone: true, android_attestation: false, verified_device: false } })
    const wrapper = mount(OrgRequests); await flushPromises()
    const policy = wrapper.find('[data-testid=request-policy]')
    expect(policy.find('[data-testid=requirement-assurance]').text()).toBe('organisations.requests.assessment.policy.assuranceAttested')
    expect(policy.find('[data-testid=verified-device-blocker]').text()).toBe('organisations.requests.assessment.policy.verifiedDevice.iphone')
  })

  it('says below a required live rung that a second device or person is not ruled out', async () => {
    const line = 'Whether a second device or person helped: not ruled out. Only a live segment, where a person asks unscripted questions, rules it out.'
    const probed = assessmentItem()
    probed.request.issuance_policy = { min_verification_rung: 'probed' }
    arm({ assessments: [probed] })
    let wrapper = mount(OrgRequests); await flushPromises()
    expect(wrapper.find('[data-testid=request-policy] [data-testid=second-device]').text()).toBe(line)

    const live = assessmentItem()
    live.request.issuance_policy = { min_verification_rung: 'live' }
    arm({ assessments: [live] })
    wrapper = mount(OrgRequests); await flushPromises()
    expect(wrapper.find('[data-testid=request-policy] [data-testid=second-device]').exists()).toBe(false)
  })

  it('shows no requirements for a request without a policy and never asks about the device', async () => {
    arm({ assessments: [assessmentItem()] })
    const wrapper = mount(OrgRequests); await flushPromises()
    expect(wrapper.find('[data-testid=request-policy]').exists()).toBe(false)
    expect(mocks.invoke.mock.calls.map((c) => c[0])).not.toContain('integrity_device_support')
  })

  it('marks a credential the policy would refuse, with the reason, and still lets it be previewed', async () => {
    const item = assessmentItem()
    item.request.issuance_policy = { min_trust_profile: 'camera' }
    arm({
      assessments: [item],
      credentials: [
        { ...shareable, id: 'cred-core', meets_policy: false, refusal_code: 'trust_profile_below_floor', refusal: "issuance policy: trust profile 'core' does not meet the 'camera' floor" },
        { ...shareable, id: 'cred-camera' },
      ],
    })
    const wrapper = mount(OrgRequests); await flushPromises()
    await button(wrapper, 'organisations.requests.assessment.choose').trigger('click'); await flushPromises()
    const refused = wrapper.find('[data-testid=credential-refused]')
    expect(refused.attributes('value')).toBe('cred-core')
    expect(refused.text()).toContain('organisations.requests.assessment.refusedOption')
    expect(wrapper.find('[data-testid=credential-meets]').attributes('value')).toBe('cred-camera')

    await wrapper.find('[data-testid=credential-picker] select').setValue('cred-core')
    expect(wrapper.find('[data-testid=credential-refused-note]').text()).toBe('organisations.requests.assessment.refusedNote')
    await button(wrapper, 'organisations.requests.assessment.preview').trigger('click'); await flushPromises()
    expect(mocks.invoke).toHaveBeenCalledWith('exchange_preview', { request: item.request, orgProof: proof, credentialId: 'cred-core' })

    await wrapper.find('[data-testid=credential-picker] select').setValue('cred-camera')
    expect(wrapper.find('[data-testid=credential-refused-note]').exists()).toBe(false)
    expect(wrapper.find('[data-testid=credential-meets-note]').exists()).toBe(true)
  })

  it('opens the requested assessment with the request and Cloud in the query', async () => {
    arm({ assessments: [assessmentItem()] })
    const wrapper = mount(OrgRequests); await flushPromises()
    await button(wrapper, 'organisations.requests.assessment.assess').trigger('click')
    expect(mocks.push).toHaveBeenCalledWith({ path: '/assessment/skill_big_o', query: { request: 'cr-1', directory: CLOUD } })
  })

  it('shows each problem once, even when every call reports it', async () => {
    arm({ problems: [{ directory: 'Alexandria Cloud', detail: 'offline' }] })
    const wrapper = mount(OrgRequests); await flushPromises()
    expect(wrapper.findAll('[data-testid=request-problems] [role=alert]').map((p) => p.text())).toEqual(['offline'])
    expect(wrapper.text()).toContain('organisations.requests.empty')
  })

  it('hides a request with "Not now" without telling anyone, for the rest of the session', async () => {
    arm({ access: [accessItem('ar-not-now')] })
    const wrapper = mount(OrgRequests); await flushPromises()
    await button(wrapper, 'organisations.requests.access.notNow').trigger('click')
    expect(wrapper.find('[data-testid=request-access]').exists()).toBe(false)
    expect(mocks.invoke.mock.calls.map((c) => c[0])).not.toContain('org_grant')
    wrapper.unmount()
    const again = mount(OrgRequests); await flushPromises()
    expect(again.find('[data-testid=request-access]').exists()).toBe(false)
  })
})
