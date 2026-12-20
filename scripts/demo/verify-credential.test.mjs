// node --test scripts/demo/verify-credential.test.mjs
//
// The standalone verifier must agree with the published vectors on every
// case it can judge from a document alone, and must say "pending", not
// "accept", when evidence it was not given would be needed.
import { test } from 'node:test'
import assert from 'node:assert/strict'
import { readFileSync, readdirSync } from 'node:fs'
import { join } from 'node:path'
import { gzipSync } from 'node:zlib'
import { createHash, generateKeyPairSync, randomBytes, sign as cryptoSign } from 'node:crypto'
import { createServer } from 'node:http'
import { decodeEncodedList, describeListSource, isListUrl, jcs, loadInput, resolveDidPeer4, resolveStatusLists, verifyCredential } from './verify-credential.mjs'

const VECTORS = join(import.meta.dirname, '../../crates/alexandria-verify/tests/vectors')
const vector = (name) => JSON.parse(readFileSync(join(VECTORS, name), 'utf8'))

function contextOf(v) {
  const statusLists = {}
  for (const [id, hex] of Object.entries(v.store?.statusLists ?? {})) statusLists[id] = new Uint8Array(Buffer.from(hex, 'hex'))
  const didDocuments = { ...(v.store?.didDocuments ?? {}) }
  return {
    now: new Date(v.verificationTime),
    didDocuments,
    statusLists,
    requiredSuites: v.policy?.required_suites ?? ['eddsa-jcs-2022', 'mldsa65-jcs-2024'],
  }
}

test('JCS sorts keys, keeps numbers in ES6 form and escapes strings', () => {
  assert.equal(jcs({ b: 1, a: [true, null, 'x"y'], c: { z: 0.5, y: 1e21 } }), '{"a":[true,null,"x\\"y"],"b":1,"c":{"y":1e+21,"z":0.5}}')
})

test('did:peer:4 resolves to verified Ed25519 and ML-DSA-65 keys and rejects legacy did:key', () => {
  const v = vector('01-valid.json')
  const resolved = resolveDidPeer4(v.credential.issuerDidDocument, v.credential.issuer)
  assert.equal(resolved.ed25519.length, 32)
  assert.equal(resolved.mldsa65.length, 1952)
  assert.throws(() => resolveDidPeer4('did:key:z6MkvwtuLDu19TcdGubq4U8c81JmgULwCSrdExbBCCZ6oVQT'))
  assert.throws(() => resolveDidPeer4('did:web:example.com'))
})

test('agrees with every published vector on signature, expiry and revocation', () => {
  const files = readdirSync(VECTORS).filter((f) => /^\d\d-.*\.json$/.test(f))
  assert.ok(files.length >= 12)
  for (const file of files) {
    const v = vector(file)
    const r = verifyCredential(v.credential, contextOf(v))
    assert.equal(r.signature === 'valid', v.expect.validSignature, `${file}: signature`)
    assert.equal(r.validity === 'expired', v.expect.expired, `${file}: expiry`)
    assert.equal(r.status === 'revoked', v.expect.revoked, `${file}: revocation`)
    const policyOnly = file.startsWith('09-') || file.startsWith('10-')
    const custody = (v.expect.custodyDefects ?? []).length > 0
    if (!policyOnly && !custody) assert.equal(r.decision, v.expect.acceptanceDecision, `${file}: decision (${r.reasons.join('; ')})`)
  }
})

test('agrees with every bundle vector on each credential’s result', async (t) => {
  const BUNDLES = join(VECTORS, 'bundles')
  const files = readdirSync(BUNDLES).filter((f) => /^\d\d-.*\.json$/.test(f)).sort()
  assert.ok(files.length >= 10)
  for (const file of files) {
    await t.test(file, () => {
      const v = JSON.parse(readFileSync(join(BUNDLES, file), 'utf8'))
      const input = loadInput(v.bundle)
      const results = input.credentials.map((vc) => verifyCredential(vc, { ...input, now: new Date(v.verificationTime) }))
      assert.deepEqual(
        results.map((r) => ({
          credentialId: r.id, acceptanceDecision: r.decision, pendingReasons: r.pendingReasons,
          revoked: r.revoked, suspended: r.suspended, ...(r.statusValidFrom ? { statusValidFrom: r.statusValidFrom } : {}),
        })),
        v.expect,
        v.description,
      )
    })
  }
})

