// A complete Alexandria credential verifier, written from README.md alone.
//
// It exists as evidence rather than as shipped code: it uses no Alexandria
// library, imports nothing but Node's standard crypto, and implements JCS by
// hand in a dozen lines. Identities are four-key DIF `did:peer:4` identifiers
// committing via SHA2-256 to an Ed25519 signing key, an ML-DSA-65 signing key,
// an SLH-DSA-SHA2-192s reserve key, and an X-Wing sealing key. Credentials
// carry a W3C Data Integrity proof set with both `eddsa-jcs-2022` (JCS,
// SHA-256, Ed25519) and `mldsa65-jcs-2024` (JCS, SHA-384, pure FIPS 204
// ML-DSA-65). Both verify with Node's built-in crypto. If this file passes
// every vector — and it does — then the format is documented well enough for
// somebody else to implement, which is the whole claim. It also implements the
// strict bounded JSON limits by hand and checks them against the exact bytes
// in `limits/`.
//
//   node crates/alexandria-verify/tests/vectors/independent-verifier.mjs
//
// It reads the vectors beside it, so it runs from any directory. It is not
// part of the Rust test suite, but CI runs it on every backend change and
// fails the build if any vector disagrees: a second implementation that
// nothing checks proves nothing, and the claim is only worth making if a
// divergence is caught rather than believed away.
//
// Note what is absent: no network, no JSON-LD processor, no DID resolver
// service, no Alexandria anything. It is intentionally small and auditable.
import { readFileSync, readdirSync } from 'node:fs'
import { fileURLToPath } from 'node:url'
import { createHash, createPublicKey, verify } from 'node:crypto'

// Vector paths resolve against this file, not the working directory.
const here = path => fileURLToPath(new URL(path, import.meta.url))

const ALPHA = '123456789ABCDEFGHJKLMNPQRSTUVWXYZabcdefghijkmnopqrstuvwxyz'
function b58decode(s) {
  if (!s.length) throw new Error('empty base58')
  let n = 0n
  for (const c of s) {
    const idx = ALPHA.indexOf(c)
    if (idx < 0) throw new Error(`bad base58 char ${c}`)
    n = n * 58n + BigInt(idx)
  }
  const bytes = []
  while (n > 0n) {
    bytes.push(Number(n & 0xffn))
    n >>= 8n
  }
  bytes.reverse()
  for (const c of s) {
    if (c !== '1') break
    bytes.unshift(0)
  }
  return Buffer.from(bytes)
}

// JCS (RFC 8785): keys sorted by UTF-16 code unit, no whitespace.
function jcs(v) {
  if (v === null || typeof v === 'boolean' || typeof v === 'number') return JSON.stringify(v)
  if (typeof v === 'string') return JSON.stringify(v)
  if (Array.isArray(v)) return '[' + v.map(jcs).join(',') + ']'
  const keys = Object.keys(v).sort()
  return '{' + keys.map(k => JSON.stringify(k) + ':' + jcs(v[k])).join(',') + '}'
}

const ED25519_SPKI_PREFIX = Buffer.from('302a300506032b6570032100', 'hex')
const MLDSA65_SPKI_PREFIX = Buffer.from(
  '308207b2300b0609608648016503040312038207a100',
  'hex',
)

function ed25519KeyFromRaw(raw32) {
  const spki = Buffer.concat([ED25519_SPKI_PREFIX, raw32])
  return createPublicKey({ key: spki, format: 'der', type: 'spki' })
}

function mldsa65KeyFromRaw(raw1952) {
  const spki = Buffer.concat([MLDSA65_SPKI_PREFIX, raw1952])
  return createPublicKey({ key: spki, format: 'der', type: 'spki' })
}

function parseDidPeer4ShortHash(did) {
  if (typeof did !== 'string' || !did.startsWith('did:peer:4z')) return null
  const rest = did.slice('did:peer:4'.length)
  if (rest.includes(':') || rest.includes('#')) return null
  try {
    const mh = b58decode(rest.slice(1))
    if (mh.length !== 34 || mh[0] !== 0x12 || mh[1] !== 0x20) return null
    return mh.subarray(2)
  } catch {
    return null
  }
}

