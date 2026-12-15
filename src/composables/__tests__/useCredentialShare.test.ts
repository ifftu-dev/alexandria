import { beforeEach, describe, expect, it, vi } from 'vitest'
import type {
  CredentialShare,
  CredentialTrustView,
  OrganisationBacking,
  VerifiableCredential,
  VerificationPendingReason,
  VerificationResult,
} from '@/types'
import type { ShareCandidate, ShareEnvironment } from '../useCredentialShare'

const mocks = vi.hoisted(() => ({
  invoke: vi.fn<(command: string, args?: Record<string, unknown>) => Promise<unknown>>(),
  session: 'session-1' as string | null,
}))

vi.mock('../useLocalApi', () => ({ useLocalApi: () => ({ invoke: mocks.invoke }) }))
vi.mock('../profileSession', () => ({
  getProfileSessionToken: () => mocks.session,
}))

const NOW = '2026-12-01T10:00:00Z'
const STATUS_DATE = '2026-11-12T08:00:00Z'
const ISSUER = 'did:peer:4zQmissuer'
const LEARNER = 'did:peer:4zQmlearner'
const NOT_SUPPLIED = { outcome: 'not_supplied' } as const

function credential(id: string, { withStatus = true, issuer = ISSUER } = {}): VerifiableCredential {
  return {
    '@context': ['https://www.w3.org/ns/credentials/v2'],
    id,
    type: ['VerifiableCredential', 'FormalCredential'],
    issuer,
    validFrom: '2026-11-01T00:00:00Z',
    credentialSubject: { id: LEARNER, skillId: 'rust', level: 4, score: 0.9 },
    credentialStatus: withStatus
      ? { id: 'urn:list#1', type: 'BitstringStatusListEntry', statusPurpose: 'revocation', statusListIndex: '1', statusListCredential: 'urn:list' }
      : null,
    proof: [
      { type: 'DataIntegrityProof', cryptosuite: 'eddsa-jcs-2022', created: NOW, verificationMethod: `${issuer}#k`, proofPurpose: 'assertionMethod', proofValue: 'z' },
      { type: 'DataIntegrityProof', cryptosuite: 'mldsa65-jcs-2024', created: NOW, verificationMethod: `${issuer}#ukSR`, proofPurpose: 'assertionMethod', proofValue: 'u' },
    ],
  } as VerifiableCredential
}

function candidate(id: string, name: string, issuer = 'Alice', vc = credential(id)): ShareCandidate {
  return { id, name, issuer, credential: vc }
}

function result(over: Partial<VerificationResult> = {}): VerificationResult {
  return {
    credentialId: 'urn:uuid:a',
    validSignature: true,
    issuerResolved: true,
    revoked: false,
    statusValid: true,
    expired: false,
    subjectBound: true,
    integrityAnchored: false,
    suspended: false,
    superseded: false,
    verificationTime: NOW,
    statusValidFrom: STATUS_DATE,
    pendingReasons: [],
    attestation: NOT_SUPPLIED,
    verifiedAssuranceLevel: 'local',
    acceptanceDecision: 'accept',
    ...over,
  } as VerificationResult
}

function pendingResult(reasons: VerificationPendingReason[]): VerificationResult {
  return result({ acceptanceDecision: 'pending', statusValidFrom: undefined, pendingReasons: reasons })
}

// The trust views below are what `credentials::trust::trust_view` serialises.

/**
 * Signed by another key. `provenance()` reads self-reported unless the
 * organisation is verified, and `trust` carries the organisation only when
 * one was judged.
 */
function issuerSigned(organisation: OrganisationBacking | null = null): CredentialTrustView {
  return {
    trust: {
      state: 'verified_issuer_signed',
      issuer: ISSUER,
      attestation: NOT_SUPPLIED,
      ...(organisation ? { organisation } : {}),
    },
    provenance: organisation?.outcome === 'verified'
      ? { kind: 'organisation', name: organisation.name, domain: organisation.domain }
      : { kind: 'self_reported', attestation: NOT_SUPPLIED },
    issuer: ISSUER,
    organisation,
    suspension: { state: 'not_suspended' },
    coverage_statement: null,
  }
}