test('a one-byte change to the claim breaks the signature', () => {
  const v = vector('01-valid.json')
  const good = verifyCredential(v.credential, contextOf(v))
  assert.equal(good.decision, 'accept')
  const forged = structuredClone(v.credential)
  forged.credentialSubject.score = 1.0
  const bad = verifyCredential(forged, contextOf(v))
  assert.equal(bad.signature, 'invalid')
  assert.equal(bad.decision, 'reject')
})

test('an issuer whose key cannot be found is pending, not forged', () => {
  const v = vector('12-missing-issuer-key.json')
  const r = verifyCredential(v.credential, contextOf(v))
  assert.match(r.signature, /^unverified/)
  assert.equal(r.decision, 'pending')
  assert.deepEqual(r.pendingReasons, v.expect.pendingReasons)
})

test('a missing status list is pending, never accepted', () => {
  const v = vector('07-revoked.json')
  const withoutList = verifyCredential(v.credential, { now: new Date(v.verificationTime) })
  assert.equal(withoutList.signature, 'valid')
  assert.match(withoutList.status, /^pending/)
  assert.equal(withoutList.decision, 'pending')
})

test('decodes a Bitstring Status List encodedList and reads bits from the left', () => {
  const bits = Buffer.from('0040000000000000', 'hex')
  const encoded = 'u' + gzipSync(bits).toString('base64').replace(/\+/g, '-').replace(/\//g, '_').replace(/=+$/, '')
  assert.deepEqual(Buffer.from(decodeEncodedList(encoded)), bits)
  assert.throws(() => decodeEncodedList('zNope'))
})

test('reads the format 1.0 export shape, but never its unsigned status rows', () => {
  const v = vector('07-revoked.json')
  const bundle = {
    format_version: 'alexandria-credential-bundle/1.0',
    credentials: [v.credential, vector('01-valid.json').credential],
    key_registry: [],
    status_lists: [{ list_id: 'urn:uuid:status-list-1', issuer_did: v.credential.issuer, version: 1, status_purpose: 'revocation', bits_b64: Buffer.from('0040000000000000', 'hex').toString('base64'), bit_length: 64 }],
  }
  const input = loadInput(bundle)
  assert.equal(input.credentials.length, 2)
  const [revoked, fine] = input.credentials.map((c) => verifyCredential(c, { ...input, now: new Date(v.verificationTime) }))
  assert.match(revoked.status, /^pending: status list not supplied/)
  assert.equal(revoked.decision, 'pending')
  assert.equal(fine.decision, 'accept')
  assert.throws(() => loadInput({ hello: 'world' }))
})

test('recognises which status list references can be fetched', () => {
  assert.equal(isListUrl('https://cloud.example/status-lists/did:peer:4zQmExample/1'), true)
  assert.equal(isListUrl('http://127.0.0.1:8080/status-lists/did:peer:4zQmExample/1'), true)
  assert.equal(isListUrl('http://cloud.example/status-lists/did:peer:4zQmExample/1'), false)
  assert.equal(isListUrl('urn:alexandria:status-list:did:peer:4zQmExample:1'), false)
})

test('fetches a URL-named status list, checks it is the issuer’s, and reads the bit', async () => {
  const bundle = JSON.parse(readFileSync(join(import.meta.dirname, 'fixtures/status-list-bundle.json'), 'utf8'))
  const { credentials, didDocuments, statusLists: offline } = loadInput(bundle)
  // A host serves each list as its issuer signed it, document attached; the
  // bundle carries that document once and the lists refer to it.
  const listVcs = bundle.status_list_credentials.map((list) => ({ ...list, issuerDidDocument: bundle.did_documents[0] }))
  const pathOf = (id) => new URL(id).pathname
  const served = new Map()
  const server = createServer((request, response) => {
    const document = served.get(request.url)
    if (!document) { response.writeHead(404); response.end('{}'); return }
    response.writeHead(200, { 'content-type': 'application/vc' })
    response.end(JSON.stringify(document))
  })
  await new Promise((resolve) => server.listen(0, '127.0.0.1', resolve))
  const origin = `http://127.0.0.1:${server.address().port}`
  try {
    const rebase = (s) => s.replace(bundle.origin, origin)
    for (const listVc of listVcs) {
      const live = structuredClone(listVc); live.id = rebase(live.id); live.credentialSubject.id = rebase(live.credentialSubject.id)
      served.set(pathOf(live.id), live)
    }
    const vcs = credentials.map((vc) => {
      const c = structuredClone(vc)
      for (const entry of c.credentialStatus) { entry.statusListCredential = rebase(entry.statusListCredential); entry.id = rebase(entry.id) }
      return c
    })
    assert.equal(Object.keys(offline).length, 2, 'the export carries both lists offline too; the fetch path below ignores them')

    const lists = {}
    let problems = await resolveStatusLists(vcs, lists, { didDocuments })
    assert.equal(problems.length, 2)
    for (const problem of problems) assert.match(problem, /signature/)
    assert.match(verifyCredential(vcs[0], { didDocuments, statusLists: lists }).status, /^pending/)

    for (const listVc of listVcs) served.set(pathOf(listVc.id), listVc)
    const fetchAt = (url, init) => fetch(rebase(url), init)
    const lists2 = {}
    problems = await resolveStatusLists(credentials, lists2, { fetch: fetchAt, didDocuments })
    assert.deepEqual(problems, [])
    const results = credentials.map((vc) => verifyCredential(vc, { didDocuments, statusLists: lists2 }))
    assert.deepEqual(results.map((r) => r.status), ['revoked', 'active'])
    assert.deepEqual(results.map((r) => r.decision), ['reject', 'accept'])

    const forged = structuredClone(listVcs[0]); forged.issuer = credentials[1].credentialSubject.id
    served.set(pathOf(listVcs[0].id), forged)
    const lists3 = {}
    problems = await resolveStatusLists(credentials, lists3, { fetch: fetchAt, didDocuments })
    assert.equal(problems.length, 1)
    assert.match(problems[0], /not issued by the credential issuer/)

    served.clear()
    const lists4 = {}
    problems = await resolveStatusLists(credentials, lists4, { fetch: fetchAt, didDocuments })
    assert.match(problems[0], /404/)
    assert.match(verifyCredential(credentials[0], { didDocuments, statusLists: lists4 }).status, /not fetched/)
  } finally {
    server.close()
  }
})

// ---------- a test issuer, signing four-key did:peer:4 with node:crypto ----------
const ALPHABET = '123456789ABCDEFGHJKLMNPQRSTUVWXYZabcdefghijkmnopqrstuvwxyz'
function base58Encode(bytes) {
  let n = BigInt(`0x${Buffer.from(bytes).toString('hex') || '0'}`)
  let out = ''
  while (n > 0n) { out = ALPHABET[Number(n % 58n)] + out; n /= 58n }
  for (const b of bytes) { if (b === 0) out = '1' + out; else break }
  return out
}

function testIssuer() {
  const ed = generateKeyPairSync('ed25519')
  const ml = generateKeyPairSync('ml-dsa-65')
  const edRaw = ed.publicKey.export({ format: 'der', type: 'spki' }).subarray(-32)
  const mlRaw = ml.publicKey.export({ format: 'der', type: 'spki' }).subarray(-1952)
  const slhRaw = randomBytes(48)
  const xwRaw = randomBytes(1216)
  const inputDoc = {
    '@context': ['https://www.w3.org/ns/did/v1', 'https://w3id.org/security/multikey/v1'],
    verificationMethod: [
      { id: '#key-ed25519', type: 'Multikey', publicKeyMultibase: `z${base58Encode(Buffer.concat([Buffer.from([0xed, 0x01]), edRaw]))}` },
      { id: '#key-mldsa65', type: 'Multikey', publicKeyMultibase: `u${Buffer.concat([Buffer.from([0x91, 0x24]), mlRaw]).toString('base64url')}` },
      { id: '#key-slhdsa192s', type: 'Multikey', publicKeyMultibase: `u${Buffer.concat([Buffer.from([0xa4, 0x24]), slhRaw]).toString('base64url')}` },
      { id: '#key-xwing', type: 'Multikey', publicKeyMultibase: `u${Buffer.concat([Buffer.from([0x8e, 0x24]), xwRaw]).toString('base64url')}` },
    ],
    authentication: ['#key-ed25519'],
    assertionMethod: ['#key-ed25519', '#key-mldsa65'],
    keyAgreement: ['#key-xwing'],
  }
  const encodedDoc = `z${base58Encode(Buffer.concat([Buffer.from([0x80, 0x04]), Buffer.from(JSON.stringify(inputDoc), 'utf8')]))}`
  const digest = createHash('sha256').update(Buffer.from(encodedDoc, 'ascii')).digest()
  const hashPart = `z${base58Encode(Buffer.concat([Buffer.from([0x12, 0x20]), digest]))}`
  const did = `did:peer:4${hashPart}`
  const longDid = `${did}:${encodedDoc}`

  const sign = (document, created) => {
    const docWithDid = { ...document, issuerDidDocument: longDid }
    const edProof = {
      type: 'DataIntegrityProof', cryptosuite: 'eddsa-jcs-2022', proofPurpose: 'assertionMethod',
      verificationMethod: `${did}#key-ed25519`, created,
    }
    const edHashData = Buffer.concat([
      createHash('sha256').update(jcs({ ...edProof, '@context': docWithDid['@context'] })).digest(),
      createHash('sha256').update(jcs(docWithDid)).digest(),
    ])
    const mlProof = {
      '@context': docWithDid['@context'],
      type: 'DataIntegrityProof', cryptosuite: 'mldsa65-jcs-2024', proofPurpose: 'assertionMethod',
      verificationMethod: `${did}#key-mldsa65`, created,
    }
    const mlHashData = Buffer.concat([
      createHash('sha384').update(jcs(mlProof)).digest(),
      createHash('sha384').update(jcs(docWithDid)).digest(),
    ])
    return {
      ...docWithDid,
      proof: [
        { ...edProof, proofValue: `z${base58Encode(cryptoSign(null, edHashData, ed.privateKey))}` },
        { ...mlProof, proofValue: `u${cryptoSign(null, mlHashData, ml.privateKey).toString('base64url')}` },
      ],
    }
  }
  const credential = (id, entries) => sign({
    '@context': ['https://www.w3.org/ns/credentials/v2'], id, type: ['VerifiableCredential', 'FormalCredential'],
    issuer: did, validFrom: '2026-01-01T00:00:00Z',
    credentialSubject: { id: did, skillId: 'skill_demo', level: 3, score: 0.9 },
    credentialStatus: entries.map(([purpose, list, index]) => ({
      id: `${list}#${index}`, type: 'BitstringStatusListEntry', statusPurpose: purpose, statusListIndex: String(index), statusListCredential: list,
    })),
  }, '2026-01-01T00:00:00Z')
  const list = (id, purpose, set, validFrom) => {
    const bits = Buffer.alloc(16384)
    for (const i of set) bits[i >> 3] |= 0x80 >> (i & 7)
    const encodedList = 'u' + gzipSync(bits).toString('base64').replace(/\+/g, '-').replace(/\//g, '_').replace(/=+$/, '')
    return sign({
      '@context': ['https://www.w3.org/ns/credentials/v2'], id, type: ['VerifiableCredential', 'BitstringStatusListCredential'],
      issuer: did, validFrom,
      credentialSubject: { id: `${id}#list`, type: 'BitstringStatusList', statusPurpose: purpose, encodedList },
    }, validFrom)
  }
  return { did, longDid, credential, list }
}

test('the test issuer signs what this verifier accepts', () => {
  const issuer = testIssuer()
  assert.equal(verifyCredential(issuer.credential('urn:uuid:signed', [])).decision, 'accept')
})

test('a bundle copy of a URL-named list is refreshed from the host, unless the host is older', async () => {
  const origin = 'https://cloud.example'
  const issuer = testIssuer()
  const listId = `${origin}/status-lists/${issuer.did}/1`
  const suspensionId = `${origin}/status-lists/${issuer.did}/2`
  const revokedVc = issuer.credential('urn:uuid:revoked', [['revocation', listId, 0], ['suspension', suspensionId, 0]])
  const activeVc = issuer.credential('urn:uuid:active', [['revocation', listId, 1], ['suspension', suspensionId, 1]])
  const credentials = [revokedVc, activeVc]
  const EXPORTED = '2026-11-01T00:00:00Z'
  const REVOKED = '2026-11-16T00:00:00Z'
  const suspensionVc = issuer.list(suspensionId, 'suspension', [], EXPORTED)
  const hostList = issuer.list(listId, 'revocation', [0], REVOKED)
  const exported = (revocationList) => loadInput({
    format_version: 'alexandria-credential-bundle/2.0',
    did_documents: [issuer.longDid],
    credentials,
    status_list_credentials: [revocationList, suspensionVc],
  })
  const beforeRevocation = () => exported(issuer.list(listId, 'revocation', [], EXPORTED))

  const served = new Map()
  const server = createServer((request, response) => {
    const document = served.get(request.url)
    if (!document) { response.writeHead(404); response.end('{}'); return }
    response.writeHead(200, { 'content-type': 'application/vc' })
    response.end(JSON.stringify(document))
  })
  await new Promise((resolve) => server.listen(0, '127.0.0.1', resolve))
  const local = `http://127.0.0.1:${server.address().port}`
  const fetchAt = (url, init) => fetch(url.replace(origin, local), init)
  const serve = (...vcs) => { for (const vc of vcs) served.set(new URL(vc.id).pathname, vc) }
  try {
    serve(hostList, suspensionVc)

    let input = beforeRevocation()
    assert.equal(verifyCredential(revokedVc, input).status, 'active')
    assert.equal(describeListSource(listId, input.listInfo[listId]), `  (list from the exported bundle, as of ${EXPORTED})`)

    input = beforeRevocation()
    let problems = await resolveStatusLists(credentials, input.statusLists, { fetch: fetchAt, didDocuments: input.didDocuments, listInfo: input.listInfo })
    assert.deepEqual(problems, [])
    assert.equal(verifyCredential(revokedVc, input).status, 'revoked')
    assert.equal(verifyCredential(activeVc, input).status, 'active')
    assert.deepEqual(input.listInfo[listId], { source: 'fetched', validFrom: REVOKED })
    assert.equal(describeListSource(listId, input.listInfo[listId]), `  (list fetched from ${listId})`)

    served.clear()
    input = beforeRevocation()
    problems = await resolveStatusLists(credentials, input.statusLists, { fetch: fetchAt, didDocuments: input.didDocuments, listInfo: input.listInfo })
    assert.equal(problems.length, 2)
    assert.match(problems[0], /404; using the exported copy/)
    assert.equal(verifyCredential(revokedVc, input).status, 'active')
    assert.equal(input.listInfo[listId].source, 'bundle')

    serve(issuer.list(listId, 'revocation', [0], EXPORTED), suspensionVc)
    const LATER = '2026-12-01T00:00:00Z'
    input = exported(issuer.list(listId, 'revocation', [], LATER))
    problems = await resolveStatusLists(credentials, input.statusLists, { fetch: fetchAt, didDocuments: input.didDocuments, listInfo: input.listInfo })
    assert.equal(problems.length, 1)
    assert.match(problems[0], /older than the exported copy/)
    assert.equal(verifyCredential(revokedVc, input).status, 'active')
    assert.equal(describeListSource(listId, input.listInfo[listId]), `  (list from the exported bundle, as of ${LATER})`)
  } finally {
    server.close()
  }
})

test('a decoy list under the issuer’s id cannot make the host’s newer list look older', async () => {
  const origin = 'https://cloud.example'
  const issuer = testIssuer()
  const presenter = testIssuer()
  const listId = `${origin}/status-lists/${issuer.did}/1`
  const revokedVc = issuer.credential('urn:uuid:revoked', [['revocation', listId, 0]])
  const input = loadInput({
    format_version: 'alexandria-credential-bundle/2.0',
    did_documents: [issuer.longDid, presenter.longDid],
    credentials: [revokedVc],
    status_list_credentials: [
      issuer.list(listId, 'revocation', [], '2026-11-01T00:00:00Z'),
      presenter.list(listId, 'revocation', [], '2099-01-01T00:00:00Z'),
    ],
  })
  const hostList = issuer.list(listId, 'revocation', [0], '2026-11-16T00:00:00Z')
  const fetchHost = async () => new Response(JSON.stringify(hostList), { status: 200 })
  const problems = await resolveStatusLists([revokedVc], input.statusLists, { fetch: fetchHost, didDocuments: input.didDocuments, listInfo: input.listInfo })
  assert.deepEqual(problems, [])
  assert.equal(verifyCredential(revokedVc, input).status, 'revoked')
})