function isLongDidPeer4(did) {
  return typeof did === 'string' && did.startsWith('did:peer:4z') && did.slice('did:peer:4'.length).includes(':')
}

function isValidDidPeer4(did) {
  if (parseDidPeer4ShortHash(did)) return true
  if (isLongDidPeer4(did)) {
    try {
      resolveDidPeer4Long(did)
      return true
    } catch {
      return false
    }
  }
  return false
}

// Resolve a long-form `did:peer:4zQm...:z...`, verifying the SHA2-256 multihash
// over the ASCII bytes of the encoded document and validating all four
// Multikey verification methods and their relationships.
function resolveDidPeer4Long(longDid, expectedShortDid = null) {
  if (typeof longDid !== 'string' || !longDid.startsWith('did:peer:4z')) {
    throw new Error('not a did:peer:4')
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
    throw new Error('did:peer:4 short DID mismatch')
  }
  const expectedDigest = parseDidPeer4ShortHash(shortDid)
  if (!expectedDigest) throw new Error('invalid SHA2-256 multihash')
  if (!encodedDoc.startsWith('z')) throw new Error('encoded document is not base58btc')
  const actualDigest = createHash('sha256').update(Buffer.from(encodedDoc, 'ascii')).digest()
  if (!actualDigest.equals(expectedDigest)) {
    throw new Error('did:peer:4 SHA2-256 hash mismatch')
  }
  const prefixed = b58decode(encodedDoc.slice(1))
  if (prefixed.length < 2 || prefixed[0] !== 0x80 || prefixed[1] !== 0x04) {
    throw new Error('did:peer:4 multicodec is not JSON (0x0200)')
  }
  const doc = JSON.parse(prefixed.subarray(2).toString('utf8'))
  if (!Array.isArray(doc.verificationMethod) || doc.verificationMethod.length !== 4) {
    throw new Error('did:peer:4 must commit to exactly 4 verification methods')
  }
  const methods = new Map()
  for (const vm of doc.verificationMethod) {
    if (vm.type !== 'Multikey' || typeof vm.id !== 'string' || typeof vm.publicKeyMultibase !== 'string') {
      throw new Error('invalid Multikey entry')
    }
    methods.set(vm.id, vm.publicKeyMultibase)
  }

  const edMb = methods.get('#key-ed25519')
  if (!edMb?.startsWith('z')) throw new Error('missing #key-ed25519')
  const edPrefixed = b58decode(edMb.slice(1))
  if (edPrefixed.length !== 34 || edPrefixed[0] !== 0xed || edPrefixed[1] !== 0x01) {
    throw new Error('invalid #key-ed25519 multicodec')
  }
  const ed25519Raw = edPrefixed.subarray(2)

  const mlMb = methods.get('#key-mldsa65')
  if (!mlMb?.startsWith('u')) throw new Error('missing #key-mldsa65')
  const mlPrefixed = Buffer.from(mlMb.slice(1), 'base64url')
  if (mlPrefixed.length !== 1954 || mlPrefixed[0] !== 0x91 || mlPrefixed[1] !== 0x24) {
    throw new Error('invalid #key-mldsa65 multicodec')
  }
  const mldsa65Raw = mlPrefixed.subarray(2)

  const slhMb = methods.get('#key-slhdsa192s')
  if (!slhMb?.startsWith('u')) throw new Error('missing #key-slhdsa192s')
  const slhPrefixed = Buffer.from(slhMb.slice(1), 'base64url')
  if (slhPrefixed.length !== 50 || slhPrefixed[0] !== 0xa4 || slhPrefixed[1] !== 0x24) {
    throw new Error('invalid #key-slhdsa192s multicodec')
  }

  const xwMb = methods.get('#key-xwing')
  if (!xwMb?.startsWith('u')) throw new Error('missing #key-xwing')
  const xwPrefixed = Buffer.from(xwMb.slice(1), 'base64url')
  if (xwPrefixed.length !== 1218 || xwPrefixed[0] !== 0x8e || xwPrefixed[1] !== 0x24) {
    throw new Error('invalid #key-xwing multicodec')
  }

  const rel = name => Array.isArray(doc[name]) ? doc[name] : []
  const auth = rel('authentication')
  const assertM = rel('assertionMethod')
  const ka = rel('keyAgreement')
  if (!auth.includes('#key-ed25519')) throw new Error('#key-ed25519 missing from authentication')
  if (!assertM.includes('#key-ed25519') || !assertM.includes('#key-mldsa65')) {
    throw new Error('assertionMethod must include #key-ed25519 and #key-mldsa65')
  }
  if (!ka.includes('#key-xwing')) throw new Error('#key-xwing missing from keyAgreement')
  if (auth.includes('#key-slhdsa192s') || assertM.includes('#key-slhdsa192s') || ka.includes('#key-slhdsa192s')) {
    throw new Error('#key-slhdsa192s reserve key must not hold day-to-day relationships')
  }

  return {
    shortDid,
    ed25519Raw,
    ed25519Key: ed25519KeyFromRaw(ed25519Raw),
    mldsa65Key: mldsa65KeyFromRaw(mldsa65Raw),
  }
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
  const proofConfig = { ...proof }
  delete proofConfig.proofValue
  if (Object.hasOwn(proofConfig, '@context')) {
    if (!hoistContextMatches(document['@context'], proofConfig['@context'])) {
      throw new Error('proof @context mismatch')
    }
  } else {
    proofConfig['@context'] = document['@context']
  }
  return Buffer.concat([
    createHash(alg).update(Buffer.from(jcs(proofConfig), 'utf8')).digest(),
    createHash(alg).update(Buffer.from(jcs(document), 'utf8')).digest(),
  ])
}

