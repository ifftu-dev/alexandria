#!/usr/bin/env node
// Verify an Alexandria credential with nothing but Node's standard library.
//
// No Alexandria code, no Alexandria server, no npm packages. Identities are
// four-key DIF `did:peer:4` identifiers committing via SHA2-256 to an Ed25519
// signing key, an ML-DSA-65 signing key, an SLH-DSA-SHA2-192s reserve key, and
// an X-Wing sealing key. The credential is a W3C Verifiable Credential (Data
// Model 2.0) secured with a Data Integrity proof set (`eddsa-jcs-2022` and
// `mldsa65-jcs-2024`). Revocation is a Bitstring Status List. The algorithm is
// the W3C one, restated with the test vectors in
// crates/alexandria-verify/tests/vectors/README.md; this file is an
// independent implementation of it.
//
//   node scripts/demo/verify-credential.mjs <file.json> [--at 2026-10-09T00:00:00Z]
//
// <file.json> may be: a bare credential, an array of credentials, or the
// bundle the app exports from Credentials → Export (which also carries the
// status lists and issuer DID documents, so revocation can be checked offline).
//
// Output, per credential: who issued it, to whom, what it claims, whether the
// proof set verifies against the issuer's hash-verified did:peer:4 document,
// whether it is in its validity window, and its revocation status with where
// that list came from. Three separate answers on purpose; never one green tick.

import { readFileSync } from 'node:fs'
import { createHash, createPublicKey, verify as cryptoVerify } from 'node:crypto'
import { gunzipSync } from 'node:zlib'

// ---------- JCS (RFC 8785) ----------
export function jcs(value) {
  if (value === null || typeof value === 'boolean') return JSON.stringify(value)
  if (typeof value === 'number') {
    if (!Number.isFinite(value)) throw new Error('JCS: non-finite number')
    return JSON.stringify(value) // ES6 Number::toString, which is what RFC 8785 specifies
  }
  if (typeof value === 'string') return JSON.stringify(value)
  if (Array.isArray(value)) return `[${value.map(jcs).join(',')}]`
  if (typeof value === 'object') {
    // Keys sort by UTF-16 code units, which is JavaScript's default string order.
    const keys = Object.keys(value).sort()
    return `{${keys.map((k) => `${JSON.stringify(k)}:${jcs(value[k])}`).join(',')}}`
  }
  throw new Error(`JCS: unsupported value ${typeof value}`)
}

// ---------- base58btc + did:peer:4 ----------
const ALPHABET = '123456789ABCDEFGHJKLMNPQRSTUVWXYZabcdefghijkmnopqrstuvwxyz'
export function base58Decode(text) {
  if (!text.length) throw new Error('base58: empty input')
  let n = 0n
  for (const ch of text) {
    const i = ALPHABET.indexOf(ch)
    if (i < 0) throw new Error(`base58: bad character ${ch}`)
    n = n * 58n + BigInt(i)
  }
  const bytes = []
  while (n > 0n) { bytes.unshift(Number(n & 0xffn)); n >>= 8n }
  for (const ch of text) { if (ch === '1') bytes.unshift(0); else break }
  return Uint8Array.from(bytes)
}

const ED25519_SPKI_PREFIX = Buffer.from('302a300506032b6570032100', 'hex')
const MLDSA65_SPKI_PREFIX = Buffer.from('308207b2300b0609608648016503040312038207a100', 'hex')

function parseShortPeerDid4Digest(did) {
  if (typeof did !== 'string' || !did.startsWith('did:peer:4z')) return null
  const rest = did.slice('did:peer:4'.length)
  if (rest.includes(':') || rest.includes('#')) return null
  try {
    const mh = base58Decode(rest.slice(1))
    if (mh.length !== 34 || mh[0] !== 0x12 || mh[1] !== 0x20) return null
    return Buffer.from(mh.slice(2))
  } catch {
    return null
  }
}

function isLongPeerDid4(did) {
  return typeof did === 'string' && did.startsWith('did:peer:4z') && did.slice('did:peer:4'.length).includes(':')
}

function isValidPeerDid4(did) {
  if (parseShortPeerDid4Digest(did)) return true
  if (isLongPeerDid4(did)) {
    try {
      resolveDidPeer4(did)
      return true
    } catch {
      return false
    }
  }
  return false
}

