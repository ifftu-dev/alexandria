# Research and peer review

Status: draft
Updated: 2027-01-02
Triage: needs-triage
Repos: alexandria, alexandria-relay, alexandria-monitoring

People can publish research in Alexandria, have it reviewed by a named journal, and review papers that were published elsewhere. Anyone can read it. Creating research, peer review and reading are free, permanently. It follows [workspaces-spec.md](workspaces-spec.md) and [copying-checks-spec.md](copying-checks-spec.md).

The owner approved the mocks for step 1 on 2027-01-02. `needs-triage` until the owner says to build. Writing papers in LaTeX (steps 15 and 16) needs mocks of its own.

## Problem Statement

- **Alexandria teaches existing knowledge and has no place for new knowledge.** An instructor can write a course on a result but cannot publish the result.
- **A review is invisible.** Elsewhere, readers usually see that a paper was reviewed, not by whom, by what rules or of which version.
- **Good work is locked up or costly.** Readers pay to read, or authors pay to publish.
- **Courses cite papers by loose link.** When a paper is retracted, the courses built on it never find out.

## Solution

**Publish.** An author uploads a PDF with a title, summary and references. Every co-author signs. The paper is public at once, marked **Not peer reviewed**.

**Review.** The author submits one exact version to a journal. An editor invites reviewers, reviewers sign public reviews, and an editor decides and publishes the reasons. An accepted version carries **Peer reviewed by** and the journal's name. A new version starts as not reviewed.

**Review elsewhere.** A journal can review a paper hosted on another site, by link. The review lives here. The paper stays there.

**Use it.** Lessons cite an exact version and show its review status. A correction or retraction reaches the course author and the learners.

Alexandria itself approves nothing. There is no network vote, no score and no journal ranking.

## User Stories

### Authors

1. As an author, I want to publish a paper without asking permission, clearly marked as not reviewed, so that work is available early.
2. As an author, I want each co-author to confirm the version and their part in it, so that nobody is listed without agreeing.
3. As an author, I want to add a dataset, method, software, replication or negative result, so that useful work that is not an article has a place.
4. As an author, I want to know a journal's rules, editors and history before I submit.
5. As an author, I want to read the reviews and the editor's reasons, and appeal to a different editor once.
6. As an author, I want to publish a corrected version while the old one stays readable with a notice.
7. As a 16-year-old, I want to draft freely and publish under a pseudonym with my guardian's approval.

### Reviewers and editors

8. As an outside expert, I want to review from an invitation link without adding a workspace or holding a credential.
9. As a reviewer, I want to declare a conflict or decline, so that an editor finds someone else.
10. As a reviewer, I want a signed record of the reviews I have done, so that the work counts for something.
11. As an editor, I want to see who was invited, who accepted and what is overdue.
12. As an editor, I want to hand the journal to new editors, or close it, without past labels losing their meaning.

### Readers

13. As a reader, I want to see whether this exact version was reviewed, by whom and under what rules, before I rely on it.
14. As a reader, I want every published paper to be free, and to keep a copy.
15. As a reader, I want to report faked data or a serious error and see the answer.
16. As a teacher, I want to cite a paper in a lesson and be told if it is corrected or retracted.

## Decisions

Settled with the owner on 2026-12-31 and 2027-01-01 (rounds S1–S32).

**Free**

1. No fee to submit, review, publish or read, now or later. The app has no payments for any of it.
2. A journal that charges authors or readers, in the app or anywhere else, cannot run on Alexandria.
3. Every published paper has a licence that lets anyone read and share it: CC BY (preselected), CC0, CC BY-SA or CC BY-NC. All rights reserved is not offered.
4. Reviewers volunteer. Time paid for by an employer or a grant is allowed and declared. An author never pays a reviewer. Authors declare their funding.
5. A paper on another site may cost money there. The page says so and links to a free legal copy when a reviewer has added one.

**Papers**

