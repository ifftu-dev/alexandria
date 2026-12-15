import { computed, readonly, ref, shallowRef } from 'vue'
import { useCredentials } from './useCredentials'
import { isMobilePlatform } from './usePlatform'
import { getProfileSessionToken } from './profileSession'
import { downloadTextFile } from '@/utils/downloadFile'
import { errorMessage } from '@/utils/errorMessage'
import { PENDING_REASON_KEY } from '@/components/credential/trustSentences'
import {
  issuerDid,
  type ConfirmedDisclosureKind,
  type CredentialShare,
  type CredentialTrustView,
  type LinkWithheld,
  type TrustInvalidReason,
  type VerifiableCredential,
  type VerificationPendingReason,
  type VerificationResult,
} from '@/types'

/**
 * The share flow (docs/credential-share-spec.md, Flow): choose one
 * credential, preview what the person checking it will see, then send a link
 * or the share file.
 *
 * The backend builds the share and verifies it as a checker would
 * (`share_credential`); this composable only decides what the flow shows
 * from that answer, in the wording of the verification verdicts table. State
 * is per instance: the share dialog owns one.
 */

/** One row of the chooser, already worded by the view. */
export interface ShareCandidate {
  id: string
  /** The credential's name, as the Credentials page words it. */
  name: string
  /** Who issued it and when, as the page words it. */
  issuer: string
  credential: VerifiableCredential
}

/** The parts of `navigator` the flow uses, so tests can stand in for it. */
export interface ShareNavigator {
  share?: (data: ShareData) => Promise<void>
  canShare?: (data?: ShareData) => boolean
  clipboard?: { writeText: (text: string) => Promise<void> }
}

export interface ShareEnvironment {
  /** A phone build: the system share sheet replaces copy and save there. */
  mobile: boolean
  navigator: ShareNavigator
  /** Saves a text file: the same path the credential export uses. */
  download: (name: string, text: string) => void
}

/** The three verdicts of the verification wording table. */
export type ShareVerdict = 'valid' | 'not_valid' | 'cant_confirm'

/** A sentence by message key. */
export interface Sentence {
  key: string
  params?: Record<string, string>
  /** Parameters that are message keys themselves, translated before use. */
  keyParams?: Record<string, string>
}

/** Who stands behind the credential, in the app's provenance sentences. */
export interface WhoLine {
  /** `caution` for a self-reported credential; the verdict is not changed by it. */
  tone: 'success' | 'primary' | 'caution' | 'neutral'
  lines: Sentence[]
}

export type SharePreviewState =
  | { kind: 'idle' }
  | { kind: 'loading' }
  | { kind: 'error'; message: string }
  | {
      kind: 'ready'
      verdict: ShareVerdict
      /** The one reason for Not valid, worst first. */
      reason: TrustInvalidReason | null
      /** What is missing, for Can't confirm yet. */
      pendingReasons: VerificationPendingReason[]
      /** Pending only for want of the issuer's signed status; sharing later includes it. */
      issuerStatusMissing: boolean
      /** What is missing and the one thing to do, for Can't confirm yet. */
      nextStep: Sentence | null
      /** The issuer's status date the verdict rests on (`statusValidFrom`). */
      statusDate: string | null
      /** Valid, and the credential names no status list, so it cannot be revoked. */
      namesNoStatusList: boolean
      /** Shown for Valid and Can't confirm yet; Not valid carries its reason instead. */
      who: WhoLine | null
    }

export interface ShareDelivery {
  link: string | null
  /** Why only the file is offered. */
  withheld: LinkWithheld['reason'] | null
  /** The system share sheet replaces copy and save. */
  sheet: boolean
}

/** Not valid reasons, worst first, as the wording table orders them. */
const REASON_ORDER: TrustInvalidReason[] = [
  'missing_required_suite',
  'invalid_signature',
  'issuer_unresolved',
  'revoked',
  'suspended',
  'expired',
]

const LIST_MISSING: VerificationPendingReason[] = ['status_list_missing', 'suspension_list_missing']
const LIST_UNAVAILABLE: VerificationPendingReason[] = ['status_list_unavailable', 'suspension_list_unavailable']
const ISSUER_KEY: VerificationPendingReason[] = ['issuer_key_missing', 'issuer_key_unavailable']