/**
 * Resolve a long-form `did:peer:4zQm…:z…` into its hash-verified Ed25519 and
 * ML-DSA-65 public keys (and verify all four committed Multikey entries).
 */
export function resolveDidPeer4(longDid, expectedShortDid = null) {
  if (typeof longDid !== 'string' || !longDid.startsWith('did:peer:4z')) {
    throw new Error(`not a did:peer:4: ${longDid}`)
  }
  const rest = longDid.slice('did:peer:4'.length)
  const colon = rest.indexOf(':')
  if (colon < 0 || rest.indexOf(':', colon + 1) >= 0) {
    throw new Error('not a long-form did:peer:4')
  }
  const hashPart = rest.slice(0, colon)
  const encodedDoc = rest.slice(colon + 1)
  const shortDid = `did:peer:4${hashPart}`
  if (expectedShortDid && shortDid !== expectedShortDid) {
    throw new Error('did:peer:4 short DID does not match expected issuer')
  }
  const expectedDigest = parseShortPeerDid4Digest(shortDid)
  if (!expectedDigest) throw new Error('did:peer:4 hash is not a SHA2-256 multihash')
  if (!encodedDoc.startsWith('z')) throw new Error('did:peer:4 encoded document is not base58btc')
  const actualDigest = createHash('sha256').update(Buffer.from(encodedDoc, 'ascii')).digest()
  if (!actualDigest.equals(expectedDigest)) {
    throw new Error('did:peer:4 SHA2-256 document hash mismatch')
  }
  const prefixed = base58Decode(encodedDoc.slice(1))
  if (prefixed.length < 2 || prefixed[0] !== 0x80 || prefixed[1] !== 0x04) {
    throw new Error('did:peer:4 document multicodec is not JSON (0x0200)')
  }
  const doc = JSON.parse(Buffer.from(prefixed.slice(2)).toString('utf8'))
  if (!Array.isArray(doc.verificationMethod) || doc.verificationMethod.length !== 4) {
    throw new Error('did:peer:4 document must contain exactly 4 verification methods')
  }
  const methods = new Map()
  for (const vm of doc.verificationMethod) {
    if (vm.type !== 'Multikey' || typeof vm.id !== 'string' || typeof vm.publicKeyMultibase !== 'string') {
      throw new Error('invalid Multikey verificationMethod entry')
    }
    methods.set(vm.id, vm.publicKeyMultibase)
  }

  const edMb = methods.get('#key-ed25519')
  if (!edMb?.startsWith('z')) throw new Error('missing #key-ed25519')
  const edDecoded = base58Decode(edMb.slice(1))
  if (edDecoded.length !== 34 || edDecoded[0] !== 0xed || edDecoded[1] !== 0x01) {
    throw new Error('#key-ed25519 is not multicodec 0xed01')
  }
  const ed25519 = edDecoded.slice(2)

  const mlMb = methods.get('#key-mldsa65')
  if (!mlMb?.startsWith('u')) throw new Error('missing #key-mldsa65')
  const mlDecoded = Buffer.from(mlMb.slice(1), 'base64url')
  if (mlDecoded.length !== 1954 || mlDecoded[0] !== 0x91 || mlDecoded[1] !== 0x24) {
    throw new Error('#key-mldsa65 is not multicodec 0x1211')
  }
  const mldsa65 = mlDecoded.subarray(2)

  const slhMb = methods.get('#key-slhdsa192s')
  if (!slhMb?.startsWith('u')) throw new Error('missing #key-slhdsa192s')
  const slhDecoded = Buffer.from(slhMb.slice(1), 'base64url')
  if (slhDecoded.length !== 50 || slhDecoded[0] !== 0xa4 || slhDecoded[1] !== 0x24) {
    throw new Error('#key-slhdsa192s is not multicodec 0x1224')
  }

  const xwMb = methods.get('#key-xwing')
  if (!xwMb?.startsWith('u')) throw new Error('missing #key-xwing')
  const xwDecoded = Buffer.from(xwMb.slice(1), 'base64url')
  if (xwDecoded.length !== 1218 || xwDecoded[0] !== 0x8e || xwDecoded[1] !== 0x24) {
    throw new Error('#key-xwing is not multicodec 0x120e')
  }

  const rel = (name) => (Array.isArray(doc[name]) ? doc[name] : [])
  const auth = rel('authentication')
  const assertM = rel('assertionMethod')
  const ka = rel('keyAgreement')
  if (!auth.includes('#key-ed25519')) throw new Error('#key-ed25519 missing from authentication')
  if (!assertM.includes('#key-ed25519') || !assertM.includes('#key-mldsa65')) {
    throw new Error('assertionMethod must contain #key-ed25519 and #key-mldsa65')
  }
  if (!ka.includes('#key-xwing')) throw new Error('#key-xwing missing from keyAgreement')
  if (auth.includes('#key-slhdsa192s') || assertM.includes('#key-slhdsa192s') || ka.includes('#key-slhdsa192s')) {
    throw new Error('#key-slhdsa192s reserve key must not be in day-to-day relationships')
  }

  return { shortDid, ed25519, mldsa65 }
}

