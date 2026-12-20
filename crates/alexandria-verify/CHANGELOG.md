# Changelog

## Unreleased

### Changes

- **A bundle carries each issuer's document once.**
  `CredentialBundle::carry_documents_once` moves every attached
  `issuerDidDocument` that is its short-form issuer's document into
  `did_documents` and leaves the issuer's short DID in its place. Opening a
  bundle (`bundle::open`, `bundle::open_value`) restores the document on
  credentials and status lists before verifying, so each is checked as the
  exact document its issuer signed; signed bytes do not change. Only an
  entry's own issuer DID is read as a reference, and one whose document the
  bundle does not carry leaves the issuer's key missing. A reader older than
  this version reads such a credential's reference as a document that does
  not match its issuer.
- A signed status list can declare both revocation and suspension. New
  credentials use adjacent indexes in one list. Existing single-purpose
  lists remain readable.
- **New bundle vector** `11-issuer-document-not-carried`; vectors 01, 02 and
  04 to 09 are written in the new form.

## 0.10.0 (2026-12-05)

A pass mark per role, and a check for the places a role's policy is saved.

### Breaking changes

- **The default policy now asks for 70%.** `IssuancePolicy::pass_mark:
  Option<f64>` (`pass_mark`, omitted while unset) is the lowest score a role
  accepts, as a fraction of the attempt; the rule judges
  `policy::DEFAULT_PASS_MARK` (0.7) while it is unset, so a policy stored
  before this version, and `IssuancePolicy::default()`, now refuse a score
  below 0.7. A stored pass mark that is not finite or lies outside [0,1] is
  never met. A struct literal of `IssuancePolicy` must set it.
- **`policy::evaluate` takes the score.** Its new fourth argument,
  `score: Option<f64>`, is the score of the credential being judged: its
  skill claim's, which `policy::claim_score` reads. `evaluate_hosted` judges
  `HostedAttemptEvidence::score` and `evaluate_assessed` judges
  `AssessedCredentialEvidence::score`. The pass mark is judged right after
  custody and before status.
- **`PolicyRefusal` gains two variants.** `ScoreBelowPass { score,
  pass_mark }` (`score_below_pass`) and `NoScore` (`no_score`), when the rule
  has no score to judge or the one stated is not a fraction in [0,1]. A
  match over `PolicyRefusal` must handle them.
- **The assessed credential entry states its score.**
  `AssessedCredentialEvidence::score: Option<f64>` (`score`, omitted while
  unset), which `AssessedCredentialEvidence::new` fills from the assessed
  credential's skill claim, so the issuer states the score it judged. A score
  outside [0,1] makes the entry malformed, and `new` refuses an assessed
  credential claiming one. Verifiers before 0.10.0 ignore the field.
  `AssessedCredentialEvidence` no longer derives `Eq`, and a struct literal
  must set `score`.
- **New role-policy check.** `IssuancePolicy::check_role_policy` returns the
  first `policy::RolePolicyDefect`: `LiveRequiresIssuerCustody`
  (`live_requires_issuer_custody`), for a `live` rung without `issuer`
  answer custody, since a live segment counts only for an attempt the
  organisation's hosted service runs; and `PassMarkOutOfRange`
  (`pass_mark_out_of_range`). Call it where a role's policy is created or
  saved, not where a credential is judged.

### Vectors

The issuance-policy vector format gains a `score` input for `evaluate`; a
role-credential vector's entry states its score. Existing vectors carry a
passing score and keep their expected results. Vectors 54–71 cover the pass
mark at the default and at a set value on each entry point, `no_score`, and a
stored pass mark outside [0,1].

## 0.9.0 (2026-12-04)

Review fixes to the unreleased 0.8.0 (never published; read its notes below
as part of this release): `issuer` answer custody is no longer taken on the
assertion's word.

It also carries learning records: a learner can share their learning
records with an organisation under an access grant, and can export their
activity log with a signature anyone can check.

And it opens credential bundles: a status list in a bundle counts for a
credential only when that credential's issuer signed it, so a presenter can no
longer clear their own revocation with a list they wrote.

### Breaking changes