/** The issuer is the holder: no issuer and no organisation are stated. */
function selfClaim(): CredentialTrustView {
  return {
    trust: { state: 'verified_self_claim', endorsement: NOT_SUPPLIED, attestation: NOT_SUPPLIED },
    provenance: { kind: 'self_reported', attestation: NOT_SUPPLIED },
    issuer: null,
    organisation: null,
    suspension: { state: 'not_suspended' },
    coverage_statement: null,
  }
}

/** Pending or invalid: no provenance, issuer or organisation are stated. */
function unsettled(trust: CredentialTrustView['trust']): CredentialTrustView {
  return {
    trust,
    provenance: null,
    issuer: null,
    organisation: null,
    suspension: { state: 'unknown', reason: 'suspension_list_missing' },
    coverage_statement: null,
  }
}

function pendingView(reasons: VerificationPendingReason[]): CredentialTrustView {
  return unsettled({ state: 'pending', reasons })
}

function share(over: Partial<CredentialShare> = {}, preview: Partial<CredentialShare['preview']> = {}): CredentialShare {
  return {
    share_file: '{"format_version":"alexandria-credential-bundle/2.0"}',
    link: null,
    link_withheld: { reason: 'no_verify_page' },
    preview: { result: result(), trust: issuerSigned(), issuer_status_missing: false, ...preview },
    ...over,
  }
}

function deferred<T>() {
  let resolve!: (value: T) => void
  const promise = new Promise<T>(res => { resolve = res })
  return { promise, resolve }
}

function environment(over: Partial<ShareEnvironment> = {}): ShareEnvironment {
  return {
    mobile: false,
    navigator: { clipboard: { writeText: vi.fn(async () => undefined) } },
    download: vi.fn(),
    ...over,
  }
}

async function fresh(env: ShareEnvironment = environment()) {
  vi.resetModules()
  const module = await import('../useCredentialShare')
  return { flow: module.useCredentialShare(env), env }
}

function ready<T extends { kind: string }>(state: T): Extract<T, { kind: 'ready' }> {
  if (state.kind !== 'ready') throw new Error(`preview is ${state.kind}`)
  return state as Extract<T, { kind: 'ready' }>
}

const rust = candidate('urn:uuid:a', 'Rust · Level 4', 'Acme Academy')
const speaking = candidate('urn:uuid:b', 'Public speaking', 'Self')
const statistics = candidate('urn:uuid:c', 'Statistics', 'Acme Academy')
const rows = [rust, speaking, statistics]

function defaultInvoke(sharePayload: CredentialShare = share()) {
  return async (command: string) => {
    if (command === 'share_credential') return sharePayload
    if (command === 'check_credential_disclosure') return undefined
    if (command === 'record_credential_disclosure') {
      return [
        {
          id: 'evt-1',
          credential_id: 'urn:uuid:a',
          kind: 'share_file_exported',
          audience: null,
          revealed_fields: [],
          shared_at: NOW,
        },
      ]
    }
    return undefined
  }
}

beforeEach(() => {
  mocks.session = 'session-1'
  mocks.invoke.mockReset().mockImplementation(defaultInvoke())
})