/** The issuer's DID: `issuer` itself, or the `id` of an issuer object (VC 2.0). */
export function issuerId(vc) {
  const issuer = vc?.issuer
  return issuer && typeof issuer === 'object' ? issuer.id ?? null : issuer ?? null
}

function ed25519Verify(publicKey, message, signature) {
  const key = createPublicKey({
    key: Buffer.concat([ED25519_SPKI_PREFIX, Buffer.from(publicKey)]),
    format: 'der',
    type: 'spki',
  })
  return cryptoVerify(null, Buffer.from(message), key, Buffer.from(signature))
}

function mldsa65Verify(publicKey, message, signature) {
  const key = createPublicKey({
    key: Buffer.concat([MLDSA65_SPKI_PREFIX, Buffer.from(publicKey)]),
    format: 'der',
    type: 'spki',
  })
  return cryptoVerify(null, Buffer.from(message), key, Buffer.from(signature))
}

function hoistContextMatches(docCtx, proofCtx) {
  if (docCtx === undefined) return false
  if (JSON.stringify(docCtx) === JSON.stringify(proofCtx)) return true
  if (Array.isArray(docCtx) && Array.isArray(proofCtx)) {
    return docCtx.length >= proofCtx.length &&
      proofCtx.every((entry, idx) => JSON.stringify(docCtx[idx]) === JSON.stringify(entry))
  }
  return false
}

function suiteHashData(document, proof, alg) {
  const config = { ...proof }
  delete config.proofValue
  if (Object.hasOwn(config, '@context')) {
    if (!hoistContextMatches(document['@context'], config['@context'])) {
      throw new Error('proof @context does not match document @context')
    }
  } else {
    config['@context'] = document['@context']
  }
  return Buffer.concat([
    createHash(alg).update(Buffer.from(jcs(config), 'utf8')).digest(),
    createHash(alg).update(Buffer.from(jcs(document), 'utf8')).digest(),
  ])
}

// ---------- the check ----------
/**
 * Verify one credential.
 * @param {object} vc the signed credential
 * @param {object} [context] { now: Date, didDocuments: { [shortDid]: longDid }, statusLists: { [listId]: Uint8Array }, requiredSuites?: string[] }
 */
