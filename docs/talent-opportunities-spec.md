# Opportunities, applications and interviews: the candidate's side

Status: active
Updated: 2026-12-20
Triage: ready-for-agent
Repos: alexandria, alexandria-cloud

A learner opens an employer's opening in the app, turns it into a learning goal, applies with the credentials they choose, hears back through the in-app inbox, joins the interview in the app, keeps their own transcript of it, replays it, and gets a learning plan from the feedback. Everything runs on what already exists: the app's peer-to-peer stack and the network profile's relays, on-device models, the in-app inbox and the existing push path. Background: [notifications-spec.md](notifications-spec.md), [credential-share-spec.md](credential-share-spec.md), [interviews-visual-pass-spec.md](interviews-visual-pass-spec.md), [deeplink/README.md](deeplink/README.md), [enterprise-boundary.md](enterprise-boundary.md). Vocabulary: [GLOSSARY.md](../GLOSSARY.md). The employer's side is specified in `alexandria-cloud/docs/employer-platform/` (work items 04, 13, 21, 22, 25, 26, 28).

Applying, booking and following an application in a browser, without an account, stays possible (decision T468). The app is the better path, not a gate: only the app keeps the credentials, the transcript copy, the replay and the learning plan, and only the app carries live interview audio and video.

Owner decisions are cited by their ids (decision T484 and so on). Cloud plan decisions are cited with a `C-` prefix (C-Q478) so the two numberings cannot be confused.

## Problem Statement

The app has no idea what a job is.