- **`issuer` custody counts only on a credential from a hosted attempt.**
  `policy::evaluate` and `policy::evaluate_assessed` credit `device` custody
  whatever the assertion states; `policy::evaluate_hosted` credits the
  assertion's custody only beside a `HostedAttemptEvidence` entry that says
  the issuer held the answers and graded. Before, a candidate signing about
  themselves with a second key could state `issuer` and meet a policy that
  required it. Issuance policy vector 34 now expects
  `custody_below_required`.
- **New custody defect.** `CustodyDefect::IssuerCustodyUnproven`
  (`issuer_custody_unproven`): a credential that is not self-issued states
  `issuer` custody with no `HostedAttemptEvidence` entry. Reported after
  `issuer_custody_self_issued`. `TrustInvalidReason` gains
  `IssuerCustodyUnproven`. `TRUST_CALCULATION_VERSION` is 6.
- **The hosted attempt entry states the issuer's score.**
  `HostedAttemptEvidence::score: Option<f64>` (`score`, omitted while unset;
  set with `with_score`): the fraction of drawn items the issuer graded
  correct. A score outside [0,1] makes the entry `hosted_attempt_invalid`.
  `HostedAttemptEvidence` no longer derives `Eq`.
- **Access requests and grants may carry a record scope.**
  `AccessRequest::records` and `GrantStatement::records` are
  `Option<access::RecordScope>` (`course_ids`, `kinds` of `completion` and
  `interaction`, and an optional `account`). Both structs reject unknown
  fields, so a verifier older than this version refuses a statement that
  carries the field. It is omitted from the JSON when absent, so statements
  made without it keep their canonical bytes and their signatures. A struct
  literal of either must set it.
- **A grant may name no skills when it names records.** `access::verify`
  refused any non-revoke statement with empty `skill_ids`; it now refuses one
  with neither skills nor a record scope.
- **New result field.** `VerificationResult::status_valid_from:
  Option<String>` (`statusValidFrom`, omitted while unset): the earliest
  `validFrom` among the signed status lists read for the credential. A struct
  literal must set it.
- **Verification reads status through `VerificationStore::status_list`.**
  The new method takes the credential's status entry and issuer and returns a
  `StatusListEvidence` (bits and an optional `valid_from`). Its default calls
  `status_list_bits` with no date, so an existing store behaves as before; a
  store that overrides `status_list` decides per credential which list counts.
- **A domain with no Alexandria record is its own error.**
  `org::descriptor_from_txt` returns `OrgError::NoRecord` when none of the TXT
  records is ours, apart from `BadDescriptor` for a record that cannot be read
  or appears twice. A domain that says nothing lists no key; an unreadable
  record leaves the key unchecked.

### Added

- **Credential bundles** (`bundle`): `open` and `open_value` parse a bundle
  of format `alexandria-credential-bundle/2.0` (`FORMAT_VERSION`) or `1.0`
  (`LEGACY_FORMAT_VERSION`) under `BUNDLE_JSON_LIMITS` and return an
  `OpenedBundle`: its credentials, coverage statements and a `BundleStore`.
  A list in `status_list_credentials` counts for a credential only when its
  proof verifies, its issuer is the credential's issuer, its `id` is the one
  the status entry names and its purpose is the entry's. A present list that
  fails one of these is `*_unavailable`; an absent one, including a format
  1.0 unsigned `status_lists` row, which is never read, is `*_missing`.
  `CredentialBundle` is the format 2.0 shape writers serialize; `BundleError`
  says why a bundle could not be opened at all.
- **Bundle vectors** under `tests/vectors/bundles/`, run by
  `tests/bundle_vectors.rs`: whole bundles, including an old-format unsigned
  row, altered bits, a list from another issuer, signed by another key or of
  the wrong purpose, with the result expected per credential.
- **Vectors**: credential vectors 30 (`issuer_custody_unproven`) and 31 (a
  hosted score out of range); issuance policy vectors 52 (`issuer` stated on
  an assessed credential) and 53 (a hosted entry that does not say what a
  hosted attempt is). The independent JavaScript verifier checks both new
  rules.
- `access::RecordScope`, `RecordKind`, `RecordAccount`, `validate_request`
  and the limits `MAX_COURSES`, `MAX_ACCOUNT_NAME_LEN` and
  `MAX_ACCOUNT_HOME_PAGE_LEN`. A grant's scope must be within the request's
  (`check_answers`) and must name the account its records carry; an update
  may narrow the scope but neither widen it nor change the account
  (`check_follows`). Completion records are always part of a scope.