describe('choosing the credential', () => {
  it('starts on the list when nothing is preselected and shares nothing yet', async () => {
    const { flow } = await fresh()
    flow.open(rows)

    expect(flow.step.value).toBe('choose')
    expect(flow.chosen.value).toBeNull()
    expect(mocks.invoke).not.toHaveBeenCalled()
  })

  it('opens on the credential chosen from the detail view', async () => {
    const { flow } = await fresh()
    await flow.open(rows, 'urn:uuid:b')

    expect(flow.step.value).toBe('preview')
    expect(flow.chosen.value?.id).toBe('urn:uuid:b')
    expect(mocks.invoke).toHaveBeenCalledWith('share_credential', { credentialId: 'urn:uuid:b' })
  })

  it('searches the list by name and issuer line', async () => {
    const { flow } = await fresh()
    flow.open(rows)

    flow.query.value = 'acme'
    expect(flow.filtered.value.map(r => r.id)).toEqual(['urn:uuid:a', 'urn:uuid:c'])
    flow.query.value = 'SPEAK'
    expect(flow.filtered.value.map(r => r.id)).toEqual(['urn:uuid:b'])
  })

  it('shares exactly the credential chosen', async () => {
    const { flow } = await fresh()
    flow.open(rows)
    await flow.choose(statistics)

    expect(mocks.invoke).toHaveBeenCalledTimes(1)
    expect(mocks.invoke).toHaveBeenCalledWith('share_credential', { credentialId: 'urn:uuid:c' })
    expect(flow.chosen.value?.id).toBe('urn:uuid:c')
  })

  it('keeps the newest choice when an earlier share answers late', async () => {
    const first = deferred<CredentialShare>()
    mocks.invoke.mockImplementationOnce(() => first.promise)
    const { flow } = await fresh()
    flow.open(rows)

    const slow = flow.choose(rust)
    flow.back()
    await flow.choose(speaking)
    first.resolve(share({ share_file: 'stale' }))
    await slow

    expect(flow.chosen.value?.id).toBe('urn:uuid:b')
    expect(flow.share.value?.share_file).not.toBe('stale')
  })
})