- There is no opportunity object, no apply action and no message that tells a candidate what happened after an interview. A learner who sees an opening on a job board can paste its description into a goal, and that is all.
- Alexandria Cloud has the employer's half: openings with a skill graph and a pay range, public listings, browser applications with a private resume link, credential disclosures, scheduling, an interview room, timed agendas, a written-feedback duty and measured employer facts. A candidate reaches all of it only in a browser.
- Interview invitations and offers already reach the app (signed holder flows, push, the candidate's Interviews page), and the candidate already joins a live call in the app. But the candidate leaves the call with nothing: no transcript, no replay, no feedback in the app and no next step.
- Decision T495 forbids anything that needs new infrastructure to run. Live audio and video therefore stay in the app on its own media stack, with no TURN server and no browser media. Captions, transcripts, messages and calendar availability must be built into the app.

## Solution

Seven areas, built in the order decision T484 sets: link to goal, apply and share, messages, interview, own transcript copy, replay, learning plan.

1. **Opportunity.** An opening arrives by an `opportunity` deep link or from an organisation the learner already knows. The app shows pay, the employer's verification level, measured public facts and the skills asked for. Opening it tells the employer nothing (decision T146).
2. **Opportunity to goal.** One action turns the required skills into a goal through the existing goals machinery and shows the gap against the learner's own credentials, privately (decisions T16, T93, T214).
3. **Apply and share.** The learner picks what to disclose, sees what the employer will see, submits and can withdraw. Withdrawal stops the employer's access as soon as Cloud acknowledges it, and the app does not say "withdrawn" before then.
4. **Messages and duties.** Invitations, offers, stage changes, change notices, feedback and no-show reports live in the in-app inbox, with existing push where Cloud already sends it.
5. **Interviews.** Live calls are app-only. The candidate sees the agenda with its reserved question time, and can compare offered times with their own device calendar without that calendar leaving the device.
6. **Own transcript and replay.** Each device transcribes its own speaker. The candidate keeps the merged, attributed transcript on their device and replays the interview from it. Recording stays off (decision T442).
7. **Learning plan.** Each feedback criterion maps back to a skill. The app proposes goals; the learner approves them (decisions T217, T449).

All of this is core, AGPL app behaviour. It sits on the core side of [enterprise-boundary.md](enterprise-boundary.md).

## User Stories

1. As a learner, I want an opening's link to open in the app, so that I see the role next to my own skills and credentials.
2. As a learner, I want to see the pay range, the employer's verification level and its measured facts before anything else, so that I know whether the role is worth my time.
3. As a learner, I want to see which skills the opening asks for and at what depth, so that I can judge my fit.
4. As a learner, I want opening and reading an opportunity to tell the employer nothing, so that I can browse freely.
5. As a learner, I want to make a goal from an opportunity without applying, so that I can prepare in private.
6. As a learner, I want the gap between my credentials and the opening shown per skill, so that I know what to learn and what to prove.
7. As a learner, I want my goal kept and marked closed when the opening closes, so that my preparation is not lost (decision T103).
8. As a learner, I want to apply before I meet every requirement, so that a near miss does not stop me (decision T18).
9. As a learner, I want to choose exactly which credentials go with an application, so that I disclose no more than I mean to.
10. As a learner, I want to see what the employer will see before I submit, so that nothing surprises me (decision T212).
11. As a learner, I want to know that the employer screens evidence blind by default, so that I understand what my name and history reveal.
12. As a learner, I want a receipt when I submit, so that I can prove I applied.
13. As a learner, I want to withdraw at any time, so that the employer stops seeing my application.
14. As a learner, I want withdrawal to show as pending until Cloud confirms it, so that I am never told something false.
15. As a learner, I want to stop one credential share without withdrawing, so that I can narrow what I disclosed.
16. As a learner, I want stage changes, notices and feedback in my inbox, so that I do not have to keep checking.
17. As a learner, I want written feedback within the employer's stated deadline after an interview, and to read it in the app, so that the interview was worth something even if I am not hired.
18. As a learner, I want to report that the employer did not turn up, so that it counts on their public facts.
19. As a learner, I want the interview's agenda, its criteria and my reserved question time before the call, so that I can prepare.
20. As a learner, I want offered times checked against my own calendar on my device, so that I do not double-book and my calendar is never sent anywhere.
21. As a learner, I want the call itself in the app on any of my devices, so that it works without other software.
22. As a learner, I want a transcript of the interview that I keep, so that I can review what was said.
23. As a learner, I want to agree or decline before anyone transcribes me, and a decline never to count against me (decision T443).
24. As a learner, I want segments the employer marked confidential labelled as such and kept out of anything I export or share, so that I keep the agreement.
25. As a learner, I want to replay the interview as a timeline of questions, answers and exercise snapshots, so that I can see where I did well and where I did not.
26. As a learner, I want feedback turned into proposed learning goals I can accept, edit or discard, so that rejection leads somewhere.
27. As a learner, I want my learning plan computed on my device and never shown to the employer.
28. As a learner using any of the nine app languages, I want all of this in my language.
29. As a learner on any of the five platforms, I want the same behaviour, and a plain statement where my device cannot do something.
30. As a learner, I want Opportunities as its own item in the sidebar, and on my phone in More unless I pin it to the tab bar, so that I can find openings without going through Goals or Settings (decision T551).
31. As a learner aged 16 or 17, I want to see openings and prepare an application, and to have my guardian approve exactly what will be sent before it goes, so that I can apply with my guardian's knowledge (decision T550).
32. As a guardian, I want to see the opening and exactly what my child's application will send before I approve it, so that I know what an employer will receive.
33. As a learner under 16, I want an opportunity link to tell me politely that openings are not available on my profile yet, so that I am not left on a broken screen (decision T550).

## Implementation Decisions

### Shared rules

- **Two ways the app talks to Cloud for hiring.** Invitations, offers and interview rooms use the existing signed holder flows keyed by the learner's DID. Applications use Cloud's portal: a private resume token the app generates, sends only as a hash when starting, and presents in the body of every later call. The app keeps the token in the wallet's database on the device, in a table that never syncs, is never logged and never goes into a URL. One application is tied to one wallet and one device in this release.
- **Cloud origin.** Every opportunity names the Cloud origin it came from. A link naming an origin other than the network profile's configured Cloud asks first, the same way the interview link does: it names the host and says the app will contact it.
- **Nothing is sent before an explicit action.** Opening, reading, making a goal and computing a gap send nothing that identifies the learner. Fetching a public listing and the employer's public facts is an anonymous request carrying the organisation and listing ids only.
- **Notifications.** New kinds join the shared vocabulary in `domain/notification.rs` and the generated frontend list. Copy stays generic: no organisation name, person name or role title in any provider-visible field (see [notifications-spec.md](notifications-spec.md)).
- **Background discovery.** Application updates are found by the existing discovery loop (`notifications_discover`), which reads each held application through the portal with its token. Desktop finds them while running; phones find them on resume and in granted background time. Push for application events needs the Cloud change listed below; until it lands, polling is the path and the inbox is complete without push.
- **Migrations.** The latest migration on main was 86. Opportunities took 87 and applications 88; later tickets take the next free numbers, so the numbers below are placeholders. The project is pre-launch with disposable data, so there are no data migrations.
- **Mocks first.** Screen work follows the approved mocks (ticket 02, approved 2026-12-20).
- **Age rules** (decision T550). The app recomputes age from the birthdate on the device at every unlock, as it does for guardian activation; nothing about age is stored or sent.
  - **Under 16**: the profile has no Opportunities. There is no sidebar or More item, no Openings in Settings → Organisations, and no opportunity, goal of kind `opportunity` or application can be created. An `opportunity` link opens a plain screen, "Openings aren't available on this profile yet", with a way back, and contacts nobody. Opportunities already on the device from before stay hidden, not deleted.
  - **16 and 17**: everything in this spec is available, except that each application is sent only after guardian approval (section 3). Opening, reading, making a goal, computing a gap and withdrawing need no approval.
  - **What Cloud sees.** Cloud never receives a birthdate, an age, a guardian's identity or an approval. It sees the same draft, staged shares and submission as for any applicant, and the submission arrives only after approval. Cloud needs no change for the age rules.
- **Navigation** (decision T551). Opportunities is its own top-level destination in the learner and parent sidebars, after Goals, and can be hidden or reordered like every other sidebar item. On a phone it is not in the default tab bar: it is listed on the More page with the other destinations, and the learner can pin it to the tab bar through the existing tab bar settings. Application pages open under it.
- **Skill levels.** Every per-skill level is drawn with the existing six-step bar, `src/components/skills/BloomSteps.vue`, not a continuous bar or a percentage.

### 1. Opportunity

**Behaviour.**

- New deep link kind `opportunity`. Custom scheme `alexandria://opportunity?cloud=<origin>&org=<org id>&listing=<listing id>`; HTTPS form `https://<site>/opportunity?cloud=…&org=…&listing=…` on the existing site host, handed to the app by the existing association files, with the interstitial falling back to the custom scheme. An invitation token for a private listing travels only after `#` in the custom-scheme form; the HTTPS form never carries one.
- The parser (`src/deeplink/parse.ts`) returns `{ kind: 'opportunity', cloud, org, listing, invite? }`. Links queue on the locked screens and replay after unlock like every other kind.
- The opportunity page shows, top to bottom: title, organisation, verification level, pay range (or the stated basis for unpaid, cofounder or equity-only roles, decision T475), location, schedule, closing date, effort estimate and any native-app requirement; the recruitment process and its stages; the skills asked for, grouped as the employer grouped them ("any 2 of these 4"), each with its depth; the employer's measured facts; change notices.
- **Verification level.** Shown as one of three: unverified, domain-verified, entity-verified (decision T481). The app also runs its own domain check through the existing organisation trust check (DNS TXT) and shows "Domain checked by this device" when it passes. A listing without a level shows "Not stated".
- **Measured facts.** Response time, feedback on time and employer no-shows over the last year, as Cloud computes them. A figure Cloud withholds for too few samples shows "Not enough interviews yet", never zero.
- **Found in the app** (decision T552). Settings → Organisations shows "Openings" beside an organisation only when the learner has already opened one of its opportunities on this device. It reads that organisation's public directory, using the Cloud origin and organisation id stored with the opened opportunity. Organisation grants gain no Cloud origin, so an organisation known only through a grant shows no Openings. Removing the last opened opportunity from an organisation removes its Openings entry. Cross-employer search is out of scope (see Settled questions).
- Opportunities the learner opened are listed on the Opportunities page (the sidebar destination under Navigation), newest first, with Remove. Remove deletes the local copy and nothing else.
- When a refresh finds the listing closed or gone, the opportunity is marked closed and kept.

**Data model.** `src-tauri/src/domain/opportunity.rs`, mirrored in `src/types/index.ts`:

```
Opportunity { id, cloud_origin, org_id, listing_id, version_id, revision,
  organisation, title, pay_range, pay_basis?, location, schedule,
  eligibility, start_date?, closes_at?, effort_minutes?, native_requirements?,
  stages: Vec<OpportunityStage>, groups: Vec<RequirementGroup>,
  verification_level?: 'unverified'|'domain_verified'|'entity_verified',
  domain_checked_at?, source: 'link'|'directory', opened_at, refreshed_at,
  closed_at? }
RequirementGroup { mode, minimum, priority, requirements: Vec<SkillRequirement> }
SkillRequirement { skill_id, min_bloom }
EmployerFacts { org_id, window_days, response_hours_median?, feedback_due,
  feedback_on_time, feedback_late, feedback_overdue, interviews_held,
  employer_no_shows, fetched_at }
```

Migration 87 `opportunities`: `opportunities` (one row per Cloud origin + listing, requirement groups and stages as JSON) and `employer_facts` (one row per Cloud origin + organisation, replaced on refresh).

**Commands** (`commands/opportunities.rs`): `opportunity_check_link` (reads a link, contacts nobody), `opportunity_open`, `opportunity_get`, `opportunity_list`, `opportunity_refresh`, `opportunity_remove`, `opportunity_directory`.

**Cloud routes.** Existing: `POST /api/portal/listing`, `POST /api/portal/directory`, `POST /api/portal/employer-facts`. New: the public listing carries the organisation's verification level (a field on the existing listing read; today the level is readable only by the organisation's own members).