function verdictOf(result: VerificationResult): ShareVerdict {
  switch (result.acceptanceDecision) {
    case 'accept': return 'valid'
    case 'reject': return 'not_valid'
    default: return 'cant_confirm'
  }
}

/** The single reason sentence for a rejected credential, worst first. */
export function worstReason(result: VerificationResult, view: CredentialTrustView): TrustInvalidReason | null {
  const reasons = new Set<TrustInvalidReason>(view.trust.state === 'invalid' ? view.trust.reasons : [])
  if (result.missingRequiredSuites?.length) reasons.add('missing_required_suite')
  else if (!result.validSignature) reasons.add('invalid_signature')
  if (!result.issuerResolved) reasons.add('issuer_unresolved')
  if (result.revoked) reasons.add('revoked')
  if (result.suspended) reasons.add('suspended')
  if (result.expired) reasons.add('expired')
  for (const reason of REASON_ORDER) if (reasons.has(reason)) return reason
  const [first] = reasons
  return first ?? null
}

/**
 * The one next step for a pending result, worst first: an issuer the checker
 * cannot identify, status information not provably the issuer's, then status
 * the device has not received, then the plain name of anything else.
 */
export function nextStep(reasons: VerificationPendingReason[], issuerStatusMissing: boolean): Sentence {
  if (reasons.some(r => ISSUER_KEY.includes(r))) return { key: 'credentials.share.next.issuerKey' }
  if (reasons.some(r => LIST_UNAVAILABLE.includes(r))) return { key: 'credentials.share.next.listUnavailable' }
  if (issuerStatusMissing) return { key: 'credentials.share.issuerStatusMissing' }
  // A missing list beside another reason is not the whole story: name the other.
  const missing = reasons.find(r => !LIST_MISSING.includes(r)) ?? reasons[0]
  return missing
    ? { key: 'credentials.share.next.other', keyParams: { what: PENDING_REASON_KEY[missing] } }
    : { key: 'credentials.share.next.other', keyParams: { what: PENDING_REASON_KEY.status_list_missing } }
}

/**
 * Who stands behind the credential, in the credential view's sentences, per
 * the verdicts table. The trust view states no issuer or organisation while
 * the result is pending, and reads an issuer-signed credential with no
 * verified organisation as self-reported, so who signed it and whether that
 * is the holder are read from the credential itself.
 */
export function whoStandsBehind(view: CredentialTrustView, credential: VerifiableCredential): WhoLine {
  const signer = view.issuer ?? issuerDid(credential.issuer)
  const selfIssued = signer === credential.credentialSubject?.id
  const signedBy: Sentence = { key: 'credentials.detail.trustProvenance.signedBy', params: { issuer: signer } }
  if (view.provenance?.kind === 'device_attested') {
    return {
      tone: 'primary',
      lines: [{ key: 'credentials.detail.trustProvenance.deviceAttested' }, ...(selfIssued ? [] : [signedBy])],
    }
  }
  if (selfIssued) {
    return {
      tone: 'caution',
      lines: [
        { key: 'credentials.detail.trustProvenance.selfReported' },
        { key: 'credentials.detail.trustProvenance.selfReportedBody' },
      ],
    }
  }
  const organisation = view.organisation
  switch (organisation?.outcome) {
    case 'verified':
      return {
        tone: 'success',
        lines: [{ key: 'credentials.detail.trustProvenance.organisation', params: { name: organisation.name, domain: organisation.domain } }],
      }
    case 'key_not_listed':
      return { tone: 'neutral', lines: [signedBy, { key: 'credentials.detail.trustProvenance.keyNotListed' }] }
    case 'wrong_domain':
    case 'invalid_descriptor':
    case 'descriptor_not_supplied':
      return { tone: 'neutral', lines: [signedBy, { key: 'credentials.detail.trustProvenance.organisationUnchecked' }] }
    default:
      return { tone: 'neutral', lines: [signedBy] }
  }
}

function namesStatusList(credential: VerifiableCredential): boolean {
  const status = credential.credentialStatus
  return Array.isArray(status) ? status.length > 0 : !!status
}

