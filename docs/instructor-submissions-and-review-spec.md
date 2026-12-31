# Instructor authoring, submissions and review across devices
Status: active
Updated: 2026-12-31
Triage: ready-for-agent
Repos: alexandria

## Problem Statement

A learner can submit work through the bundled IRL Review plugin and receive a local submission ID while the teaching assistant (TA), using another device, has nothing to open. A reviewer can record a score locally, but the learner needs to know when feedback arrives, whether another attempt is allowed, and which result counts. Authors need to see who owns the next action and what a plugin actually asks the learner to do. On a phone, being able to open the inbox is of little use if the reviewer cannot inspect the evidence or finish the decision there.

## Solution

Use one course workflow from configuring an activity to releasing its result. A single-chapter tutorial can use the same workflow. Build it first with the bundled IRL Review upload, existing course creator, plugin host and course-scoped staff roles. Use Alexandria’s existing typography, theme tokens, light and dark themes, instructor mode indicator and navigation conventions.

**First implementation milestone.** An author configures and previews a bundled upload with a rubric, publishes it and enrolls a learner through the existing course flow. The learner submits an attachment offline, restarts, reconnects and sees a receipt when staff can open the whole attempt. A TA claims it, inspects the original, returns actionable feedback and grants a revision. The learner resubmits. An authorised author releases the revised grade. The learner can see both attempts, feedback and the effect on completion. Run this with separate identities and devices, including a route completed entirely on phones. Private transfer, course permissions, retry safety, draft recovery and equivalent phone controls belong in this milestone.

**Subsequent coverage.** Use that same acceptance contract for other assessed plugins. Complete the broader authoring, support, reconsideration and bulk workflows below. The first milestone can ship independently of those additions. Each submission or review capability ships with its phone interaction.

## User Stories

### Authoring and publication

1. As an author, I want a self-paced tutorial to start with one chapter and optional practice, so that a short lesson takes little setup.
2. As an author, I want to add a reviewed activity to either a tutorial or a course, so that personal feedback is available in both.
3. As an author, I want to see the plugin’s expected evidence, who grades it, device requirements and credential eligibility, so that I can choose an appropriate activity.
4. As an author, I want to preview a sample as a learner and open the resulting evidence as a reviewer, so that I can check the configuration before publishing.
5. As a learner, I want to see the prompt, accepted formats, rubric, effective terms and completion rule before I start, so that I can plan my work.
6. As an author, I want equivalent ways to demonstrate the same skill, so that a learner can submit a photographed chart when the chart editor is unavailable.
7. As an author, I want optional due dates, cut-offs, attempt limits and individual overrides, so that I can run a cohort and accommodate one learner without changing everyone’s terms.
8. As an author, I want to choose submission, a released passing result or the applicable automatic result as the completion rule, so that the activity measures what I intended.
9. As an author, I want publication review to identify who will receive a change, so that I can offer a caption fix to enrolled learners and preserve assessment terms for active attempts.
10. As an author, I want to reorder lessons by tap or keyboard, supply captions or an equivalent text lesson, describe informative images and mark decorative ones, so that I can publish accessible content from either form factor.
11. As an author, I want each publication finding to open the affected item and bring me back afterward, so that I can repair it and verify it in learner preview.

### Submission and delivery

12. As a learner, I want to inspect my chosen file before submitting, so that I can catch a wrong attachment on my phone.
13. As a learner, I want submitting offline to freeze my attempt and survive an app restart, so that I can meet a deadline without a connection.
14. As a learner, I want distinct receipts for local save, attachment transfer, staff receipt and reviewer claim, so that I know when I need to act.
15. As a learner, I want a retry to deliver the same attempt and file once, so that interruptions do not consume attempts.
16. As a learner, I want to replace a delivered file before staff claim it and see the timing consequences first, so that I can correct a mistake and retain my on-time original.
17. As a learner, I want to ask for a replacement after a claim or cut-off, so that the reviewer knows about the change.
18. As a learner, I want a revision request to carry actionable feedback, a fresh opportunity and an effective deadline, so that I can respond even after my last allowed attempt.
19. As a learner, I want to continue to lessons whose prerequisites I meet while awaiting review, so that a staff delay need not interrupt unrelated study.