**Privacy.** Reads are anonymous. The device keeps the copy; it does not sync. The employer's per-channel counts see at most an anonymous listing read.

### 2. Opportunity to goal

**Behaviour.**

- "Make this a goal" on the opportunity page adds a goal of kind `opportunity` to the synced `learner.targets` setting through `useGoals().addGoal`. Label: the opening's title and organisation. Target skills: every skill in every group. Identity: `source_key` = Cloud origin + listing id, so two openings with the same skills stay two goals, and opening the same link twice does not add a second.
- The goal's learning path is the existing `compute_learning_path`. Nothing changes in the planner.
- **Gap.** One row per required skill: met (a credential at or above the asked depth), below the asked depth, missing, or "not in your skill graph" for a skill id the local taxonomy does not know. Each met row names the credentials behind it. Groups show "2 of 4 met". This is computed on the device and is not a match score (decision T94).
- When the opportunity closes, the goal stays, labelled closed (decision T103).

**Data model.** `Goal.kind` gains `opportunity`; `Goal` gains `closed_at?`. `GoalInput` (Rust enum and TS union) gains `{ kind: 'opportunity', opportunity_id }`, resolved by `resolve_goal` from the stored requirement groups. New `OpportunityGap { opportunity_id, rows: Vec<GapRow>, groups: Vec<GroupProgress> }`, `GapRow { skill_id, skill_name?, min_bloom, held_bloom?, state: 'met'|'below'|'missing'|'unknown_skill', credential_ids }`. No migration: goals stay in synced settings.

**Commands.** `resolve_goal` (extended), `opportunity_gap`.

**Cloud routes.** None.

**Privacy.** The goal syncs only to the learner's own devices, like every goal. Nothing about the goal or the gap reaches the employer (decision T16).

### 3. Apply and share

**Behaviour.**

- "Apply" is separate from opening and from making a goal (decision T146). It needs a backed-up recovery phrase first (decision T136).
- **Guardian approval for 16 and 17** (decision T550). For a learner aged 16 or 17, "Submit" on the employer view becomes "Ask my guardian". It sends a guardian approval request of a new kind, `application`, through the existing guardian approval queue, carrying what the guardian needs to decide: the opening's title, organisation, verification level, pay range or basis, and the employer view exactly as it will be sent (answers, chosen credentials and their verdicts). The approval binds to that exact content: changing an answer, a credential or the share length, or a newer opening version, makes it stale and needs a new request. Until the guardian allows it the application stays a draft labelled "Waiting for your guardian", staged credentials stay invisible to the employer, and nothing is submitted. When the guardian allows it, the app submits on the next pass and the receipt arrives as for any applicant. A decline or an expired request leaves the draft, which the learner can change and ask again, or discard. If the guardian withdraws approval after submission, the app withdraws the application through the normal withdrawal path. The learner can withdraw at any time without asking. If the guardian's link ends before the application is sent, their approval ends with it and the learner asks again. If Cloud has closed the application or no longer holds it before it is sent, the app shows it as closed or withdrawn and takes back a request nobody has answered.
- The apply sheet shows, before anything is sent: the process and effort estimate, the native-app requirement, the questions the listing asks, and the line "This employer reviews evidence with names and details hidden by default." It then starts a draft (the first call that creates anything on Cloud).
- **Choose what to disclose.** A list of the learner's own credentials, those covering a required skill first, none preselected. Each chosen credential goes as a share file ([credential-share-spec.md](credential-share-spec.md)), the existing bundle format of one credential. Before staging, the app shows Cloud's own preview of each one: the verdict the employer will get and the fields it will read. Share length is chosen per application, up to the limit Cloud sets (30 days today).
- **Employer's view.** A preview screen assembles exactly what the employer's reviewer will receive: answers, staged credentials and their verdicts, and the blind-screening note. Nothing else is sent.
- **Submit.** Cloud returns a receipt id. The app stores it and the pinned opening version (decision T102), and shows the application on the Opportunities page with its public stage.
- **Withdraw.** One action, available at any stage, including after the listing closes. The app sends the withdrawal, then revokes each live share. Until Cloud acknowledges the withdrawal the application shows "Withdrawal pending" and the app retries on the next discovery pass; it shows "Withdrawn" only after acknowledgement. After it, the employer's reads of the application, its shares, its agenda and its room answer gone; already-received feedback stays with the learner.
- **Narrow.** On a submitted application, each share can be stopped on its own. Stopping one does not withdraw (decision T274).
- Existing organisation grants (Settings → Organisations) are a separate, standing permission and are not changed by applying or withdrawing (decision T269). The apply sheet says so when a grant to the same organisation exists, and links to it.

