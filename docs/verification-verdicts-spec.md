# Verification verdicts people can read

Status: implemented
Updated: 2026-12-12
Triage: done
Repos: alexandria, website
Blocked by: alexandria/docs/status-list-authenticity-spec.md

Anyone checking a credential sees one of three plain verdicts, who stands behind the credential, and at most one thing to do next, and sees the same answer on every surface. Background: [protocol-specification.md](protocol-specification.md) §14.12b and §14.13, [status-list-authenticity-spec.md](status-list-authenticity-spec.md), [credential-share-spec.md](credential-share-spec.md), [ADR 0003](adr/0003-credential-authority.md), [enterprise-boundary.md](enterprise-boundary.md). Vocabulary: [GLOSSARY.md](../GLOSSARY.md).

## Problem Statement

The public verify page can show "Signature valid" with a tick for a credential its issuer has revoked or suspended, and the surfaces that check credentials do not agree with each other.

On the verify page:

1. **It reads one status entry.** Credentials issued by the app carry two, one for revocation and one for suspension. The page expects a single object, finds no list reference, and checks neither.
2. **It never checks suspension.**
3. **A status it could not read leaves the headline positive.** A caveat sits underneath; the headline is what a person acts on.
4. **It could not read a list even if the code were right.** The site's content security policy allows connections only to the site itself and its analytics provider, so the browser blocks every request to an issuer's status host. And credentials issued today name their lists by an identifier that is not a web address at all.
5. **It accepts only a bare credential.** It cannot read what the app's Share produces, nor a bundle.
6. **It is a second implementation.** It skips eight checks the reference verifier performs, some of which reject.

Across surfaces, the same unknown status reads three ways: the verify page says "Signature valid"; the hosted console lists it under "need attention" beside real failures; the CLI summary counts it with rejections.

And "valid" alone says too little. A credential names its issuer and its holder as keys. One issued by an organisation and one a learner issued to themself look the same unless the result says who stands behind it.

## Solution

**One rule in the protocol specification**, binding on any surface that shows a verification result:

> A surface that shows a verification result derives its headline from the acceptance decision. A pending outcome never uses the wording, symbol or colour that surface uses for acceptance, and it names what could not be read.

**One wording table** for every surface where someone checks another person's credential: three verdicts, a line saying who stands behind the credential, the status date, and one next step. Reason codes and per-check results sit under Details.

**The verify page runs the reference verifier**, compiled for the browser, on a share link or share file. It makes no request for status lists. It can then say "Valid" without hedging, because it performs the checks the app performs.

What a person checking a credential sees:

```
✓ Valid                            ✕ Not valid                  ? Can't confirm yet
Issued by Name (domain)            Revoked by its issuer.       Status information is missing.
Issuer's status as of 12 Nov 2026                               Ask the holder for a new share link.
[Details]                          [Details]                    [Details]
```

## User Stories