describe('the preview', () => {
  it('is loading until the share arrives', async () => {
    const pending = deferred<CredentialShare>()
    mocks.invoke.mockImplementationOnce(() => pending.promise)
    const { flow } = await fresh()
    flow.open(rows)

    const done = flow.choose(rust)
    expect(flow.preview.value).toEqual({ kind: 'loading' })
    pending.resolve(share())
    await done
    expect(flow.preview.value.kind).toBe('ready')
  })

  it('reads Valid with the organisation that stands behind it and the status date', async () => {
    mocks.invoke.mockResolvedValue(share({}, {
      trust: issuerSigned({ outcome: 'verified', name: 'Acme', domain: 'acme.example' }),
    }))
    const { flow } = await fresh()
    await flow.open(rows, 'urn:uuid:a')

    const preview = ready(flow.preview.value)
    expect(preview.verdict).toBe('valid')
    expect(preview.statusDate).toBe(STATUS_DATE)
    expect(preview.who).toEqual({
      tone: 'success',
      lines: [{ key: 'credentials.detail.trustProvenance.organisation', params: { name: 'Acme', domain: 'acme.example' } }],
    })
  })

  it('says only who signed a credential from another key that names no organisation', async () => {
    const { flow } = await fresh()
    await flow.open(rows, 'urn:uuid:a')

    expect(ready(flow.preview.value).who).toEqual({
      tone: 'neutral',
      lines: [{ key: 'credentials.detail.trustProvenance.signedBy', params: { issuer: ISSUER } }],
    })
  })

  it('says the organisation does not stand behind it when its domain no longer lists the key', async () => {
    mocks.invoke.mockResolvedValue(share({}, { trust: issuerSigned({ outcome: 'key_not_listed' }) }))
    const { flow } = await fresh()
    await flow.open(rows, 'urn:uuid:a')

    expect(ready(flow.preview.value).who).toEqual({
      tone: 'neutral',
      lines: [
        { key: 'credentials.detail.trustProvenance.signedBy', params: { issuer: ISSUER } },
        { key: 'credentials.detail.trustProvenance.keyNotListed' },
      ],
    })
  })

  it("says the organisation could not be checked when its domain record wasn't read", async () => {
    mocks.invoke.mockResolvedValue(share({}, { trust: issuerSigned({ outcome: 'descriptor_not_supplied' }) }))
    const { flow } = await fresh()
    await flow.open(rows, 'urn:uuid:a')

    expect(ready(flow.preview.value).who?.lines.map(l => l.key)).toEqual([
      'credentials.detail.trustProvenance.signedBy',
      'credentials.detail.trustProvenance.organisationUnchecked',
    ])
  })

  it('marks a self-claim self-reported in the caution tone without changing the verdict', async () => {
    const own = candidate('urn:uuid:own', 'Rust · Level 4', 'You', credential('urn:uuid:own', { issuer: LEARNER }))
    mocks.invoke.mockResolvedValue(share({}, { trust: selfClaim() }))
    const { flow } = await fresh()
    await flow.open([own], 'urn:uuid:own')

    const preview = ready(flow.preview.value)
    expect(preview.verdict).toBe('valid')
    expect(preview.who?.tone).toBe('caution')
    expect(preview.who?.lines.map(l => l.key)).toEqual([
      'credentials.detail.trustProvenance.selfReported',
      'credentials.detail.trustProvenance.selfReportedBody',
    ])
  })

  it('keeps the device-attested line', async () => {
    mocks.invoke.mockResolvedValue(share({}, {
      trust: { ...issuerSigned(), provenance: { kind: 'device_attested', platform: 'ios' } },
    }))
    const { flow } = await fresh()
    await flow.open(rows, 'urn:uuid:a')

    expect(ready(flow.preview.value).who).toEqual({
      tone: 'primary',
      lines: [
        { key: 'credentials.detail.trustProvenance.deviceAttested' },
        { key: 'credentials.detail.trustProvenance.signedBy', params: { issuer: ISSUER } },
      ],
    })
  })

  it('says a credential that names no status list cannot be revoked', async () => {
    mocks.invoke.mockResolvedValue(share({}, { result: result({ statusValidFrom: undefined }) }))
    const { flow } = await fresh()
    const bare = { ...rust, credential: credential('urn:uuid:a', { withStatus: false }) }
    flow.open([bare])
    await flow.choose(bare)

    const preview = ready(flow.preview.value)
    expect(preview.statusDate).toBeNull()
    expect(preview.namesNoStatusList).toBe(true)
  })

  it('reads Not valid with the worst reason first', async () => {
    mocks.invoke.mockResolvedValue(share({}, {
      result: result({ acceptanceDecision: 'reject', expired: true, revoked: true }),
      trust: unsettled({ state: 'invalid', reasons: ['expired', 'revoked'] }),
    }))
    const { flow } = await fresh()
    await flow.open(rows, 'urn:uuid:a')

    const preview = ready(flow.preview.value)
    expect(preview.verdict).toBe('not_valid')
    expect(preview.reason).toBe('revoked')
    expect(preview.who).toBeNull()
    expect(preview.nextStep).toBeNull()
  })

  it("reads Can't confirm yet, names the signer from the credential and says the issuer's status has not arrived", async () => {
    const reasons: VerificationPendingReason[] = ['status_list_missing', 'suspension_list_missing']
    mocks.invoke.mockResolvedValue(share({}, {
      result: pendingResult(reasons),
      trust: pendingView(reasons),
      issuer_status_missing: true,
    }))
    const { flow } = await fresh()
    await flow.open(rows, 'urn:uuid:a')

    const preview = ready(flow.preview.value)
    expect(preview.verdict).toBe('cant_confirm')
    expect(preview.issuerStatusMissing).toBe(true)
    expect(preview.pendingReasons).toEqual(reasons)
    expect(preview.statusDate).toBeNull()
    expect(preview.namesNoStatusList).toBe(false)
    expect(preview.who).toEqual({
      tone: 'neutral',
      lines: [{ key: 'credentials.detail.trustProvenance.signedBy', params: { issuer: ISSUER } }],
    })
    expect(preview.nextStep).toEqual({ key: 'credentials.share.issuerStatusMissing' })
  })

  it('reads a pending self-claim as self-reported, from the credential', async () => {
    const own = candidate('urn:uuid:own', 'Rust · Level 4', 'You', credential('urn:uuid:own', { issuer: LEARNER }))
    mocks.invoke.mockResolvedValue(share({}, {
      result: pendingResult(['status_list_missing']),
      trust: pendingView(['status_list_missing']),
      issuer_status_missing: true,
    }))
    const { flow } = await fresh()
    await flow.open([own], 'urn:uuid:own')

    expect(ready(flow.preview.value).who?.tone).toBe('caution')
  })

  it('names unprovable status information and says to share again later', async () => {
    mocks.invoke.mockResolvedValue(share({}, {
      result: pendingResult(['status_list_unavailable']),
      trust: pendingView(['status_list_unavailable']),
    }))
    const { flow } = await fresh()
    await flow.open(rows, 'urn:uuid:a')

    const preview = ready(flow.preview.value)
    expect(preview.issuerStatusMissing).toBe(false)
    expect(preview.nextStep).toEqual({ key: 'credentials.share.next.listUnavailable' })
  })

  it('says the issuer cannot be identified before anything else', async () => {
    const reasons: VerificationPendingReason[] = ['status_list_unavailable', 'issuer_key_missing']
    mocks.invoke.mockResolvedValue(share({}, { result: pendingResult(reasons), trust: pendingView(reasons) }))
    const { flow } = await fresh()
    await flow.open(rows, 'urn:uuid:a')

    expect(ready(flow.preview.value).nextStep).toEqual({ key: 'credentials.share.next.issuerKey' })
  })

  it('names what else is missing when a missing list is not the only reason', async () => {
    const reasons: VerificationPendingReason[] = ['status_list_missing', 'integrity_anchor_unavailable']
    mocks.invoke.mockResolvedValue(share({}, { result: pendingResult(reasons), trust: pendingView(reasons) }))
    const { flow } = await fresh()
    await flow.open(rows, 'urn:uuid:a')

    const preview = ready(flow.preview.value)
    expect(preview.issuerStatusMissing).toBe(false)
    expect(preview.nextStep).toEqual({
      key: 'credentials.share.next.other',
      keyParams: { what: 'credentials.detail.trustPending.anchorUnavailable' },
    })
  })

  it("gives every Can't confirm yet a next step", async () => {
    const all: VerificationPendingReason[] = [
      'issuer_key_missing', 'issuer_key_unavailable', 'status_list_missing', 'status_list_unavailable',
      'suspension_list_missing', 'suspension_list_unavailable', 'supersession_state_unavailable',
      'integrity_anchor_unavailable',
    ]
    for (const reason of all) {
      mocks.invoke.mockResolvedValue(share({}, { result: pendingResult([reason]), trust: pendingView([reason]) }))
      const { flow } = await fresh()
      await flow.open(rows, 'urn:uuid:a')
      expect(ready(flow.preview.value).nextStep, reason).toBeTruthy()
    }
  })

  it('shows the error when the share fails', async () => {
    mocks.invoke.mockRejectedValue(new Error('credential not found'))
    const { flow } = await fresh()
    await flow.open(rows, 'urn:uuid:a')

    expect(flow.preview.value).toEqual({ kind: 'error', message: 'credential not found' })
  })
})