**Data model.** `src-tauri/src/domain/application.rs`:

```
Application { id, opportunity_id, state: 'draft'|'submitted'|'withdraw_pending'
  |'withdrawn'|'closed', public_stage?, receipt_id?, version_id, revision,
  submitted_at?, withdrawn_at?, last_synced_at? }
ApplicationShare { id, application_id, credential_id, remote_id?,
  phase: 'staged'|'shared'|'revoke_pending'|'revoked', decision?, expires_at }
EmployerViewPreview { answers, shares: Vec<ApplicationShare>, blind_by_default }
```

Migration 88 `applications`: `applications`, `application_tokens` (token, Cloud origin, org id; never mirrored to TypeScript, never returned by a command), `application_shares`. Migration 96 `application_guardian_approval` adds `application` to the guardian request kinds, the `awaiting_guardian` state, the request an application waits for and the submission being sent. `GuardianRequestKind` (Rust and TS) gains `application` with an `ApplicationAsk` payload built from the employer view.

**Commands** (`commands/applications.rs`): `application_start`, `application_list`, `application_get`, `application_share_preview`, `application_share_stage`, `application_share_unstage`, `application_employer_view`, `application_submit`, `application_share`, `application_share_revoke`, `application_withdraw`, `application_sync`.

**Cloud routes.** Existing: `POST /api/portal/start`, `POST /api/portal/read`, `POST /api/portal/change` (`submit`, `correct`, `withdraw`, `preferences`), `POST /api/portal/pre-disclosures` (`read`, `preview`, `stage`, `remove`), `POST /api/portal/disclosures` (`read`, `share`, `revoke`), `POST /api/portal/timeline`. These calls are added to Cloud's app route contract check.

**Privacy.** Only what the learner picked leaves the device. The guardian's copy of an application request travels only between the learner's and the guardian's devices, like every guardian approval. Staged credentials are invisible to the employer before submission. Each share expires and never outlives the application. The token is the application's only key; losing the device loses the ability to change the application from the app, and the screen says so before submitting.

### 4. Messages and duties

**Behaviour.**

- The inbox gains application events: stage changed, change notice published, interview offered, feedback received, feedback overdue, application closed. Invitations, offers and room openings keep their existing kinds and push.
- Each application has a message list on its page, newest first: every event above, with its full text, kept after the inbox row is cleared.
- **Feedback.** After an interview took place, the employer owes written feedback per criterion within the deadline stated in the invitation, five working days by default (decisions T453, T471). The application page shows the due date from the day the interview completes. For each criterion the panel records the level it saw. The app shows that level on the step bar against the level asked, the derived result (met, partly or not shown) and one sentence of evidence (decision T541). When the deadline passes without feedback the page says "Feedback is overdue" and the inbox gets one event; the overdue fact counts on the employer's public facts, which the app does not compute.
- **No-show.** After a booked interview's start time has passed, the application page offers "The employer did not join". One report per interview. The candidate never sees a record of their own no-show; that stays with the employer (decision T456).
- Before an interview, only status and closure notices are owed (decision T471). The page says so instead of showing an empty feedback box.

**Data model.**

```
HiringMessage { id, application_id, kind, title, body, received_at, read_at? }
InterviewFeedback { application_id, sent_at, due_at?, signed?: bool,
  criteria: Vec<FeedbackCriterion> }
FeedbackCriterion { skill_id, asked_bloom, shown_bloom?,
  result: 'met'|'partly'|'not_shown', evidence }   // result derived from the levels
NoShowReport { application_id, round_id, reported_at, acknowledged_at? }
```

Migration 89 `hiring_messages`: `hiring_messages`, `interview_feedback`, `no_show_reports`. New `NotificationKind` values: `application_stage_changed`, `application_notice`, `application_closed`, `interview_feedback_sent`, `interview_feedback_overdue`.

**Commands.** `application_messages`, `application_feedback`, `application_report_no_show`; `notifications_discover` extended.

**Cloud routes.** Existing: `POST /api/portal/timeline`, `POST /api/portal/interview-feedback`, `POST /api/portal/interview-no-show`, push device registration. New: a signature on sent feedback, so the candidate's copy is a signed record (decisions T458, T476); push for application events, which needs the application tied to the learner's DID (see Cloud work).

**Privacy.** Message bodies stay in the wallet's database on the device. Push carries generic copy only.

### 5. Interviews

**Behaviour.**