export function verifyCredential(vc, context = {}) {
  const now = context.now ?? new Date()
  const issuer = issuerId(vc)
  const requiredSuites = context.requiredSuites ?? ['eddsa-jcs-2022', 'mldsa65-jcs-2024']
  const result = {
    id: vc.id ?? null,
    issuer,
    subject: vc.credentialSubject?.id ?? null,
    claim: vc.credentialSubject ? {
      skillId: vc.credentialSubject.skillId ?? null,
      level: vc.credentialSubject.level ?? null,
      score: vc.credentialSubject.score ?? null,
    } : null,
    signature: 'invalid',
    validity: 'unknown',
    status: 'unknown',
    reasons: [],
    pendingReasons: [],
    revoked: false,
    suspended: false,
    statusValidFrom: null,
  }

  // 1. Issuer identity: resolve four-key did:peer:4 from long issuer DID,
  // attached `issuerDidDocument`, or `context.didDocuments`. Legacy `did:key`
  // and unknown methods are rejected outright.
  let keys = null
  // Reported after the status reasons, in the library's order.
  let issuerKeyMissing = false
  if (isLongPeerDid4(issuer)) {
    try {
      if (vc.issuerDidDocument && vc.issuerDidDocument !== issuer) {
        throw new Error('issuerDidDocument disagrees with long issuer DID')
      }
      keys = resolveDidPeer4(issuer)
    } catch (e) {
      result.reasons.push(`issuer: ${e.message}`)
    }
  } else if (parseShortPeerDid4Digest(issuer)) {
    if (typeof vc.issuerDidDocument === 'string') {
      try {
        keys = resolveDidPeer4(vc.issuerDidDocument, issuer)
      } catch (e) {
        result.reasons.push(`issuer: ${e.message}`)
      }
    } else {
      const stored = context.didDocuments?.[issuer]
      if (typeof stored === 'string') {
        try {
          keys = resolveDidPeer4(stored, issuer)
        } catch (e) {
          result.reasons.push(`issuer: ${e.message}`)
        }
      } else {
        result.signature = 'unverified: issuer DID document not available'
        result.reasons.push('issuer: did:peer:4 document not supplied')
        issuerKeyMissing = true
      }
    }
  } else {
    result.reasons.push(`issuer: unsupported DID method (${issuer})`)
  }

  // 2-5. Proof set: verify every required and present cryptosuite against the
  // issuer's hash-verified #key-ed25519 and #key-mldsa65 keys.
  const proofs = Array.isArray(vc.proof) ? vc.proof : (vc.proof && typeof vc.proof === 'object' ? [vc.proof] : [])
  const missingSuites = requiredSuites.filter((req) => !proofs.some((p) => p?.cryptosuite === req))
  if (missingSuites.length > 0) {
    result.reasons.push(`missing required cryptosuite(s): ${missingSuites.join(', ')}`)
  } else if (proofs.length === 0) {
    result.reasons.push('credential has no proof')
  } else if (keys) {
    try {
      const document = structuredClone(vc); delete document.proof
      const seen = new Set()
      let verified = 0
      for (const proof of proofs) {
        if (!proof || typeof proof !== 'object') throw new Error('malformed proof entry')
        if (!proof.cryptosuite || seen.has(proof.cryptosuite)) throw new Error('duplicate cryptosuite')
        seen.add(proof.cryptosuite)
        if (proof.cryptosuite !== 'eddsa-jcs-2022' && proof.cryptosuite !== 'mldsa65-jcs-2024') {
          if (requiredSuites.includes(proof.cryptosuite)) throw new Error(`unsupported suite ${proof.cryptosuite}`)
          continue
        }
        if (proof.type !== 'DataIntegrityProof') throw new Error(`unsupported proof type ${proof.type}`)
        if (proof.proofPurpose !== 'assertionMethod') throw new Error('proofPurpose is not assertionMethod')
        const [controller, fragment] = String(proof.verificationMethod ?? '').split('#')
        if (controller !== issuer || !fragment) throw new Error('verificationMethod is not controlled by the issuer')
        if (proof.cryptosuite === 'eddsa-jcs-2022') {
          if (fragment !== 'key-ed25519') throw new Error('eddsa-jcs-2022 must reference #key-ed25519')
          if (typeof proof.proofValue !== 'string' || !proof.proofValue.startsWith('z')) throw new Error('proofValue is not multibase base58btc')
          const signature = base58Decode(proof.proofValue.slice(1))
          if (signature.length !== 64) throw new Error('proofValue is not a 64-byte Ed25519 signature')
          const hashData = suiteHashData(document, proof, 'sha256')
          if (!ed25519Verify(keys.ed25519, hashData, signature)) throw new Error('Ed25519 signature does not verify')
          verified++
        } else if (proof.cryptosuite === 'mldsa65-jcs-2024') {
          if (fragment !== 'key-mldsa65') throw new Error('mldsa65-jcs-2024 must reference #key-mldsa65')
          if (typeof proof.proofValue !== 'string' || !proof.proofValue.startsWith('u')) throw new Error('proofValue is not multibase base64url')
          const signature = Buffer.from(proof.proofValue.slice(1), 'base64url')
          if (signature.length !== 3309) throw new Error('proofValue is not a 3309-byte ML-DSA-65 signature')
          const hashData = suiteHashData(document, proof, 'sha384')
          if (!mldsa65Verify(keys.mldsa65, hashData, signature)) throw new Error('ML-DSA-65 signature does not verify')
          verified++
        }
      }
      if (verified > 0) result.signature = 'valid'
      else result.reasons.push('no supported proofs verified')
    } catch (e) {
      result.reasons.push(`signature: ${e.message}`)
    }
  }

  // 6. Validity window and subject binding.
  const from = vc.validFrom ? new Date(vc.validFrom) : null
  const until = vc.validUntil ? new Date(vc.validUntil) : null
  if (from && Number.isNaN(from.getTime())) result.reasons.push('validFrom is not a date')
  else if (from && now < from) { result.validity = 'not yet valid'; result.reasons.push('validFrom is in the future') }
  else if (until && now >= until) { result.validity = 'expired'; result.reasons.push(`expired at ${vc.validUntil}`) }
  else result.validity = until ? `valid until ${vc.validUntil}` : 'valid, no expiry'
  const subjectBound = isValidPeerDid4(result.subject)
  if (!subjectBound) result.reasons.push('credentialSubject.id is not a valid did:peer:4 identifier')

  // Bitstring Status Lists.
  const entries = statusEntries(vc).filter((e) => e.statusPurpose === 'revocation' || e.statusPurpose === 'suspension')
  if (!entries.length) result.status = 'no status list named'
  else {
    const listFor = (entry) => {
      const id = entry.statusListCredential
      const held = context.statusLists?.[id]
      if (held == null) return null
      if (!Array.isArray(held)) return { bits: held, validFrom: context.listInfo?.[id]?.validFrom ?? null }
      const counted = held.filter((l) => l.issuer === issuer && l.purposes.includes(entry.statusPurpose))
      return counted.reduce((best, l) => (!best || isOlder(best.validFrom, l.validFrom) ? l : best), null)
    }
    const read = (entry) => {
      const id = entry.statusListCredential
      const found = listFor(entry)
      const list = found?.bits
      if (found?.validFrom && (!result.statusValidFrom || isOlder(found.validFrom, result.statusValidFrom))) {
        result.statusValidFrom = found.validFrom
      }
      const index = Number.parseInt(entry.statusListIndex, 10)
      const what = entry.statusPurpose === 'suspension' ? 'suspension list' : 'status list'
      const present = context.statusLists?.[id] != null || (context.rejectedListIds ?? []).includes(id)
      if (!list) {
        const reason = `${entry.statusPurpose === 'suspension' ? 'suspension' : 'status'}_list_${present ? 'unavailable' : 'missing'}`
        if (!result.pendingReasons.includes(reason)) result.pendingReasons.push(reason)
      }
      if (!list && present) return `pending: the bundle's ${what} is not one the issuer signed for this entry`
      if (!list) return isListUrl(id)
        ? `pending: ${what} not fetched (run without --offline, or export a bundle)`
        : `pending: ${what} not supplied (export a bundle to include it)`
      if (!Number.isInteger(index) || index < 0 || index >= list.length * 8) return 'invalid'
      return (list[index >> 3] >> (7 - (index & 7))) & 1 ? 'set' : 'clear'
    }
    const outcome = Object.fromEntries(entries.map((e) => [e.statusPurpose, read(e)]))
    result.revoked = outcome.revocation === 'set'
    result.suspended = outcome.suspension === 'set'
    const pending = Object.values(outcome).find((o) => o.startsWith('pending'))
    if (Object.values(outcome).includes('invalid')) { result.status = 'invalid status reference'; result.reasons.push('statusListIndex is out of range') }
    else if (outcome.revocation === 'set') result.status = 'revoked'
    else if (pending) result.status = pending
    else if (outcome.suspension === 'set') { result.status = 'suspended'; result.reasons.push('suspended by its issuer') }
    else result.status = 'active'
  }

  if (issuerKeyMissing) result.pendingReasons.push('issuer_key_missing')

  // 7. Coverage statement digest binding.
  const namedDigest = vc.integrity?.coverageStatementDigest ?? null
  const coverageMismatch = (Array.isArray(vc.relatedResource) ? vc.relatedResource : [])
    .map((r) => coverageStatementDigest(String(r?.id ?? '')))
    .some((d) => d !== null && d !== namedDigest)
  if (coverageMismatch) result.reasons.push('relatedResource names a coverage statement other than the integrity assertion’s')

  const rejected =
    result.signature === 'invalid' || missingSuites.length > 0 || !subjectBound || result.validity === 'expired' || result.validity === 'not yet valid'
    || result.status === 'revoked' || result.status === 'suspended' || result.status === 'invalid status reference'
    || coverageMismatch
  const pending = result.signature.startsWith('unverified') || result.status.startsWith('pending')
  result.decision = rejected ? 'reject' : pending ? 'pending' : 'accept'
  return result
}

