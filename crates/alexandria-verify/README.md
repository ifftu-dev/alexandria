# alexandria-verify

Verify [Alexandria](https://github.com/ifftu-dev/alexandria) credentials: W3C
Verifiable Credentials Data Model 2.0 secured with Data Integrity proof sets
(`proof` array of `DataIntegrityProof` entries, cryptosuites `eddsa-jcs-2022`
and `mldsa65-jcs-2024` via an extensible `SuiteRegistry`), Bitstring Status List
revocation and suspension, four-key DIF `did:peer:4` resolution, and JCS
canonicalization (RFC 8785).

New in 0.10.0: a pass mark per role in the issuance policy (`pass_mark`,
0.7 unless set), judged on every path against the score the rule can see, and
a role-policy check that refuses a policy no candidate could meet (`live`
without `issuer` custody, or a pass mark outside 0 to 1). The assessed
credential entry states the score it was issued on. The default policy now
asks for 70%. It breaks the 0.9 API; see [CHANGELOG.md](CHANGELOG.md).

`MIT OR Apache-2.0`, while the Alexandria application itself is
AGPL-3.0-or-later. That split is deliberate. Alexandria promises that checking a
credential is free, offline-capable, and permanent — a copyleft verification
library would contradict it, because an HR platform, a registrar, or an ATS
embedding this would have to publish their own product under the AGPL. The
ability to check a signature has to be everywhere to be worth anything.

## No I/O

The crate does not open a socket, a file, or a database. Verification needs
persistent state in four places — the long-form `did:peer:4` document for an
issuer whose short-form `did:peer:4zQm...` appears without an attached
`issuerDidDocument` (always hash-verified via SHA2-256 against the short DID;
legacy `did:key` identifiers are rejected outright), the bits
of the revocation and suspension status lists, whether something supersedes the
credential, and the credential's anchor receipt (`RECEIPT_VERSION = 2`: `kind: "cardano"` with
`network` + `signed_tx_cbor` for offline CBOR/witness verification, or
`kind: "opentimestamps"` with `.ots` v1 proofs and 80-byte Bitcoin block
headers) with the caller's ledger observation — and each arrives through the
`VerificationStore` trait. Inputs that are not per-credential state are plain
arguments: attestation trust inputs (`AttestationTrust`) and an organisation's
domain descriptor, which the caller resolves. The anchor lookup has a default that knows no
anchors. Otherwise the verifier recomputes the credential's hash, folds the
receipt's Merkle path up to the anchored root (RFC 9162 tree, BLAKE3), and
checks the root, the issuer and that the issuer's `#key-ed25519` key signed the
transaction (or verifies the OTS proof and Bitcoin block header PoW + Merkle
root) before setting `integrityAnchored`. `vc::anchor` also builds the
trees and audit paths, so issuers and verifiers share one implementation.

## Proof sets and `SuiteRegistry`

`VerifiableCredential.proof` is a JSON Data Integrity proof set (an array of
`DataIntegrityProof` objects). Every issuer and subject uses a four-key DIF
`did:peer:4` identity (`#key-ed25519`, `#key-mldsa65`, reserve `#key-slhdsa192s`,
and `#key-xwing`), carrying `issuerDidDocument` (or, inside a bundle, a
reference to its `did_documents` entry) so short-form `did:peer:4zQm...`
identifiers verify offline via SHA2-256 multihash. Built-in cryptosuites live in `SuiteRegistry`:

- **`eddsa-jcs-2022`** (W3C VC-DI-EdDSA 1.0): JCS, SHA-256, Ed25519
  (`#key-ed25519`, multicodec `0xed` / `0xed 0x01`), multibase base58btc (`z`).