6. Types: article, literature review, replication, negative result, dataset, method, software. One format with a type label.
7. A published paper is a PDF, made anywhere, with title, summary and references typed in. Authors can also write it in LaTeX inside the app (33 to 36), which comes after publishing works.
8. Publishing needs no approval. Copying, licence and safety rules apply.
9. Every listed author signs every version. Someone without Alexandria can be named, marked "not confirmed".
10. Contributions use the 14 CRediT roles. Each author confirms their own.
11. Authors say where data and code are, or why they cannot be shared. A journal can require sharing. Small files attach. Large ones stay elsewhere, with a fingerprint that shows a change. Alexandria runs none of it.
12. Authors and reviewers say which AI tools they used and for what. AI cannot be an author or a reviewer. There is no AI detector, and nobody is refused on suspicion.
13. Versions never change. Corrections and retractions stay visible. Unlawful or private material stops being served, without a promise that every copy disappears.

**Journals and review**

14. Only a named journal gives the "peer reviewed" label, and only to one exact version.
15. Any adult or organisation can start a journal. It needs at least two named editors and public rules. An organisation can prove its web domain. A journal shows its age and record.
16. Reviewers are named and reviews are public. Anonymous review comes later, once the app can hide who talks to whom; the app says so.
17. The editor chooses reviewers. Credentials help and are not required. Reviewers declare conflicts, and authors cannot review their own work. The label needs at least two reviews.
18. Reviewers advise. A named editor decides and publishes reasons. An appeal goes to a different editor.
19. If a journal closes, its labels stay valid and show "journal closed". The name passes on only when the current editors sign it over. An abandoned name cannot be claimed.

**Reports and retraction**

20. A report of faked data or a serious error is signed and goes to the journal, which answers in public. Without a journal it goes to the authors, and their reply is shown beside it. Copying keeps its own path.
21. Authors can retract their paper. A journal can withdraw only its own label, with public reasons. Either way the paper stays readable with a notice, unless it is unlawful or private.

**People**

22. Publishing and reviewing earn signed records: "author of this version" and "reviewed this version for this journal". They are not proof of a skill.
23. Ages 13 to 17 publish with a guardian's approval and may use a pseudonym. Under 13 cannot publish. Under-18s can do practice reviews, which do not count towards the label.
24. People can show an ORCID iD as theirs by adding their Alexandria link to their public ORCID page, which the app checks.
25. Papers get a permanent Alexandria link. Authors can add a DOI issued elsewhere. Alexandria issues none.

**Finding and reading**

26. Reading never needs the Research workspace. The workspace holds My papers, Reviews, Journals and Saved.
27. Papers appear in search beside courses, labelled "Paper", with the review status always shown. Between two equally good matches, the reviewed one comes first. No citation scores and no rankings.
28. Under-18s find only reviewed papers in search. They can open an unreviewed one from a link or their course.
29. Readers discuss papers in Discussions. Comments stay apart from reviews and never affect the label.
30. Papers live on the authors' and journal's devices, and with readers who keep a copy. The app shows how many copies it can find now. It promises no permanence, and suggests a public archive as well for reviewed papers.

**Getting started**

31. On test networks, a test journal lets one person play the author, both editors and the reviewers, as test councils do.
32. The first real journal covers one low-risk subject and publishes replications or literature reviews. It excludes medical, human-subject and hazardous research. It starts only with two editors and at least five willing reviewers.

**Papers in LaTeX**

Settled on 2027-01-02.

33. Authors write or import a LaTeX project on a computer, and the app makes the PDF. Phones read and review papers and do not build them. A PDF made elsewhere is always accepted.
34. What makes the PDF is an optional download, offered the first time someone opens a LaTeX project.
35. The author chooses whether to share the LaTeX source with the paper. It is off by default, because source files often hold private comments. Readers never run anyone's LaTeX.
36. A page that fits a phone screen, made from the source, is promised only after a converter has done well on real papers (step 16). Until then phones show title, summary and references first, then the PDF.

