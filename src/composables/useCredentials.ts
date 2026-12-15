import { ref } from 'vue'
import { useLocalApi } from './useLocalApi'
import { announceCredentialsChanged } from './credentialEvents'
import type {
  CheckCredentialDisclosureRequest,
  CoverageStatement,
  CreatePresentationRequest,
  CredentialAnchorState,
  CredentialBundle,
  CredentialShare,
  CredentialTrustView,
  DerivedSkillState,
  DisclosureHistoryEntry,
  IssueCredentialRequest,
  PinboardCommitment,
  PresentationEnvelope,
  PresentationVerification,
  QuotaBreakdown,
  RecordCredentialDisclosureRequest,
  VerifiableCredential,
  VerificationResult,
  StatusPublishReport,
} from '@/types'
import { errorMessage } from '@/utils/errorMessage'

/**
 * Frontend-side wrapper for the VC-first IPC surface (PRs 2–13).
 *
 * Wraps `useLocalApi().invoke` for every command registered in
 * `src-tauri/src/lib.rs:invoke_handler!` under credentials /
 * presentation / pinning / aggregation. The shape mirrors the Rust
 * `*_impl` functions one-to-one — anything unit-tested on the
 * backend has a corresponding method here.
 *
 * State (`credentials`, `loading`, `error`) is reactive and shared
 * across calls to the same `useCredentials()` instance. Pages that
 * want isolated state should call this composable per-component;
 * the project doesn't use Pinia, so each call returns a fresh
 * reactive scope.
 */
