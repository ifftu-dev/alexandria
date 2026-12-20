# 0010. Four-key DIF `did:peer:4` identities

Status: implemented
Date: 2026-12-12
Supersedes: [0007](0007-did-key-never-rotates.md)

## Context

[0007](0007-did-key-never-rotates.md) established that personal DIDs never rotate and resolve deterministically without a registry overlay, using single-key Ed25519 `did:key`.

Alexandria's post-quantum transition requires every identity to commit simultaneously to four cryptographic keys across distinct algorithms:

1. classical Ed25519 for `eddsa-jcs-2022` proofs, Verifiable Presentations, gossip envelopes, and Cardano anchor witnesses;
2. FIPS 204 ML-DSA-65 (`1,952 B` public key) for `mldsa65-jcs-2024` hybrid credential proofs;
3. FIPS 205 SLH-DSA-SHA2-192s (`48 B` public key) as a hash-based reserve key committed up front;
4. X-Wing (`1,216 B` encapsulation key: `1,184 B` ML-KEM-768 `||` `32 B` X25519) for post-quantum hybrid sealing / key agreement.

A single-key `did:key` cannot represent four keys, and embedding ~3.2 KiB of raw public keys directly into every identifier breaks compact surfaces such as `_alexandria.<domain>` DNS TXT descriptors, database keys, status list URLs, and Cardano label-1697 anchor metadata.

## Decision