- **Live call.** App-only, on the app's own media stack over the network profile's relays, as today. No TURN server, no browser media (decision T495). The candidate joins from the existing candidate room ([interviews-visual-pass-spec.md](interviews-visual-pass-spec.md)). Panelists join from the app's existing panel seat. A browser participant can use the room's non-media tools but cannot be heard or seen.
- **Call tabs.** The call's side panel has four tabs: Agenda, Transcript, Chat and People.
- **Agenda.** The lobby and the call's Agenda tab show the round's timed agenda: each item, its minutes, the skill it probes with the level on the step bar where the item names one (decision T540), and the candidate's questions, which take at least a tenth of the interview (decision T440). Before the call the agenda is read from Cloud; changes are picked up on the next read, and the call's panel re-reads when the panel says it changed. The competencies being assessed are listed; questions are not (decision T427).
- **Integrity check.** Stays the candidate's choice unless the invitation says the interview contains a scored exercise (decision T459). A decline is never shown to the employer as a choice (decision T335).
- **Booking.** The candidate books, reschedules, cancels or asks for other times through Cloud's existing scheduling, shown in local time. "None of these work" stays.
- **Device calendar.** With permission, the app reads busy times from the device's calendars for the offered window and marks each offered slot "Free" or "Clashes with your calendar". Only start and end times are read; titles, attendees and notes are not. Nothing read leaves the device or is stored. "Add to calendar" saves an `.ics` file for the booked slot on every platform, which needs no calendar permission.

**Calendar access by platform.** No Tauri plugin for OS calendars exists in the plugin registry or the community lists surveyed. The open-source pieces are platform bindings and plugins for other frameworks:

| Platform | Source of busy times | Open-source route | Status |
|---|---|---|---|
| iOS | EventKit | New vendored Tauri mobile plugin (`crates/tauri-plugin-device-calendar`), Swift side ported from the MIT-licensed Capacitor calendar plugin (`@ebarooni/capacitor-calendar`); full read access prompt | Possible |
| Android | Calendar Provider (`CalendarContract.Instances`), `READ_CALENDAR` | Same plugin, Kotlin side ported from the same project | Possible |
| macOS | EventKit | `objc2-event-kit` from the objc2 family the app already depends on; calendar usage string and entitlement | Possible |
| Windows | Appointments API (`AppointmentStore`) through the `windows` crate | Needs package identity and the appointments capability; ticket 14 measures whether the shipped installer provides them | Unconfirmed; `.ics` import fallback |
| Linux | Evolution Data Server over D-Bus (`zbus`, already a dependency) on GNOME; KDE stores differ | No common store | GNOME only; `.ics` import fallback elsewhere |

Rejected: Flutter `device_calendar_plus`, Expo Calendar and NativeScript calendar (other frameworks, nothing reusable but their native code, which the Capacitor project covers under a permissive licence); `eventkit-rs` (single-maintainer wrapper over the same API `objc2-event-kit` exposes, adds a dependency family the app does not use); CalDAV or Google and Microsoft calendar sign-in (needs a server-side or provider account flow and sends calendar data off the device). The fallback on every platform is "Import a calendar file", which reads an `.ics` file the learner picks with the existing dialog plugin, parsed locally with an MIT or Apache licensed iCalendar crate chosen in ticket 14.

**Data model.** `InterviewAgenda { round_id, total_minutes, candidate_minutes, items: Vec<AgendaItem> }`, `AgendaItem { title, minutes, kind: 'criterion'|'exercise'|'candidate_questions'|'other', skill_id?, probe_bloom? }`, `ScheduleSlot { round_id, starts_at, ends_at, zone, state }`, `BusyWindow { starts_at, ends_at }` (never stored), `CalendarAccess { platform_support: 'native'|'file_only', permission: 'granted'|'denied'|'not_asked' }`. No migration.

**Commands.** `interview_agenda`, `interview_schedule`, `interview_schedule_change`, `interview_slot_ics`, `device_calendar_access`, `device_calendar_request`, `device_calendar_busy`, `device_calendar_import_file`.

**Cloud routes.** Existing: `POST /api/portal/interview-agenda`, `POST /api/portal/schedule`, `GET /api/interviews/for/{did}`, `POST /api/interviews/{id}/respond`, `GET /api/interviews/{id}/room`, `GET /api/interviews/rooms/for/{did}`. New: the portal schedule read names the interview linked to each round, so the app can join the right room from the application.

### 6. Own transcript copy and replay

Decision T479 sets the shape: each device transcribes its own speaker, segments merge by time, no server hears audio, and no device transcribes everyone. Decision T442 keeps recording off; replay is built from the transcript.

**The first step is a throwaway prototype** (ticket 01). It answers one question: can each platform transcribe its own speaker on the device well enough, fast enough and cheaply enough during a live call? Candidates:

- the WebView's speech recognition where it offers on-device processing (the app already refuses engines that may upload audio, so this is unavailable where the WebView lacks that control);
- the existing on-device Whisper engine (candle, CPU, the same downloadable packs the pronunciation checks use), fed by voice activity detection;
- one streaming open-source engine for comparison (sherpa-onnx or Vosk, both Apache-2.0), to see whether streaming beats chunked Whisper on phones.

Measured on one reference device per platform (Apple-silicon Mac, mid-range Windows laptop, Linux laptop, a recent iPhone, a mid-range Android phone), during a real two-person call on the app's media stack, in English and in Hindi:

| Measure | Pass |
|---|---|
| Accuracy | Word error rate at most 15% on the agreed English test script, at most 25% on Hindi |
| Speed | 95% of final segments appear within 3 s of the speaker stopping |
| Load | Call audio and video show no new stutter; transcription uses under one core on average on desktop |
| Battery | Under 10 percentage points extra per hour on both phones compared with the call alone |
| Model size | Download at most 150 MB on phones and 300 MB on desktop; memory at most 500 MB on phones |

A platform passes when one engine passes every row. The prototype's output is a short results note and a recommended engine per platform; its code is deleted. A platform that fails gets no automatic transcript in this release: the call offers manual notes and the screen says that this device cannot transcribe.

**Behaviour after the prototype.**