/** The digest a coverage statement address embeds, or null if `id` is not one. */
export function coverageStatementDigest(id) {
  const urn = 'urn:alexandria:coverage-statement:'
  let digest = null
  if (id.startsWith(urn)) digest = id.slice(urn.length)
  else {
    const at = id.lastIndexOf('/coverage-statements/')
    if (at >= 0 && id.slice(0, at).includes('://')) digest = id.slice(at + '/coverage-statements/'.length)
  }
  return digest && !digest.includes('/') ? digest : null
}

/** `credentialStatus` as a list: VC 2.0 allows one entry or several. */
export function statusEntries(vc) {
  const status = vc?.credentialStatus
  return status == null ? [] : Array.isArray(status) ? status : [status]
}

/** Is this status list reference one a verifier can fetch? https, or http on loopback for development. */
export function isListUrl(reference) {
  if (typeof reference !== 'string') return false
  try {
    const url = new URL(reference)
    const loopback = ['127.0.0.1', 'localhost', '[::1]'].includes(url.hostname) || url.hostname === '::1'
    return url.protocol === 'https:' || (url.protocol === 'http:' && loopback)
  } catch { return false }
}

/**
 * Fetch every URL-named status list the credentials reference, including one
 * a bundle already supplied.
 */
export async function resolveStatusLists(credentials, statusLists, options = {}) {
  const doFetch = options.fetch ?? globalThis.fetch
  const listInfo = options.listInfo ?? {}
  const didDocuments = { ...(options.didDocuments ?? {}) }
  for (const vc of credentials) {
    if (typeof vc?.issuerDidDocument === 'string') {
      try {
        const resolved = resolveDidPeer4(vc.issuerDidDocument)
        didDocuments[resolved.shortDid] = vc.issuerDidDocument
      } catch { /* ignore invalid attached doc */ }
    }
  }
  const problems = []
  const wanted = new Map()
  for (const vc of credentials) {
    for (const reference of statusEntries(vc)) {
      if (isListUrl(reference.statusListCredential)) {
        wanted.set(reference.statusListCredential, { issuer: issuerId(vc), purpose: reference.statusPurpose })
      }
    }
  }
  for (const [url, { issuer, purpose }] of wanted) {
    try {
      const response = await doFetch(url, { headers: { accept: 'application/vc, application/json' }, redirect: 'error' })
      if (!response.ok) throw new Error(`${response.status}`)
      const text = await response.text()
      if (text.length > 1 << 20) throw new Error('response larger than 1 MiB')
      const listVc = JSON.parse(text)
      if (listVc.id !== url) throw new Error(`document id ${listVc.id} is not the URL fetched`)
      if (issuerId(listVc) !== issuer) throw new Error('list is not issued by the credential issuer')
      if (!(listVc.type ?? []).includes('BitstringStatusListCredential')) throw new Error('not a BitstringStatusListCredential')
      const subject = listVc.credentialSubject ?? {}
      if (subject.type !== 'BitstringStatusList') throw new Error('subject is not a BitstringStatusList')
      const purposes = listPurposes(subject)
      if (!purposes?.includes(purpose)) throw new Error(`list purposes ${JSON.stringify(subject.statusPurpose)} do not include ${purpose}`)
      const checked = verifyCredential(listVc, { didDocuments })
      if (checked.signature !== 'valid') throw new Error(`list signature: ${checked.reasons.join('; ') || checked.signature}`)
      const fetched = decodeEncodedList(subject.encodedList)
      const fetchedFrom = typeof listVc.validFrom === 'string' ? listVc.validFrom : null
      const copy = heldCopy(statusLists[url], listInfo[url], issuer, purpose)
      if (copy && isOlder(fetchedFrom, copy.validFrom)) {
        problems.push(`${url}: the host served a list from ${fetchedFrom}, older than the exported copy from ${copy.validFrom}; using the exported copy`)
        continue
      }
      statusLists[url] = fetched
      listInfo[url] = { source: 'fetched', validFrom: fetchedFrom }
    } catch (e) {
      problems.push(`${url}: ${e.message}${url in statusLists ? '; using the exported copy' : ''}`)
    }
  }
  return problems
}

