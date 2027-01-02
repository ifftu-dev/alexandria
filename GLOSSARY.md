# Alexandria app

Status: live
Updated: 2027-01-01

The desktop and mobile app: learning, assessment, credentials and the integrity checks behind them. This glossary holds the app's domain vocabulary; terms enter it as they are settled.

## Language

### Workspaces

**Workspace**:
A built-in set of screens for one kind of work (Learn, Teach, Family or Hiring), with its own menu, highlight and start page. It is a view and never a right.
_Avoid_: Mode, toolkit, role, space

**Current workspace**:
The one workspace the app is in, set by the screen that is open. Screens that belong to none, such as Settings and search, keep it.
_Avoid_: Active mode

### Sentinel trust

**Integrity session**:
One monitored stretch of work (an assessment attempt or an interview check) whose observations are committed in order and summarised into the credential it backs.
_Avoid_: Proctoring session, monitoring session

**Trust profile**:
The fixed set of signals an integrity session runs, chosen once at session start and locked for the session: `core`, `attested`, `camera` or `full`.
_Avoid_: Monitoring level, signal mode, proctoring tier

**Policy floor**:
The minimum trust profile a sponsor's policy requires, met when the session's profile includes every signal set the floor names.
_Avoid_: Minimum level, required profile

**Degradation**:
A signal the locked trust profile includes that was lost or stopped counting during the session; it is recorded against the session, never resolved by switching profile.
_Avoid_: Downgrade, fallback

**Assurance level**:
What the issuing device established about the client that produced a session, on a ladder: `local` (self-reported), `companion_attested` or `device_attested` (the attempt ran in the attested app on the attested device). The device axis of trust, as the credential states it; a reader relies on the verified assurance level instead.
_Avoid_: Trust level, security level

**Companion-attested**:
The assurance level of a desktop session backed by a companion phone: a genuine phone was present, and nothing is claimed about the desktop. It never meets a requirement for `device_attested`.
_Avoid_: Phone-attested, device-attested by pairing

**Camera coverage**:
The fraction of a camera session's committed windows that carried camera checks, stated in the credential; the camera counts towards a policy floor at 90% or more.
_Avoid_: Camera uptime, camera score

**Companion phone**:
The learner's own attested phone, present and attested during a desktop session.
_Avoid_: Paired device, second device

**Verification rung**:
Positive evidence that the learner did the work, independent of the device, on a strict ladder: `none`, `process`, `probed`, `consistent`, `live`. The verification axis of trust.
_Avoid_: Verification level, proof tier

**Response-process signals**:
Timing and revision features of how a learner responded to each item, measured the same way for a click, typed text, a plugin event or a spoken answer.
_Avoid_: Speed checks, typing signals

**Longitudinal consistency**:
Agreement between an attempt's outcome and the learner's own recent practice, lessons and earlier attempts on the same skill.
_Avoid_: Practice divergence, history score

**Probe**:
A short follow-up question made from the learner's own submission, graded by the same grader as the item, under a time limit the item fixes. Only a probe asking something the learner had not already answered counts towards the `probed` rung.
_Avoid_: Follow-up item, challenge question

**Probe policy**:
How an assessment or role produces its probes: `none`, `reseed`, `authored`, `plugin` or `llm`.
_Avoid_: Follow-up mode

**Generated probe**:
A probe written by a sponsor-configured model connection under the `llm` probe policy.
_Avoid_: AI question, LLM follow-up

**Live segment**:
An unscripted part of an interview held in Alexandria that the panel marks done; the evidence for the `live` rung.
_Avoid_: Live check, oral exam

**Voice checks**:
Listening to an interview call's microphone for when speech starts and whether a second voice is present, without recording or transcribing anything.
_Avoid_: Audio monitoring, voice recording

**Interview signal feed**:
The live timings and cues a candidate's integrity check sends the panel during an interview held in Alexandria.
_Avoid_: Interview telemetry

### Measurement