- **Consent.** Before the call each person agrees or declines for themself, on their own device (existing candidate choice). The lobby's "Transcribe what I say" box starts unticked. A transcript exists only if every speaker agrees (decision T443). The panel sees who declined and may not score it. A decline costs the candidate nothing.
- **What the candidate keeps.** A full attributed transcript: their own segments from their own device, and the panel's segments received over the call's data channel. Each segment has speaker role, display name, time, text and source. Panel notes and scorecards never reach the candidate's device (decision T444).
- **Confidential segments.** The panel may mark segments confidential, up to Cloud's cap (decision T447). The mark arrives over the call's data channel with the segment or later through the room read. On the candidate's device a confidential segment is kept, labelled, and excluded from export, from anything shared, and from AI explanations unless the candidate turns that on for one segment (decision T450). The screen states that marking is an agreement between the two parties.
- **Employer's copy.** Lives in Cloud, sent by the panel's devices; the candidate may ask for early deletion through Cloud (decision T446). The candidate's copy is unaffected by anything the employer does.
- **Replay.** A private timeline: agenda items as chapters, transcript segments under them, exercise snapshots saved at the end of the call from the room's final read, and the criteria. Tap a criterion to jump to the moments tagged with it; search the transcript. Optional AI explanations use the learner's own provider key, off by default.
- **Delete.** The candidate can delete their copy and replay at any time.

**Data model.**

```
CandidateTranscript { interview_id, application_id?, consent: 'all_agreed'
  |'declined'|'none', started_at, ended_at?, segments: Vec<TranscriptSegment> }
TranscriptSegment { id, speaker_role: 'candidate'|'panel', speaker_name,
  started_at_ms, ended_at_ms, text, source: 'local_stt'|'remote'|'manual',
  confidence?, confidential: bool, criterion_ids }
ReplaySnapshot { interview_id, kind: 'code'|'whiteboard'|'document'
  |'simulation', captured_at, body }
Replay { transcript, agenda?, snapshots, criteria }
```

Migration 90 `candidate_transcripts` (`candidate_transcripts`, `candidate_transcript_segments`); migration 91 `interview_replays` (`replay_snapshots`, a copy of the agenda). Separate from the interviewer's `interview_transcript_segments`, which belongs to interviews this device runs.

**Commands.** `candidate_transcript_get`, `candidate_transcript_append` (from the call page), `candidate_transcript_mark` (applies received marks), `candidate_transcript_export` (text file, confidential segments left out), `candidate_transcript_delete`, `interview_replay_get`, `interview_replay_capture`.

**Cloud routes.** Existing: `POST /api/portal/room` (`read`, read-only after the round completes). New: the employer copy's upload from the panel's devices and its retention, and confidential marks in the room read.

**Privacy.** Audio never leaves the device that captured it. Text segments travel only between the call's participants. The candidate copy is never synced, never uploaded, and never visible to the employer.

### 7. Learning plan after a decision

**Behaviour.**

- When feedback arrives, the application page offers "Make a learning plan". Each criterion is a skill id. "Not shown" and "partly" criteria become proposed target skills; "met" criteria are listed as strengths and proposed as nothing.
- Proposals: add the skills to the opportunity's existing goal, or make a new goal "After <role> interview". Each skill can be removed before accepting. Nothing is added without the learner's approval (decision T217).
- The resulting goal uses the existing learning path, so its activities explain themselves the way every path does.
- The replay links each criterion to the transcript moments tagged with it.

**Data model.** `LearningProposal { application_id, skill_id, result, action: 'add_to_goal'|'new_goal'|'strength' }`. Accepted proposals become goals; `interview_feedback` gains `plan_made_at` (in migration 89).

**Commands.** `learning_plan_from_feedback`.

**Cloud routes.** None. The plan is computed on the device and the employer never sees it (decision T449).

## Platforms

| Area | macOS | Windows | Linux | iOS | Android |
|---|---|---|---|---|---|
| Opportunity link | Yes | Yes | Yes | Yes | Yes |
| Goal, gap, apply, messages | Yes | Yes | Yes | Yes | Yes |
| Push for invitations and offers | Pull while running | Pull while running | Pull while running | Push | Push |
| Push for application events | Pull | Pull | Pull | After the Cloud change | After the Cloud change |
| Live call | Yes | Yes | Yes | Yes (`tutoring-video-ios`) | Yes |
| Device calendar | EventKit | Unconfirmed; file import | GNOME only; file import | EventKit | Calendar Provider |
| On-device transcript | Per prototype | Per prototype | Per prototype | Per prototype | Per prototype |

iOS builds are checked with `--features tutoring-video-ios`. The calendar plugin follows the vendored-plugin pattern of `crates/tauri-plugin-mobile-push`.

## Approved mocks

One clickable mock per area (ticket 02), each screen at desktop and phone width shown together, light and dark, with the empty, loading, error and offline states named below. All seven rows were approved as drawn on 2026-12-20, with the screen rules under "Settled questions". Screen work follows them.

The age rules and the sidebar item add no new screen design. The under-16 link screen, "Waiting for your guardian" and the guardian's application card reuse the existing guardian approval and empty-state patterns; tickets 03 and 06 show them at desktop and phone width, light and dark, before closing.

| Area | Screens | States that must be drawn |
|---|---|---|
| 1 | Link confirmation for a foreign Cloud; opportunity page; Opportunities list; organisation Openings | Unverified employer; facts withheld; closed; unpaid or equity-only basis |
| 2 | Gap view; goal card with the opportunity source | Unknown skill; all met; closed goal |
| 3 | Apply sheet; credential chooser; employer view; receipt | No matching credentials; recovery phrase not backed up; withdrawal pending; withdrawn |
| 4 | Application page with messages; feedback card; no-show action | Feedback not owed yet; due; overdue; received |
| 5 | Lobby agenda; agenda in the call panel; slot list with calendar marks; calendar permission ask | Permission denied; file-only platform; clash |
| 6 | Transcript consent in the lobby; transcript view; replay timeline | Someone declined; device cannot transcribe; confidential segment |
| 7 | Learning plan proposal | Only strengths; add to existing goal versus new goal |

## Languages