Formulas in titles, summaries, reviews and discussions are typed between dollar signs, as in the rest of the app.

## Implementation notes

**Records.** Everything is a signed statement, and a paper's or journal's state is worked out from its statements, the same on every device and in any order. `council/record.rs` and `council/cases/state.rs` already work this way; follow their shape in a new `research/` module.

| Record | Signed by | Says |
|---|---|---|
| Paper version | every confirmed author | paper id, version, previous version, type, title, summary, licence, authors and roles, references, file hashes, statements on data, code, AI and funding, outside DOI |
| Outside paper | the journal's editor | DOI or link, title, authors, version, free copy if any |
| Journal charter | every editor | name, scope, rules, editors, minimum reviews, domain proof |
| Submission | the submitting author | one paper version, one journal, the author's agreement that reviews become public |
| Invitation, acceptance | editor, reviewer | the version, due date, declared conflicts |
| Review | reviewer | findings, recommendation, AI use, paid time |
| Decision | editor | accept, revise or decline, the reviews it rests on, reasons |
| Appeal decision | a different editor | keep or change, reasons |
| Notice | authors, or the journal | correction, retraction or withdrawn label, with reasons |
| Report and answer | reporter; journal or authors | what is wrong, evidence, the reply |

The label is computed, never stored as a claim: an accepting decision by an editor of that charter, naming that version, with at least the minimum number of counting reviews, and not withdrawn.

**Collecting signatures.** A draft goes to co-authors over the app's private review connection (`p2p/review_delivery.rs`), which councils and course staff already use. Any edit clears the signatures, and the screen says so. Nothing is published until every author with an identity has signed the same bytes.

**Files.** PDFs and attachments are blobs in the content store, found through the DHT as course content is. Text for search and the copying check comes from `document_text.rs`, which limits a file to 20 MiB and its text to 1 MiB and parses desktop PDFs in a separate process. The reader shows the PDF in the app; on phones, title, summary and references come first because PDFs read badly there.

**LaTeX.** Engines compared on 2027-01-02:

| Engine | Licence | Result |
|---|---|---|
| Tectonic | MIT | Chosen. Written in Rust, can be embedded, has a mode for untrusted input |
| BusyTeX, TeXlyre build | AGPL-3.0 | Rejected. 32 MB engine plus 90 to 400 MB of packages |
| SwiftLaTeX | AGPL | Rejected. Frozen at TeX Live 2020 |
| Typst | Apache-2.0 | Rejected for this. It is a different language, and journals and authors use LaTeX |

Tectonic fetches LaTeX packages from its own public server as a project first needs them. The app says so before the first build and works offline afterwards. An imported project may come from someone else, so Tectonic runs as a separate process, in untrusted mode, without access to files outside the project. Step 15 confirms its download size, its bibliography support and that limit on macOS, Windows and Linux.

The source, when shared, is one more attachment whose hash is in the paper version. For the phone page, step 16 tries `latexml-oxide` (CC0, beta), a Rust port of the converter behind arXiv's HTML papers. The author's computer makes the page, the author checks it, and the reader's app cleans it as it cleans lesson text. The PDF stays the version of record.

**Announcing.** Papers and journals need a gossip topic of their own beside the catalogue. A new topic is a wire change: the app, relay and monitoring ship it together. Announcements carry ids and hashes, not text, to stay under 64 KiB.

**Search.** Title, summary, authors and references join the local full-text index, with a filter for papers. An unknown age counts as under 18.

**Guardian approval.** Add `publish_paper` to `GuardianRequestKind`. The pseudonym is the name shown, and the real one never leaves the two linked devices.

**Contribution records.** A new credential class with zero weight, as `EntitlementCredential` has, so it can never count towards a skill. It needs a release of `alexandria-verify`.

**Domain proof** reuses `org_trust.rs`.