function allowedType(vc, policy) {
  const allowed = policy.allowed_types ?? []
  return allowed.length === 0 || vc.type.some(type => allowed.includes(type))
}

// Organisation identity: a lowercase DNS name of at least two labels.
function normaliseDomain(domain) {
  const d = String(domain).trim().toLowerCase()
  if (d.length > 253 || !d.includes('.')) return null
  const label = /^[a-z0-9]([a-z0-9-]{0,61}[a-z0-9])?$/
  return d.split('.').every(l => label.test(l)) ? d : null
}

// The descriptor the caller resolved from the domain's TXT record must pass
// the same checks a reader of the record applies before it backs anything.
function descriptorValid(d) {
  if (d.format !== 'alexandria-org/1' || normaliseDomain(d.domain) !== d.domain) return false
  const name = String(d.name)
  if (!name || name.trim() !== name || [...name].length > 120 || /\p{Cc}/u.test(name)) return false
  if (!Array.isArray(d.keys) || d.keys.length === 0 || d.keys.length > 8) return false
  return d.keys.every(k => parseDidPeer4ShortHash(k) !== null)
}

function organisationBacking(issuerId, issuerDomain, descriptor) {
  if (!descriptor) return { outcome: 'descriptor_not_supplied' }
  if (!descriptorValid(descriptor)) return { outcome: 'invalid_descriptor' }
  if (typeof issuerDomain === 'string' && normaliseDomain(issuerDomain) !== descriptor.domain) {
    return { outcome: 'wrong_domain' }
  }
  if (!descriptor.keys.includes(issuerId)) return { outcome: 'key_not_listed' }
  return { outcome: 'verified', name: descriptor.name, domain: descriptor.domain }
}