1. As an employer, I want a single plain verdict, so that I know whether I can rely on a credential without reading a list of checks.
2. As an employer, I want a revoked credential shown as not valid with "revoked" as the reason, so that I do not rely on something its issuer withdrew.
3. As an employer, I want a suspended credential shown as not valid with "suspended" as the reason and a note that the issuer may reinstate it, so that I know it is paused rather than gone.
4. As an employer, I want a credential whose status could not be established shown as "can't confirm yet" and never as valid, so that I do not mistake "not checked" for "not revoked".
5. As an employer, I want every "can't confirm yet" to tell me the one thing to do about it, so that I am not left at a dead end.
6. As an employer, I want to see whether a named organisation stands behind a credential, and that its domain was checked, so that I know who is vouching.
7. As an employer, I want a self-reported credential to say so, in a different colour from an organisation's, so that I do not read a learner's own claim as someone else's assessment.
8. As an employer, I want to see the date of the issuer's status the answer rests on, so that I can judge how current it is.
9. As an employer, I want to open a link I was sent and see the verdict with nothing to paste or upload, so that checking takes one step.
10. As an employer, I want to drop a file onto the page as an alternative, so that I can check something sent as an attachment.
11. As an employer checking a file with several credentials, I want one row per credential and three counts, so that one bad credential does not colour the rest and I am not shown a single misleading headline.
12. As an employer, I want the detail available when I ask for it and out of the way when I do not, so that the page is readable.
13. As an employer, I want the page to say plainly that it cannot tell me who holds the credential, so that I confirm the person by my own means.
14. As a registrar, I want the page, the app and the CLI to give the same decision for the same file, so that the answer does not depend on the tool.
15. As a holder, I want a missing or unreadable status to show as "can't confirm yet" rather than "not valid", so that I am not treated as a forger for something that is not my fault.
16. As a holder, I want the credential in my link not to be sent to any third party when someone opens it, so that sharing it with one person does not disclose it to an analytics company.
17. As a holder, I want the link's contents removed from the address bar once read, so that they are not left in a screenshot or copied onward by accident.
18. As a person using the verify page, I want it to tell me what leaves my browser and to whom, so that I can decide whether to use it.
19. As a person using the verify page, I want it to work with no connection once loaded, apart from the organisation lookup, so that offline use still gives a verdict.
20. As an issuer, I want revocation and suspension honoured on the public page, so that the status changes only I can make take effect there.
21. As an organisation that issues credentials, I want my name shown only when my domain lists the signing key, so that nobody borrows my name.
22. As a developer using the CLI, I want accepted, pending and rejected counted separately in the same words as the page, so that I can tell an unknown from a failure.
23. As a third-party developer, I want the presentation rule in the protocol specification, so that I know a pending outcome may not be dressed as acceptance.
24. As a third-party developer, I want a browser build of the reference verifier under the same permissive licence, so that I can embed the same checks.
25. As a maintainer, I want one verifier rather than two, so that there is no list of known differences to maintain.
26. As a maintainer, I want the browser build pinned to a release and checked by checksum, so that the page runs exactly the code that was reviewed.

## Implementation Decisions

### The rule

- The presentation rule in **Solution** is added to the protocol specification next to §14.12b as a normative requirement.
- It constrains presentation only. The verification algorithm and the acceptance predicate do not change.

### Wording table

Applies to the verify page, the CLI, the app's share preview and the hosted console. It is defined once here as keys with English text; each surface localises as it already does.

| Verdict | Shown when the decision is | Carries |
|---|---|---|
| Valid | accept | who stands behind it; the status date, or that the credential names no status list and so cannot be revoked |
| Not valid | reject | one reason sentence, worst first: missing required cryptosuite (`missing_required_suite`), signature, issuer, revoked, suspended, expired, then the rest |
| Can't confirm yet | pending | what is missing in plain words and one next step |

Who stands behind it, one of:

| Case | Line |
|---|---|
| Names an organisation and its domain lists the signing key | Issued by {name} ({domain}) |
| Names an organisation and its domain does not list the key | Signed by {key}. {name} does not list this key, so it does not stand behind this credential |
| Names an organisation and the domain could not be checked | Signed by {key}. It names {name}; that could not be checked |
| Names no organisation, issuer is not the holder | Signed by {key} |
| Issuer is the holder | Self-reported. Nothing outside the holder's device checked these figures |

The self-reported line is shown in the surface's caution colour. The verdict line is not changed by it.

Next step for each pending reason:

| Pending reason | Sentence and step |
|---|---|
| status or suspension list missing | Status information is missing. Ask the holder for a new share link |
| status or suspension list unavailable | The status information supplied is not provably the issuer's. Ask the holder for a new share link |
| issuer key missing or unavailable | This tool cannot identify the issuer. Check the credential with the Alexandria app |
| any other | The plain name of what is missing. Check the credential with the Alexandria app |

- The app already has reason and provenance sentences in every locale for its own credential view. This table reuses those sentences where they exist.
- The app's view of the holder's own credentials keeps "Waiting for evidence" for a pending result. There the device receives the missing list by itself and the holder has nothing to do. The presentation rule still binds it.
- Details hold: the per-check results, the reason codes, where the status came from ("supplied with the credential by whoever shared it"), that the tool cannot tell who holds the credential, and what the tool did not check.

### Browser build of the reference verifier

