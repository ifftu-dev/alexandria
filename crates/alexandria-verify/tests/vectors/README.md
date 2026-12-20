# Alexandria credential test vectors

Signed credentials with known-correct verification outcomes. Written so that an
independent verifier — in any language — can be checked against this one and
shown to agree.

Nothing here depends on Alexandria being reachable, running, or involved. Each
file is self-contained: the credential, whatever state verification needs, the
verification time, the policy, and the expected result. There is no network
access anywhere in the verification path.

## What a verifier needs

Five primitives, and no more:

- **JCS** — JSON Canonicalization Scheme, [RFC 8785](https://www.rfc-editor.org/rfc/rfc8785)
- **SHA-256** and **Ed25519** ([RFC 8032](https://www.rfc-editor.org/rfc/rfc8032)) — for `eddsa-jcs-2022`
- **SHA-384** and **ML-DSA-65** (pure [FIPS 204](https://csrc.nist.gov/pubs/fips/204/final) with empty context string) — for `mldsa65-jcs-2024`

`proof` is a W3C Data Integrity proof set (a JSON array of `DataIntegrityProof`
entries). Alexandria credentials carry both `eddsa-jcs-2022`
([VC Data Integrity 1.0](https://www.w3.org/TR/vc-data-integrity/),
[VC-DI-EdDSA 1.0 §3.3](https://www.w3.org/TR/vc-di-eddsa/#eddsa-jcs-2022)) and
`mldsa65-jcs-2024` (W3C Quantum-Resistant Cryptosuites Editor's Draft), so any
conforming Data Integrity verifier supporting those suites accepts them as-is.
You do **not** need JSON-LD tooling: both suites canonicalize JSON, not RDF.
`@context` is covered by the signature like any other field, and nothing expands
or dereferences it.

## The algorithm, in short

1. Take the credential without its `proof` array. Canonicalize it with JCS.
2. For each proof entry in the `proof` array:
   - Take the proof without `proofValue`. If it carries `@context`, check that
     it matches the credential's `@context` (`hoistContext`); otherwise inject
     the credential's `@context` (`injectContext`). Canonicalize that proof
     configuration with JCS.
   - For **`eddsa-jcs-2022`**: `hashData = SHA-256(canonical proof configuration) || SHA-256(canonical document)` (64 bytes). `proofValue` is multibase base58btc (`z`) of the 64-byte Ed25519 signature over `hashData`.
   - For **`mldsa65-jcs-2024`**: `hashData = SHA-384(canonical proof configuration) || SHA-384(canonical document)` (96 bytes). `proofValue` is multibase base64url-nopad (`u`) of the 3,309-byte pure FIPS 204 ML-DSA-65 signature over `hashData` (empty context string).
   - Check the proof options: `type` is `DataIntegrityProof`, `cryptosuite` is
     a supported suite in `SuiteRegistry`, `proofPurpose` is `assertionMethod`,
     and `verificationMethod` is `<issuer DID>#key-ed25519` (for
     `eddsa-jcs-2022`) or `<issuer DID>#key-mldsa65` (for `mldsa65-jcs-2024`)
     matching the corresponding `assertionMethod` key in the issuer's
     hash-verified `did:peer:4` document. References to `#key-slhdsa192s`
     (reserve key), `#key-xwing` (sealing key), or unknown fragments are
     rejected.
3. Every recognized proof in the proof set MUST verify, and every suite listed
   in `policy.required_suites` (default: `["eddsa-jcs-2022", "mldsa65-jcs-2024"]`)
   MUST be present and verified. Missing required suites are recorded in
   `missingRequiredSuites` and reject the credential (distinct
   `missing_required_suite` trust invalid reason).
4. Apply the remaining checks: expiry, subject binding, the revocation and
   suspension status lists, supersession, the coverage statement cross-check,
   answer custody, and the supplied verification policy.
5. Return `accept`, `pending`, or `reject`. Missing issuer-key or referenced
   status-list evidence is pending. A failed cryptographic/policy check, a
   missing required suite, or an invalid status reference is rejected.

## Presentations

A holder presents credentials as a W3C Verifiable Presentation secured the
same way: `proof.type` `DataIntegrityProof`, cryptosuite `eddsa-jcs-2022`,
`proofPurpose` `authentication`, `challenge` = the verifier's nonce, `domain`
= the verifier's audience, `created` and `expires` at most 300 seconds apart,
`verificationMethod` = `<holder DID>#<fragment>`. The hash data is computed
exactly as for a credential (steps 1–4 above) over the presentation document.
Verify the holder's signature first, then each credential inside
`verifiableCredential` on its own terms.

## Resolving the issuer key

Alexandria uses four-key [DIF `did:peer:4`](https://identity.foundation/peer-did-method-spec/#method-4-short-form-and-long-form)
exclusively; legacy `did:key` and all other DID methods are rejected outright
(`35-legacy-did-key-rejected.json`).

A `did:peer:4` has a 57-character short form (`did:peer:4zQm...`) and a long
form (`did:peer:4zQm...:z...`):

```text
encoded_doc = "z" + base58btc([0x80, 0x04] || compact_json_utf8)
hash        = "z" + base58btc([0x12, 0x20] || SHA2-256(encoded_doc.as_bytes()))
short_did   = "did:peer:4" + hash
long_did    = "did:peer:4" + hash + ":" + encoded_doc
```

The decoded JSON Input Document (`@context` including DID Core v1 and Multikey
v1, max 32 KiB) commits to exactly four `Multikey` verification methods:

- `#key-ed25519` (`authentication`, `assertionMethod`): multicodec `0xed`
  (`0xed 0x01`), 32 B, multibase `z` (base58btc)
- `#key-mldsa65` (`assertionMethod`): multicodec `0x1211` (`0x91 0x24`),
  1,952 B, multibase `u` (base64url-nopad)
- `#key-slhdsa192s` (`verificationMethod` only — reserve key, rejected for
  routine proofs): multicodec `0x1224` (`0xa4 0x24`), 48 B, multibase `u`
- `#key-xwing` (`keyAgreement`): multicodec `0x120e` (`0x8e 0x24`), 1,216 B,
  multibase `u`

Resolution order:

1. **Long-form `issuer`**: decode and verify the SHA2-256 multihash directly
   (if `issuerDidDocument` is also present, it must match identically).
2. **Short-form `issuer` with attached `issuerDidDocument`**: verify that
   `issuerDidDocument` hashes to `issuer` and decode all four keys. A tampered
   attached document rejects immediately without consulting the store
   (`34-tampered-did-document.json`). A poisoned `store.didDocuments` entry
   cannot override a valid attached document (`08-did-key-ignores-registry.json`).
3. **Short-form `issuer` without `issuerDidDocument`**: look up
   `store.didDocuments[issuer]` and verify that the returned long-form document
   hashes to `issuer`. Missing documents leave the credential `pending` with
   `issuer_key_missing` (`12-missing-issuer-key.json`).

The issuer is either the DID string or an object whose `id` is the DID, with
other properties (an organisation's `name` and `domain`) covered by the proof
like any other field. Resolve the document and check each proof's
`verificationMethod` against `id`.

## What a bare credential cannot tell you

A credential carrying a long-form `did:peer:4` or an attached
`issuerDidDocument` is self-certifying, so the proof set verifies with nothing
but the document in front of you. Status does not: a credential names its revocation
and suspension lists; it does not carry them. That needs no contact with
Alexandria, only having been given the lists, which is what a credential
*bundle* is for: it carries the issuer's signed status list documents and
long-form `did_documents` next to
the credentials, and verifies entirely offline. A list in a bundle counts only
when the credential's issuer signed it; see [Bundle vectors](#bundle-vectors).
A status
list named by an `https` URL (`{origin}/status-lists/{issuer}/{n}`) can also be
fetched from that URL: the document served there is the signed
`BitstringStatusListCredential` whose `id` is the URL. A verifier that fetches
one checks `id`, issuer and signature before reading a bit — the reference
implementation is `verify_fetched_list` in `src/vc/status.rs`, and
`scripts/demo/verify-credential.mjs` in the app shows the same check in Node.
The vectors themselves stay offline: their lists are supplied in `store`.

## Status lists

`credentialStatus` is one [Bitstring Status List](https://www.w3.org/TR/vc-bitstring-status-list/)
entry (`BitstringStatusListEntry`) or a list of them. Alexandria issues two at
the same index: `statusPurpose` `revocation` (list number 1) and `suspension`
(list number 2). Each entry's bit decides only its own purpose; an entry of
another purpose is skipped. `statusListIndex` is a bit index into the
list named by `statusListCredential`. Bit *n* is byte `n / 8`, bit `n % 8`
counted **from the most significant bit** — so index 9 is byte 1, mask `0x40`.
Getting this backwards is the single most common interoperability bug, which
is why `07-revoked.json` exists. The published list is a
`BitstringStatusListCredential` whose subject carries the bitstring GZIP-compressed
and multibase base64url encoded (`u…`); the vectors supply the decoded bytes as hex.

A status list the verifier does not have is not evidence of revocation or active
status. The verifier returns `pending` with `status_list_missing` (or
`suspension_list_missing` for the suspension entry); it does not accept the
credential or label it revoked. A storage failure is separately reported as
`status_list_unavailable` (`suspension_list_unavailable`). A malformed or out-of-range bit index
sets `statusValid` to false and rejects the credential.

## Coverage statements

An integrity assertion names the coverage statement it was issued under by
`coverageStatementDigest` (`blake3:` + 64 hex). A credential may name it again
in `relatedResource` as `{ id, digestSRI, mediaType }`, where `id` is
`urn:alexandria:coverage-statement:{digest}` or a URL ending in
`/coverage-statements/{digest}`. When the digest in any such `id` differs from
`coverageStatementDigest`, the credential names two statements: set
`coverageStatementMismatch` and reject. The check needs no registry and no
BLAKE3. `digestSRI` is for readers who fetch the statement bytes; the
statement texts themselves are in the crate's `coverage` registry.

## Answer custody

An integrity assertion may state `answerCustody`: `device` when the candidate's
device held the items and their answers, `issuer` when the answers never left
the issuer. An assertion without it reads as `device`. A credential is
self-issued when its issuer DID is its subject's.

An organisation's role credential from a hosted attempt carries one `evidence`
entry of type `HostedAttemptEvidence`: `attemptId`, `answerCustody` (`issuer`),
`gradedBy` (`issuer`), the issuer's `score` (a fraction in [0,1], omitted when
it states none), the issuer's `probe` summary (omitted when no probe step ran),
the `attestation` outcome and the `verifiedAssuranceLevel` the issuer found.

Set `custodyDefects` (omitted from `expect` while empty), in this order, and
reject when any is set:

| Code | When |
|---|---|
| `issuer_custody_self_issued` | A self-issued credential states `issuer` custody: nobody holds answers away from themselves |
| `issuer_custody_unproven` | A credential that is not self-issued states `issuer` custody with no `HostedAttemptEvidence` entry: only a hosted attempt shows the issuer held the answers, and a candidate's second key is not self-issued by the DID test |
| `hosted_attempt_self_issued` | A self-issued credential carries a `HostedAttemptEvidence` entry |
| `hosted_attempt_invalid` | More than one entry, or one that does not parse, does not say `answerCustody` and `gradedBy` `issuer`, or states a `score` outside [0,1] |
| `hosted_attempt_custody_mismatch` | An entry beside an assertion that does not state `issuer` custody, or beside no assertion |

## Organisation backing

A vector may supply `organisationDescriptor`, the `alexandria-org/1` record an
organisation publishes in its domain's DNS TXT record (`domain`, `name`,
`keys`: one to eight short-form `did:peer:4zQm...` identifiers), and `expectOrganisationBacking`.
Backing is judged apart from the verification result, which it never changes:

| Outcome | When |
|---|---|
| `descriptor_not_supplied` | No descriptor was given |
| `invalid_descriptor` | The descriptor fails its own checks (format, normalised domain, name, key list) |
| `wrong_domain` | The issuer object names a different `domain` |
| `key_not_listed` | The descriptor does not list the issuer key. The signature still verifies |
| `verified` | Listed: report the descriptor's `name` and `domain`, not the issuer object's |

## File format

```jsonc
{
  "description": "what this case asserts, in a sentence",
  "verificationTime": "2026-06-01T00:00:00Z",   // the `now` to verify against
  "policy": { ... },                            // acceptance rules
  "credential": { ... },                        // the signed credential
  "store": {                                    // optional; empty = no local context
    "didDocuments": { "<short did:peer:4>": "<long did:peer:4>" }, // cached issuer documents
    "statusLists":  { "<list id>": "<hex bytes>" },  // bitmaps named by status entries
    "superseded":   [ "<credential id>" ]
  },
  "organisationDescriptor": { ... },            // optional, see above
  "expectOrganisationBacking": { "outcome": ... },  // optional
  "expect": { ... }                             // the required result
}
```

Compare at least `validSignature`, `issuerResolved`, `missingRequiredSuites`
(omitted from `expect` while empty), `statusValid`, `expired`,
`revoked`, `suspended`, `subjectBound`, `coverageStatementMismatch` (omitted
from `expect` while false), `custodyDefects` (omitted while empty),
`pendingReasons`, and `acceptanceDecision`. Every
`expect` here also carries `attestation` (`not_supplied`) and
`verifiedAssuranceLevel` (`local`); the attestation set below exercises them. The
booleans matter independently of the decision: policy changes the decision,
never the facts. `09` and `05` are the same expired credential, and differ only
in what the policy does about it.

## The suite

| Vector | Asserts |
|---|---|
| `01-valid` | The happy path: signature, self-resolution, acceptance |
| `02-tampered-payload` | A claim altered after signing. The sharpest test of a JCS implementation — a verifier that canonicalizes differently may wrongly accept |
| `03-wrong-signing-key` | Signed by a key the issuer DID does not name |
| `04-malformed-proof-value` | `proof.proofValue` is not a multibase Ed25519 signature. Must reject, not error |
| `05-expired` | `validUntil` precedes the verification time |
| `06-non-did-subject` | Subject id is not a DID, so nothing is bound |
| `07-revoked` | Status-list bit set. Pins the bit-order convention |
| `08-did-key-ignores-registry` | A `did:peer:4` issuer with a hash-verified `issuerDidDocument` alongside a poisoned `store.didDocuments` entry mapping that DID to another key; the attached document verifies and the poisoned store entry cannot redirect verification |
| `09-expired-permissive-policy` | Same expired credential, policy does not reject. `expired` stays true |
| `10-type-not-allowed` | Every cryptographic check passes; policy still rejects |
| `11-missing-status-list` | Signature verifies, but the referenced status list is absent; decision is pending |
| `12-missing-issuer-key` | A short-form `did:peer:4` issuer with no attached `issuerDidDocument` and no matching document in `store.didDocuments`; decision is pending with `issuer_key_missing` |
| `13-coverage-statement-v1` | A version-1 statement named by digest alone; accepted |
| `14-coverage-statement-v2` | A version-2 statement named by digest and by a `relatedResource` URL; accepted |
| `15-coverage-statement-mismatch` | `relatedResource` names a different statement; rejected with `coverageStatementMismatch` |
| `16-suspended` | Revocation and suspension entries; the suspension bit is set, so rejected and not revoked |
| `17-reinstated` | The same credential with the suspension bit cleared; accepted |
| `18-suspension-list-missing` | Suspension list absent; pending with `suspension_list_missing` |
| `19-object-issuer` | Issuer object with `name` and `domain`; accepted, backing `descriptor_not_supplied` |
| `20-organisation-backing-verified` | The descriptor lists the key; backing `verified` with the descriptor's name |
| `21-organisation-key-not-listed` | The key was removed from the descriptor; backing `key_not_listed`, still accepted |
| `22-organisation-wrong-domain` | A descriptor for another domain; backing `wrong_domain` |
| `23-organisation-invalid-descriptor` | A descriptor that fails its checks; backing `invalid_descriptor` |
| `24-device-custody-self-issued` | A self-issued credential stating `device` custody under a version-3 statement; accepted |
| `25-issuer-custody-self-issued` | A self-issued credential stating `issuer` custody; rejected with `issuer_custody_self_issued` |
| `26-hosted-attempt-issuer-signed` | An organisation's role credential with a `HostedAttemptEvidence` entry and `issuer` custody; accepted |
| `27-hosted-attempt-self-issued` | A hosted attempt entry on a self-issued credential; rejected with `issuer_custody_self_issued` and `hosted_attempt_self_issued` |
| `28-hosted-attempt-custody-mismatch` | A hosted attempt entry beside `device` custody; rejected with `hosted_attempt_custody_mismatch` |
| `29-hosted-attempt-graded-by-device` | A hosted attempt entry that says the device graded; rejected with `hosted_attempt_invalid` |
| `30-issuer-custody-unproven` | A credential signed by a key other than its subject's stating `issuer` custody with no hosted attempt entry; rejected with `issuer_custody_unproven` |
| `31-hosted-attempt-score-out-of-range` | A hosted attempt entry stating a score above 1; rejected with `hosted_attempt_invalid` |
| `32-tampered-mldsa65-proof` | Classical `eddsa-jcs-2022` proof is intact, but the post-quantum `mldsa65-jcs-2024` `proofValue` was tampered with; both proofs must verify, so rejected |
| `33-missing-required-suite` | Credential carrying only an `eddsa-jcs-2022` proof under Alexandria's default hybrid policy; rejected with `missingRequiredSuites: ["mldsa65-jcs-2024"]` |
| `34-tampered-did-document` | A `did:peer:4` credential whose attached `issuerDidDocument` hashes to a different short DID than `issuer`; rejected before any signature is accepted |
| `35-legacy-did-key-rejected` | A legacy `did:key` issuer credential; rejected outright because only four-key `did:peer:4` identities are accepted |

`mldsa65/` holds official W3C `mldsa65-jcs-2024` hashing/signing vectors and
NIST ACVP / Wycheproof FIPS 204 ML-DSA-65 known-answer tests.

The suite contains accepted, rejected, and pending cases, including independent
signature, missing-required-suite, expiry, subject-binding, revocation,
suspension, type-policy, coverage-statement, answer-custody, organisation-backing
and missing-evidence outcomes.

## Bundle vectors

`bundles/` holds whole credential bundles, as a presenter would hand them
over. Each file is a `description`, a `verificationTime`, a `policy`, the
`bundle`, and `expect`: one entry per credential, in bundle order, with
`credentialId`, `acceptanceDecision`, `pendingReasons`, `revoked`, `suspended`
and, when a dated list was read, `statusValidFrom`.

A bundle comes from the person presenting it, so a list in its
`status_list_credentials` counts for a credential only when all four hold: its
proof verifies against the `#key-ed25519` key committed in its issuer's
hash-verified `did:peer:4` document (carried on the list, on a credential's
`issuerDidDocument`, or in `did_documents`), its issuer is the credential's
issuer, its `id` is the list the credential's status entry names, and its
`statusPurpose` is the entry's purpose. A format 2.0 bundle carries each
issuer's document once, in `did_documents`; its credentials and lists keep the
issuer's short DID in `issuerDidDocument` as a reference, and a reader restores
the document before verifying. A list document present under that
`id` that fails any of them is pending with `status_list_unavailable`
(`suspension_list_unavailable`); an absent list, including one carried only as
an unsigned `status_lists` row in a format 1.0 bundle, is pending with
`status_list_missing` (`suspension_list_missing`). A reject still outranks a
pending reason. `statusValidFrom` is the earliest `validFrom` among the lists
read for the credential.

| Vector | Asserts |
|---|---|
| `01-signed-list-clear` | Both bits clear in one issuer-signed list; accepted, dated by that list |
| `02-signed-revocation-set` | The combined list has the revocation bit set; rejected |
| `03-legacy-unsigned-row` | Format 1.0, the list only as an unsigned row clearing a revoked credential; pending with `status_list_missing` |
| `04-altered-bits` | The list's `encodedList` replaced after signing; pending with `status_list_unavailable` |
| `05-list-from-another-issuer` | The list is genuinely signed, by another issuer under its own DID; pending with `status_list_unavailable` |
| `06-list-of-the-wrong-purpose` | The issuer's list, but a suspension list where a revocation list is named; pending with `status_list_unavailable` |
| `07-revoked-with-bad-suspension-list` | Revoked on a good list, suspension list altered; rejected, still reporting `suspension_list_unavailable` |
| `08-one-bad-list-among-several` | Three credentials, one naming an altered list; only that one is pending |
| `09-list-signed-by-another-key` | The list names the credential's issuer but another key signed it; pending with `status_list_unavailable` |
| `10-legacy-signed-document` | Format 1.0 with a clearing row and the issuer's signed document with the bit set; the row is not read, rejected |
| `11-issuer-document-not-carried` | The credential and the combined list refer to their issuer's document, which `did_documents` does not carry; pending with `status_list_unavailable`, `suspension_list_unavailable` and `issuer_key_missing` |
| `12-one-list-suspended-not-revoked` | The combined list sets only the suspension bit; suspended and not revoked |

`tests/bundle_vectors.rs` runs them against `alexandria_verify::bundle`, and
the app's demo verifier (`scripts/demo/verify-credential.test.mjs`) and the
browser build (`crates/alexandria-verify-wasm`) must agree.
The independent verifier below does not check this set.

## Access vectors

`access/` holds signed access grants (`alexandria-grant/1`), including record
shares. Each file is a `description`, `now`, the `signed` grant statement,
optionally the `request` it answers or the `current` statement it follows, and
`expect`: `accept`, `malformed`, `bad_signature`, `stale`, `mismatch` or
`expired`. The outcome is the first refusal of: verifying the signature and
freshness at `now`, validating the request and checking the grant answers it,
then checking an update follows the current statement.

A record scope names 1 to 64 distinct courses and kinds that always include
`completion`; a grant must name the account its records carry. A grant may not
share a course or kind that was not asked for, and an update may narrow the
scope but may not widen it or change the account.

| Vector | Asserts |
|---|---|
| `01-skills-grant-without-records` | A skills grant with no `records` field keeps its bytes; accepted |
| `02-record-share-derived-account` | A record-only share under the account the app derived; accepted |
| `03-record-share-narrowed` | One of two courses, completion only; accepted |
| `04-record-share-proposed-account` | The account the organisation proposed; accepted |
| `05-record-share-wider-courses` | A course that was not asked for; `mismatch` |
| `06-record-share-unrequested-kind` | Interaction records when only completion was asked for; `mismatch` |
| `07-records-not-asked-for` | Records in answer to a skills-only request; `mismatch` |
| `08-grants-nothing` | No skills and no records; `malformed` |
| `09-record-scope-without-completion` | Interaction records alone; `malformed` |
| `10-record-scope-duplicate-course` | One course named twice; `malformed` |
| `11-grant-without-account` | No account for the records; `malformed` |
| `12-record-scope-tampered` | A course added after signing; `bad_signature` |
| `13-update-narrows-records` | An update dropping a course and the interaction records; accepted |
| `14-update-widens-records` | An update adding interaction records back; `mismatch` |
| `15-update-changes-account` | An update moving the records to another account; `mismatch` |
| `16-revoke-record-share` | A revoke with no skills and no scope; accepted |
| `17-record-share-stale` | Signed an hour before it is checked; `stale` |

`tests/access_vectors.rs` runs them, and the hosted service runs the same files
from its vendored copy. The independent verifier below does not check this set.

## Record export vectors

`record-export/` holds exact-byte statement files, detached signature files and
`manifest.json`, which pairs each statement file with a signature file and the
outcome it must produce: `accept` (with the expected `signer`), `wrong_file`,
`bad_signature`, `unknown_format`, `malformed` or `invalid_signer`. A signature
file is `{format, signer, signer_did_document, sha256, signature}` with
`format` `alexandria-record-export/1`; `signer` is the learner's short-form
`did:peer:4zQm...`, `signer_did_document` carries the hash-verified long-form
`did:peer:4zQm...:z...` document, and the signature is Ed25519 by
`#key-ed25519` over the ASCII format tag, one zero byte, then the statement
file's exact bytes. `tests/record_export.rs` runs them against
`alexandria_verify::record_export`. The independent verifier below does not
check this set.

## Attestation vectors

`attestation/` holds credentials with and without a `DeviceAttestationEvidence`
entry in `evidence`. Each file adds `trust`, the inputs a verifier is given:
`apple` (`rootPem`, `appId`, `allowDevelopment`) and `playIntegrity`
(`packageName`, response `keys`). The roots and keys are synthetic stand-ins for
Apple's and Google's. `expect` holds `attestation` (`outcome`, plus `platform`
or the invalid `reason`), `verifiedAssuranceLevel` and `acceptanceDecision`.

The cases cover not supplied, credential-bound on iOS, Android and a companion
phone, session-bound from the device and from a companion phone, unverifiable without Play Integrity keys, and invalid
evidence (untrusted chain, wrong nonce, wrong app id, evidence lifted from
another credential, a companion binding for another learner, duplicate
entries). Only verified credential-bound evidence from the attempt's own device
reads `device_attested`; a companion phone's reads `companion_attested`, and
either binding from a companion says `companion: true`; invalid evidence
rejects; every other outcome leaves the decision to the rest
of verification. The binding digest, the per-platform proofs and the outcome
rules are documented in the crate's `attestation` module and in
`tests/attestation_vectors.rs`. The independent verifier below does not check
this set.

## Issuance policy vectors

`issuance-policy/` holds the shared issuance rule that an issuing app and a
hosted service both apply. Each file is a `policy`, the `integrity` assertion,
the `attestation` outcome a verifier established and, for a role credential,
the `assessed` entry naming the credential it was issued on or the `hosted`
entry naming the hosted attempt it was issued from, and the `score` the
credential states (its skill claim's; a role credential's entry states its own
`score` instead). `expect.refusal` is `null` or the first unmet requirement
with its stable `code`, in the order custody (`custody_below_required`), pass
mark (`score_below_pass`, `no_score`), status, integrity score, flags,
assurance, floor, rung, probes. The pass mark is the policy's `pass_mark`, or
0.7 while unset; a score at it meets it, a stored one outside 0 to 1 is never
met, and the rule refuses `no_score` when there is no score to judge (54–71). A required answer custody of `issuer` is met only by a role
credential from a hosted attempt: an assertion stating `issuer` beside a
`hosted` entry that says the issuer held the answers and graded. Without such
an entry the rule credits `device` whatever the assertion states, since anyone
can sign an assertion stating `issuer`; `device` accepts either (vectors
32–36, 52–53). A required
assurance level is met only by the verified level, and a companion phone's
evidence verifies `companion_attested`. A floor's device attestation signal
counts only for verified evidence from the attempt's own device, never a
companion's (47–48). A degraded signal never carries a floor, except the
camera when the assertion states a `cameraCoverage` from 0.9 to 1 (23–26). The
required rung (`min_verification_rung`) is judged on the strict ladder: a
stated `probed` or higher counts only beside a probe step with outcome
`satisfied`, at least one satisfied probe and none failed or skipped, whatever
its policies (an authored variant served under `reseed` earns `probed`);
otherwise the rule credits `process`, and the refusal names the credited rung
(37–46). A hosted entry supplies the verified level, the floor's attestation
and the probe step judged, in place of the assertion's own (49–51).
`tests/policy_vectors.rs` documents the format.


## Untrusted input limits

Before typed decoding or any signature work, a credential document is parsed
as strict JSON under these limits:

| Limit | Value |
|---|---|
| Document bytes (checked before parsing) | 262,144 |
| Nesting depth (the credential object is 1) | 32 |
| Elements in one array | 4,096 |
| Entries in one object | 256 |
| UTF-8 bytes in one decoded string or key | 65,536 |

A verifier refuses a document as the first of these that applies:

| Outcome | Refused when |
|---|---|
| `too_large` | The document exceeds the byte limit |
| `too_deep` | An array or object would open beyond the depth limit. This is checked on entering it, even when empty |
| `too_many_elements` | An array receives one element more than the limit |
| `too_many_entries` | An object receives one entry more than the limit |
| `string_too_long` | A decoded string or key exceeds the string limit |
| `duplicate_key` | An object repeats a key at any depth |
| `unsafe_number` | An integer literal is outside ±(2^53−1), or a fractional/exponent literal's magnitude exceeds 2^53−1 |
| `invalid` | Malformed JSON, including invalid UTF-8, a byte-order mark, a lone surrogate escape, a literal that overflows a double, or trailing bytes |

Checks happen in document order. An array element is parsed before the count is
checked. An object key is length-checked, then duplicate-checked, then counted,
and only then is its value parsed.

`limits/manifest.json` lists the exact byte files in `limits/` and the outcome
each must produce. Every case starts from the credential in `01-valid.json` and
changes one structural property, so a failure names exactly one limit. `accept`
means the bytes pass these limits; it says nothing about the signature.

## Course completion endorsements

An instructor endorses a learner's course completion by signing its completion
binding. `endorsements/manifest.json` supplies:
- the signing `domain`;
- the endorsement's structural `limits`;
- the signed course `policy`;
- the `expectedBinding` for the completion;
- the outcome of each byte file in `endorsements/`;
- `thresholds` evaluated over sets of those files.

To verify one endorsement against the policy and expected binding:

1. Parse the exact bytes as strict JSON under the manifest limits (see the
   previous section). A structural refusal is the outcome.
2. Its `binding` must equal the expected binding, compared as JCS. If not:
   `binding_mismatch`.
3. `attestor_did` must name an entry in `policy.authorized_attestors`, and
   `attestor_public_key_hex` must equal that entry's key exactly. If not:
   `unauthorized_attestor`.
4. The key must be 64 lowercase hex digits (else `invalid_public_key`). The
   attestor's `did:peer:4` (with its `did_document` when short-form) must
   hash-verify and commit to that exact `#key-ed25519` key (else
   `identity_mismatch`).
5. `signature_hex` must be 128 lowercase hex digits. It must be a valid
   Ed25519 signature over `domain || 0x00 || JCS(expected binding)`. If
   either check fails: `invalid_signature`.
6. Otherwise the outcome is `valid`.

For a threshold, count each attestor DID at most once, and only for a `valid`
endorsement. Every other endorsement in the set is rejected. The policy is
satisfied when the count reaches `required_attestors`.

## A worked implementation

`independent-verifier.mjs` in this directory is a complete verifier written from
this document alone — no Alexandria library, nothing but Node's standard OpenSSL
crypto (verifying both Ed25519 and FIPS 204 ML-DSA-65 against four-key DIF
`did:peer:4` documents), with JCS implemented by
hand. It passes all 35 credential vectors in this directory (including
organisation backing, tampered ML-DSA-65 proof, missing required suite, tampered
`issuerDidDocument`, and legacy `did:key` rejection),
the limit vectors and the endorsement vectors, and runs from any directory.

```sh
node crates/alexandria-verify/tests/vectors/independent-verifier.mjs
```

It is here as evidence, not as shipped code. If it stops passing, either this
document has drifted from the format or the format changed without the document
being updated — and both are bugs in the promise that anyone can verify.

## The browser build

`crates/alexandria-verify-wasm`, this verifier compiled for the browser, runs
every credential vector (fed its `store` as `tests/vectors.rs` does), every
bundle vector and every attestation vector in its own tests, and must give the
same decision, pending reasons and flags. It applies the default policy, so
`09` and `10` differ in the decision only, and its tests name them.

## Regenerating

```sh
ALEXANDRIA_REGENERATE_VECTORS=1 cargo test -p alexandria-verify --test vectors
ALEXANDRIA_REGENERATE_VECTORS=1 cargo test -p alexandria-verify --test limit_vectors
ALEXANDRIA_REGENERATE_VECTORS=1 cargo test -p alexandria-verify --test endorsement_vectors
ALEXANDRIA_REGENERATE_VECTORS=1 cargo test -p alexandria-verify --test policy_vectors
ALEXANDRIA_REGENERATE_VECTORS=1 cargo test -p alexandria-verify --test bundle_vectors
ALEXANDRIA_REGENERATE_VECTORS=1 cargo test -p alexandria-verify --test access_vectors
ALEXANDRIA_REGENERATE_VECTORS=1 cargo test -p alexandria-verify --test record_export
ALEXANDRIA_REGENERATE_VECTORS=1 cargo test -p alexandria-verify --features attestation --test attestation_vectors
```

Signing keys derive from fixed byte patterns, so regeneration is deterministic
and produces byte-identical files. If a regeneration changes a file, the wire
format moved — which is worth seeing in a diff rather than discovering in
somebody else's implementation.

The keys here are published on purpose and secure nothing.