let pass = 0, fail = 0
for (const f of readdirSync(here('.')).filter(f => f.endsWith('.json')).sort()) {
  const v = JSON.parse(readFileSync(here(f), 'utf8'))
  const vc = v.credential

  // 1-2: document without proof set
  const document = JSON.parse(JSON.stringify(vc)); delete document.proof
  const proofs = Array.isArray(vc.proof) ? vc.proof : []
  const requiredSuites = v.policy.required_suites ?? ['eddsa-jcs-2022', 'mldsa65-jcs-2024']
  const missingRequiredSuites = []
  for (const req of requiredSuites) {
    if (!proofs.some(p => p.cryptosuite === req) && !missingRequiredSuites.includes(req)) {
      missingRequiredSuites.push(req)
    }
  }

  // 3-5: resolve the issuer's hash-verified four-key did:peer:4 document,
  // then verify every proof in the proof set against its committed keys.
  const issuerId = typeof vc.issuer === 'string' ? vc.issuer : String(vc.issuer?.id)
  let validSignature = false
  let issuerResolved = false
  const pendingReasons = []
  let keys = null
  try {
    if (isLongDidPeer4(issuerId)) {
      if (vc.issuerDidDocument && vc.issuerDidDocument !== issuerId) {
        throw new Error('issuerDidDocument disagrees with long issuer DID')
      }
      keys = resolveDidPeer4Long(issuerId)
      issuerResolved = true
    } else if (parseDidPeer4ShortHash(issuerId)) {
      if (typeof vc.issuerDidDocument === 'string') {
        keys = resolveDidPeer4Long(vc.issuerDidDocument, issuerId)
        issuerResolved = true
      } else {
        const stored = (v.store?.didDocuments ?? {})[issuerId]
        if (typeof stored === 'string') {
          keys = resolveDidPeer4Long(stored, issuerId)
          issuerResolved = true
        } else {
          pendingReasons.push('issuer_key_missing')
        }
      }
    }
    // Any non-did:peer:4 identifier (including legacy did:key) is rejected outright.
  } catch {
    issuerResolved = false
    keys = null
  }
  if (keys && missingRequiredSuites.length === 0) {
    try {
      if (proofs.length === 0) throw new Error('empty proof set')
      const seen = new Set()
      let verified = 0
      for (const p of proofs) {
        if (!p.cryptosuite || seen.has(p.cryptosuite)) throw new Error('duplicate cryptosuite')
        seen.add(p.cryptosuite)
        if (p.cryptosuite !== 'eddsa-jcs-2022' && p.cryptosuite !== 'mldsa65-jcs-2024') {
          if (requiredSuites.includes(p.cryptosuite)) throw new Error('unknown required suite')
          continue
        }
        if (p.type !== 'DataIntegrityProof' || p.proofPurpose !== 'assertionMethod') {
          throw new Error('unsupported proof')
        }
        const [controller, fragment] = String(p.verificationMethod).split('#')
        if (controller !== issuerId || !fragment) throw new Error('method not controlled by issuer')
        if (p.cryptosuite === 'eddsa-jcs-2022') {
          if (fragment !== 'key-ed25519') throw new Error('unexpected Ed25519 fragment')
          if (!String(p.proofValue).startsWith('z')) throw new Error('not multibase base58btc')
          const sig = b58decode(p.proofValue.slice(1))
          if (sig.length !== 64) throw new Error('not an Ed25519 signature')
          const hashData = suiteHashData(document, p, 'sha256')
          if (!verify(null, hashData, keys.ed25519Key, sig)) throw new Error('eddsa verify failed')
          verified++
        } else if (p.cryptosuite === 'mldsa65-jcs-2024') {
          if (fragment !== 'key-mldsa65') throw new Error('unexpected ML-DSA-65 fragment')
          if (!String(p.proofValue).startsWith('u')) throw new Error('not multibase base64url')
          const sig = Buffer.from(p.proofValue.slice(1), 'base64url')
          if (sig.length !== 3309) throw new Error('not an ML-DSA-65 signature')
          const hashData = suiteHashData(document, p, 'sha384')
          if (!verify(null, hashData, keys.mldsa65Key, sig)) throw new Error('mldsa65 verify failed')
          verified++
        }
      }
      validSignature = verified > 0
    } catch { validSignature = false }
  }

  // 6: expiry, subject binding, and conclusive status evidence
  const expired = !!(vc.validUntil && vc.validUntil < v.verificationTime)
  const subjectBound = isValidDidPeer4(vc.credentialSubject?.id)
  const facts = { revocation: false, suspension: false }
  const missingReason = { revocation: 'status_list_missing', suspension: 'suspension_list_missing' }
  let statusValid = true
  const entries = vc.credentialStatus == null ? []
    : Array.isArray(vc.credentialStatus) ? vc.credentialStatus : [vc.credentialStatus]
  for (const entry of entries) {
    const purpose = entry.statusPurpose
    if (!Object.hasOwn(facts, purpose)) continue
    const indexText = entry.statusListIndex
    if (!/^\d+$/.test(indexText)) { statusValid = false; continue }
    const listId = entry.statusListCredential
    const lists = v.store?.statusLists ?? {}
    if (Object.hasOwn(lists, listId)) {
      const bits = Buffer.from(lists[listId], 'hex')
      const n = Number(indexText)
      const byte = Math.floor(n / 8)
      // Bitstring Status List: bit 0 of each byte is the most significant.
      if (!Number.isSafeInteger(n) || byte >= bits.length) statusValid = false
      else if (((bits[byte] >> (7 - (n % 8))) & 1) === 1) facts[purpose] = true
    } else if (!pendingReasons.includes(missingReason[purpose])) {
      pendingReasons.push(missingReason[purpose])
    }
  }
  const revoked = facts.revocation
  const suspended = facts.suspension
  const superseded = (v.store?.superseded ?? []).includes(vc.id)
  const integrityAnchored = false

  // 7: a coverage statement named by relatedResource must be the one the
  // integrity assertion names by digest.
  const statementDigest = id => {
    const urn = 'urn:alexandria:coverage-statement:'
    let digest = null
    if (id.startsWith(urn)) digest = id.slice(urn.length)
    else {
      const at = id.lastIndexOf('/coverage-statements/')
      if (at >= 0 && id.slice(0, at).includes('://')) digest = id.slice(at + '/coverage-statements/'.length)
    }
    return digest && !digest.includes('/') ? digest : null
  }
  const namedDigest = vc.integrity?.coverageStatementDigest ?? null
  const coverageStatementMismatch = (vc.relatedResource ?? [])
    .map(r => statementDigest(String(r.id)))
    .some(d => d !== null && d !== namedDigest)

  // 8: answer custody.
  const selfIssued = issuerId === String(vc.credentialSubject.id)
  const custody = vc.integrity ? (vc.integrity.answerCustody ?? 'device') : null
  const hostedEntries = (vc.evidence ?? []).filter(e =>
    e.type === 'HostedAttemptEvidence' ||
    (Array.isArray(e.type) && e.type.includes('HostedAttemptEvidence')))
  const levels = ['local', 'companion_attested', 'device_attested']
  const hostedValid = hostedEntries.length === 1 && (e =>
    typeof e.attemptId === 'string' && e.answerCustody === 'issuer' &&
    e.gradedBy === 'issuer' && typeof e.attestation?.outcome === 'string' &&
    (e.score === undefined || (typeof e.score === 'number' && e.score >= 0 && e.score <= 1)) &&
    levels.includes(e.verifiedAssuranceLevel))(hostedEntries[0])
  const hasHosted = hostedEntries.length > 0
  const custodyDefects = [
    [selfIssued && custody === 'issuer', 'issuer_custody_self_issued'],
    [!selfIssued && custody === 'issuer' && hostedEntries.length === 0, 'issuer_custody_unproven'],
    [selfIssued && hasHosted, 'hosted_attempt_self_issued'],
    [hasHosted && !hostedValid, 'hosted_attempt_invalid'],
    [hasHosted && custody !== 'issuer', 'hosted_attempt_custody_mismatch'],
  ].filter(([found]) => found).map(([, code]) => code)

  const issuerCanComplete = (validSignature && issuerResolved) ||
    (!issuerResolved && pendingReasons.includes('issuer_key_missing'))
  const passes = issuerCanComplete && missingRequiredSuites.length === 0 && statusValid && subjectBound &&
    allowedType(vc, v.policy) && !revoked &&
    !(v.policy.reject_expired && expired) &&
    !(v.policy.reject_suspended && suspended) &&
    !(v.policy.reject_superseded && superseded) &&
    !(v.policy.require_integrity_anchor && !integrityAnchored) &&
    !coverageStatementMismatch && custodyDefects.length === 0
  const acceptanceDecision = !passes ? 'reject' : pendingReasons.length ? 'pending' : 'accept'

  const e = { coverageStatementMismatch: false, custodyDefects: [], missingRequiredSuites: [], ...v.expect }
  const got = {
    validSignature, missingRequiredSuites, issuerResolved, revoked, statusValid, expired, subjectBound,
    integrityAnchored, suspended, superseded, coverageStatementMismatch,
    custodyDefects, pendingReasons, acceptanceDecision,
  }
  if (v.expectOrganisationBacking) {
    got.organisationBacking = organisationBacking(issuerId, vc.issuer?.domain, v.organisationDescriptor)
    e.organisationBacking = v.expectOrganisationBacking
  }
  const fields = Object.keys(got)
  const ok = fields.every(field => JSON.stringify(got[field]) === JSON.stringify(e[field]))
  console.log(`${ok ? 'PASS' : 'FAIL'}  ${f}`)
  if (!ok) {
    for (const field of fields) {
      if (JSON.stringify(got[field]) !== JSON.stringify(e[field])) {
        console.log(`      ${field}: got=${JSON.stringify(got[field])} want=${JSON.stringify(e[field])}`)
      }
    }
    fail++
  } else pass++
}