- A wrapper crate beside the verification library, under the same permissive licence, exposes it to JavaScript. It performs no I/O.
- Two calls. The first takes the input and returns how many credentials it holds and which DNS names, if any, the caller should look up. The second takes the input, the verification time and any DNS answers, and returns one result per credential: the decision, pending reasons, per-check results, the provenance case, and the status date. It returns codes, not sentences.
- Input is a share file, a bundle of any supported format version, a bare credential, or an array of credentials. Bundles are opened by the library's bundle module ([status-list-authenticity-spec.md](status-list-authenticity-spec.md)).
- The build is attached to the app's releases. The website pins a release and a checksum and fetches it at build time. A scheduled job on the website reports when a newer release exists. Nothing is published to a package registry.

### Spike first

One day, before anything else in this spec, to settle:

1. The wrapper builds and its compressed size is under 1 MiB.
2. It loads on the verify page under a content security policy that adds only `'wasm-unsafe-eval'`.
3. The hosting platform can serve the verify page with its own policy (no analytics origin, the addition above, one DNS resolver) while the rest of the site keeps the current one.
4. The chosen resolver answers a browser request from another origin.
5. Device-attestation checking builds for the browser. It does not today: the build stops at a randomness dependency, and what lies beyond that is unknown.

Outcomes:

- Items 1 to 4 pass: proceed as specified.
- Item 5 fails: proceed without attestation checking. The page says of such a credential that it carries attestation evidence this page cannot check, so the evidence proves nothing here. That is the one stated exception to "the page runs what the app runs", and it is listed under Details.
- Item 1, 2 or 3 fails: fall back. The page keeps its own TypeScript verifier, made to return the three-way decision and reason codes and to read both status forms from a share file, held to the conformance vectors with an explicit list of the checks it does not perform. Its positive headline is then "Signature valid, not revoked or suspended" rather than "Valid", and the provenance line is limited to what it can establish. Record the outcome in this spec's notes before continuing.

### Verify page

- Inputs: a share link, a dropped or pasted file, a bare credential.
- A share link's data is read from the address, and the address is then rewritten without it before anything else runs.
- The page loads no analytics script, and its policy does not allow the analytics origin.
- The page makes no request for a status list. The existing fetch path and its copy are removed.
- The only request to another origin is the organisation lookup: a TXT query for the name the library gives, to one public DNS-over-HTTPS resolver, the operator the app already uses for the same lookup. It is made only when a credential names an organisation, with a five-second limit. A failure gives the "could not be checked" line; it never changes the verdict.
- The privacy note states: the credential is checked in the browser; nothing is sent to this site; when a credential names an organisation, a public DNS resolver is asked for that organisation's domain record and learns the domain, not the credential or the holder.
- One credential shows the verdict block. Several show one row each with three counts above and no overall headline.
- A bare credential that names status lists is "can't confirm yet" with the missing-status step.
- The sample offered on the page becomes a share file with signed lists made with a throwaway key, so the sample shows a full verdict.
- The page's TypeScript verifier is deleted on the main path.
- All copy follows the website's content policy.

### CLI

- The offline verification summary reports three counts in the table's words and lists "can't confirm yet" credentials separately from rejected ones, each with its sentence.
- Exit status and machine-readable output keep their meaning.

### Documentation

- Protocol specification: the presentation rule, and a pointer to this wording table.
- [GLOSSARY.md](../GLOSSARY.md): entries for "acceptance decision", "pending reason" and "share file".
- The website's QA notes: the three verdicts, the provenance lines, the cleared address, and the absence of third-party requests as manual checks.

## Testing Decisions

A good test here gives a tool an input and a time and asserts the decision, or gives the view a result and asserts what is shown. It does not assert which check ran in what order.

- **Browser build: vectors in, decisions out.** Under the website's existing runner, the browser build is run over the credential vectors and the bundle vectors and must give the reference decision, pending reasons and flags for every one. No list of exceptions exists on the main path. Prior art: the app repository's test for the standalone demo verifier, which reads the same directories.
- **Result to view.** The mapping from a result to verdict, provenance line, status line and next step is a pure function, tested as a table. One assertion stands alone: a pending result never maps to the acceptance state.
- **Organisation lookup.** With the request stubbed: key listed, key not listed, lookup failed, lookup timed out. The verdict is the same in all four; only the provenance line differs.
- **Verify page in a browser.** Opening a share link shows "Valid" and leaves the address without the data. A revoked share shows "Not valid". A bare credential that names status lists shows "can't confirm yet". Across all three the page makes no request to any origin other than its own and the resolver, and none carrying the share data. Prior art: the website's existing browser suite.
- **Copy.** The existing source-level copy test for the page is updated.
- **CLI.** The three counts and the separate listing are tested at the report-formatting level with one result of each kind.