**Signal**:
One named observation an integrity session can raise, such as a flag or a response-process feature.
_Avoid_: Check, detector

**Channel**:
A group of signals that are one piece of evidence; the decision rule counts channels, not signals.
_Avoid_: Signal family, category

**Advisory signal**:
A signal with no certified error rate: it can send a session to review, never decide it.
_Avoid_: Soft flag, unweighted signal

**Review status**:
The outcome of an integrity session that raised a warning or critical flag, or one channel over threshold: a reason for a person to look, not a verdict.
_Avoid_: Soft-flagged, pending

**Measurement corpus**:
Labelled sessions, scripted red-team attacks and consented clean sessions, that signals' error rates are measured on.
_Avoid_: Training data, dataset

**Certification**:
A reviewed record admitting signals to a trust profile with their measured rates, the operating threshold and the corpus they were measured on. A signal outside it stays advisory.
_Avoid_: Calibration, validation

**Coverage statement**:
A fixed, content-addressed text per trust profile and verification rung stating what a session checked, what it did not, the platform ceilings and the certified rates.
_Avoid_: Integrity summary, disclosure

**Coverage statement registry**:
Every coverage statement version ever published, held in the verifier library so any digest resolves offline; a text change adds a version and never replaces one.
_Avoid_: Statement table, statement cache

### Credential trust

**Identity DID**:
An immutable four-key `did:peer:4` identifier committing by hash to a holder's classical signing key, post-quantum signing key, reserve key and sealing key: a short form for compact references and a long form carrying the full key document.
_Avoid_: `did:key`, personal key

**Self-issued credential**:
A credential whose issuer is its subject: the holder's own word, scored as a self-claim whatever type it declares.
_Avoid_: Self-signed credential, learner credential

**Organisation-issued credential**:
A credential signed by a key that an organisation's domain lists, naming the organisation as issuer.
_Avoid_: Sponsor credential, cloud credential

**Organisation backing**:
Whether an organisation's domain descriptor lists the key that signed a credential. Removing the key withdraws backing from everything it signed; the signatures still verify.
_Avoid_: Organisation verification, endorsement

**Attestation evidence**:
The platform's own signed material for a session (App Attest or Play Integrity), carried in the credential so any verifier can check it.
_Avoid_: Attestation proof, device proof

**Credential-bound**:
Attestation evidence over this credential's subject, claim and integrity assertion, so it cannot be moved to another credential. The only evidence that raises the verified assurance level.
_Avoid_: Fully bound, strong attestation

**Session-bound**:
Attestation evidence that covers only the session's own attestation, not this credential's content. It never rejects and never raises the verified assurance level.
_Avoid_: Weak attestation, partial binding

**Verified assurance level**:
The assurance level a verifier established from the attestation evidence, as opposed to the level the credential states.
_Avoid_: Real assurance, checked level

**Assessed credential evidence**:
The entry in a role credential naming the assessment credential it was issued on, with the attestation outcome and verified assurance level the issuer found for it, and the score it was judged on.
_Avoid_: Source credential, parent credential

**Issuance policy**:
The bounds a role or a credential request sets on an integrity assertion before a credential is issued, judged by one shared rule that returns the first unmet requirement as a stable refusal code.
_Avoid_: Integrity gate, role rules

**Required rung**:
The lowest verification rung an issuance policy accepts. A role requiring `live` must also require `issuer` answer custody: a live segment counts only for a hosted attempt.
_Avoid_: Minimum proof, rung floor

**Pass mark**:
The lowest score, a fraction from 0 to 1, that earns a role's credential: the issuance policy's own, or 0.7 when it sets none. Judged right after answer custody on the score the credential's skill claim or the hosted attempt's evidence states; a credential stating no score is refused. Shown and entered as a percentage.
_Avoid_: Pass threshold, cut score, passing grade

**Answer custody**:
Who held an assessment's answers during the attempt: `issuer`, only when the answers never left the issuer, or `device`. Stated in every integrity assertion; a self-issued credential stating `issuer` is invalid.
_Avoid_: Item exposure, private or public bank