export function useCredentials() {
  const { invoke } = useLocalApi()

  const credentials = ref<VerifiableCredential[]>([])
  const loading = ref(false)
  const error = ref<string | null>(null)

  /** Run a backend call, surfacing errors into `error.value` instead of throwing. */
  async function run<T>(fn: () => Promise<T>): Promise<T | null> {
    loading.value = true
    error.value = null
    try {
      return await fn()
    } catch (e) {
      error.value = errorMessage(e)
      return null
    } finally {
      loading.value = false
    }
  }

  /** Refresh `credentials.value` from the backend. */
  async function list(filter?: { subject?: string; skillId?: string }) {
    const result = await run(() =>
      invoke<VerifiableCredential[]>('list_credentials', {
        subject: filter?.subject,
        skillId: filter?.skillId,
      }),
    )
    if (result) credentials.value = result
    return result
  }

  async function get(credentialId: string) {
    return run(() =>
      invoke<VerifiableCredential | null>('get_credential', { credentialId }),
    )
  }

  async function issue(req: IssueCredentialRequest) {
    return run(async () => {
      const vc = await invoke<VerifiableCredential>('issue_credential', { req })
      announceCredentialsChanged()
      return vc
    })
  }

  async function revoke(credentialId: string, reason: string) {
    return run(async () => {
      await invoke<void>('revoke_credential', { credentialId, reason })
      announceCredentialsChanged()
    })
  }

  /**
   * Push every status list that is ahead of what its host serves. Revocation
   * already does this inline; this is the retry when that push failed.
   */
  async function publishStatusLists() {
    return run(() => invoke<StatusPublishReport>('publish_status_lists'))
  }

  async function verify(credential: VerifiableCredential) {
    return run(() =>
      invoke<VerificationResult>('verify_credential_cmd', { credential }),
    )
  }

  /**
   * What the credential views state about a stored credential's trust:
   * provenance, suspension and coverage statement. `null` when it is not
   * stored locally.
   */
  async function trust(credentialId: string) {
    return run(() =>
      invoke<CredentialTrustView | null>('get_credential_trust', { credentialId }),
    )
  }

  /** Anchor state of every credential this device issued. */
  async function listAnchors() {
    return run(() => invoke<CredentialAnchorState[]>('list_credential_anchors'))
  }

  /** One credential's anchor state; `null` when this device never queued it. */
  async function anchor(credentialId: string) {
    return run(() =>
      invoke<CredentialAnchorState | null>('get_credential_anchor', { credentialId }),
    )
  }

  /** Queue a failed anchor for another attempt. */
  async function retryAnchor(credentialId: string) {
    return run(() =>
      invoke<CredentialAnchorState | null>('retry_credential_anchor', { credentialId }),
    )
  }

  /**
   * The coverage statement a credential's integrity assertion names by
   * digest, from the statements bundled with the app; `null` when this build
   * does not carry it.
   */
  async function coverageStatement(digest: string) {
    return run(() =>
      invoke<CoverageStatement | null>('integrity_coverage_statement', { digest }),
    )
  }

  /** Returns the JCS-canonical bundle string, ready to write to disk. */
  async function exportBundle() {
    return run(() => invoke<string>('export_credentials_bundle'))
  }

  /**
   * Prepare one credential share: its share file, the share link when one can
   * be offered (else `link_withheld` says why), and the share file verified as
   * a checker would. Does not record disclosure history.
   */
  async function share(credentialId: string) {
    return run(() => invoke<CredentialShare>('share_credential', { credentialId }))
  }

  /**
   * Verify that the active profile's latest privacy restrictions allow a
   * specific credential delivery action right before it runs.
   */
  async function checkDisclosure(req: CheckCredentialDisclosureRequest) {
    return run(async () => {
      await invoke<void>('check_credential_disclosure', { req })
      return true as const
    })
  }

  /**
   * Record a confirmed credential delivery action in the active profile's
   * disclosure history.
   */
  async function recordDisclosure(req: RecordCredentialDisclosureRequest) {
    return run(() =>
      invoke<DisclosureHistoryEntry[]>('record_credential_disclosure', { req }),
    )
  }

  // --- Selective-disclosure presentations ---

  async function createPresentation(req: CreatePresentationRequest) {
    return run(() =>
      invoke<PresentationEnvelope>('create_presentation', { req }),
    )
  }

  async function verifyPresentation(
    envelope: PresentationEnvelope,
    audience: string,
  ) {
    return run(() =>
      invoke<PresentationVerification>('verify_presentation', {
        envelope,
        audience,
      }),
    )
  }

  // --- PinBoard ---

  async function declarePinboardCommitment(
    subjectDid: string,
    scope: string[],
  ) {
    return run(() =>
      invoke<PinboardCommitment>('declare_pinboard_commitment', {
        subjectDid,
        scope,
      }),
    )
  }

  async function revokePinboardCommitment(commitmentId: string) {
    return run(() =>
      invoke<void>('revoke_pinboard_commitment', { commitmentId }),
    )
  }

  async function listMyCommitments() {
    return run(() => invoke<PinboardCommitment[]>('list_my_commitments'))
  }

  async function listIncomingCommitments() {
    return run(() =>
      invoke<PinboardCommitment[]>('list_incoming_commitments'),
    )
  }

  async function getQuotaBreakdown() {
    return run(() => invoke<QuotaBreakdown>('get_quota_breakdown'))
  }

  // --- Derived skill state ---

  async function getDerivedSkillState(subjectDid: string, skillId: string) {
    return run(() =>
      invoke<DerivedSkillState | null>('get_derived_skill_state', {
        subjectDid,
        skillId,
      }),
    )
  }

  async function listDerivedStates(subjectDid?: string) {
    return run(() =>
      invoke<DerivedSkillState[]>('list_derived_states', { subjectDid }),
    )
  }

  async function recomputeAll() {
    return run(() => invoke<number>('recompute_all'))
  }

  return {
    // reactive state
    credentials,
    loading,
    error,

    // credentials
    list,
    get,
    issue,
    revoke,
    publishStatusLists,
    verify,
    trust,
    exportBundle,
    share,
    checkDisclosure,
    recordDisclosure,
    coverageStatement,

    // integrity anchors
    listAnchors,
    anchor,
    retryAnchor,

    // presentations
    createPresentation,
    verifyPresentation,

    // pinboard
    declarePinboardCommitment,
    revokePinboardCommitment,
    listMyCommitments,
    listIncomingCommitments,
    getQuotaBreakdown,

    // derived state
    getDerivedSkillState,
    listDerivedStates,
    recomputeAll,
  }
}

/** Convenience: parse a bundle string for the offline verifier UI flow. */
export function parseBundle(json: string): CredentialBundle {
  return JSON.parse(json) as CredentialBundle
}