### Review, release and course support

20. As a TA, I want to see unassigned work for my course and claim it, so that the next action has a named owner.
21. As a reviewer, I want the original instructions, rubric, plugin version and evidence for each attempt, so that I can fairly assess what the learner was actually asked to do.
22. As a reviewer, I want to zoom a chart, replay an audio passage or read submitted source and test output on a phone, so that I can judge each relevant criterion there.
23. As a reviewer, I want the evidence position, selected criterion, marks and unsent feedback restored after an interruption, so that I can resume the same decision.
24. As a reviewer, I want readable fallback evidence and a way to defer or reassign, so that a missing viewer cannot force me to guess a grade.
25. As a TA, I want to return a revision directly, use a private staff note or escalate for a second opinion, so that each message reaches its intended audience.
26. As an author, I want to see unassigned work, wait times, unresolved escalations and outstanding learner questions, so that I can intervene where someone is waiting.
27. As an author, I want to assign, reassign, take over and delegate final release to a named TA for this course, so that responsibility is clear.
28. As a solo author, I want to receive unclaimed work and pick up a departed TA’s open reviews with their history, so that learners retain their original receipts.
29. As an author, I want to resolve concurrent offline decisions with both drafts visible, so that an unseen change cannot overwrite feedback a learner has received.
30. As a learner, I want automatic test results, pending human judgment and a released grade distinguished, so that I know what counts.
31. As an author, I want routine automatic results to release under my chosen rule and grader failures to retain evidence in the queue, so that staff handle the exceptions.
32. As a learner, I want to ask a question or request reconsideration of a named rubric criterion on the original attempt, so that staff can understand and answer in context.
33. As a staff member with release authority, I want to uphold or correct a released grade with a reason and see the completion impact first, so that the learner can follow the decision.
34. As a TA, I want to propose a lesson edit in response to repeated questions, so that the author can fix the source of the confusion.
35. As an author, I want to compare, edit, accept or decline proposed wording and see the associated support work, so that I can improve the next draft and explain my decision.
36. As an author on a phone, I want the same filters, multi-selection, confirmation and release actions as on desktop, so that I can manage a full course away from my desk.
37. As a course participant, I want actionable notifications addressed to the person who owns the next step, so that handoffs are visible without broadcasting private work.

## Implementation Decisions