// Untrusted input limits (README.md, "Untrusted input limits").
function strictParse(bytes, limits) {
  if (bytes.length > limits.maxBytes) return 'too_large'
  let text
  try {
    text = new TextDecoder('utf-8', { fatal: true, ignoreBOM: true }).decode(bytes)
  } catch {
    return 'invalid'
  }
  const MAX_SAFE = 2n ** 53n - 1n
  const NUMBER = /-?(0|[1-9]\d*)(\.\d+)?([eE][+-]?\d+)?/y
  const ESCAPES = { '"': '"', '\\': '\\', '/': '/', b: '\b', f: '\f', n: '\n', r: '\r', t: '\t' }
  class Refusal { constructor(kind) { this.kind = kind } }
  const refuse = kind => { throw new Refusal(kind) }
  let i = 0

  const skipWhitespace = () => { while (i < text.length && ' \t\n\r'.includes(text[i])) i++ }
  const hex4 = () => {
    const digits = text.slice(i, i + 4)
    if (!/^[0-9a-fA-F]{4}$/.test(digits)) refuse('invalid')
    i += 4
    return parseInt(digits, 16)
  }
  const string = () => {
    if (text[i] !== '"') refuse('invalid')
    i++
    let out = ''
    for (;;) {
      if (i >= text.length) refuse('invalid')
      const c = text[i++]
      if (c === '"') break
      if (c === '\\') {
        const e = text[i++]
        if (Object.hasOwn(ESCAPES, e)) out += ESCAPES[e]
        else if (e === 'u') {
          const unit = hex4()
          if (unit >= 0xd800 && unit <= 0xdbff) {
            if (text.slice(i, i + 2) !== '\\u') refuse('invalid')
            i += 2
            const low = hex4()
            if (low < 0xdc00 || low > 0xdfff) refuse('invalid')
            out += String.fromCharCode(unit, low)
          } else if (unit >= 0xdc00 && unit <= 0xdfff) refuse('invalid')
          else out += String.fromCharCode(unit)
        } else refuse('invalid')
      } else if (c < ' ') refuse('invalid')
      else out += c
    }
    if (Buffer.byteLength(out, 'utf8') > limits.maxStringBytes) refuse('string_too_long')
    return out
  }
  const number = () => {
    NUMBER.lastIndex = i
    const m = NUMBER.exec(text)
    if (!m) refuse('invalid')
    i += m[0].length
    if (!m[2] && !m[3]) {
      const n = BigInt(m[0])
      if ((n < 0n ? -n : n) > MAX_SAFE) refuse('unsafe_number')
    } else {
      const x = Number(m[0])
      if (!Number.isFinite(x)) refuse('invalid')
      if (Math.abs(x) > Number(MAX_SAFE)) refuse('unsafe_number')
    }
  }
  const value = depth => {
    skipWhitespace()
    const c = text[i]
    if (c === '[' || c === '{') {
      if (depth + 1 > limits.maxDepth) refuse('too_deep')
      i++
      skipWhitespace()
      if (c === '[') {
        if (text[i] === ']') { i++; return }
        let count = 0
        for (;;) {
          value(depth + 1)
          if (count === limits.maxArrayLen) refuse('too_many_elements')
          count++
          skipWhitespace()
          if (text[i] === ',') { i++; continue }
          if (text[i] === ']') { i++; return }
          refuse('invalid')
        }
      }
      if (text[i] === '}') { i++; return }
      const keys = new Set()
      for (;;) {
        skipWhitespace()
        const key = string()
        if (keys.has(key)) refuse('duplicate_key')
        if (keys.size === limits.maxObjectEntries) refuse('too_many_entries')
        keys.add(key)
        skipWhitespace()
        if (text[i] !== ':') refuse('invalid')
        i++
        value(depth + 1)
        skipWhitespace()
        if (text[i] === ',') { i++; continue }
        if (text[i] === '}') { i++; return }
        refuse('invalid')
      }
    }
    if (c === '"') { string(); return }
    for (const literal of ['true', 'false', 'null']) {
      if (text.startsWith(literal, i)) { i += literal.length; return }
    }
    number()
  }

  try {
    value(0)
    skipWhitespace()
    if (i !== text.length) refuse('invalid')
    return 'accept'
  } catch (error) {
    if (error instanceof Refusal) return error.kind
    throw error
  }
}