- **`mldsa65-jcs-2024`** (W3C Quantum-Resistant Cryptosuites Editor's Draft):
  JCS with `injectContext`/`hoistContext`, SHA-384 96-byte `hashData`, pure
  FIPS 204 ML-DSA-65 with empty context string (`fips204`, `#key-mldsa65`),
  multibase base64url-nopad (`u`), multicodec `0x1211` (`0x91 0x24`).

`VerificationPolicy.required_suites` names the cryptosuites a credential's
proof set MUST carry and verify. By default Alexandria requires both
`eddsa-jcs-2022` and `mldsa65-jcs-2024`; single-proof credentials are rejected
with `missing_required_suites` populated on `VerificationResult` and the
distinct `missing_required_suite` invalid reason in `trust::TrustInvalidReason`
(calculation version 7). Callers verifying external single-suite issuers can
override `VerificationPolicy.required_suites` and register custom suites in
`SuiteRegistry`.

```rust
use alexandria_verify::{
    NullStore,
    vc::{AcceptanceDecision, VerificationPolicy, verify::verify_credential},
};

// NullStore supplies no external status or key-registry state. A signed
// credential that references an absent status list remains pending.
let store = NullStore;
let policy = VerificationPolicy::default();
let result = verify_credential(&store, &credential, "2026-08-13T00:00:00Z", &policy);

assert!(result.valid_signature);
if credential.credential_status.is_some() {
    assert_eq!(result.acceptance_decision, AcceptanceDecision::Pending);
}
```

Implement `VerificationStore` over whatever you actually have — SQLite,
Postgres — and the same verification logic runs against it. Verification reads
a status list through `VerificationStore::status_list(entry, issuer)`, which
returns the bits and, when the store knows it, the `validFrom` its issuer
signed. Its default asks `status_list_bits` and carries no date; a store whose
lists came from an untrusted party overrides it to count a list only for the
credentials whose issuer signed it. `tests/no_io_deps.rs` fails the build if a
dependency that reaches the outside world is ever added.

New Alexandria credentials refer to adjacent bits in a single signed list,
with revocation at the even index and suspension at the following index.
The verifier also accepts single-purpose lists for earlier credentials.
It checks that the signed list declares the purpose of each referenced entry.

## Credential bundles

`bundle::open(bytes)` opens a credential bundle and returns its credentials
and a `BundleStore` built from it; `OpenedBundle::verify` checks every
credential against that store. Bundles carry `did_documents` (long-form
`did:peer:4zQm...:z...` documents, hash-verified on open) alongside credentials
and `status_list_credentials` so short-form `did:peer:4` issuers verify offline
even if a credential omits `issuerDidDocument`. Each issuer's document is
carried once: `CredentialBundle::carry_documents_once` moves attached documents
into `did_documents` and leaves the issuer's short DID in `issuerDidDocument`,
and opening restores the document before verifying, so every credential and
list is checked as the exact document its issuer signed. A reference whose
document the bundle does not carry leaves the issuer key missing. A bundle
comes from the person presenting it,
so a list in `status_list_credentials` counts for a credential only when its
proof verifies, its issuer is the credential's issuer, its `id` is the list the
credential's status entry names, and its purpose is the entry's purpose. A list
that is present but fails one of these leaves the credential pending with the
`*_unavailable` reason; an absent list, including one carried only as an
unsigned row in a format 1.0 bundle, with the `*_missing` reason. The bundle is
refused as a whole only when it is not a bundle, exceeds `BUNDLE_JSON_LIMITS`
or the per-credential limits, holds a credential entry that does not decode,
or declares a version other than `FORMAT_VERSION` (2.0) or
`LEGACY_FORMAT_VERSION` (1.0). An optional field of the wrong shape reads as
absent and a list document that does not decode is skipped, so its credentials
are pending instead.

Each result's `status_valid_from` is the earliest `validFrom` among the signed
lists read for it: the bundle proves the status as of then, and nothing later.

## Attestation, organisation backing and policy

- **Device attestation** (`attestation`). A credential may carry one
  `DeviceAttestationEvidence` entry in `evidence`: App Attest or Play Integrity
  material that is credential-bound (over the credential's binding digest) or
  session-bound. `verify_credential_with_attestation` takes the trust inputs
  and sets `attestation` and `verifiedAssuranceLevel` on the result. Only
  verified credential-bound evidence from the attempt's own device reads
  `device_attested`; a paired phone's reads `companion_attested`, and the
  outcome says `companion` for either binding. The assertion's own
  `assuranceLevel` is the issuer's word. Invalid evidence
  rejects. The certificate and token checks are behind the `attestation`
  feature; without it evidence verifies as `unverifiable`. `test-support`
  adds synthetic chains and tokens for tests.
- **Organisation backing** (`org`). The issuer may be an object with the
  signing key's DID as `id` and the organisation's `name` and `domain`.
  `organisation_backing` checks the key against the domain's descriptor and
  never changes the verification result.
  `trust::classify_credential_with_organisation` carries it into the
  classification.
- **Coverage statements** (`coverage`). Every published statement text, by
  digest, resolvable offline. Version 3 says, below `live`, that a second
  device or person was not ruled out. A credential that names a statement in
  `relatedResource` other than its assertion's `coverageStatementDigest` is
  rejected.
- **Answer custody** (`custody`). The assertion's `answerCustody` says
  whether the candidate's `device` or the `issuer` held the answers (absent
  reads `device`). A role credential from a hosted attempt carries a
  `HostedAttemptEvidence` entry. Verification rejects `issuer` custody on a
  self-issued credential and a hosted attempt entry that is self-issued,
  malformed or beside another custody, reporting `custodyDefects`.
- **Issuance policy** (`policy`, `integrity`). `policy::evaluate` is the one
  rule an issuing app and a hosted service apply to a credential's integrity
  assertion and attestation outcome, returning the first unmet requirement
  with a stable code. `evaluate_assessed` judges a role credential from its
  `AssessedCredentialEvidence` entry (`assessed`), `evaluate_hosted` from its
  `HostedAttemptEvidence` entry. A required answer custody is judged first,
  then the pass mark (`pass_mark`, `DEFAULT_PASS_MARK` 0.7 while unset)
  against the score each entry point sees: the hosted entry's grade, the
  assessed entry's score, or the score `evaluate`'s caller passes
  (`claim_score`). `IssuancePolicy::check_role_policy` is for the places a
  role's policy is saved: it refuses the `live` rung without `issuer` custody
  and a pass mark outside 0 to 1. The
  required rung is judged on the strict ladder, where `probed` and above need a probe
  step with every probe satisfied. A floor's device attestation counts only
  for the attempt's own device, never a paired phone. A policy floor counts
  the camera despite degraded windows only when the assertion states
  `cameraCoverage` of at least `MIN_CAMERA_COVERAGE` (0.9).

## Untrusted input

`json::parse_untrusted` and `json::decode_untrusted` parse bytes from a peer, a
file, or a service under explicit `JsonLimits` before any typed decoding or
signature work. They refuse, as distinct errors:
- documents over the byte limit, checked before parsing;
- nesting deeper than the depth limit;
- arrays, objects, or strings over their limits;
- duplicate object keys at any depth;
- numbers outside JavaScript's exact integer range (±2^53−1) or non-finite;
- trailing bytes.

`vc::decode_credential` applies `vc::CREDENTIAL_JSON_LIMITS`:
- 256 KiB;
- depth 32;
- 4096 array elements;
- 256 object entries;
- 64 KiB strings.

A payload that holds several credentials may have its own outer limits, but
each credential in it must still pass these.
`tests/credential_limits.rs` checks every limit at its exact boundary and one
past it.

## Trust classification

A valid signature says who signed a credential, not that the signer is approved
for anything. `trust::classify_credential` turns a verification result into a
provenance state: `Invalid` (with reason codes), `Pending` (with the missing
evidence), `VerifiedSelfClaim`, `VerifiedIssuerSigned`, or
`VerifiedCourseEndorsement`. It rechecks the supplied result against the
credential, so a result for another credential or an `accept` that contradicts
its own flags is invalid.

A self-claim is only classified as course-endorsed when its signed evidence
references name the exact course document and completion root of a supplied
`CourseCompletionBinding`, the binding matches the expected network and subject,
and distinct authorized attestors meet the signed policy threshold. These states
carry no privilege; policy qualification is a separate decision.

## Interoperability

`tests/vectors/` holds signed credentials with known-good and known-bad
outcomes, plus `independent-verifier.mjs` — a small Node implementation
written against the specification rather than against this code, verifying both
`eddsa-jcs-2022` and `mldsa65-jcs-2024` proofs against four-key DIF `did:peer:4`
identities using Node's built-in OpenSSL
crypto. It passes all 35 credential vectors (including tampered ML-DSA-65 proof,
missing required suite, tampered `issuerDidDocument`, and legacy `did:key`
rejection cases), the W3C / NIST ACVP / Wycheproof FIPS 204
KATs in `tests/vectors/mldsa65/`, the exact-byte limit vectors in
`tests/vectors/limits/`, and the course completion endorsement vectors in
`tests/vectors/endorsements/`. `tests/limit_vectors.rs` and
`tests/endorsement_vectors.rs` check those against this crate, and the app's
endorsement import consumes the same endorsement bytes. The attestation
(`tests/vectors/attestation/`) and issuance policy
(`tests/vectors/issuance-policy/`) sets have their own Rust runners, as do the
bundle vectors (`tests/vectors/bundles/`, run by `tests/bundle_vectors.rs`):
whole bundles, including forged and stripped ones, with the result expected
for each credential. Access grants with record scopes
(`tests/vectors/access/`, run by `tests/access_vectors.rs`) and signed record
exports (`tests/vectors/record-export/`, run by `tests/record_export.rs`) have
theirs too. If you are writing your own verifier in another language, start there:
the vectors are the contract, and this crate is one implementation of it.

Presentations (`vc::presentation`) are W3C Verifiable Presentations with a
holder `DataIntegrityProof` of purpose `authentication`, bound to the
verifier's `challenge` and `domain` and valid for at most five minutes; the
credential exchange (`exchange`) is built on them.

Each proof in the proof set uses a standard W3C Data Integrity cryptosuite
(`eddsa-jcs-2022` and `mldsa65-jcs-2024`), so a general-purpose Data Integrity
verifier that supports those suites (for example `@digitalbazaar/data-integrity`
with `@digitalbazaar/eddsa-jcs-2022-cryptosuite` for the classical proof)
verifies an Alexandria credential without any Alexandria code. The one detail
independent implementations get wrong is the status list bit order: Bitstring
Status List counts from the most significant bit of each byte.

A credential's `statusListCredential` is either a `urn:` (the list travels
between nodes and in credential bundles) or the URL a host serves it at,
`{origin}/status-lists/{issuer}/{n}` — `vc::status::list_url` and
`parse_list_url` go between the two. A verifier that fetches such a URL hands
the document to `vc::status::verify_fetched_list(document, url, issuer,
purpose)`, which accepts it only as that list, issued and signed by that
issuer, and returns the bitstring; the crate does no I/O itself.