describe('sending it', () => {
  it('offers the file only, saying links are not on this network yet, when no verify page is set', async () => {
    const { flow, env } = await fresh()
    await flow.open(rows, 'urn:uuid:a')

    expect(flow.delivery.value).toEqual({ link: null, withheld: 'no_verify_page', sheet: false })
    expect(await flow.copyLink()).toBe(false)
    expect(env.navigator.clipboard?.writeText).not.toHaveBeenCalled()
  })

  it('offers the file only, saying the credential is too large, when the link is over the limit', async () => {
    mocks.invoke.mockResolvedValue(share({ link_withheld: { reason: 'too_long', length: 9_300, limit: 8_000 } }))
    const { flow } = await fresh()
    await flow.open(rows, 'urn:uuid:a')

    expect(flow.delivery.value).toEqual({ link: null, withheld: 'too_long', sheet: false })
  })

  it('copies the link when one is offered and records share_link_copied after confirmation', async () => {
    mocks.invoke.mockImplementation(
      defaultInvoke(share({ link: 'https://verify.example/#v1.abc', link_withheld: null })),
    )
    const { flow, env } = await fresh()
    await flow.open(rows, 'urn:uuid:a')

    // Preview alone never records a disclosure.
    expect(mocks.invoke).not.toHaveBeenCalledWith('record_credential_disclosure', expect.anything())

    expect(flow.delivery.value.link).toBe('https://verify.example/#v1.abc')
    expect(await flow.copyLink()).toBe(true)
    expect(mocks.invoke).toHaveBeenCalledWith('check_credential_disclosure', {
      req: { credential_ids: ['urn:uuid:a'], kind: 'share_link_copied', includes_link: false },
    })
    expect(env.navigator.clipboard?.writeText).toHaveBeenCalledWith('https://verify.example/#v1.abc')
    expect(mocks.invoke).toHaveBeenCalledWith('record_credential_disclosure', {
      req: { credential_ids: ['urn:uuid:a'], kind: 'share_link_copied' },
    })
    expect(flow.auditError.value).toBeNull()
  })

  it('saves the share file as JSON named after the credential and records share_file_exported', async () => {
    const { flow, env } = await fresh()
    await flow.open(rows, 'urn:uuid:a')

    expect(await flow.saveFile()).toBe(true)
    expect(mocks.invoke).toHaveBeenCalledWith('check_credential_disclosure', {
      req: { credential_ids: ['urn:uuid:a'], kind: 'share_file_exported', includes_link: false },
    })
    expect(env.download).toHaveBeenCalledWith(
      'rust-level-4-credential.json',
      '{"format_version":"alexandria-credential-bundle/2.0"}',
    )
    expect(mocks.invoke).toHaveBeenCalledWith('record_credential_disclosure', {
      req: { credential_ids: ['urn:uuid:a'], kind: 'share_file_exported' },
    })
  })

  it('uses the system share sheet on a phone whose web view offers it and records share_sheet_handoff', async () => {
    const shareSheet = vi.fn(async () => undefined)
    const env = environment({
      mobile: true,
      navigator: { share: shareSheet, canShare: () => true, clipboard: { writeText: vi.fn(async () => undefined) } },
    })
    mocks.invoke.mockImplementation(
      defaultInvoke(share({ link: 'https://verify.example/#v1.abc', link_withheld: null })),
    )
    const { flow } = await fresh(env)
    await flow.open(rows, 'urn:uuid:a')

    expect(flow.delivery.value.sheet).toBe(true)
    expect(await flow.shareSheet()).toBe(true)
    expect(mocks.invoke).toHaveBeenCalledWith('check_credential_disclosure', {
      req: { credential_ids: ['urn:uuid:a'], kind: 'share_sheet_handoff', includes_link: true },
    })
    const [data] = shareSheet.mock.calls[0] as unknown as [ShareData]
    expect(data.url).toBe('https://verify.example/#v1.abc')
    expect(data.files?.[0]?.name).toBe('rust-level-4-credential.json')
    expect(mocks.invoke).toHaveBeenCalledWith('record_credential_disclosure', {
      req: { credential_ids: ['urn:uuid:a'], kind: 'share_sheet_handoff' },
    })
  })

  it('keeps copy and save where the web view has no share sheet', async () => {
    const { flow } = await fresh(environment({ mobile: true }))
    await flow.open(rows, 'urn:uuid:a')

    expect(flow.delivery.value.sheet).toBe(false)
    expect(await flow.shareSheet()).toBe(false)
  })

  it('does not offer the share sheet on desktop', async () => {
    const env = environment({ navigator: { share: vi.fn(async () => undefined), canShare: () => true } })
    const { flow } = await fresh(env)
    await flow.open(rows, 'urn:uuid:a')

    expect(flow.delivery.value.sheet).toBe(false)
  })

  it('treats dismissing the share sheet as no error and records no disclosure', async () => {
    const dismissed = Object.assign(new Error('cancelled'), { name: 'AbortError' })
    const env = environment({
      mobile: true,
      navigator: { share: vi.fn(async () => { throw dismissed }), canShare: () => true },
    })
    const { flow } = await fresh(env)
    await flow.open(rows, 'urn:uuid:a')

    expect(await flow.shareSheet()).toBe(false)
    expect(flow.actionError.value).toBeNull()
    expect(mocks.invoke).not.toHaveBeenCalledWith('record_credential_disclosure', expect.anything())
  })

  it('records no disclosure when clipboard, download, or share sheet fails', async () => {
    const clipboardErr = new Error('clipboard denied')
    const env = environment({
      navigator: { clipboard: { writeText: vi.fn(async () => { throw clipboardErr }) } },
      download: vi.fn(() => { throw new Error('download blocked') }),
    })
    mocks.invoke.mockImplementation(
      defaultInvoke(share({ link: 'https://verify.example/#v1.abc', link_withheld: null })),
    )
    const { flow } = await fresh(env)
    await flow.open(rows, 'urn:uuid:a')

    expect(await flow.copyLink()).toBe(false)
    expect(flow.actionError.value).toEqual({ key: 'credentials.disclosure.copyFailed' })
    expect(await flow.saveFile()).toBe(false)
    expect(flow.actionError.value).toEqual({ key: 'credentials.disclosure.downloadFailed' })
    expect(mocks.invoke).not.toHaveBeenCalledWith('record_credential_disclosure', expect.anything())
  })

  it('rejects absent profile session before preparing or delivering', async () => {
    mocks.session = null
    const { flow } = await fresh()
    await flow.open(rows, 'urn:uuid:a')

    expect(mocks.invoke).not.toHaveBeenCalled()
    expect(flow.share.value).toBeNull()
    expect(flow.actionError.value).toEqual({ key: 'credentials.disclosure.sessionRequired' })
  })

  it('blocks delivery when latest privacy restrictions reject check_credential_disclosure', async () => {
    mocks.invoke.mockImplementation(async (command: string) => {
      if (command === 'share_credential') return share({ link: 'https://verify.example/#v1.abc', link_withheld: null })
      if (command === 'check_credential_disclosure') throw new Error('credential share links are turned off')
      return undefined
    })
    const { flow, env } = await fresh()
    await flow.open(rows, 'urn:uuid:a')

    expect(await flow.copyLink()).toBe(false)
    expect(env.navigator.clipboard?.writeText).not.toHaveBeenCalled()
    expect(mocks.invoke).not.toHaveBeenCalledWith('record_credential_disclosure', expect.anything())
    expect(flow.actionError.value).toEqual({ key: 'credentials.disclosure.deliveryBlocked' })
  })

  it('blocks delivery and clears prepared share when profile session changes before delivery', async () => {
    mocks.invoke.mockImplementation(
      defaultInvoke(share({ link: 'https://verify.example/#v1.abc', link_withheld: null })),
    )
    const { flow, env } = await fresh()
    await flow.open(rows, 'urn:uuid:a')

    mocks.session = 'session-2'
    expect(await flow.copyLink()).toBe(false)
    expect(env.navigator.clipboard?.writeText).not.toHaveBeenCalled()
    expect(mocks.invoke).not.toHaveBeenCalledWith('check_credential_disclosure', expect.anything())
    expect(mocks.invoke).not.toHaveBeenCalledWith('record_credential_disclosure', expect.anything())
    expect(flow.share.value).toBeNull()
    expect(flow.actionError.value).toEqual({ key: 'credentials.disclosure.sessionChanged' })
  })

  it('surfaces audit failure honestly when delivery succeeds but history recording fails', async () => {
    mocks.invoke.mockImplementation(async (command: string) => {
      if (command === 'share_credential') return share({ link: 'https://verify.example/#v1.abc', link_withheld: null })
      if (command === 'check_credential_disclosure') return undefined
      if (command === 'record_credential_disclosure') throw new Error('disclosure history malformed')
      return undefined
    })
    const { flow, env } = await fresh()
    await flow.open(rows, 'urn:uuid:a')

    expect(await flow.copyLink()).toBe(true)
    expect(env.navigator.clipboard?.writeText).toHaveBeenCalledWith('https://verify.example/#v1.abc')
    expect(flow.actionError.value).toBeNull()
    expect(flow.auditError.value).toEqual({ key: 'credentials.disclosure.auditFailed' })
  })

  it('refuses to record audit under a new profile if session switches immediately after delivery', async () => {
    const env = environment({
      navigator: {
        clipboard: {
          writeText: vi.fn(async () => {
            mocks.session = 'session-2'
          }),
        },
      },
    })
    mocks.invoke.mockImplementation(
      defaultInvoke(share({ link: 'https://verify.example/#v1.abc', link_withheld: null })),
    )
    const { flow } = await fresh(env)
    await flow.open(rows, 'urn:uuid:a')

    expect(await flow.copyLink()).toBe(true)
    expect(mocks.invoke).not.toHaveBeenCalledWith('record_credential_disclosure', expect.anything())
    expect(flow.auditError.value).toEqual({
      key: 'credentials.disclosure.auditRecordFailed',
      keyParams: { error: 'credentials.disclosure.sessionChanged' },
    })
  })

  it('does not attribute a pending delivery to a replacement profile session or touch its UI', async () => {
    const pendingShare = deferred<void>()
    const shareFn = vi.fn(() => pendingShare.promise)
    const env = environment({
      mobile: true,
      navigator: { share: shareFn, canShare: () => true },
    })
    mocks.invoke.mockImplementation(
      defaultInvoke(share({ link: 'https://verify.example/#v1.abc', link_withheld: null })),
    )
    const { flow } = await fresh(env)
    await flow.open(rows, 'urn:uuid:a')

    const inflight = flow.shareSheet()
    await vi.waitFor(() => expect(shareFn).toHaveBeenCalledTimes(1))

    // User switches to session-2 and prepares a new share while session-1's share sheet is still open.
    mocks.session = 'session-2'
    await flow.choose(speaking)
    expect(flow.chosen.value?.id).toBe('urn:uuid:b')

    // Prior session-1 share sheet resolves -> must NOT record under session-2 or disturb session-2 UI.
    pendingShare.resolve()
    await inflight

    expect(mocks.invoke).not.toHaveBeenCalledWith('record_credential_disclosure', expect.anything())
    expect(flow.chosen.value?.id).toBe('urn:uuid:b')
    expect(flow.share.value).not.toBeNull()
    expect(flow.actionError.value).toBeNull()
    expect(flow.auditError.value).toBeNull()
  })

  it('preserves recording for a completed same-session delivery even if user navigated back while pending', async () => {
    const pendingClipboard = deferred<void>()
    const writeText = vi.fn(() => pendingClipboard.promise)
    const env = environment({ navigator: { clipboard: { writeText } } })
    mocks.invoke.mockImplementation(
      defaultInvoke(share({ link: 'https://verify.example/#v1.abc', link_withheld: null })),
    )
    const { flow } = await fresh(env)
    await flow.open(rows, 'urn:uuid:a')

    const inflight = flow.copyLink()
    await vi.waitFor(() => expect(writeText).toHaveBeenCalledTimes(1))

    // User goes back in the same session while clipboard promise is still settling.
    flow.back()
    pendingClipboard.resolve()
    await inflight

    expect(mocks.invoke).toHaveBeenCalledWith('record_credential_disclosure', {
      req: { credential_ids: ['urn:uuid:a'], kind: 'share_link_copied' },
    })
    expect(flow.chosen.value).toBeNull()
  })

  it('does not execute delivery side effect if flow is invalidated while check_credential_disclosure is pending', async () => {
    const pendingCheck = deferred<void>()
    mocks.invoke.mockImplementation(async (command: string) => {
      if (command === 'share_credential') return share({ link: 'https://verify.example/#v1.abc', link_withheld: null })
      if (command === 'check_credential_disclosure') return pendingCheck.promise
      return undefined
    })
    const { flow, env } = await fresh()
    await flow.open(rows, 'urn:uuid:a')

    const inflight = flow.copyLink()
    flow.invalidate()
    pendingCheck.resolve()
    expect(await inflight).toBe(false)

    expect(env.navigator.clipboard?.writeText).not.toHaveBeenCalled()
    expect(mocks.invoke).not.toHaveBeenCalledWith('record_credential_disclosure', expect.anything())
  })
})
