# Credit and copying checks

Status: draft
Updated: 2027-01-01
Triage: needs-triage
Repos: alexandria, website

Courses say what they may be used for and where they came from. The app finds passages that match another course, or another submission for the same assignment, and shows them side by side. It never calls anything plagiarism: software finds matches, people judge them. It follows [workspaces-spec.md](workspaces-spec.md) and comes before [research-and-peer-review-spec.md](research-and-peer-review-spec.md), which uses the same checker for papers.

`needs-triage` until the owner approves the mocks (step 1 of the build order).

## Problem Statement

- **A course cannot give credit.** It has no licence and nowhere to list sources, so nobody can tell honest reuse from copying.
- **Nobody is told about a match.** An author finds out that their course was copied by reading the other one.
- **Reporting exists only on test networks.** Test councils already decide [copying reports](demo/setup.md#test-councils), but the reporter has to find each passage by hand.
- **Teachers have no help.** Two near-identical submissions for one assignment look unrelated in the inbox.

## Solution

**Credit.** Every public course carries a licence, with CC BY preselected, and every lesson can list its sources. **Reuse this lesson** copies a lesson whose licence allows it and fills in the credit.

**Courses.** A public course publishes a compact fingerprint of its text. Any device can compare fingerprints without downloading every course. Matches are confirmed against the real text before anyone sees them.

**Learners' work.** When a teacher opens a submission, their device compares it with the other submissions for that assignment.

**One panel in the editor.** "Sources and matches" runs when the author opens it and again before publishing. It never runs while they type.

## User Stories

1. As an author, I want a licence chosen for me that I can change, so that others know how they may use my course.
2. As an author, I want to list the sources of a lesson, so that credit is part of the course.
3. As an author, I want to reuse someone's openly licensed lesson with the credit filled in, so that doing it properly is the easy way.
4. As an author, I want to see what my draft matches before I publish, so that I can credit it, replace it or state that I have permission.
5. As an author, I want to be told when another course matches mine, and to start a report with the passages already filled in.
6. As a reader, I want to see that a course has a large match with no credit, and open the other course, without the app saying who copied whom.
7. As a teacher, I want to see two matching submissions side by side, with the question and starter code left out.
8. As a learner, I want to check my own work against the course material before I submit, so that I can credit what I used.
9. As a learner, I want to see which of my passages matched, and answer, without my classmates' names or work being shown to me or mine to them.
10. As a copyright owner who does not use Alexandria, I want somewhere to complain.

## Decisions

Settled with the owner on 2026-12-31 (rounds P1–P27).

**What it is**

1. It covers text, code and media copied without credit. It does not guess whether something was written by AI. Text drafted with AI is checked like any other.
2. The result is always matching passages side by side, never a verdict, a percentage of guilt or a grade change.
3. The screen says what was compared: "Compared with Alexandria courses only." Checks against the web and published papers wait for the research work.
4. Courses first, then learners' work, then papers. All three share one checker.

**Credit**

5. Publishing publicly requires a licence: CC BY (preselected), CC0, CC BY-SA, CC BY-NC, or all rights reserved. Each of them, including the last, lets Alexandria devices pass copies on, and the screen says so.
6. Sources are listed per lesson. Each can say "quoted", "adapted" or "used with permission".
7. An author's own work, and their co-authors', never counts as a match.

**Courses**

8. Only public courses publish a fingerprint. Private courses and drafts never do.
9. Other people's devices compare again when a course arrives.
10. A large match with no credit stays visible. It ranks lower in search and carries a note linking to the matching course. Nothing is hidden automatically.
11. The app shows when this device first saw each course. It never says who is the original author.
12. Publishing only warns. Refusing to publish a course that mostly matches another is switched on later, and only once tests show fewer than 1 in 100 honest courses would be refused, in every language the app supports.

**Learners' work**

13. The check runs on the teacher's device, over submissions for the same assignment that the teacher already holds, including earlier classes. Written answers and code are compared. The question, lesson text and starter code are left out.
14. It changes no grade, and no central store of student work exists.
15. A learner sees only their own matching passages and the words "matches another submission". They can respond.
16. Learners can check their work against the course material before submitting. That check never mentions classmates' work.
17. Courses with no teacher skip the check, and their credentials are unaffected. Where there is a teacher, only the credential's issuer can revoke it, after a person decides.

**Media**

18. The first version finds exact copies of any file and near-identical images. Recordings are compared by their transcripts. The app says that re-edited audio and video is not checked.

**Reports**

19. Reports, rulings, one appeal and the pause after three rejected reports in 90 days work as built for test councils. Current learners keep the course, their progress and credentials.
20. Where no council runs, nobody rules: after 14 days the app shows the match with both statements.
21. An upheld ruling shows on the author's profile for 12 months. There is no permanent ban. For an author under 18 nothing is public, and their guardian is told.
22. The website offers a contact for copyright owners who do not use Alexandria. It covers what the project itself runs: the website, hosted services and the default search list.

## Implementation notes

**Licence and sources.** Add `licence` to `CourseDocumentPayload` and `sources` to `DocumentElement` in `domain/course_document.rs`, both omitted from the JSON when absent so existing signatures still verify. A source is `{ kind, title, authors, url?, licence?, use, ref? }`, where `kind` is course, paper, book, web or other, and `ref` names an exact course version and lesson. A publicly published course without a licence is refused at publish. The rule is not applied to courses that arrive from older versions: they show "No licence stated".

**Share-alike and non-commercial.** When a reused lesson's licence does not fit the course's, the panel names the lesson and the licence that would fit. All rights reserved has no reuse button.

**Checker.** Lift the normalising and shingling in `ai_chat/bank_guard.rs` into a module both use. Courses add winnowing (Schleimer, Wilkerson and Aiken, 2003), which keeps a small, evenly spread subset of hashes and still guarantees to catch any shared run longer than a chosen length. Length, window and normalising differ by script; the evaluation sets them for Latin, Devanagari, Bengali, Telugu, Arabic and Chinese text rather than one value for all.

**Fingerprint.** A blob of sorted hashes with lesson and position, named by hash in the signed course document and fetched like other course content. It stays out of the catalogue announcement, which is limited to 64 KiB. A device that has the course works the fingerprint out from the text and prefers its own.

**Comparing at scale.** A full index of every course would outgrow a phone. Each device indexes a fixed sample of the hash space, looks up candidates there, then fetches the few candidate fingerprints and confirms against the text. The index has a size limit per device, set after measurement, and the work runs in the background lane.

**Code.** Try [Dolos](https://github.com/dodona-edu/dolos) first: open source (MIT), made for student code, and it has a browser version, so it may run in the webview with no server. Its parsers must cover the languages of the code editors (JavaScript, TypeScript, Python, C++). If it does not fit on phones, fall back to the text checker over normalised tokens.

**Images.** Exact copies by BLAKE3, which the content store already has. Near copies by perceptual hash; `image_hasher` (MIT or Apache-2.0) is the first candidate.

**Submissions.** Run when the teacher opens a submission, over the evidence already delivered by [instructor-submissions-and-review-spec.md](instructor-submissions-and-review-spec.md). Store matches beside the review on the teacher's device. What reaches the learner carries positions in their own work and nothing from the other submission.

**Reports.** `council/cases/` is the base. `ReportCopying.vue` gains "start from these matches". Decision 20 needs the report and reply without a council, so that stage must stand on its own.

**Evaluation before blocking.** A set of honest courses per language, including ones that quote, translate and share definitions, from openly licensed teaching material. Showing that fewer than 1 in 100 are refused, with 95% confidence, takes about 300 courses with no false refusal. The blocking rule ships behind a constant that stays off until those results are in the pull request that turns it on.

## Questions every feature answers

- **Workspace.** Credit and reading are core. The editor panel and submission matches belong to Teach.
- **Without the workspace.** A reported author replies from a notification.
- **Downloads and background.** Fingerprints only, small and in the background lane. Nothing runs for a person who neither publishes nor receives courses.
- **Offline.** Compares with what the device holds and says when it last received courses.
- **Removing Teach.** Matches and reports stay. Notifications still open them.
- **Stores.** Reporting and acting on copied content supports the rules both stores set for content made by users.

## Filled in while writing

Not asked in the grilling; change any of these in review.

- A match is "large" when more than half of a course's lesson text matches another course and no source covers it. The evaluation may move the number.
- A learner sees matches on their work once a teacher chooses to raise them, or with the released review. Nobody is told about a match a teacher has not looked at.
- A course that reached this device before licences existed is never marked down for lacking one.

## Build order

Tickets are cut from this table when workspaces are done, because the course editor and shell will have moved by then.

| # | Step | Needs |
|---|---|---|
| 1 | Mocks: licence and sources in the editor, the panel, the note on a course, submission matches for teacher and learner. Owner sign-off | — |
| 2 | Licence and sources in the course document, editor and course page | 1 |
| 3 | Reuse this lesson | 2 |
| 4 | Shared checker with a labelled test set in nine languages | — |
| 5 | Fingerprints: publish, fetch, sampled index, measured on a low-end phone | 4 |
| 6 | The Sources and matches panel, warning only | 2, 5 |
| 7 | Comparison on arrival: note, ranking, telling the matched author | 5 |
| 8 | Reports start from matches, and work without a council | 7 |
| 9 | Dolos trial, then code matching | 4 |
| 10 | Submission matches for teachers, the learner's view and reply | 1, 4, 9 |
| 11 | Learner's own check before submitting | 4 |
| 12 | Images and transcripts | 5 |
| 13 | Rulings on profiles for 12 months, and the under-18 rule | 8 |
| 14 | Website contact page | owner names who answers, and legal advice |
| 15 | The honest-course evaluation, then the decision on refusing to publish | 6 |

## Out of scope

- AI-writing detection.
- Paraphrase and translation. The optional search model may help later.
- Comparing with the web. It needs a paid service or a very large index.