## Browser build

`crates/alexandria-verify-wasm` wraps this crate for JavaScript with
`wasm-bindgen`, under the same licence and with no I/O. It has three calls:
`inspect(input)` says what the input is, how many credentials it holds and
which TXT names to look up for the organisations they name;
`verify(input, now, dnsAnswers?, trust?)` returns, per credential, the
decision, pending reasons, the full result, the provenance case and the status
date; and `verify_anchor(credentialJson, receiptJson, bitcoinHeader?)` verifies
a v2 Cardano or OpenTimestamps `AnchorReceipt` completely offline. All return
codes, never sentences, and throw a JSON error code for input they cannot read. The input is a share link or its fragment, a bundle of either
format version, a bare credential or an array of credentials. It applies the
default policy, and its tests run every credential, bundle and attestation
vector against this crate.

`scripts/build-verify-wasm.sh` builds it (a clang that targets wasm32,
`llvm-ar`, and the `wasm-bindgen` CLI at the version `Cargo.lock` pins) into
`target/verify-wasm/alexandria-verify-wasm-<version>.tar.gz` with a `.sha256` beside it: the
module, its JavaScript glue and `trust.json`, the attestation trust inputs
generated from the app's network profile. Each app release on GitHub carries
that archive.

## Licence

MIT OR Apache-2.0, at your option.