**ORCID.** Anonymous reads of public records are allowed up to 25,000 a day per address, so each device can check for itself with no key and no server. Confirm in step 11 that the public record's website links are readable this way. Adding reviews to someone's ORCID record appears to need paid membership and is left out.

**Citing from lessons.** Reuse `sources` from the copying spec with `kind: paper` and the exact version. A notice on a cited version reaches the course author as a notification and shows in the lesson.

**Keeping copies.** Authors and editors keep a journal's papers automatically. "Copies found" counts providers the DHT returns and says it is a count right now. "Save a copy" is a file, not only a link.

**Outside sources for the copying check.** OpenAlex now asks for an API key and allows only a small free budget a day, so shipping one key in the app will not work. Step 13 compares per-person keys, a downloadable subject slice, and doing without.

## Questions every feature answers

- **Workspace.** Research, compiled in like the others and absent from the app until step 12.
- **Without the workspace.** Read, cite, report and discuss papers; sign as a co-author; complete an invited review.
- **Downloads and background.** Announcements only. A PDF downloads when opened.
- **Offline.** Draft, read saved papers and write a review offline. Signing is offline; sending waits.
- **Removing it.** Papers, reviews and editor duties stay. Invitations and overdue work keep notifying.
- **Stores.** Content made by users needs a way to report it, to block a person and to reach someone. Confirm each covers papers before step 12. Nothing is sold.

## Filled in while writing

Not asked in the grilling; change any of these in review.

- Reviews are published with the decision, also when the paper is declined. The author agrees to this on submitting, and can withdraw until the decision.
- A paper is under review at one journal at a time.
- A retraction takes effect when more than half of the confirmed authors sign it, so one unreachable author cannot block it.
- A review is due in 21 days unless the editor sets another date. Late reviewers are reminded, and only the editor can replace them.
- A report becomes visible with its answer, or after 14 days without one. Three rejected reports in 90 days pause reporting for 90 days, as for copying.
- An editor cannot decide on their own paper or a co-author's.
- A journal left with one editor keeps its labels and cannot decide anything new until a second joins.

## Build order

Tickets are cut from this table when the copying checks are done.

| # | Step | Needs |
|---|---|---|
| 1 | Mocks: a paper's page, publishing, co-author signing, an invited review, an editor's desk, the four workspace pages, search. Owner sign-off | workspaces |
| 2 | Record formats and the computed label, with fixed test vectors and tests that shuffle the order of arrival | — |
| 3 | Publish a paper: PDF, details, licence, co-author signatures, versions, notices | 1, 2 |
| 4 | Read a paper: page, PDF, saving a copy, copies found | 3 |
| 5 | Announce and find papers, with relay and monitoring | 2 |
| 6 | Journals: charter, editors, domain proof, handover, closing | 2 |
| 7 | Submission, invitations, reviews, decision, appeal | 3, 6 |
| 8 | Reviewing a paper hosted elsewhere | 7 |
| 9 | Under-18s: guardian approval, pseudonyms, practice reviews, search rule | 3, 5 |
| 10 | Reports, answers and retraction | 7 |
| 11 | Contribution records, ORCID check, citing from lessons, discussions | 4, 7 |
| 12 | The Research workspace and the test journal, on test networks. Independent review before this step merges | 3–10 |
| 13 | Copying checks for papers, and the decision on outside sources | copying checks, 4 |
| 14 | The first real journal | 12, two editors, five reviewers |
| 15 | Write a paper in LaTeX on a computer: mocks and owner sign-off, then import, edit, build the PDF, choose whether to share the source | 3 |
| 16 | Trial of the phone page on at least 50 openly licensed papers from several subjects. The owner decides from the results | 15 |

## Out of scope

- Anonymous review, and running submitted code other than an author building their own LaTeX.
- Building LaTeX on phones.
- Issuing DOIs, and adding reviews to ORCID records.
- Medical, human-subject and hazardous research.
- Citation counts, impact factors and any ranking of journals or people.
