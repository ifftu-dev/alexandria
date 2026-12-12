# Sharing one credential

Status: implemented
Updated: 2026-12-12
Triage: done
Repos: alexandria
Blocked by: alexandria/docs/status-list-authenticity-spec.md

A learner shares one credential with one button and gets a link or a file that anyone can check. Background: [status-list-authenticity-spec.md](status-list-authenticity-spec.md) for what the shared file contains, `verification-verdicts-spec.md` for what the person checking it sees, [enterprise-boundary.md](enterprise-boundary.md). Vocabulary: [GLOSSARY.md](../GLOSSARY.md).

## Problem Statement

A learner has no usable way to hand one credential to an employer.

The Credentials page offers two actions. **Share** opens a form that asks for a credential identifier, a comma-separated list of field paths, the recipient's identifier and a one-time code, and returns a block of JSON to copy. It produces a presentation that expires five minutes after it is made and answers a code the recipient is expected to have issued. The website's verify page cannot read it. **Export all** writes every credential on the device into one file.

So a learner who wants to send one credential either sends everything, or fills in a form built for a live exchange between two systems. Neither reaches a result an employer can open.

## Solution

Share becomes: choose a credential, see what the person checking it will see, send a link or a file.

- The thing sent is a **share file**: the credential and the issuer's signed status for it. It is the existing bundle with one credential in it. The word "bundle" does not appear in the interface.
- The default is a **share link** to the public verify page with the share file carried in the part of the address after `#`. The file is the fallback and the offline route.
- Before sending, the learner sees the exact verdict the checker will get.
- The existing form stays available as an advanced option, unchanged.

## User Stories

1. As a learner, I want to pick a credential from a list by its name, so that I never have to find or type an identifier.
2. As a learner, I want one action that gives me something to send, so that sharing takes seconds.
3. As a learner, I want a link I can paste into an email or a message, so that the person receiving it knows where to go.
4. As a learner, I want a file as an alternative, so that I can share where a long link will not survive or the checker is offline.
5. As a learner, I want to see what the checker will see before I send, so that an amber or "can't confirm" result does not surprise me afterwards.
6. As a learner, I want to be told when my device does not yet hold the issuer's status for a credential, so that I know the checker will see "can't confirm yet" and why.
7. As a learner, I want to be told plainly that anyone with the link can read the credential and that a link cannot be recalled, so that I choose who gets it.
8. As a learner, I want sharing one credential to send only that credential, so that I do not expose the rest.
9. As a learner on a phone, I want sharing to use the system share sheet, so that it behaves like sharing anything else.
10. As a learner who needs to reveal only part of a credential to a system that asks for it, I want the existing selective form still available, so that nothing I could do before is lost.
11. As a learner, I want my self-issued credentials to carry status signed at the moment I share, so that the checker sees a current date.
12. As an employer, I want what I am sent to open on the public verify page with no account and no install, so that checking costs me nothing.
13. As an employer, I want the same file to verify with the app or the CLI, so that I am not tied to one website.
14. As an issuer, I want a shared credential to carry my signed status and nothing the holder wrote in its place, so that my revocations are respected.
15. As a maintainer, I want the share file to be the existing bundle format rather than a new one, so that there is one format to keep correct.
16. As a maintainer, I want the verify page's address to come from the network profile, so that it is not copied into code.

## Implementation Decisions

### Share file

- A share file is a bundle in the current format version holding exactly one credential, the signed list documents its status entries name, and its anchor receipt and coverage statement where the device holds them.
- It is built by the same export as "Export all", given a set of one.
- A status list the device issues is signed at share time. Any other list is the newest signed copy the device holds. A list the device does not hold is left out.
- The share carries no signature by the holder. The existing presentation format is for a live exchange: it expires five minutes after creation and requires a code from the verifier, so it cannot be mailed. A share therefore shows that a credential is genuine and what its status was, not who is holding it.

### Share link

- Form: the verify page's address, then `#`, then a version tag and the share file compressed and encoded for use in an address.
- The verify page's address is a new optional field in the network profile. When the profile has none, Share offers the file only.
- A link longer than a fixed limit is not offered and the file is offered instead, with one line saying why. The limit is set from measurement during implementation. Measured so far: 0.9 to 3.5 thousand characters across the 44 conformance-vector credentials, each with two signed lists. Real platform attestation evidence has not been measured and may be larger.
- The network profile is copied byte for byte by the monitoring repository and checked in its CI, so adding the field is a coordinated change there.

### Flow

- Entry points: **Share** on the Credentials page and on a credential's detail view. From the detail view the credential is already chosen.
- Steps: choose a credential from a searchable list showing its name, issuer line and status; preview; **Copy link** or **Save file**. On mobile the system share sheet replaces both.
- The preview runs the share file just built through the same bundle verification a checker's tool runs and shows the verdict, the line saying who stands behind the credential, and the status date, in the wording defined by `verification-verdicts-spec.md`.
- When the preview is "can't confirm yet" because the device lacks the issuer's signed status, it says that the device has not yet received the issuer's status and that sharing again later will include it.
- The preview states that anyone with the link or file can read the credential, that it cannot be recalled once sent, and that it shows the status as of the date displayed.
- The existing form moves behind **Advanced: share selected details** and keeps its behaviour.
- "Export all" stays.

### Interface to the backend

- One command takes a credential identifier and returns the share file, the link when one can be offered, and the preview result.
- All new copy is added in every locale the app ships.

### Documentation

