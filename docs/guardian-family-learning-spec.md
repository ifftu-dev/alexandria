# Family learning and guardian access

Status: active
Updated: 2026-12-06
Triage: ready-for-agent
Repos: alexandria

## Problem Statement

A child sharing a tablet can see their guardian open Alexandria, but cannot easily predict what the adult knows about their practice, questions, or drawings. Today the guardian link copies full rows from selected tables. A submission can arrive with individual answers even if the guardian screen only displays a score. A family needs the promise made on the child’s screen to hold on each recipient’s device.

A guardian opening the app between other responsibilities wants to recognise each child, see what they are learning and decide how to help. When siblings work together at home, one preparation and one time slot can serve two different goals. Each child still needs their own role, voice and outcome.

## Solution

Open the guardian view on each child’s illustrated notebook. Surface a request the child sent to this guardian or a recent piece of shared work. Offer a learning activity for the child and a practical prompt for the adult, grounded in evidence the adult can open. Families can make the week planner their home screen, plan offline, and count a shared activity once while recording a different outcome for each participant.

Before an assessment starts or an item is shared, show the child what will leave the notebook and who will receive it. Deliver authorised updates automatically. Let the learner manage each adult’s access and reach an independent support contact where one exists. The first deliverable is a desktop and phone mock for a paired family walkthrough. Production work follows that review.

## User Stories

1. As a guardian, I want to open on my children’s notebooks and see one current item for each child, so that I can decide who could use my attention.
2. As a child, I want to choose my artwork and colour and change them as I grow, so that my current and earlier work feel like mine.
3. As a guardian, I want names, artwork, chart patterns and a local high-contrast option, so that I can distinguish children who choose the same colour.
4. As a guardian, I want to see the last received activity and update time when a device is offline, so that I know how current my view is.
5. As a guardian, I want authorised updates to arrive automatically, so that checking a child’s work requires no sync action.
6. As a homeschooling guardian, I want to start in the week planner by choice, so that I can prepare the day on a phone or desktop.
7. As a family, we want to plan and begin an activity together on one device offline, so that our first lesson can happen before device pairing.
8. As a guardian, I want to schedule one activity with one materials list and separate roles, so that I can teach siblings together.
9. As a learner, I want to recognise and swap my role, so that I can make a meaningful contribution at my level.
10. As a guardian, I want to end a shared session once and keep each learner’s outcome separately, so that one child can finish and the other can return tomorrow.
11. As a guardian, I want to assign work and record a dated observation against the right child, so that I can plan a useful follow-up.
12. As a learner, I want personal goals, adult assignments and jointly accepted goals to retain their authorship, so that my notebook reflects what I chose.
13. As a learner, I want to choose “Come back later,” “Ask for help,” or “I’m done for today” and preview who sees it, so that I can speak for myself and give a reason only when I wish.
14. As a learner, I want to save a question, try recalling it later, revisit the lesson and keep or retire it privately, so that practice can follow my curiosity.
15. As a guardian, I want a recommended learning resource for my child and a short guide for me, so that I know what to try and how to support it.
16. As a guardian, I want to open the shared evidence behind a summary or recommendation, so that I can distinguish a demonstrated skill from a score with limited detail.
17. As a learner, I want a concrete example of what each named adult will see before my first assessment answer, so that I understand that attempt’s audience.
18. As a learner, I want private attempts and retries to keep their original audience, so that an adult changing future assessment settings cannot expose earlier work.
19. As a learner, I want to preview one selected item, any words I add, and its recipients before sending, so that I can show one adult a drawing or ask them to let me try first.
20. As a learner, I want private questions and selective shares excluded from other adults’ feeds, suggestions and alerts, so that those adults cannot infer what I kept private.
21. As a guardian, I want to create a new locally managed notebook for a young child, so that we can get started without claiming an existing profile.
22. As a learner, I want both profiles to confirm a new ongoing link, so that showing an adult one item cannot silently grant future access.
23. As a child on a shared device, I want an explanation of what stays off guardian updates and who can open my notebook locally, so that I can rely on the wording.
24. As a learner taking control of my profile, I want to practise choosing an audience, set my unlock method and review each link, so that I understand the handover.
25. As a learner, I want to pause one adult, preview the notice and keep my reason private, so that I can change access independently.
26. As a learner, I want a resumed or new link to begin with future work, so that I choose each earlier item I wish to share.
27. As a learner, I want queued updates checked against each recipient’s current access, so that an outage cannot defeat a pause or revocation.
28. As a child using a room or tutor, I want to decline or leave, stop my camera and microphone, and block further invitations from the host, so that I can act immediately when uncomfortable.
29. As a child seeking help, I want to know who can receive my request, what it contains and whether it is waiting, delivered or seen, so that I can decide what to do next.
30. As a child concerned about a linked adult, I want access to a verified independent contact during normal use and profile handover, so that asking for help can bypass that adult.
31. As a homeschooled child without a verified contact, I want to discover that before writing a request and see an accessible way to seek help outside the app, so that I do not mistake a draft for a call for help.
32. As a guardian, I want discreet lock-screen alerts, so that a nearby person cannot read a child’s work or the words of a help request.

## Implementation Decisions