## Out of Scope

- Fetching a current status list from an issuer's host. Nothing can be fetched today, since lists are not named by web address; reopen it, with the policy question, when a status host exists in the network profile.
- A rule on how old a status copy may be. The date is shown; no limit is applied.
- Proof that the person presenting is the holder.
- Policy controls on the page. It applies the reference default policy.
- The hosted console. It adopts this wording table under its own spec in the hosted service's repository.
- Chain-anchor lookup on the page.

## Further Notes

- **How the page defects were confirmed.** The page's verifier was run against the shared vectors for revoked, suspended, reinstated and missing-list credentials: each produced the positive headline. A credential signed for the purpose, carrying two status entries with web addresses, produced no fetch attempt.
- **Analytics and share links.** The analytics script in use sends the page's full address, including the part after `#`, with every page view. A share link opened on a page that loads it would send the whole credential to the analytics provider. This is why the page loads no analytics and why [credential-share-spec.md](credential-share-spec.md) must not enable links before this page change is live.
- **This spec describes a live defect on a public page, in a public repository.** Land it together with the fix, not ahead of it.
- **Exposure.** The project is pre-launch with no known relying parties.
- **What was measured for the spike.** The verification library builds for the browser target without attestation checking. It has not been wrapped, sized or loaded in a page.

## Notes