**Hosted item bank**:
The items and answers an organisation imports into the hosted service for one role.
_Avoid_: Cloud bank, private bank

**Hosted attempt**:
An attempt whose items the hosted service draws, delivers one at a time, times and grades, including code items it grades with a bundled grader over test cases the device never receives. The candidate's device only shows the items and contributes integrity evidence.
_Avoid_: Online attempt, remote assessment

**Suspension list**:
The issuer's published status list of suspended credentials, read by every verifier; suspension is reversible, revocation is not.
_Avoid_: Suspension flag, hold list

**Signed list document**:
The issuer's signed and dated `BitstringStatusListCredential` for one status list: the only form in which a list is served, gossiped, kept for export or carried in a bundle.
_Avoid_: Status row, list snapshot

**Credential bundle**:
One exported file of credentials with the signed list documents and issuer key documents they name, checkable with nothing else to hand. It comes from the person presenting it, so a list in it counts for a credential only when that credential's issuer signed it.
_Avoid_: Export file, survivability package

**Share file**:
A credential bundle of one credential: the form a holder shares, as a file or inside a share link. It shows that the credential is genuine and what its status was, not who holds it.
_Avoid_: Share bundle, export, presentation

**Acceptance decision**:
The verifier's one answer for a credential: `accept`, `pending` or `reject`. Every surface derives its headline from it (Valid, Can't confirm yet, Not valid), and a pending decision is never shown as acceptance.
_Avoid_: Verification status, pass or fail

**Pending reason**:
A stable code naming evidence that verification needed and could not read, such as a missing status list or an unavailable issuer-key lookup. Any one makes the decision pending, never a rejection; a surface shows it as what is missing and one next step.
_Avoid_: Warning, soft failure, unknown status

### Learning standards

**Standards package**:
A SCORM 1.2, SCORM 2004 or cmi5 content package, stored as one content-addressed archive.
_Avoid_: SCORM file, course zip

**Package element**:
A course element of element type `package` whose content is one whole standards package, whatever its internal structure. Its content hash is the hash of the archive.

**Package attempt**:
One learner's run through a package under an enrolment, with its own run-time state. Attempts stay on the device that ran them; only the element's progress syncs.

**Activity tree**:
The structure of a package's lessons and their groupings, parsed from its manifest or course structure; the player shows it as the table of contents.

**Package launch**:
An open serving of one package's files under an unguessable path prefix that is valid only while the launch is open.

**Preview attempt**:
An author's run of a package in their own course without an enrolment, held in memory only: nothing is stored, recorded or synced.

**Assignable unit**:
One launchable unit of a cmi5 course structure. Only units packaged in the archive are played.

**cmi5 session**:
One launch of an assignable unit, with its own loopback endpoint on the device that takes the unit's statements and ends with the session.

**Learning record**:
An xAPI statement written on the learner's device about the learner's own activity.
_Avoid_: Activity record, xAPI event

**Record kind**:
How much a learning record says: completion-level (launch, progress, completion, pass, fail, score) or interaction-level (the individual responses a package reported). Interaction-level records leave the device only under a scope that names them.

**Activity log**:
The learner's local, readable collection of learning records, with a visible size limit.

**Signed export**:
The activity log exported as a file of xAPI statements with a detached signature by the learner's key over its exact bytes (format `alexandria-record-export/1`).

**Guardian approval** — A guardian’s decision on a supervised learner’s request for a model connection, record destination or organisation grant. The decision binds to the endpoint or exact payload the guardian saw. A guardian may withdraw approval later.

**Record destination**:
An xAPI store the learner has named and authorised to receive records directly from the device.

**Recipient label**:
The text a recipient's identifiers are derived from: the store address and user name for a record destination, the access request for a record share.

**Record share**:
A learner-signed grant that lets an organisation receive learning records through the hosted service within a stated scope.

**Recipient identifier**:
The identifier a learner's records carry at one record destination or record share, derived for that recipient alone so that two recipients cannot match their records by identifier.