function heldCopy(held, info, issuer, purpose) {
  if (held == null) return null
  if (!Array.isArray(held)) return { validFrom: info?.validFrom ?? null }
  const counted = held.filter((l) => l.issuer === issuer && l.purposes.includes(purpose))
  if (!counted.length) return null
  return { validFrom: counted.reduce((best, l) => (best === null || isOlder(best, l.validFrom) ? l.validFrom : best), null) }
}

function isOlder(a, b) {
  if (!a || !b) return false
  const ta = Date.parse(a), tb = Date.parse(b)
  return Number.isFinite(ta) && Number.isFinite(tb) && ta < tb
}

export function describeListSource(listId, info) {
  if (!info) return ''
  if (info.source === 'fetched') return `  (list fetched from ${listId})`
  return `  (list from the exported bundle${info.validFrom ? `, as of ${info.validFrom}` : ''})`
}

/** `encodedList` → bitstring: multibase base64url (`u`) of GZIP bytes. */
export function decodeEncodedList(encoded) {
  if (typeof encoded !== 'string' || !encoded.startsWith('u')) throw new Error('encodedList is not multibase base64url')
  const compressed = Buffer.from(encoded.slice(1).replace(/-/g, '+').replace(/_/g, '/'), 'base64')
  return new Uint8Array(gunzipSync(compressed, { maxOutputLength: 1 << 20 }))
}