New `opportunities.json` and `applications.json` namespaces in all nine locales (bn, en, es, fr, hi, mr, te, ur, zh), checked by the existing parity script. Notification copy is generic and translated. Feedback evidence sentences and employer text are shown as written, with the language the employer wrote in, and are not machine-translated (see Not possible under this rule). Right-to-left (Urdu) is checked on every new screen.

## Testing Decisions

A good test drives a command or composable and checks what the learner or the employer would observe. It does not assert call order or private helpers.

- **Rust, in-memory database.** Every command against `Database::open_in_memory()` plus migrations, with a local stand-in for Cloud's portal and holder routes in the test. Prior art: the hiring and notification cloud-pull tests.
- **Opportunity.** Link parsing for both forms and the private-listing token; a foreign origin asks first; a closed listing marks the opportunity closed; a withheld median reads as not enough data.
- **Goal and gap.** Same link twice adds one goal; two listings with identical skills add two; unknown skill ids show as such; a closed opening keeps the goal.
- **Apply.** Nothing is staged without explicit selection; the employer-view preview equals what is sent; a failed withdrawal stays pending across restart and retries; "Withdrawn" appears only after acknowledgement; the token never appears in a command result, a log line or synced settings.
- **Messages.** Polling and push for the same event make one inbox row; feedback before an interview is impossible; overdue appears once; a no-show can be reported once and only after the start time.
- **Calendar.** Busy-time reads return only times; nothing is written to the database; a denied permission leaves booking usable; `.ics` import and export round-trip.
- **Transcript.** No segment is stored without all speakers' agreement; panel notes never appear; confidential segments are absent from export and AI context; deleting removes segments and snapshots.
- **Learning plan.** Met criteria propose nothing; nothing is added before approval.
- **Age rules.** Under 16: no Opportunities destination, no Openings, an opportunity link refused without contacting anyone, and opportunity commands refuse; turning 16 shows Opportunities after the next unlock. 16 and 17: submit sends nothing until the guardian allows the exact request; an edit after approval makes it stale; a decline leaves the draft; a withdrawn approval withdraws the application; no birthdate, age or guardian data appears in any call to Cloud.
- **Openings entry.** Settings → Organisations shows Openings only for organisations with an opened opportunity on this device, and never for one known only through a grant.
- **Frontend.** Composables in Vitest; deep-link parser tests extended; `npm run check:tauri-commands`; strict `vue-tsc`.
- **Contract.** Cloud's app route contract check covers every new app call.
- **By hand.** Each slice on all five platforms, desktop and phone widths, light and dark, before closing.

## Out of Scope

- Cross-employer discovery and local matching against private preferences (decisions T21, T240); guest mode and a recruitment-only mode (decision T484).
- Continuing an application on a second device.
- Asynchronous, group and externally hosted interviews; mock interviews.
- Candidate ratings of interviews (public later, decision T472).
- Raw audio or video recording.
- Writing interviews into the device calendar beyond the `.ics` file.
- Reconsideration requests, counterproposals and team applications.

## Ordered tickets

Each is a vertical slice that ships alone. Ticket files go under `docs/talent-opportunities/` when claimed.

| # | Ticket | Blocked by | Triage |
|---|---|---|---|
| 01 | Transcript prototype, throwaway: three engines, five reference devices, the pass table above; results note only | — | ready-for-human |
| 02 | Mocks: opportunity, goal and gap, apply sheet and employer view, application page with messages and feedback, agenda and calendar marks in the lobby, transcript and replay, learning plan; desktop and phone, light and dark; approved 2026-12-20 | — | done |
| 03 | `opportunity` deep link, listing fetch, opportunity page, Opportunities sidebar destination and list, employer facts, device domain check, under-16 gating | — | ready-for-agent |
| 04 | Opportunity to goal: `GoalInput::Opportunity`, gap view, closed goals | 03 | ready-for-agent |
| 05 | Openings in Settings → Organisations for organisations whose opportunities the learner has opened | 03 | ready-for-agent |
| 06 | Apply: draft, disclosures as share files, employer view, guardian approval for 16 and 17, submit, receipt | 03 | ready-for-agent |
| 07 | Withdraw and stop a share, with pending state and retry | 06 | ready-for-agent |
| 08 | Application messages and inbox kinds through discovery polling | 06 | ready-for-agent |
| 09 | Feedback reading, overdue state, no-show report | 08 | ready-for-agent |
| 10 | Learning plan from feedback | 04, 09 | ready-for-agent |
| 11 | Agenda and booking in the candidate room and application page; join from the application | 06, C3 | ready-for-agent |
| 12 | Candidate transcript copy: consent check, own segments plus received panel segments, confidential marks, export, delete | 01 | ready-for-agent |
| 13 | Replay: timeline, snapshots captured at call end, criterion jumps | 11, 12 | ready-for-agent |
| 14 | Device calendar: plugin for iOS, Android, macOS; Windows identity check; GNOME reader; `.ics` import and export | 11 | needs-triage |
| 15 | Push for application events | 08, C4 | ready-for-agent |
| 16 | Release check on five platforms, nine locales, light and dark | 03–14 | ready-for-human |

C3 and C4 are the Cloud items below.

Acceptance criteria for the owner's 2026-12-20 rules:

- **Ticket 03.** Opportunities is a sidebar destination after Goals for learner and parent profiles, hideable and reorderable; on a phone it appears on the More page and can be pinned to the tab bar. A profile under 16 has no Opportunities destination, its `opportunity` links show "Openings aren't available on this profile yet" and contact nobody, and the opportunity commands refuse. The rule follows the birthdate at each unlock.
- **Ticket 05.** "Openings" appears in Settings → Organisations only beside an organisation with an opened opportunity on this device, reads the directory with that opportunity's Cloud origin and organisation id, and disappears when the last such opportunity is removed. Organisation grants are unchanged and carry no Cloud origin.
- **Ticket 06.** For a learner aged 16 or 17, submit raises a guardian approval request of kind `application` carrying the employer view; nothing is submitted until the guardian allows that exact content; any change makes the approval stale; a decline or expiry leaves an editable draft; a withdrawn approval after submission withdraws the application; Cloud receives no age or guardian data. Learners 18 and over submit directly, as before.