- [enterprise-boundary.md](enterprise-boundary.md) gains a worked-example row: sharing one credential as a link or file is core.
- Protocol specification §14.20 notes that a bundle of one credential is the form a holder shares, and gives the link encoding.
- The network profile's documentation gains the new field.

## Testing Decisions

A good test here shares a credential and checks what a verifier makes of the result. It does not assert how the file was assembled.

- **Main seam: share, then verify.** At the Rust level with in-memory databases: an issued credential shared and opened through the library's bundle module is accepted; a revoked one is rejected; one whose list the device lacks is pending, and the preview result says so; a credential issued by another device carries that issuer's stored signed list and none written by the holder. Prior art: the existing bundle tests.
- **Link round trip.** Decoding a link yields the share file's bytes exactly. A file over the limit yields no link.
- **Only one credential.** A device holding several shares exactly the one chosen and only the lists it names.
- **Frontend.** The composable that drives the flow is covered in the existing unit-test runner: the chosen credential, the preview state, and the absent-link case.
- **By hand.** The flow on desktop and on a phone, including the share sheet, and a shared link opened on the verify page.

## Out of Scope

- A signature by the holder on the share, and any live proof that the person presenting is the holder. Recorded as a follow-up for high-stakes checks.
- Expiring or recalling a link.
- QR codes and link shortening.
- Redesigning selective disclosure. The advanced form is moved, not changed.
- Opening a share link inside the app.
- What the verify page does with a link (`verification-verdicts-spec.md`).

## Further Notes

- **Privacy of the link.** The part of an address after `#` is not sent to the web server, but it is visible to any script on the page that opens it. The verify page's side of that is specified in `verification-verdicts-spec.md`; a share link must not be enabled before that page change is live.
- **Why not a signed share.** A signature by the holder would stop someone who has only the bare credential from making a share. It would not stop anyone forwarding a real share, and it would not tell the checker who is in front of them. It would add a new long-lived signed format, a check and a line of interface for that.

## Notes

- 2026-12-01: ticket 01, link limit measured. The figures are fragment lengths (the text after `#`) for a one-credential share file with two signed lists, encoded as §14.20.5 describes: 44 conformance-vector credentials (31 top-level, 13 attestation) 1,038 to 3,595 characters; a credential the app issues 1,226; one carrying a coverage statement 2,721. The vector attestation evidence is synthetic and carries no App Attest receipt. Replacing it with 5.5 KB of incompressible bytes, an estimate of a real certificate chain and receipt, gives 9,207 to 10,545 across the 10 vectors that carry an attestation object. Chosen limit: 8,000 characters for the whole link (`credentials::share::MAX_LINK_CHARS`), the URI length RFC 9110 §4.1 asks every sender and recipient to support. Every vector credential fits with room for the verify page's address. A credential with full-size device attestation evidence is offered as the file, with the reason `too_long`. The verify page address is the optional profile field `verify_page_https_url`. preprod leaves it out, so no link is offered yet.
- 2026-12-01: ticket 02, share sheet and saving. On a phone build the flow offers the Web Share API (`navigator.share`), with the link and, where `navigator.canShare` accepts files, the share file. Android System WebView does not implement the API (browser-compat-data lists `webview_android` as unsupported), so Android keeps **Copy link** and **Save file**. iOS WKWebView follows Safari on iOS (sharing since 12.2, files since 15), so iOS should get the sheet; neither phone has been tried yet. Desktop keeps copy and save. **Save file** uses the same download as **Export all**, a Blob behind a download link, not the dialog and file-system plugins: Export all never used them, and writing through them would widen the file-system permission, which grants reading only. Whether a phone's web view saves that download is also untried. The preview reuses the credential view's reason and provenance sentences; outside English those are still pending translation and show in English.
- 2026-12-01: ticket 02, review. List rows show the credential's name, the issuer line and its anchor state, which is all the Credentials page loads per credential. A revoked, suspended or active state would take one verification per row: the stored `revoked` and `suspended` flags record only status changes this device made as issuer, not a revocation that arrived in another issuer's signed list, so reading them would show such a credential as active. The verdict is shown in the preview instead. Two deliberate choices: the list offers only credentials whose subject is the learner, since credentials the device issued to other people are not the learner's to share; and **Advanced: share selected details** opens the selective form with the chosen credential filled in, otherwise unchanged. The preview's next step uses the checker's wording from the verdicts table for an issuer that cannot be identified and for any other missing input, since the preview shows what the checker will see; status information that is not provably the issuer's is worded for the holder, who can share again once the device has the issuer's signed status.

- 2026-12-01: link limit raised to 11,000 characters at the owner's request, so that a credential with full-size device attestation evidence (estimated 9,207 to 10,545 characters of fragment) is offered as a link. This is above the 8,000 octets RFC 9110 §4.1 asks every sender and recipient to support; some mail and chat clients may cut a link that long, and the file stays the fallback.

- **2026-12-01, closed.** Both tickets implemented, code-reviewed on two axes and fixed. The share link stays off until the network profile names a verify page, which waits on the verify page change.
- **2026-12-12, hybrid proof-set link limit:** With credentials and signed status lists carrying hybrid `eddsa-jcs-2022` + `mldsa65-jcs-2024` Data Integrity proof sets (each ML-DSA-65 signature is 3,309 bytes and incompressible), `credentials::share::MAX_LINK_CHARS` was raised to `32_000` characters so hybrid share files remain shareable by link while keeping the share file as the fallback for larger payloads.