- Shared access vectors under `tests/vectors/access/`, checked by
  `tests/access_vectors.rs` here and by the hosted service from its vendored
  copy.
- `record_export`: the detached signature of an activity log export
  (`alexandria-record-export/1`), with vectors under
  `tests/vectors/record-export/`.

## 0.8.0 (unreleased, superseded by 0.9.0)

Assessment hardening: a credential says who held the answers, a desktop
session backed by a paired phone gets its own level, and an organisation's
policy can require issuer-held answers and a rung that its evidence shows.

### Breaking changes

- **The integrity assertion states answer custody.**
  `IntegrityAssertion::answer_custody: Option<AnswerCustody>`
  (`answerCustody`: `device` or `issuer`, omitted from JSON when absent). An
  assertion without it reads as `device` (`IntegrityAssertion::answer_custody()`).
  A struct literal of `IntegrityAssertion` must set it; assertions without it
  serialize and hash as before. This is the assertion format change; the
  assertion carries no format version field of its own, so this crate's
  version is it.
- **`companion_attested`.** `VerifiedAssuranceLevel` gains
  `CompanionAttested`, ordered `local` < `companion_attested` <
  `device_attested`, with `ALL` and `parse`.
  `AttestationOutcome::VerifiedCredentialBound` and `VerifiedSessionBound`
  gain `companion: bool` (omitted from JSON while false), set when a paired
  phone produced the evidence. Companion credential-bound evidence verifies
  as `companion_attested`, never `device_attested`. Patterns naming the
  fields need `companion` or `..`.
- **Companion evidence no longer carries a policy floor.** A floor's device
  attestation signal counts only for verified evidence from the attempt's own
  device; a paired phone's evidence, either binding, says nothing about the
  desktop.
- **New issuance policy requirement.** `IssuancePolicy::required_answer_custody:
  Option<AnswerCustody>` (omitted from the stored shape while unset):
  `issuer` is met only by `issuer`, `device` by either. A struct literal must
  set it. `PolicyRefusal::CustodyBelowRequired` (`custody_below_required`) is
  judged first: the order is custody, status, score, flags, assurance, floor,
  rung, probes. A required `device_attested` is not met by
  `companion_attested`; a required `companion_attested` is met by either.
- **The required rung is judged on the strict ladder.** A stated rung of
  `probed` or above counts only beside a probe step with outcome `satisfied`,
  at least one satisfied probe and none failed or skipped (its policies are
  not judged, so a `reseed` policy still counts); otherwise the rule credits
  `process`. `RungBelowMinimum::rung` names the credited rung.
- **New result field.** `VerificationResult::custody_defects:
  Vec<CustodyDefect>` (omitted from JSON while empty); any defect rejects.
- **Trust classification.** `TrustInvalidReason` gains
  `IssuerCustodySelfIssued`, `HostedAttemptSelfIssued`, `HostedAttemptInvalid`
  and `HostedAttemptCustodyMismatch`; a result whose `custody_defects` differ
  from the credential's is `InconsistentVerificationResult`.
  `TRUST_CALCULATION_VERSION` is 5.
- **Coverage statements.** `CURRENT_VERSION` is `"3"` and `VERSIONS` gains
  it. Every published version-1 and version-2 digest still resolves.

### Added