- **Freeze the terms at start and the evidence at submit.** Bind each attempt to the enrolled course release, activity, instructions, rubric, plugin and applicable grading rules. Keep the selected evidence revision with each decision. A materially changed prompt, rubric or grader creates a new activity version. An explicit replacement opportunity preserves the original. Publication identifies affected cohorts on desktop and phone.
- **Make receipt truthful in both directions.** Persist a stable attempt identity, the original attachment and pending delivery on the sending profile before reporting a local save. Resume after process death. A course inbox acknowledges the complete readable attachment and attempt, even if the original receipt was lost. Track feedback delivery separately from the reviewer’s local save. Repeated sends and acknowledgments leave one attempt, one decision and one allowance charge.
- **Use both clocks.** A frozen offline attempt at 16:59 for a 17:00 deadline counts as on time if it reaches staff at 17:10. Display submission and receipt times. Allow staff to flag a disputed timestamp with its history. A pre-claim replacement has its own time, retains the original, and uses the same allowance. Warn before a late replacement, keep the original eligible, and record which version was marked. A closed cut-off requires reopening.
- **Protect private work on public and private courses alike.** Use the course owner, co-instructor and TA authorities defined by course access. Authenticate and scope listing, evidence reads, claims, decisions and release. Unassigned queue entries expose the activity, wait and review type. A TA opens learner evidence on claim. Recheck current grants when queued decisions arrive. Other courses, public content discovery, plugin diagnostics and learner-visible responses must not expose private evidence or staff notes. A course being public does not make submissions public.
- **Separate marking from release.** The responsible TA can return feedback, escalate or recommend a result. Final release belongs to the author by default and can be explicitly delegated per course. Keep one next owner. A revision grants one more submission and requires a new deadline when the cut-off has passed. A learner sees revision feedback when delivered and a final grade when released. Freeze both drafts on conflict until the author resolves it. Preserve any delivered decision and issue a visible correction.
- **Keep the universal plugin contract small.** Assessed plugins describe required evidence, its author-visible configuration, evaluator and device capabilities. The host must identify what was asked, what was submitted and who or what assessed it. Preview both sides once per assessment configuration, repeat for changes to required evidence or grading, and isolate preview from enrollment, production submissions, grade and credential issuance. Permit fallback review only when the available evidence suffices for every relevant criterion.
- **Make phones full participants.** Desktop may show evidence beside the rubric. Phone may show them in successive views with position, criterion and draft preserved across navigation, connection loss and restart. All queue and bulk actions are available on phones. Confirm the exact recipient count before a bulk release, isolate changed attempts and let the author proceed with the rest. A device handoff remains optional for ordinary bundled activities.
- **Make authorship and support visible.** Link learner questions, private escalation, clarification replies and reconsideration to the attempt. Reconsideration names a criterion and routes to release authority. Corrections show the old result, new result, reason and completion effect. Link TA proposals to the lesson and supporting questions. Acceptance changes the draft, with publication as a separate decision. Use actionable work history and wait times for oversight.
- **Distinguish publication blockers from author judgment.** Require captions or an equivalent text lesson for spoken material the author marks essential. Allow decorative images to be marked once. Present existing chart descriptions beside their charts for author judgment. Provide tap and keyboard alternatives to dragging.
- Reuse the existing course composer, enrollment version binding, plugin host, submission review and profile persistence. Extend the production submission and review operations to support the above lifecycle. Keep shared domain behaviour within the existing runtime boundary. A course grade, completion endorsement, integrity-session review status and issuer decision remain distinct.

## Testing Decisions

**Primary acceptance seam:** exercise the installed app through ordinary learner, TA and author actions using separate profiles and real device-to-device delivery. Assert only what each actor can see, open or do. The desktop and phone mocks establish interaction expectations. A shared browser fixture, seeded inbox, role switch on one profile or local submission ID cannot establish cross-device delivery or privacy.

| Acceptance case | Observable pass condition |
|---|---|
| First milestone, complete cycle | Author previews both roles and publishes. Learner submits a recognisable original attachment offline, terminates the app and restarts. During partial transfer staff cannot open the attempt as received. After reconnect and duplicate retry the TA claims one complete attempt, inspects the original and returns criterion feedback. The learner receives it, revises once, and the author releases the revised result. The learner can open the original feedback, revised evidence, final score and completion state. |
| Device parity | Exercise the same bundled assessment and rubric on desktop, iOS and Android. Include desktop/mobile handoffs and an Android learner, iPhone TA and phone-based author completing the whole path. On phones, zoom the evidence, switch criteria, interrupt the app and verify the recovered draft and evidence position. Record device runs before declaring the plugin supported. |
| Permissions and conflict | An unrelated learner and another course’s staff cannot read evidence or act on it. Two reviewers claim or decide offline. Reconnection leaves one owner, preserves conflicting drafts and rejects queued work by a removed TA. The author recovers the open review. A learner never receives staff notes. |
| Timing and versions | Exercise a late delivery of an on-time attempt, a late replacement, a post-claim replacement request, an individual extension and a last-attempt revision past cut-off. Publish a changed rubric mid-attempt. Verify timestamps, effective allowances, selected evidence and rubric independently for each learner. |
| Plugin and authoring coverage | Run human, automatic, mixed and practice-only examples. Verify zero production side effects from preview, grader failure in the queue, readable fallback versus justified deferral, phone capability disclosure, and required accessibility repairs before publication. |
| Staff follow-through | Open a learner question, a private escalation and a criterion reconsideration. Correct a released result with a reason, confirm the completion impact, accept a TA edit into draft and check the original release. Bulk-release filtered items from a phone while one changes concurrently. Assert the actual recipients and retained exception. |