/**
 * A list's `statusPurpose`: one string or an array of them, read as an
 * array; `null` when it is neither. One list may serve several purposes,
 * each entry naming its own index.
 */
function listPurposes(subject) {
  const purpose = subject?.statusPurpose
  if (typeof purpose === 'string') return [purpose]
  if (Array.isArray(purpose) && purpose.length && purpose.every((p) => typeof p === 'string')) return purpose
  return null
}

function signedList(listVc, didDocuments) {
  if (!listVc || typeof listVc !== 'object' || typeof listVc.id !== 'string') return null
  const subject = listVc.credentialSubject ?? {}
  if (!(Array.isArray(listVc.type) && listVc.type.includes('BitstringStatusListCredential'))) return null
  const purposes = listPurposes(subject)
  if (subject.type !== 'BitstringStatusList' || !purposes) return null
  if (verifyCredential(listVc, { didDocuments }).signature !== 'valid') return null
  try {
    return {
      id: listVc.id,
      issuer: issuerId(listVc),
      purposes,
      bits: decodeEncodedList(subject.encodedList),
      validFrom: typeof listVc.validFrom === 'string' ? listVc.validFrom : null,
    }
  } catch { return null }
}

/**
 * A bundle carries each issuer's long-form document once, in
 * `did_documents`; a credential or list there whose `issuerDidDocument` is
 * its own short issuer DID refers to that copy. Put it back, so the document
 * verified is the one the issuer signed. Without the copy it carries none.
 */
function attachDocument(vc, didDocuments) {
  if (!vc || typeof vc !== 'object') return vc
  const issuer = issuerId(vc)
  if (typeof issuer !== 'string' || !parseShortPeerDid4Digest(issuer) || vc.issuerDidDocument !== issuer) return vc
  const { issuerDidDocument: _reference, ...rest } = vc
  const document = didDocuments[issuer]
  return typeof document === 'string' ? { ...rest, issuerDidDocument: document } : rest
}

/**
 * Accept a bare credential, an array, or an exported bundle.
 */
