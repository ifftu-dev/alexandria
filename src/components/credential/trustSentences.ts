import type { TrustInvalidReason, VerificationPendingReason } from '@/types'

/** The reason sentence for each way a credential fails, as a fragment. */
export const INVALID_REASON_KEY: Record<TrustInvalidReason, string> = {
  inconsistent_verification_result: 'credentials.detail.trustReason.inconsistent',
  issuer_unresolved: 'credentials.detail.trustReason.issuerUnresolved',
  invalid_signature: 'credentials.detail.trustReason.invalidSignature',
  missing_required_suite: 'credentials.detail.trustReason.missingRequiredSuite',
  subject_not_bound: 'credentials.detail.trustReason.subjectNotBound',
  invalid_status_reference: 'credentials.detail.trustReason.invalidStatusReference',
  revoked: 'credentials.detail.trustReason.revoked',
  expired: 'credentials.detail.trustReason.expired',
  suspended: 'credentials.detail.trustReason.suspended',
  superseded: 'credentials.detail.trustReason.superseded',
  integrity_anchor_missing: 'credentials.detail.trustReason.anchorMissing',
  type_not_allowed: 'credentials.detail.trustReason.typeNotAllowed',
  invalid_attestation: 'credentials.detail.trustReason.invalidAttestation',
  issuer_custody_self_issued: 'credentials.detail.trustReason.issuerCustodySelfIssued',
  issuer_custody_unproven: 'credentials.detail.trustReason.issuerCustodyUnproven',
  hosted_attempt_self_issued: 'credentials.detail.trustReason.hostedAttemptSelfIssued',
  hosted_attempt_invalid: 'credentials.detail.trustReason.hostedAttemptInvalid',
  hosted_attempt_custody_mismatch: 'credentials.detail.trustReason.hostedAttemptCustodyMismatch',
}

/** What a pending verification is waiting for, as a fragment. */
export const PENDING_REASON_KEY: Record<VerificationPendingReason, string> = {
  issuer_key_missing: 'credentials.detail.trustPending.issuerKeyMissing',
  issuer_key_unavailable: 'credentials.detail.trustPending.issuerKeyUnavailable',
  status_list_missing: 'credentials.detail.trustPending.statusListMissing',
  status_list_unavailable: 'credentials.detail.trustPending.statusListUnavailable',
  suspension_list_missing: 'credentials.detail.trustPending.suspensionListMissing',
  suspension_list_unavailable: 'credentials.detail.trustPending.suspensionListUnavailable',
  supersession_state_unavailable: 'credentials.detail.trustPending.supersessionUnavailable',
  integrity_anchor_unavailable: 'credentials.detail.trustPending.anchorUnavailable',
}