Alexandria adopts four-key [DIF `did:peer:4`](https://identity.foundation/peer-did-method-spec/#method-4-short-form-and-long-form) as its sole DID method, superseding [0007](0007-did-key-never-rotates.md) and amending the identity row of [0001](0001-vc-first-credentials.md) while preserving immutability and no personal key rotation.

### Canonical four-key document

Every Alexandria identity builds a canonical DIF `did:peer:4` Input Document (`@context`: `["https://www.w3.org/ns/did/v1", "https://w3id.org/security/multikey/v1"]`, serialized with JCS per RFC 8785, bounded to `32 KiB` decoded) containing exactly four `Multikey` verification methods:

| Verification method | Multicodec name | Code (varint) | Key size | Multibase | Relationships | Role |
|---|---|---|---|---|---|---|
| `#key-ed25519` | `ed25519-pub` | `0xed` (`0xed 0x01`) | 32 B | `z` (base58btc) | `authentication`, `assertionMethod` | Classical signing (`eddsa-jcs-2022`, presentations, Cardano anchor witness, gossip) |
| `#key-mldsa65` | `mldsa-65-pub` | `0x1211` (`0x91 0x24`) | 1,952 B | `u` (base64url-nopad) | `assertionMethod` | Post-quantum FIPS 204 credential signing (`mldsa65-jcs-2024`) |
| `#key-slhdsa192s` | `slhdsa-sha2-192s-pub` | `0x1224` (`0xa4 0x24`) | 48 B | `u` (base64url-nopad) | `verificationMethod` only | FIPS 205 hash-based reserve key; excluded from day-to-day signing relationships and rejected if referenced by a proof |
| `#key-xwing` | `mlkem-768-x25519-pub` | `0x120e` (`0x8e 0x24`) | 1,216 B | `u` (base64url-nopad) | `keyAgreement` | Post-quantum hybrid sealing (`ML-KEM-768 \|\| X25519`) |

`capabilityInvocation` and `capabilityDelegation` MUST be absent or empty, and self-controlled entries in the Input Document omit `controller`.

### Short form and long form

Per DIF `did:peer:4`:

```text
encoded_doc = "z" + base58btc([0x80, 0x04] || compact_json_utf8)
hash        = "z" + base58btc([0x12, 0x20] || SHA2-256(encoded_doc.as_bytes()))
short_did   = "did:peer:4" + hash                       // 57 chars: did:peer:4zQm...
long_did    = "did:peer:4" + hash + ":" + encoded_doc
```

`[0x80, 0x04]` is the `0x0200` (`json`) multicodec varint; `[0x12, 0x20]` is the 32-byte `sha2-256` multihash header. Note that `SHA2-256` hashes the UTF-8 bytes of the multibase-encoded document string (`encoded_doc.as_bytes()`). The 57-character short form is used anywhere a compact identifier is needed (credential `issuer` and `credentialSubject.id`, `_alexandria.<domain>` DNS TXT `key=` entries, status-list URLs, Cardano metadata, and database columns); the long form carries the complete four-key document for self-certifying resolution.

### Deterministic derivation and key separation

All four identity keys derive deterministically from the 24-word BIP-39 mnemonic seed (`mnemonic.to_seed("")`) via domain-separated HKDF-SHA256 with salt `alexandria-pqc-kdf-v1` and distinct `info` labels:

| Key | HKDF `info` label | Output length |
|---|---|---|
| `#key-ed25519` | `alexandria:identity-signing:ed25519:v1` | 32 B seed |
| `#key-mldsa65` | `alexandria:credential-signing:ml-dsa-65:v1` | 32 B seed |
| `#key-slhdsa192s` | `alexandria:identity-reserve:slh-dsa-sha2-192s:v1` | 72 B (`sk_seed \|\| sk_prf \|\| pk_seed`, `n = 24`) |
| `#key-xwing` | `alexandria:identity-sealing:x-wing:v1` | 32 B seed |

Identity keys are strictly separated from CIP-1852 Cardano payment and stake keys (`m/1852'/1815'/0'/0/0`, `m/1852'/1815'/0'/2/0`) and per-device libp2p transport keys (`derive_libp2p_keypair`).

### Offline resolution and verification

`alexandria-verify` resolves an issuer `did:peer:4` in strict order without I/O:

1. **Long-form `issuer`**: self-resolves directly after verifying the SHA2-256 multihash and all four `Multikey` entries (if `issuerDidDocument` is also present, it must match identically).
2. **Short-form `issuer` with attached `issuerDidDocument`**: verifies that `issuerDidDocument` hashes to `issuer` and decodes all four keys. A tampered `issuerDidDocument` rejects immediately without falling back to any store.
3. **Short-form `issuer` without `issuerDidDocument`**: consults `VerificationStore::did_document(issuer)` — backed by `did_documents` in a credential bundle or local `key_registry (did, long_did)` in SQLite — and recomputes the SHA2-256 multihash against `issuer`. A missing document returns `Pending` (`issuer_key_missing`); an unavailable store returns `Pending` (`issuer_key_unavailable`).

Every write to `key_registry` validates the hash and four-key shape before storing, and every read re-verifies the hash against `did`. Because the short DID cryptographically commits to the exact encoded document, caching in `key_registry` or gossiping long-form documents on `{ns}/vc-did/1.0` introduces no trust-on-first-use and cannot alter resolution.

### Immutability and legacy `did:key` rejection

- A `did:peer:4` identity never rotates. Personal rotation remains deleted, and `rotated_to` fields on `{ns}/vc-did/1.0` are ignored.
- Organisations rotate by editing the short-form `did:peer:4zQm...` key list in their `_alexandria.<domain>` DNS TXT descriptor ([0008](0008-hosted-organisation-issued-credentials.md)).
- Legacy `did:key` identifiers and all non-`did:peer:4` DID methods are rejected outright (`DidError::UnsupportedMethod`) across `alexandria-verify`, `key_registry`, credentials, presentations, governance genesis, and plugin manifests.

## Consequences

- One 57-character short DID commits to both classical and post-quantum signing keys, a hash-based reserve key, and an X-Wing sealing key, keeping DNS TXT descriptors, URLs, and on-chain metadata compact.
- Credentials carrying `issuerDidDocument` and bundles carrying `did_documents` remain 100% verifiable offline with standard DIF `did:peer:4` tooling and zero Alexandria infrastructure. A bundle carries each issuer's document once in `did_documents`; its credentials and status lists refer to it by the issuer's short DID in `issuerDidDocument`, and readers restore the document before verifying, so signed bytes are unchanged.
- `key_registry` is purely a hash-verified document cache (`did TEXT PRIMARY KEY, long_did TEXT NOT NULL`), so a poisoned cache row can never redirect verification to another key.
- Because the project is pre-launch, legacy `did:key` credentials and profiles are rejected cleanly rather than carrying dual-method compatibility code.
- As in [0007](0007-did-key-never-rotates.md), losing or compromising a recovery phrase still requires starting a new identity, and removing a key from an organisation's domain withdraws backing from everything that key signed while its signatures continue to verify.