export function loadInput(json) {
  if (Array.isArray(json)) return { credentials: json, didDocuments: {}, statusLists: {}, listInfo: {}, rejectedListIds: [] }
  if (json && typeof json.format_version === 'string' && Array.isArray(json.credentials)) {
    const statusLists = {}
    const listInfo = {}
    const rejectedListIds = []
    const didDocuments = {}
    for (const longDid of Array.isArray(json.did_documents) ? json.did_documents : []) {
      try {
        const resolved = resolveDidPeer4(longDid)
        didDocuments[resolved.shortDid] = longDid
      } catch { /* ignore invalid document */ }
    }
    for (const vc of json.credentials) {
      if (typeof vc?.issuerDidDocument === 'string') {
        try {
          const resolved = resolveDidPeer4(vc.issuerDidDocument)
          didDocuments[resolved.shortDid] = vc.issuerDidDocument
        } catch { /* ignore invalid attached doc */ }
      }
    }
    const credentials = json.credentials.map((vc) => attachDocument(vc, didDocuments))
    for (const carried of Array.isArray(json.status_list_credentials) ? json.status_list_credentials : []) {
      const listVc = attachDocument(carried, didDocuments)
      const list = signedList(listVc, didDocuments)
      if (!list) {
        if (typeof listVc?.id === 'string') rejectedListIds.push(listVc.id)
        continue
      }
      ;(statusLists[list.id] ??= []).push(list)
      if (!listInfo[list.id] || isOlder(listInfo[list.id].validFrom, list.validFrom)) {
        listInfo[list.id] = { source: 'bundle', validFrom: list.validFrom }
      }
    }
    return { credentials, didDocuments, statusLists, listInfo, rejectedListIds }
  }
  if (json && json.proof) return { credentials: [json], didDocuments: {}, statusLists: {}, listInfo: {}, rejectedListIds: [] }
  throw new Error('input is not a credential, an array of credentials, or an alexandria-credential-bundle')
}

async function main(argv) {
  const file = argv.find((a, i) => !a.startsWith('--') && argv[i - 1] !== '--at')
  if (!file) {
    console.error('usage: node verify-credential.mjs <credential-or-bundle.json> [--at <ISO time>] [--offline]')
    return 2
  }
  const atIndex = argv.indexOf('--at')
  const now = atIndex >= 0 ? new Date(argv[atIndex + 1]) : new Date()
  const input = loadInput(JSON.parse(readFileSync(file, 'utf8')))
  const { credentials, didDocuments, statusLists, listInfo } = input
  if (!argv.includes('--offline')) {
    for (const problem of await resolveStatusLists(credentials, statusLists, { didDocuments, listInfo })) console.error(`status list: ${problem}`)
  }
  let worst = 0
  for (const vc of credentials) {
    const r = verifyCredential(vc, { ...input, now })
    console.log(`\n${r.id ?? '(no id)'}`)
    console.log(`  issuer     ${r.issuer}`)
    console.log(`  subject    ${r.subject}`)
    if (r.claim) console.log(`  claim      ${r.claim.skillId}  level ${r.claim.level}  score ${r.claim.score}`)
    console.log(`  signature  ${r.signature}`)
    console.log(`  validity   ${r.validity}`)
    const listId = statusEntries(vc).find((e) => e.statusPurpose === 'revocation')?.statusListCredential
    const listRead = listId && statusLists[listId] && !r.status.startsWith('pending')
    const source = listInfo[listId]?.source === 'fetched' ? listInfo[listId] : { source: 'bundle', validFrom: r.statusValidFrom ?? null }
    console.log(`  status     ${r.status}${listRead ? describeListSource(listId, source) : ''}`)
    console.log(`  decision   ${r.decision.toUpperCase()}`)
    for (const reason of r.reasons) console.log(`             - ${reason}`)
    worst = Math.max(worst, r.decision === 'accept' ? 0 : r.decision === 'pending' ? 1 : 3)
  }
  console.log(`\nChecked ${credentials.length} credential(s) at ${now.toISOString()} with node:crypto only.`)
  return worst
}

if (process.argv[1] && import.meta.url === new URL(`file://${process.argv[1]}`).href) {
  process.exitCode = await main(process.argv.slice(2))
}