## Holder-authorized credential exchange

`exchange` defines `alexandria-credential-exchange/1`: an organisation request
and the holder's answer, a Verifiable Presentation carrying one complete
credential and the exact request it answers. The holder's proof binds the
request, audience (`domain`), nonce (`challenge`), subject, skill, network,
taxonomy digest, and validity window. Shares expire within five minutes.
Receiving applications must load the expected request from their own store and
enforce atomic replay handling.

A request may carry `issuance_policy`, the policy the organisation will judge
the answer against before issuing its own credential. It is part of the
request, so the organisation's request proof and the holder's presentation
signature both cover it, and `verify_share` refuses a share whose request
differs from the expected one. A request never names a device's model
connection: `CredentialRequest::check` refuses one carrying
`probe_connection_id`, and `IssuancePolicy::for_request` builds a policy
without it.

A new-assessment request additionally requires an `AssessmentCredential` with
`assessment-items-bloom-v1`, terminal integrity, and an evidence reference
`request:<id>:<nonce>`. The receiver must check issuance after invitation and
apply its configured taxonomy policy. This is an authenticity and binding
contract, not proof that the holder-controlled device is tamper-proof.

Only a holder who is also the credential issuer may include `IssuerState` in
the signed disclosure. It represents that issuer's current lifecycle assertion;
it does not turn self-issued evidence into independent corroboration. Third-party
status not supplied through a trusted verification store remains pending.
`verify_share` returns the ordinary accept/pending/reject result. Receivers must
preserve that distinction and record the verification time.