- Extend the existing guardian home, child detail and planner in the app’s theme and navigation. Give each child a consistent cover, name and colour across screens and history. Distinguish chart series with patterns. Keep identity colours independent of performance or warning states. Place shared roles alongside one another on desktop and in the same reading order on a phone.
- Keep one family calendar entry and duration with separate roles, learner responses and completion states. A quiet exit leaves work open. Only an explicit request reports that the learner wants help. Separate a guardian’s observation from the child’s own words.
- For an assessment, establish its disclosure terms before the attempt begins. For ongoing sharing or a one-time item, compute the permitted content for each recipient on the sending device. Apply those limits to automatic push, pull responses, retry and initial linking. Exclude raw answers, private goals, retries and unselected content from routine guardian payloads. Offer a fresh assessment or an explicit individual share when the family wants to share earlier work. Preserve issuer grading and existing assessment integrity boundaries.
- Use the existing sealed, per-link guardian protocol. Make richer internal representations and older full-row snapshots unavailable as fallback delivery paths. An existing link alone is insufficient evidence of consent to historical disclosure. Previously delivered data cannot be promised erased. Keep out-of-scope data out of current summaries, previews and derived suggestions, including when an earlier app version received it.
- Keep assessment outcome, available feedback and mutually agreed evidence distinguishable. Pair learner resources with guardian guidance based on information visible to that recipient. A score of three out of five alone supports reporting that score. Evidence about specific fraction comparisons can support a corresponding practice activity. Offline time supplies no evidence of missed work.
- Permit local family activities before pairing through a locally managed profile. Preserve minor activation rules for features that require a guardian link. Only an active adult profile with the parent role can set up a child's notebook, accept a guardian invitation or plan a family week. Pairing establishes a linked adult for future learning updates. It does not establish custody or safeguarding authority. Use the existing role credential and verification rules. Keep permission to receive learning updates separate from credential status and from one-time item sharing.
- On a shared tablet, the guardian entry point opens the adult’s received information. Enter a learner-managed notebook through the learner’s own profile and unlock. Adult-managed copy can promise “It won’t be sent to your guardian.” Promise sole local access only where the unlock supports it. Handover uses the child’s own settings, supports listening, pointing or reading, and includes a review of each linked adult.
- Pause, resume and delivery decisions operate per recipient. Preview what the adult will see and when the pause takes effect. The learner’s reason stays private. Recheck authority before delivery, hold while uncertain and discard the affected pending delivery when access ends. Ordinary reconnection delivers still-authorised work. Resuming after a pause starts with new work. Retries must preserve the intended audience and yield one visible item.
- Keep unknown-adult invitations closed, require approval for a new tutor or room, and let the child decline or leave immediately. Camera and microphone start off and stop on exit. The child can block future invites from that host. Name the recipient before a help request and explain that they may involve someone else. Offer sending only for a configured, verified contact with a tested delivery path. The responsible organisation controls its independent contact’s availability and replacement. Linked adults manage ordinary family contacts.
- Show “Waiting for connection,” “Delivered” and “Seen” only when the corresponding event occurred. A request to a guardian takes priority in that guardian’s notebook once received. A request solely to an independent contact creates no family-feed or notification event. A routine lock-screen alert may say “You have a learning update.” A directly addressed safety alert can convey urgency while keeping the child’s words private.

## Testing Decisions

Use two acceptance checks. The family walkthrough tests whether people understand the product. The existing guardian-link end-to-end test exercises real identities, credentials, sealed messages and recipient stores. Both check observable outcomes. Layout classes, internal helper calls and a hidden row in a guardian screen cannot establish privacy.

| Check | Exercise | Acceptance evidence |
| --- | --- | --- |
| Paired desktop and phone walkthrough | Give the family three uncoached tasks. Plan one activity for two children and finish only one role. Ask the child to predict each of two adults’ views of a shared assessment, a private question and a drawing addressed to one adult. Ask the guardian to identify a next step and open its supporting evidence. | Each child recognises their role, the calendar counts the time once, and the remaining work is findable. Compare the prediction with both actual recipient views. If the child expected privacy and an adult can see the item, revise the mock before production. |
| Guardian-link end-to-end test | Extend the existing child/adult lifecycle scenario to a child and two independently linked adults. Drive ordinary provider operations through push, pull, offline queue, retry, pause, revocation and resume. Put distinguishable private answers and notes in the source records. | Open each recipient’s sealed payload as that recipient and read their received activity. Assert exact allowed content and absence of private text, answers, references that expose the item, and traces of another adult’s share. Retry gives one item. Revoking one adult while offline preserves the other’s authorised delivery. Resume never backfills the paused interval. |

Use those same scenarios to check that an adult cannot open a learner-managed notebook from the guardian route, private evidence cannot affect another adult’s recommendation or notification, and an independently addressed help request is absent from both adults’ records. Exercise unavailable contact, offline, delivered and seen states with distinguishable evidence for each. A simulated pilot receipt is labelled as such. A real help route needs a verified recipient and a delivery check before it can be offered to a child.

## Out of Scope

This issue does not establish legal guardianship, adjudicate custody, verify homeschool compliance, or create a safeguarding service. It does not change credential issuance, assessment grading or answer custody. Public activity broadcasts, sibling rankings, surveillance-derived alerts and retroactive access to private attempts fall outside the agreed feature. The walkthrough uses sample family data.

## Further Notes

The approved sequence is the revised interactive mock, a paired walkthrough, then production work. The current mock starts on the planner, has one finish control for a family activity and permits prototype-only switching into a learner view. Correct those differences and provide two distinct recipient views for the pilot. The walkthrough and protocol verification remain to be run against the revised design.

The [design brief](guardian-family-design-brief.md) records the family-facing decisions. The [research note](guardian-family-learning-research.md) records the evidence and limits. Existing technical references include the [guardian-link end-to-end test](../src-tauri/tests/guardian_e2e.rs), [guardian protocol](../src-tauri/src/p2p/guardian.rs), and [credential authority decision](adr/0003-credential-authority.md).