For deterministic failure cases reuse the existing two-node network integration pattern with real identities, separate profile stores and production handlers. Exercise interrupted transfer, dropped acknowledgments, duplicate delivery and changed permissions through that boundary. Existing signed peer-fetch tests supply the two-node precedent. Settings sync exercises production handlers on paired devices sharing one identity. This feature requires distinct learner and staff identities. The course-editor UI fixture is prior art for focused interaction checks. Keep assertions on receipts, readable evidence, authority, restored work and released results rather than private tables or component structure.

## Out of Scope

The first milestone covers the bundled human-reviewed upload. Bulk release, richer plugin viewers, automatic and mixed grading rollout, TA editorial proposals, formal reconsideration, and the wider accessibility and release-management tools remain agreed follow-on work. No new credential authority, hosted attempt, central grading service, public evidence feed or TA productivity ranking is introduced. Credential issuance and status changes remain subject to existing policy, including exact bundled manifest and grader bytes where required and issuer-bound status changes.

## Further Notes

Course access defines staff grants, withdrawal and separate completion endorsements. The workflow research records the current local-review limitation and the prior art behind these requirements. The runtime and credential decisions constrain implementation. [Course access](course-access-spec.md) · [Workflow research](instructor-workflow-research.md) · [Plugins](plugins.md) · [Runtime boundary](adr/0004-tauri-free-runtime-crate-boundary.md) · [Credential authority](adr/0003-credential-authority.md) · [Hosted attempts](adr/0009-hosted-attempts-issuer-holds-answers.md)

## Milestone 1 progress

2026-12-06 — The bundled IRL Review passed the author-to-learner release cycle across three encrypted profiles and local peers. Chromium and WebKit each exercised the full workflow at desktop and phone widths. Review history preserved original and revised evidence, feedback and final completion. The [acceptance ticket](instructor-submissions-and-review/07-e2e-milestone1-acceptance-and-closeout.md) records repository gates, device observations and outstanding verification. The follow-on milestones remain active.

## Remaining work

Checked against the code on 2026-12-31. Milestone 1 is built, including private delivery between devices. These tickets cover every follow-on story.

| Ticket | Stories | Needs |
|---|---|---|
| [07 Milestone 1 close-out](instructor-submissions-and-review/07-e2e-milestone1-acceptance-and-closeout.md) | Milestone 1 | A full gate run |
| [08 Corrections and reconsideration](instructor-submissions-and-review/08-grade-corrections-and-reconsideration.md) | 32, 33 | None |
| [09 Individual deadlines and attempts](instructor-submissions-and-review/09-individual-deadlines-and-attempts.md) | 7 | None |
| [10 Review notifications](instructor-submissions-and-review/10-review-notifications.md) | 37 | None |
| [11 Filters and bulk release](instructor-submissions-and-review/11-queue-filters-and-bulk-release.md) | 26, 36 | None |
| [12 Questions and lesson proposals](instructor-submissions-and-review/12-learner-questions-and-lesson-proposals.md) | 32, 34, 35 | None |
| [13 Automatic and mixed results](instructor-submissions-and-review/13-automatic-and-mixed-results.md) | 3, 8, 24, 30, 31 | None |
| [14 Accessible authoring](instructor-submissions-and-review/14-accessible-authoring.md) | 1, 2, 10, 11, 19 | None |
| [15 Native cross-device acceptance](instructor-submissions-and-review/15-native-cross-device-acceptance.md) | 12–16, 18, 20–23 | 07, physical devices |
| [16 Phone evidence viewers](instructor-submissions-and-review/16-phone-evidence-viewers.md) | 22–24 | 13 |
| [17 Equivalent demonstrations](instructor-submissions-and-review/17-equivalent-demonstrations.md) | 6 | 13 |
| [18 Course updates for enrolled learners](instructor-submissions-and-review/18-course-updates-for-enrolled-learners.md) | 9 | None |

Suggested order: 07, 15, 08, 10, 09, 11, 13, 16, 14, 18, 12, 17. Missing hardware for 15 does not hold up the others. The spec becomes `implemented` when all are done.