const manifest = JSON.parse(readFileSync(here('limits/manifest.json'), 'utf8'))
for (const c of manifest.cases) {
  const got = strictParse(readFileSync(here(`limits/${c.file}`)), manifest.limits)
  const ok = got === c.expect
  console.log(`${ok ? 'PASS' : 'FAIL'}  limits/${c.file}`)
  if (!ok) {
    console.log(`      got=${got} want=${c.expect}`)
    fail++
  } else pass++
}

// Course completion endorsements (README.md, "Course completion
// endorsements"). Strict bounded parsing first, then the binding, attestor
// authorization, hash-verified did:peer:4 key identity, and the
// domain-separated Ed25519 signature.
function endorsementOutcome(bytes, context) {
  const structural = strictParse(bytes, context.limits)
  if (structural !== 'accept') return structural
  const endorsement = JSON.parse(Buffer.from(bytes).toString('utf8'))
  if (jcs(endorsement.binding) !== jcs(context.expectedBinding)) return 'binding_mismatch'
  const authorized = context.policy.authorized_attestors
    .find(attestor => attestor.did === endorsement.attestor_did)
  if (!authorized || authorized.public_key_hex !== endorsement.attestor_public_key_hex) {
    return 'unauthorized_attestor'
  }
  if (!/^[0-9a-f]{64}$/.test(endorsement.attestor_public_key_hex)) return 'invalid_public_key'
  let resolved
  try {
    resolved = resolveDidPeer4Long(authorized.did_document, endorsement.attestor_did)
  } catch {
    return 'identity_mismatch'
  }
  if (resolved.ed25519Raw.toString('hex') !== endorsement.attestor_public_key_hex) {
    return 'identity_mismatch'
  }
  if (!/^[0-9a-f]{128}$/.test(endorsement.signature_hex)) return 'invalid_signature'
  const message = Buffer.concat([
    Buffer.from(context.domain, 'utf8'),
    Buffer.from([0]),
    Buffer.from(jcs(context.expectedBinding), 'utf8'),
  ])
  return verify(null, message, resolved.ed25519Key, Buffer.from(endorsement.signature_hex, 'hex'))
    ? 'valid'
    : 'invalid_signature'
}