- **Answer custody** (`custody`, `integrity::AnswerCustody`): `custody_defects`
  reports, in order, `issuer_custody_self_issued`, `hosted_attempt_self_issued`,
  `hosted_attempt_invalid` and `hosted_attempt_custody_mismatch`, judged on
  the credential alone (self-issued: the issuer DID is the subject's).
- **Hosted attempt evidence** (`custody::HostedAttemptEvidence`,
  `HOSTED_ATTEMPT_EVIDENCE_TYPE`): the `evidence` entry an organisation's role
  credential from a hosted attempt carries, with `attemptId`, `answerCustody`
  and `gradedBy` (`issuer`), the issuer's `probe` summary, and the
  `attestation` outcome and `verifiedAssuranceLevel` it found (`new`, `find`,
  `into_entry`, `assurance_level`, `states_a_hosted_attempt`). Valid only on
  an issuer-signed credential stating `issuer` custody.
  `policy::evaluate_hosted` judges a role's policy from it: its level, its
  outcome for a floor, and its probe step for the probe policy and the rung.
- **Coverage statement version 3**: below `live`, a line says a second device
  or person was not ruled out; the probe lines say the follow-up questions
  were ones the learner had not already answered, with a time limit fixed by
  the item.
- **Vectors**: credential vectors 24–29 (answer custody, hosted attempts, a
  version-3 statement), attestation vector 13 (companion session-bound),
  issuance policy vectors 27–51 (companion level, custody, the rung at every
  step and its probe evidence, companion floors, hosted attempts). The
  independent JavaScript verifier checks custody.

## 0.7.0

Credential trust: what a credential says about how it was earned becomes
checkable where the platform allows it, organisations can put their own
signature on a result, and a credential can be suspended as well as revoked.

### Breaking changes

- **`credentialStatus` is one entry or a list.**
  `VerifiableCredential::credential_status` is now
  `Option<CredentialStatuses>` (`One` or `Many`). Credentials issued by
  Alexandria carry a list: a `revocation` entry and a `suspension` entry, each
  into a Bitstring Status List of that purpose, at the same index. The form
  read is the form written back, so a credential signed with a single object
  still verifies. Use `status_entries()` / `status_entry(purpose)` on the
  credential, or `entries()` / `of_purpose(purpose)` on the status.
- **Suspension comes from the suspension list only.**
  `VerificationStore::suspension` is removed; the suspension entry's bit,
  read through `status_list_bits`, is the only suspension state verification
  reads. `VerificationPendingReason::SuspensionStateUnavailable` is replaced
  by `SuspensionListMissing` and `SuspensionListUnavailable`.
- **Key rotation is removed.** `VerificationStore::key_at(did, at)` is now
  `registered_key(did)` and is consulted only for a DID method that is not
  self-resolving; a `did:key` never asks the store, so an unavailable store no
  longer adds `IssuerKeyUnavailable` for one. `KeyRegistryEntry` loses
  `valid_from`, `valid_until` and `rotated_by`. Vector
  `08-rotated-issuer-key` is replaced by `08-did-key-ignores-registry`.
- **The issuer may be an object.** `VerifiableCredential::issuer` is now
  `CredentialIssuer`: a DID string, or an `IssuerObject` whose `id` is the DID
  and whose other properties (an organisation's `name` and `domain`) are kept
  as received, so the proof covers them. `id()` / `as_str()` return the DID;
  `From<Did>` and `PartialEq<Did>` keep call sites short. `sign_credential`
  keeps a preset issuer object whose `id` is the signing DID.
- **New envelope fields.** `evidence: Vec<EvidenceEntry>` (VC Data Model 2.0
  `evidence`) and `related_resource: Vec<RelatedResource>`, both omitted from
  JSON when empty. A struct literal of `VerifiableCredential` must set them.
- **New integrity assertion field.** `IntegrityAssertion::camera_coverage`
  (`cameraCoverage`, omitted from JSON when absent): the fraction of
  committed windows that carried camera checks, set only when the profile
  includes the camera. A struct literal of `IntegrityAssertion` must set it;
  assertions without it serialize and hash as before.
- **New result fields.** `VerificationResult` gains `attestation`
  (`AttestationOutcome`), `verified_assurance_level`
  (`VerifiedAssuranceLevel`) and `coverage_statement_mismatch` (omitted from
  JSON while false).
- **`CredentialRequest` is no longer `Eq`.** It gains a field holding an
  `IssuancePolicy` (floating-point bounds), so it derives `PartialEq` only.
  A struct literal must set `issuance_policy`.
- **Trust classification.** `CredentialTrust::VerifiedSelfClaim` gains
  `attestation`; `VerifiedIssuerSigned` gains `attestation` and
  `organisation`. `TrustInvalidReason::InvalidAttestation` is new, and
  `TRUST_CALCULATION_VERSION` is 3.

### Added

- **Device attestation evidence** (`attestation`): an `evidence` entry of type
  `DeviceAttestationEvidence` carrying Apple App Attest or Google Play
  Integrity material, credential-bound (over the credential's
  `binding_digest`: subject, claim, integrity assertion and commitment root)
  or session-bound. `verify_evidence` reports an `AttestationOutcome`
  (`not_supplied`, `verified_credential_bound`, `verified_session_bound`,
  `unverifiable`, or `invalid` with a reason); invalid evidence rejects the credential.
  `verify_credential_with_attestation` takes the trust inputs
  (`AttestationTrust`); `verify_credential` keeps its signature and passes
  none. Only verified credential-bound evidence sets `verifiedAssuranceLevel`
  to `device_attested`, whatever level the integrity assertion states. The
  certificate and token checks are behind the `attestation` feature; without
  it evidence parses and verifies as `unverifiable`. The `test-support`
  feature adds deterministic synthetic App Attest chains and Play Integrity
  tokens for tests.
- **Organisation backing** (`org`): `organisation_backing(credential,
  descriptor)` reports whether the organisation's DNS-published descriptor
  lists the issuer key: `verified { name, domain }`, `key_not_listed`,
  `wrong_domain`, `invalid_descriptor` or `descriptor_not_supplied`. Backing
  never changes the verification result.
  `trust::classify_credential_with_organisation` and
  `CredentialTrust::self_issued()` carry it into the classification.
- **Coverage statement registry** (`coverage`): every published statement
  text, content-addressed by a `blake3:` digest. `statement`, `statements`,
  `resolve` (any published version, offline), `CURRENT_VERSION` (`"2"`) and
  `VERSIONS`. A credential names its statement in `relatedResource` (`id`,
  `digestSRI`, `mediaType`); the verifier rejects one whose named statement
  is not the integrity assertion's `coverageStatementDigest`.
- **Shared issuance policy** (`policy`, `integrity`): `IssuancePolicy`,
  `ProbePolicy`, `PolicyRefusal` (with a stable `code()`) and `evaluate`, the
  one rule an issuing app and a hosted service both judge, returning the first
  unmet requirement. A required assurance level is judged against the
  verified level, never the stated one. A degraded signal never carries a
  policy floor, except the camera when the assertion states `cameraCoverage`
  at or above `MIN_CAMERA_COVERAGE` (0.9, judged by
  `integrity::camera_coverage_counts`); without the field a degraded camera
  does not count. `TrustProfile`, `ProfileSignal`, `VerificationRung`,
  `PolicyFloor`, `evaluate_floor` and `MIN_CAMERA_COVERAGE` moved here from
  the studio crate.
- **Assessed credential evidence** (`assessed`): `AssessedCredentialEvidence`
  (`ASSESSED_CREDENTIAL_EVIDENCE_TYPE`), the `evidence` entry a role credential
  carries naming the credential it was issued on by `credentialId` and
  `integrityHash`, with the `attestation` outcome and
  `verifiedAssuranceLevel` the issuer established for it (`new`, `find`,
  `into_entry`, `assurance_level`). `policy::evaluate_assessed` judges a role
  credential's policy from that entry: its verified level, counted only as
  far as its own outcome verifies it, and its outcome for a floor's device
  attestation.
- **The policy in the request** (`exchange`): `CredentialRequest` gains an
  optional `issuance_policy`, the policy the organisation will judge the
  answer against, so the candidate sees it before starting. It is covered by
  the organisation's request proof and the holder's presentation signature;
  `verify_share` refuses a presented request whose policy differs from the
  expected one. Omitted from JSON when absent, so a request without one
  serialises byte-identically to 0.6.0. A request never carries the
  device-local `probe_connection_id`: `CredentialRequest::check` refuses one
  (called by `present_credential` and `verify_share`), and
  `IssuancePolicy::for_request` builds the policy without it.
- **Vectors**: credential vectors 13–23 (coverage statements, suspension,
  issuer objects, organisation backing), and separate attestation and
  issuance-policy vector sets with their own runners (policy vectors 20–22
  judge role credentials from their assessed-credential entry; 23–26 judge a
  camera floor from the stated camera coverage). The independent
  JavaScript verifier runs from any directory.

### Fixed

- Documentation: the integrity assertion's statuses include `review`;
  `device_attested` is achievable and reported as verified only from
  evidence; the credential proof is a Data Integrity proof
  (`eddsa-jcs-2022`), not a JWS; no key-rotation language remains.

## 0.6.0 and earlier

See the repository history.