**Record store**:
The hosted service's xAPI learning record store, one per organisation.

**Access log (local)**:
The learner-readable list on the device of every send of records that reached a recipient and every voiding on removal.

### People on content

**Name snapshot**:
The name a person published alongside a piece of content (display name, and username only while their profile is public), carried with the content so a card can name them without a network lookup. A receiver accepts only names already in clean form.
_Avoid_: Cached name, author label

**Teaching roster**:
The owner-signed list in a course document of who teaches it: the owner (the document's author) first, then the co-instructors, each with a name snapshot. Teaching assistants are never on it.
_Avoid_: Staff list (the separate signed list that also holds teaching assistants), instructor list

### Openings and applications

**Opening**:
A role an organisation lists on its Alexandria Cloud, read by the app from the listing's link or the organisation's openings and kept on the device. The app's code and routes call it an opportunity.
_Avoid_: Job post, vacancy

**Gap**:
What an opening asks for that the learner's credentials do not yet cover, worked out on the device per asked skill and level. It is not a match score and is never sent.
_Avoid_: Match score, fit

**Device domain check**:
The app's own look-up, when it reads an opening, that the domain the organisation's Cloud states publishes an organisation record. The page says only that the domain publishes an organisation record.
_Avoid_: Domain verified (Cloud's level, shown by the badge)

**Application**:
The learner's answers and chosen credentials sent to an opening through its Cloud, belonging to this profile, followed on each discovery pass for stage changes, notices, interview rounds and feedback.
_Avoid_: Submission, candidacy

**Withdrawal pending**:
An application the learner withdrew whose withdrawal Cloud has not yet acknowledged. The app keeps sending it and says "Withdrawn" only once Cloud acknowledges it or no longer knows the application.
_Avoid_: Withdrawn (until acknowledged)

**Share**:
One credential an application lets the organisation read, for a set number of days. Stopping a share is pending in the same way until Cloud acknowledges it.
_Avoid_: Attachment, upload

### Online status

**Online status**:
Whether a person has Alexandria on screen now and, once they leave, their last seen, shown as a green, amber or grey dot. Each person's own device decides who receives it; a supervised learner's guardians decide for them.
_Avoid_: Presence (in user-facing text), activity status

**Open now**:
The state of a person whose Alexandria is on screen and online, shown as a green dot. It lapses to their last seen when they leave or stop sending.
_Avoid_: Online, active

**Last seen**:
When a person was last open now, shown only as precisely as their chosen format allows (roughly, just "recently", or the exact time), or hidden.
_Avoid_: Last active, last online

### Community

**Test council**:
Five members who decide skill-map additions, pass marks and copying reports for one subject field, on test networks only. Three "for" votes pass a proposal, and the member in seat 1 signs the result, which every profile recounts. One person normally runs every seat, so it tests the process and proves no independence.
_Avoid_: Demo council, governance, DAO, council (unqualified)

**Following (a council)**:
Choosing to apply a test council's decisions to your own profile: its skills and pass marks, layered over the built-in ones, and which courses its rulings take out of search. Stopping removes them again. Earned credentials keep their result.
_Avoid_: Subscribing, joining

**Copying report**:
A claim by the author of one published course that passages of another match theirs without credit. Only the two authors see it until the reporter asks the test council to decide, and only they and the council see it before a ruling.
_Avoid_: Plagiarism case, complaint, flag

**Ruling**:
What two of a copying report's three reviewers agree on: "Copied without credit", "Needs credit only" or "Not copied". The first two become public. Three different answers make no ruling. A ruling changes nobody's enrolment, progress or credentials.
_Avoid_: Verdict, conviction

**Appeal**:
The one chance a reported author has to contest a ruling. The two council members who did not review the report hear it, and both must agree to overturn it.
_Avoid_: Retrial, dispute

Note: a test council is not the network's governance and grants no authority. Its records are signed and pass between profiles and devices, but nothing is anchored on a chain.