const endorsements = JSON.parse(readFileSync(here('endorsements/manifest.json'), 'utf8'))
for (const c of endorsements.cases) {
  const got = endorsementOutcome(readFileSync(here(`endorsements/${c.file}`)), endorsements)
  const ok = got === c.expect
  console.log(`${ok ? 'PASS' : 'FAIL'}  endorsements/${c.file}`)
  if (!ok) {
    console.log(`      got=${got} want=${c.expect}`)
    fail++
  } else pass++
}
for (const t of endorsements.thresholds) {
  const counted = new Set()
  let rejected = 0
  for (const file of t.files) {
    const bytes = readFileSync(here(`endorsements/${file}`))
    const attestor = JSON.parse(bytes.toString('utf8')).attestor_did
    if (endorsementOutcome(bytes, endorsements) === 'valid' && !counted.has(attestor)) {
      counted.add(attestor)
    } else rejected++
  }
  const satisfied = counted.size >= endorsements.policy.required_attestors
  const ok = counted.size === t.validAttestors &&
    rejected === t.rejectedEndorsements && satisfied === t.satisfied
  console.log(`${ok ? 'PASS' : 'FAIL'}  endorsements threshold: ${t.description}`)
  if (!ok) {
    console.log(`      got valid=${counted.size} rejected=${rejected} satisfied=${satisfied}`)
    fail++
  } else pass++
}

console.log(`\n${pass} passed, ${fail} failed`)
process.exitCode = fail ? 1 : 0