- **2026-12-01, spike outcome: proceed as specified, with attestation checking.** All five items pass; items 3 and 5 carry conditions, listed below.
  1. **Size: pass.** `crates/alexandria-verify-wasm` wraps the library with `wasm-bindgen`. `inspect(input)` returns `{kind, credentials, dnsNames}`. `verify(input, now, dnsAnswers?, trust?)` returns one entry per credential: `decision`, `pendingReasons`, `provenance` (`organisation`, `organisation_key_not_listed`, `organisation_unchecked`, `key`, `self_reported`), `statusValidFrom` and the full `result`. `dnsAnswers` maps each TXT name to its records or `null`. Input is a share link or its fragment, a share file or bundle, a bare credential, or an array of credentials. Built with the `wasm-release` profile (release at `opt-level = "z"`), then `wasm-bindgen --target web`. Sizes of the `.wasm` in bytes, raw / gzip -9 / brotli -q 11: without attestation 584,867 / 220,962 / 184,770; with attestation 945,823 / 347,980 / 280,098. `wasm-opt -Oz` cuts raw size by about 10% but makes the compressed size about 3 to 4% larger, so leave it out. The JS glue adds about 10 KB, 3 KB compressed.
  2. **Loads under the site policy plus `'wasm-unsafe-eval'`: pass.** In headless Chromium, under the current policy with only `'wasm-unsafe-eval'` added to `script-src`, the module loaded. Credential vectors 01, 02, 05 and 11, bundle vectors 01, 02 and 08, and attestation vectors 02 and 07 gave the reference decisions and pending reasons. Without the addition, instantiation is refused. Under Node, the same build matches all 10 bundle vectors, all 13 attestation vectors and the 24 credential vectors that need no store and use the default policy. The wrapper always applies the default policy, so vectors 09 and 10, which set another policy, differ as expected.
  3. **Per-page policy: pass, on two conditions.** Netlify's headers documentation says nothing about two rules matching one path. Production shows the last matching `_headers` rule wins for a header name: `/_nuxt/builds/latest.json` matches `/_nuxt/*` and `/_nuxt/builds/*` and is served one value, `public,max-age=1,immutable`. Two policy headers would be intersected; a browser given both refused the module. So every policy rule moves into one file. The policy leaves `netlify.toml` and goes into `routeRules` in `nuxt.config.ts` as `headers`, for `/**`, `/verify` and `/verify.html`. Nitro writes these to `dist/_headers`, and `scripts/order-headers.mjs` already orders them broad to narrow, so the `/verify` rules come last. A generate with the `netlify-static` preset gave `/*`, then `/verify` and `/verify.html` with: `default-src 'self'; script-src 'self' 'unsafe-inline' 'wasm-unsafe-eval'; style-src 'self' 'unsafe-inline'; img-src 'self' data: blob:; font-src 'self' data:; connect-src 'self' https://cloudflare-dns.com; media-src 'self'; frame-ancestors 'none'; base-uri 'none'; form-action 'self'; object-src 'none'`. `/verify/` already redirects to `/verify`. Plausible is loaded from the global `app.head` today. Moved to a `useHead` in `app.vue` that skips the route `/verify`, it is absent from the prerendered `verify.html` and present on the other pages. Conditions: (a) a deploy preview must show exactly one policy header, the page's own, on `/verify` and `/verify.html`; (b) a policy belongs to the document, so a client-side navigation into `/verify` keeps the previous page's policy and the module is refused, which was reproduced. Every link to `/verify` must therefore be a full page load. That also keeps a Plausible script already running from recording the page.
  4. **Resolver: pass.** The app's organisation lookup (`org_trust.rs`) uses the system resolver and falls back to Cloudflare over plain DNS, so the page uses Cloudflare's DNS-over-HTTPS. `GET https://cloudflare-dns.com/dns-query?name=example.com&type=TXT` with `accept: application/dns-json` and an `Origin` header answered `access-control-allow-origin: *`. Its preflight allows `GET, POST` and the `accept` header. Under the policy above, headless Chromium read the answer cross-origin. The JSON `data` field keeps TXT quoting: a record split into several strings arrives as `"a" "b"` and must be unquoted and joined before `org::descriptor_from_txt`. `dns.google/resolve` also answers `access-control-allow-origin: *` if a second resolver is wanted.
  5. **Attestation checking: pass, on a toolchain condition.** `getrandom` 0.2.17 comes in through `aes-gcm`'s default `getrandom` feature and through `ring` 0.17.14 (`x509-parser`'s `verify`). The wrapper enables getrandom's `js` feature on wasm32. Verification draws no random numbers, and the built module imports nothing from getrandom. The next blocker is ring's C code. It needs a clang with the wasm32 backend (Apple clang 21 has one) and an archiver that indexes wasm objects. With macOS `ar` the build succeeds, but ring's C functions are left as imports from `env` and the module will not load. Setting `AR_wasm32_unknown_unknown` to `llvm-ar` fixes it. Nothing else fails: `x509-parser`, `time`, `p256`, `aes`, `aes-gcm` and `minicbor` compile as they are. All 13 attestation vectors give the reference outcome in the built module. The cost is about 127 KB gzip, 95 KB brotli. Untried alternative: drop `x509-parser`'s `verify` and check the chain signatures with `p256`, which removes ring and the C toolchain.
  - Build (needs `wasm-bindgen-cli` at the lockfile's `wasm-bindgen` version, 0.2.108): `AR_wasm32_unknown_unknown=llvm-ar cargo build -p alexandria-verify-wasm --target wasm32-unknown-unknown --profile wasm-release --features attestation`, then `wasm-bindgen --target web --out-dir pkg target/wasm32-unknown-unknown/wasm-release/alexandria_verify_wasm.wasm`. Use a full path to `llvm-ar` where it is not on `PATH`.
  - Trust inputs come from the caller as JSON (`AttestationTrust`). The page needs the same Apple root, app id and Play Integrity keys the app reads from its network profile. Decide how the website gets them when the release asset is built.

- **2026-12-01, closed.** All five tickets implemented, code-reviewed on two axes and fixed. Landing order: an app release must carry the browser-build archive before the website can pin it and merge; the website branch fails its build until then by design. A domain with no Alexandria record reads "does not list this key" here and "could not be checked" in the app; malformed or duplicate records read "could not be checked" in both.
- **2026-12-12, proof sets & `missing_required_suite`:** Credentials now carry W3C Data Integrity proof sets (`eddsa-jcs-2022` + `mldsa65-jcs-2024`), and `VerificationPolicy.required_suites` rejects a credential missing a required suite with a distinct `missing_required_suite` invalid reason (`TRUST_CALCULATION_VERSION = 7`) and its own localised sentence in `trustSentences.ts`. The browser build (`alexandria-verify-wasm`) also exposes `verify_anchor` for offline v2 Cardano and OpenTimestamps anchor-receipt verification.