## Cloud work this depends on

Routes marked new do not exist on the Cloud side yet.

| Id | Change | Route | Needed by |
|---|---|---|---|
| C1 | Public listing carries the organisation's verification level as `verification` (`unverified`, `domainVerified`, `entityVerified`) | `POST /api/portal/listing` (new field) | 03 |
| C2 | App calls added to the app route contract check: listing, directory, facts, start, read, change, pre-disclosures, disclosures, timeline, feedback, no-show, agenda, schedule, room | contract script | 03–13 |
| C3 | Portal schedule read names the interview linked to each round | `POST /api/portal/schedule` (new field) | 11 |
| C4 | Tie a portal application to the applicant's DID by a signed holder statement, so push and holder discovery cover application events | new route (proposed `POST /api/portal/holder`) | 15 |
| C5 | Feedback signed by the organisation as an interview record | `POST /api/portal/interview-feedback` (new signature field) | 09 |
| C6 | Feedback deadline taken from the invitation, not fixed at five days | existing duty, new input | 09 |
| C7 | Employer transcript copy uploaded from panel devices, 12-month retention, early-deletion request by the candidate | new routes | 12 |
| C8 | Confidential segment marks, with the cap, in the room read | `POST /api/portal/room` (new field) | 12 |
| C9 | Agenda drafted from the invitation's criteria and reorderable by the panel | existing agenda routes, new behaviour | 11 |
| C10 | Panel join without browser media: the room page says live audio and video need the app | Cloud console copy | 11 |

## Settled questions

The owner settled these on 2026-12-18. Each is now a rule of this spec.

1. **Invitations and offers** use the shared delivery path as a transactional class: they honour stop, withdrawal and audit, skip cooling-off, and quiet hours delay only the alert, never the record or its deadline.
2. **Agenda.** Only the owner and administrators edit the agenda before the call. Assigned interviewers may only reorder it during the call.
3. **Public facts and working days.** Facts cover the last 365 days. Five working days count the public holidays of the employer's stated country, shown on the application page as "5 working days (country)".
4. **No email** to candidates in this release. People without the app follow their application on the browser tracker.
5. **Panelists** use the app's panel seat for audio and video and the browser for everything else. Cloud says so on its screens (C10).
6. **No Cloud-side transcription.** A device that cannot transcribe gets manual notes.
7. **No cross-employer discovery** on the peer-to-peer network in release 1. Revisit after the pilot.
8. **One device per application** in release 1, stated on screen.
9. **Skill ids** on an opening are always ids from the shared taxonomy, enforced by Cloud at publish. The app shows an unknown id as unknown.
10. **Windows and Linux calendar.** `.ics` import is enough for release 1.
11. **Confidential segments** stay in the candidate's copy on the device and are left out of export, sharing and AI.

The owner settled these on 2026-12-20, when approving the mocks.

12. **Skill levels** are shown everywhere as the six-step Bloom bar (Remember to Create) with the asked level marked, using the existing `BloomSteps` component. This covers gap rows, the credential chooser, the learning plan and feedback.
13. **Interview agenda** items that name a skill show the level the panel will probe as the same step bar; minutes are text.
14. **Feedback** records the level the panel saw for each skill. Met, partly and not shown are derived from it, and the candidate sees the same step bar.
15. **Phone layout**: at most one bordered or padded container between the screen edge and the content; inner cards become plain sections. Desktop layout is unchanged.
16. **Bottom sheets** on phone keep their stand-off from the screen edge with 16 px inner padding.
17. **Identifiers** such as DIDs, organisation ids and skill ids sit in a closed "Details" section, as on the review screens; people and organisations show by name. A skill id is shown in the open only when the skill is unknown.

The owner settled these on 2026-12-20, after approving the mocks.

18. **Minors** (decision T550). Profiles aged 16 and 17 may see openings and apply; each application is sent only after the guardian approves it. Profiles under 16 see no Opportunities at all. Age stays on the device.
19. **Navigation** (decision T551). Opportunities is its own top-level sidebar item; on a phone it sits in More and can be pinned to the tab bar.
20. **Openings link** (decision T552). Settings → Organisations shows "Openings" only for organisations whose openings the learner has already opened. Organisation grants gain no Cloud origin.

## Not possible under this rule

Decision T495 (no new infrastructure) blocks these. Each is stated so the screens never promise it.

- **Live audio or video for anyone without the app.** A browser candidate or panelist cannot be heard or seen; a TURN or media relay for browsers would be new infrastructure.
- **Cloud-side transcription** as a fallback for devices that cannot transcribe.
- **Automated caption or feedback translation.** No on-device translation model is in the app today; employer text is shown as written.
- **Email or SMS to candidates.** No mail provider is in the stack; candidates without the app use the browser tracker.
- **Reading a recruiter's calendar from the browser** (Google, Microsoft). Cloud keeps manual availability.
- **Push on desktop.** Desktop finds events only while the app runs, as today.

## Proposed glossary terms

For `GLOSSARY.md`, not added here:

- **Opportunity**: a published Cloud listing as the app holds it, pinned to one opening version. _Avoid_: job, vacancy, posting.
- **Application token**: the private key the app holds for one application; it never leaves the wallet's database except in the body of a call to that Cloud. _Avoid_: resume link, session.
- **Candidate transcript**: the candidate's own attributed copy of an interview transcript, kept on their device. _Avoid_: recording, minutes.
- **Confidential segment**: a transcript segment the employer marked; kept by the candidate, never exported or shared. _Avoid_: redacted, private segment.
- **Feedback duty**: the employer's obligation to send written per-criterion feedback within the invitation's deadline after an interview took place. _Avoid_: rejection reason.