/** `Rust · Level 4` → `rust-level-4-credential.json`; letters of any script are kept. */
export function shareFileName(name: string): string {
  const slug = name
    .toLowerCase()
    .replace(/[^\p{L}\p{N}]+/gu, '-')
    .replace(/^-+|-+$/g, '')
    .slice(0, 60)
    .replace(/-+$/, '')
  return `${slug ? `${slug}-` : ''}credential.json`
}

function isDismissal(error: unknown): boolean {
  return error instanceof Error && error.name === 'AbortError'
}

function defaultEnvironment(): ShareEnvironment {
  return {
    mobile: isMobilePlatform,
    navigator: typeof navigator === 'undefined' ? {} : navigator,
    download: downloadTextFile,
  }
}

export function useCredentialShare(env: ShareEnvironment = defaultEnvironment()) {
  const api = useCredentials()

  const candidates = shallowRef<ShareCandidate[]>([])
  const query = ref('')
  const chosen = shallowRef<ShareCandidate | null>(null)
  const share = shallowRef<CredentialShare | null>(null)
  const loading = ref(false)
  const error = ref<string | null>(null)
  /** A failed copy, download, share sheet, or pre-delivery restriction check. */
  const actionError = ref<string | null>(null)
  /** Delivery succeeded, but recording the disclosure history entry failed. */
  const auditError = ref<string | null>(null)
  /** Ignores a share that answers after the learner chose another credential. */
  let generation = 0
  /** Profile session token active when the current share preview was prepared. */
  let preparedSession: string | null = null

  /** Forget the current choice and its share, and any answer still on its way. */
  function settle(row: ShareCandidate | null) {
    generation += 1
    chosen.value = row
    share.value = null
    error.value = null
    actionError.value = null
    auditError.value = null
    loading.value = false
    preparedSession = null
  }

  /** Clear a prepared share while staying on the chosen credential (e.g. policy changed). */
  function invalidate(message?: string) {
    generation += 1
    share.value = null
    loading.value = false
    error.value = message ?? null
    actionError.value = null
    auditError.value = null
    preparedSession = null
  }

  const filtered = computed(() => {
    const q = query.value.trim().toLowerCase()
    if (!q) return candidates.value
    return candidates.value.filter(row =>
      `${row.name} ${row.issuer}`.toLowerCase().includes(q),
    )
  })

  const step = computed(() => (chosen.value ? 'preview' : 'choose'))

  const preview = computed((): SharePreviewState => {
    const row = chosen.value
    if (!row) return { kind: 'idle' }
    if (loading.value) return { kind: 'loading' }
    if (error.value) return { kind: 'error', message: error.value }
    const value = share.value
    if (!value) return { kind: 'idle' }
    const { result, trust, issuer_status_missing } = value.preview
    const verdict = verdictOf(result)
    const pending = verdict === 'cant_confirm'
    return {
      kind: 'ready',
      verdict,
      reason: verdict === 'not_valid' ? worstReason(result, trust) : null,
      pendingReasons: pending ? result.pendingReasons : [],
      issuerStatusMissing: pending && issuer_status_missing,
      nextStep: pending ? nextStep(result.pendingReasons, issuer_status_missing) : null,
      statusDate: result.statusValidFrom ?? null,
      namesNoStatusList: verdict === 'valid' && !result.statusValidFrom && !namesStatusList(row.credential),
      who: verdict === 'not_valid' ? null : whoStandsBehind(trust, row.credential),
    }
  })

  const fileName = computed(() => shareFileName(chosen.value?.name ?? ''))

  function sheetData(value: CredentialShare): ShareData | null {
    const nav = env.navigator
    if (!env.mobile || typeof nav.share !== 'function') return null
    const data: ShareData = {}
    if (typeof File === 'function') {
      const file = new File([value.share_file], fileName.value, { type: 'application/json' })
      if (nav.canShare?.({ files: [file] })) data.files = [file]
    }
    if (value.link) data.url = value.link
    return data.files || data.url ? data : null
  }

  const delivery = computed((): ShareDelivery => {
    const value = share.value
    if (!value || loading.value) return { link: null, withheld: null, sheet: false }
    return {
      link: value.link,
      withheld: value.link ? null : value.link_withheld?.reason ?? null,
      sheet: sheetData(value) !== null,
    }
  })

  /** Start the flow; from a credential's detail view `preselectedId` skips the list. */
  async function open(rows: ShareCandidate[], preselectedId?: string) {
    candidates.value = rows
    query.value = ''
    settle(null)
    const preselected = preselectedId ? rows.find(row => row.id === preselectedId) : undefined
    if (preselected) await choose(preselected)
  }

  async function choose(row: ShareCandidate) {
    settle(row)
    const mine = generation
    const session = getProfileSessionToken()
    loading.value = true
    const value = await api.share(row.id)
    if (mine !== generation) return
    if (getProfileSessionToken() !== session) {
      settle(null)
      actionError.value = 'Profile session changed; prepare the share again.'
      return
    }
    share.value = value
    preparedSession = value ? session : null
    error.value = value ? null : api.error.value
    loading.value = false
  }

  /** Back to the list. */
  function back() {
    settle(null)
  }

  async function verifyBeforeDelivery(
    kind: ConfirmedDisclosureKind,
    includesLink = false,
  ): Promise<string | null> {
    const credentialId = chosen.value?.id
    if (!credentialId || !share.value) return null
    if (getProfileSessionToken() !== preparedSession) {
      settle(null)
      actionError.value = 'Profile session changed; prepare the share again.'
      return null
    }
    const mine = generation
    const allowed = await api.checkDisclosure({
      credential_ids: [credentialId],
      kind,
      includes_link: includesLink,
    })
    if (getProfileSessionToken() !== preparedSession) {
      settle(null)
      actionError.value = 'Profile session changed; prepare the share again.'
      return null
    }
    if (mine !== generation) return null
    if (!allowed) {
      actionError.value = api.error.value ?? 'Sharing is blocked by your current privacy settings.'
      return null
    }
    return credentialId
  }

  async function recordAfterDelivery(
    credentialId: string,
    kind: ConfirmedDisclosureKind,
  ): Promise<void> {
    if (getProfileSessionToken() !== preparedSession) {
      settle(null)
      auditError.value = 'Profile session changed before this disclosure could be recorded.'
      return
    }
    const recorded = await api.recordDisclosure({
      credential_ids: [credentialId],
      kind,
    })
    if (!recorded) {
      auditError.value = api.error.value ?? 'Could not record disclosure history.'
    }
  }

  async function copyLink(): Promise<boolean> {
    const link = share.value?.link
    const clipboard = env.navigator.clipboard
    if (!link || !clipboard) return false
    actionError.value = null
    auditError.value = null
    const credentialId = await verifyBeforeDelivery('share_link_copied')
    if (!credentialId) return false
    try {
      await clipboard.writeText(link)
    } catch (e) {
      actionError.value = errorMessage(e)
      return false
    }
    await recordAfterDelivery(credentialId, 'share_link_copied')
    return true
  }

  async function saveFile(): Promise<boolean> {
    const value = share.value
    if (!value) return false
    actionError.value = null
    auditError.value = null
    const credentialId = await verifyBeforeDelivery('share_file_exported')
    if (!credentialId) return false
    try {
      env.download(fileName.value, value.share_file)
    } catch (e) {
      actionError.value = errorMessage(e)
      return false
    }
    await recordAfterDelivery(credentialId, 'share_file_exported')
    return true
  }

  /** Open the system share sheet; false when it is unavailable, blocked, or dismissed. */
  async function shareSheet(): Promise<boolean> {
    const value = share.value
    const data = value ? sheetData(value) : null
    if (!data || !env.navigator.share) return false
    actionError.value = null
    auditError.value = null
    const credentialId = await verifyBeforeDelivery('share_sheet_handoff', Boolean(data.url))
    if (!credentialId) return false
    try {
      await env.navigator.share(data)
    } catch (e) {
      if (!isDismissal(e)) actionError.value = errorMessage(e)
      return false
    }
    await recordAfterDelivery(credentialId, 'share_sheet_handoff')
    return true
  }

  return {
    query,
    candidates: readonly(candidates),
    filtered,
    step,
    chosen: readonly(chosen),
    share: readonly(share),
    preview,
    delivery,
    fileName,
    actionError: readonly(actionError),
    auditError: readonly(auditError),
    open,
    choose,
    back,
    invalidate,
    copyLink,
    saveFile,
    shareSheet,
  }
}
