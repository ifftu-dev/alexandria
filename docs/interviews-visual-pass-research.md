# Interviews visual pass research

Status: research snapshot; line references and layout measurements reflect the inspection date.

**Researched:** 2026-12-05
**Scope:** Every interview screen and state in the app (`src/`) and in Alexandria Cloud's web console (`alexandria-cloud/web/src/`), for the interviewer or panel side and for the candidate, on desktop and at phone width (390×844, 360×800). Inventory, visual and UX audit, references and a proposed target layout. Research only; no application changes.
**Method:** Static reading of templates, styles and locale catalogs. Sizes are resolved from Tailwind classes and `src/assets/css/main.css` at a 16 px root. **Read** marks what the code states; **computed** marks a size or behaviour derived from the classes; **reproduced** marks the two layout claims checked in headless Chromium with a stripped copy of the page's layout classes; **proposal** marks a design recommendation. The app was not launched, no call was started, and nothing was checked in WebKit or on a device. Cloud paths carry the `alexandria-cloud/` prefix; all other paths are relative to this repository.

## Summary

1. The two roles use two different call screens. The interviewer and panel seat use `src/pages/interviews/Session.vue`; the candidate uses the tutoring screen, `src/pages/tutoring/Session.vue`, under `/interview-call/:id`. They share the transport but not tiles, control bar, dialogs, chat or labels.
2. The interviewer's in-call page is not a fixed-height surface. It is sized by `min-h` inside the shell's scrolling content area, so its columns never scroll on their own and the page grows with the transcript (**reproduced**). Below a 1024 px viewport the video area collapses to zero height (**reproduced**).
3. Neither role has a device check: no camera preview, no microphone meter, no state for a refused permission. Phones get no device controls before joining at all.
4. The candidate's side lives inside **Settings → Organisations** and a 576 px centred card. The scorecard, the panel's main task after a call, is a 352 px side card of 12 px selects.
5. The interviewer catalog (`interviews.*`, 255 lines) exists only in English; about 25 further strings are hard-coded in templates.
6. Rules that already hold: no zoom or pan button clusters, no AI-provider name in any label, motion uses the duration tokens, and no interviewer-only surface (assistant, transcript, notes, coverage, scorecard, candidate evidence) is rendered on the candidate's screens.

## Shell the screens sit in

| Region | Desktop | Phone | Source |
|---|---|---|---|
| App top bar | 48 px | 48 px + top inset | `src/components/layout/AppTopBar.vue:532`, `src/layouts/AppLayout.vue:110` |
| Sidebar | 240 px expanded, 64 px collapsed, from 768 px | none | `src/components/layout/AppSidebar.vue:365-366`, `src/layouts/AppLayout.vue:123` |
| Status bar | 28 px, from 768 px | none | `src/components/layout/AppBottomBar.vue:62,85` |
| Tab bar | none | fixed, about 46 px + bottom inset, below 768 px; four tabs (Home, Tutoring, Classrooms, Skills), none for interviews | `src/components/layout/MobileTabBar.vue:50-64` |
| Content wrapper | padding 24 px top, 32 px bottom, 32 px sides (24 px from 640 px, 16 px below) | same, plus 80 px + inset bottom clearance | `src/layouts/AppLayout.vue:131-132`, `src/assets/css/main.css:301-303` |
| Immersive routes (no padding, no page scroll) | `tutoring-session`, `interview-call` only | same | `src/layouts/AppLayout.vue:23` |

`interview-session`, `panel-session`, `interview-room` and both review routes are ordinary padded, scrolling pages. Tokens: radii 6, 8, 16 and 20 px (`main.css:87-90`), `.card` 16 px radius with `--shadow-sm` (`main.css:682-687`), `.btn` 40 px tall, `btn-sm` 32 px, `btn-xs` 28 px (`main.css:385-399,559-567`), `.input` 16 px text and 8 px radius (`main.css:627-637`), durations 120, 200 and 320 ms (`main.css:104-106`). Nine locales ship (English plus eight); Urdu is the one right-to-left locale (`src/locales/meta.ts:10,29-39`).

## Part A: inventory

### A.1 Screens

| # | Screen | Role | Where | Route | Files |
|---|---|---|---|---|---|
| 1 | Interview list and "Prepare an interview" dialog | Interviewer (Instructor mode) | App | `/interviews` | `src/pages/interviews/Index.vue:109-220` |
| 2 | Open a panel seat (deep link, or pasted link) | Panelist | App | `alexandria://interview/join…`, Settings → Organisations | `src/deeplink/useDeepLinks.ts:110-123`, `src/components/organisations/OrganisationsSettings.vue:142-152` |
| 3 | Preparation: panel brief, consent, criteria, ready check | Interviewer, panelist | App | `/interviews/:id`, `/panel/:id` | `src/pages/interviews/Session.vue:606-748`, `src/components/organisations/PanelIntegrity.vue:30-58`, `src/components/live/CallDevicePicker.vue:29-76` |
| 4 | In-call workspace: video, transcript, assistant | Interviewer, panelist | App | same routes, status `live` | `src/pages/interviews/Session.vue:750-890`, `src/components/live/{VideoGrid,LiveParticipantTile,LiveSessionControls}.vue`, `src/components/integrity/InterviewSignalFeed.vue:37-81` |
| 5 | In-call dialogs: consent, invite, chat, audio, devices, diagnostics, Sentinel state | Interviewer, panelist | App | same | `src/pages/interviews/Session.vue:892-953`, `src/components/live/LiveDiagnosticsModal.vue:32-54` |
| 6 | Review: summary, transcript, privacy and export; scorecard on a panel seat | Interviewer, panelist | App | `/interviews/:id/review`, `/panel/:id/review` | `src/pages/interviews/Review.vue:114-220` |
| 7 | Requests: invitation, accept with a time, decline, upcoming, history | Candidate | App | `/settings/organisations` | `src/components/organisations/OrgRequests.vue:482-525,681-734,768-788` |
| 8 | Waiting room and integrity choice; what was shared afterwards | Candidate | App | `/interview-room/:id` | `src/pages/interviews/CandidateRoom.vue:141-239` |
| 9 | In-call screen | Candidate | App | `/interview-call/:id` | `src/pages/tutoring/Session.vue:499-1490` |
| 10 | Offer card: accept, decline | Candidate | App | `/settings/organisations` | `src/components/organisations/OrgRequests.vue:736-761` |
| 11 | Mini call window while on another page | Both | App | every route but the call's own | `src/components/layout/TutoringPiP.vue:104-174` |
| 12 | Notifications `interview_invited`, `interview_room_opened` | Candidate | App | inbox and push; can open `/interview-room/:id` | `src/generated/notification-vocab.ts:7-8`, `src/locales/en/notifications.json:16-21` |
| 13 | Invite to interview (inline form), join links shown once | Organisation | Cloud | person and run pages | `alexandria-cloud/web/src/components/InterviewInvite.vue:88-131` |
| 14 | Interviews and offers list | Organisation | Cloud | `/interviews` | `alexandria-cloud/web/src/views/InterviewsView.vue:30-92` |
| 15 | Interview page: invitation, signed answer, panel, scorecards, integrity, record outcome, offer | Organisation | Cloud | `/interviews/:id` | `alexandria-cloud/web/src/views/InterviewDetailView.vue:92-243` |

### A.2 Requested states that do not exist today

| State | Today |
|---|---|
| Reschedule | None. The candidate picks one proposed time or declines (`OrgRequests.vue:702-731`). |
| Invitation detail page | None; the invitation is a card in the requests list. |
| Camera and microphone preview, level test | None on either side. Desktop shows three selects; phones show nothing (`Session.vue:735-741`, `CandidateRoom.vue:190-196`). |
| Permission refused | No dedicated state; a failure appears as the raw error string in an alert (`Session.vue:635`, `CandidateRoom.vue:197`). |
| Host admits from a waiting room | None. The candidate's Join button turns on when the room exists (`CandidateRoom.vue:199-203`). |
| Screen-share layout | None. A shared screen replaces that person's tile at the same size. |
| Question list | Criteria and follow-up suggestions only. |
| Scorecard entry during the call | None. Coverage is marked in the call; ratings exist only on the review page. |
| Timer against the planned length | Elapsed time only (`Session.vue:616`), though the plan stores `duration_minutes`. |
| Recording indicator | Nothing is recorded. The candidate sees "Integrity check on" and "Voice checks on" chips (`src/pages/tutoring/Session.vue:528-539`). |
| Who is speaking, remote mute state | Not shown. A peer carries only `connected` (`src/types/index.ts:1940-1945`). |
| Candidate's end-of-call screen | Return to the waiting room, or the tutoring "Session Ended" panel (`src/pages/tutoring/Session.vue:1001-1018`). |
| Loading skeletons | None in the app's interview pages; Cloud's list has one (`InterviewsView.vue:42`). |
| Panelist removal | The service supports it; the console has no control for it. |

### A.3 Interviewer and panelist screens in detail

**1. List (`/interviews`).** Desktop (**read**, `Index.vue:110-180`): a 1152 px centred column. Header row: eyebrow "INSTRUCTOR WORKSPACE" (12 px, uppercase, primary, 6 px dot), title "Interview assistant" (24 px semibold), subtitle (14 px muted), and a 40 px "New interview" button at the right. Three stat cards in a row (16 px padding): "Active plans" and "Completed locally" with 24 px numbers, and a primary-tinted "Privacy posture" card reading "Local record · explicit consent · timed deletion". Heading "Your interviews" with "{n} total". Cards in two columns from 1024 px (20 px padding): status badge and "{n} min", title (16 px), objective (14 px, two lines), a 28 px bin button at 60% opacity, then a divided footer with "CREATED" and a date at the left and a 32 px button at the right ("Open plan", "Rejoin" or "Review"). Empty: a centred card "No interviews yet" with "Create interview". Phone: the header stacks, the three stat cards stack to full width (about 280 px of statistics before the first interview), cards go to one column. The create dialog is 704 px wide with a two-column field grid that goes to one column below 640 px (`Index.vue:182-208`).

**3. Preparation.** Desktop (**read**, `Session.vue:606-748`): the page cancels the shell's padding with negative margins and draws its own 56 px header on card colour: 32 px back button, raw status badge, title (14 px), and the objective (12 px, hidden below 640 px). On a panel seat a bordered brief follows (12 px radius, 16 px padding): eyebrow "INTERVIEW FOR {ORG}", "{role} · {candidate}" (16 px), a line with the time and "Panel: {names}", a line for the room state, a 28 px "Write scorecard" button, the candidate's integrity box and chips for shared skills ("{skill} · score n/5"). Below, a 1152 px centred grid: a flexible left column and a 352 px right column, 20 px apart. Left, card one: eyebrow "PREPARATION", "Consent before capture" (20 px), a paragraph, a "RETENTION / {n} days" chip at the right; then participant tiles two across (12 px radius, 16 px padding): a 40 px initials circle, name, "{role} · stored as {pseudonym} when de-identified", a "Recorded" or "Needed" badge, three 11 px state chips ("Transcript on", "Sentinel off", "Camera off") and a full-width 32 px "Review with participant" button. Left, card two: "Interview criteria" with the hint "Used by the local follow-up recommender", then criterion boxes two across, each with its number, label, "Follow-ups for this criterion", a 10 px "Remove" text button per follow-up, and a 26 px input with a 28 px "Add a follow-up" button. Right: one card, "READY CHECK", four bullet lines with 8 px dots, the Camera, Microphone and Speaker selects (desktop only), a full-width 40 px "Start interview" button and a centred hint. Phone: one column in source order, so the brief, the consent card and every criterion come before the ready check; with two participants and four criteria "Start interview" sits roughly 1,100 px down the page (**computed**). No device controls appear.

**4. In-call workspace.** Desktop, viewport 1024 px and wider (**read**, `Session.vue:607-633,750-890`):

- Header, 56 px: back, an 8 px pulsing green dot, title, elapsed time (12 px mono). At the right: a pill "Good · 1/1 peers" (hidden below 640 px) and 28 px outline buttons "Sentinel", "Diagnostics", "Devices" ("Audio" on iOS), "Invite" and "Chat · n". The row wraps.
- Three columns, `minmax(20rem,1fr) 22rem 20rem`: video, transcript (352 px), assistant (320 px). With the 240 px sidebar the video column is 528 px wide in a 1440 px window and 368 px in a 1280 px window (**computed**).
- Video column (tinted background, 12 px padding): a warning banner "This device is no longer in the call…" with "Rejoin call" when the call drops; equal 16:9 tiles 12 px apart, sized to fit (`src/components/live/VideoGrid.vue:14-15,36-42`). Tiles are black with a 16 px radius; video is letterboxed (`object-contain`); a bottom gradient carries a 6 px green or amber dot, the name (12 px white), "You" on the self tile, a second line "Remote participant" or "This device", and a 28 px microphone badge. With no video, a 64 px initials circle (`src/components/live/LiveParticipantTile.vue:24-62`). Peers come first and the self tile last.
- Control bar under the video (12 px padding): three 40 px round buttons (microphone, camera, share screen), an incoming-level pill while audio arrives, a divider, and a red 40 px pill "End interview" (`src/components/live/LiveSessionControls.vue:32-90`).
- Transcript column (card colour): "Live transcript", "Attributed · local record", a pill toggle ("Start on-device STT", "Stop listening" or "On-device STT unavailable"), "Speaker on this microphone" with a 12 px select; then segment cards (speaker in primary 12 px, time, 14 px text, a 10 px source line) or a dashed box "Transcript is empty"; then a two-row text area "Add what the selected speaker said…", the hint "Requires {name}'s transcript consent" and a 28 px "Add" button.
- Assistant column (page colour): "Interview assistant", "Local, deterministic prompts · verify before asking"; then "LIVE SIGNALS" with "Mark question asked" and, on a panel seat, a box with "Live segment done"; "FOLLOW-UPS" cards (question 14 px, reason 12 px, "Ask now", "Mark asked", "Dismiss"); "COVERAGE" rows that cycle on click (dot, label, 10 px status); "PRIVATE NOTES" with a five-row text area and "Save note".

Phone and any viewport under 1024 px: the grid becomes one column in the order video, transcript, assistant; the header wraps to two or three rows of 28 px buttons; the connection pill is hidden. See B-01 for what the video area becomes.

**5. Dialogs.** All use the shared modal: a 50% black scrim, a card with the standard border and `--shadow-sm`, 24 px padding (`src/components/ui/AppModal.vue:38,44`). Consent is 544 px wide with one bordered checkbox row per capability and "Cancel" and "Record choices". Chat is a centred 448 px dialog with a 320 px message area and an input row. The Sentinel dialog is 768 px wide and shows three figures and raw JSON.

**6. Review.** Desktop (**read**, `Review.vue:115-218`): a 1152 px centred column. Header: 32 px back button, badge "Review", "Local draft", the title (24 px), a subtitle, and "Export & privacy" and "Save review" at the right. Four stat cards ("Transcript segments", "Criteria covered", "Partial evidence", "Deletes locally"). Three underline tabs: Summary, Transcript, Privacy. Summary tab: a flexible left card ("Evidence-linked summary", "Regenerate", an 18-row text area, "Interviewer conclusion" with five rows) and a 352 px right column: the integrity box, then on a panel seat the scorecard card, then "Criterion coverage" and "Review discipline". The scorecard card (`Review.vue:154-180`): "Scorecard for {org}", a hint, one row per criterion with a truncated 12 px label and a 26 px select ("Not rated", "1 · Weak", "2 · Mixed", "3 · Good", "4 · Strong"), "Recommendation" as four 12 px radio labels in two columns ("Strong yes", "Yes", "No", "Strong no"), "Notes for the organisation" (four rows) and a full-width "Send to {org}" button that reads "Sent" afterwards. Phone: the stat cards stack, the grid goes to one column, and the scorecard follows the 18-row summary and the conclusion, roughly 700 px down (**computed**).

### A.4 Candidate screens in detail

**7. Requests (Settings → Organisations).** (**read**, `OrgRequests.vue:482-525,681-734`.) One bordered section (12 px radius, 20 px padding) inside the settings content pane: "Requests", a note and a "Refresh" button. "Upcoming interviews" rows (primary tint): "{org} · {role}", the time, and either a 32 px "Join interview" button or "Opens 15 minutes before". Each request is a bordered card (8 px radius, 16 px padding) with the organisation badge and a kind chip. An interview card shows "{role} · In Alexandria", the message, "Where: In Alexandria", an integrity note when asked, a "Choose a time" select and a note input (both plain 4 px-radius controls, not the app's `.input`), then 32 px "Accept" and "Decline". After answering, one line of text. History sits in a collapsed `details` list. Phone: the same card at full width under the settings back link.

**8. Waiting room (`/interview-room/:id`).** (**read**, `CandidateRoom.vue:142-238`.) A 576 px centred column with 40 px top and bottom padding, on every window size. One card (24 px padding): eyebrow "INTERVIEW IN ALEXANDRIA", heading "Waiting for the panel to open the room" or "The panel is ready for you" (20 px), a paragraph, three bullets ("Nothing is recorded.", the captions line, "You can leave at any time."). When asked, a tinted box "The organisation asks for an integrity check" with three paragraphs and two radios ("Run the integrity check", with nested "Also allow camera checks" and "Also allow voice checks"; "Don't run it"). Then the three device selects (desktop only), an error alert, and a row with a 40 px "Join interview" button and "Checking every few seconds…". Afterwards, further cards: an unsent result with "Try again", and "What you shared with {org}" as a two-column list (Result, Ran for, Camera checks, Flags).

**9. In-call (`/interview-call/:id`).** (**read**, `src/pages/tutoring/Session.vue:499-1133`.) A fixed-height column, viewport minus 64 px, with its own safe-area padding.

- Top bar, about 49 px (45 px on a phone): back (chevron, with "Back" from 640 px), a 10 px dot, the title (cut at 200 px, 120 px on a phone), the chips "Integrity check on" and "Voice checks on", elapsed time, signal bars. At the right: a peer-count pill, a diagnostics icon, "Devices" (desktop) or an audio icon (iOS), "Chat", "Captions", and a red "Leave". Below 640 px every label hides and the buttons are 28 to 30 px icons.
- Stage (16 px padding): a caption strip when captions arrive, then equal 16:9 tiles with the self tile first. Video is cropped (`object-cover`). The self tile has a 16 px radius, peers 12 px. Overlays: a "You" pill at the bottom start, a microphone and level pill at the bottom end; peers carry a 10 px name pill. Alone in the room, a dashed box reads "Waiting for others to join… / Share the invite using the button above."
- Control bar (12 px padding): 44 px round microphone (with a level ring), camera, share screen (desktop), a speaker-level disc while audio arrives, a divider, and a red 44 px "Leave" pill. "Leave" opens a confirmation ("Leave the call?", "Stay", "Leave call").
- Chat: a 288 px side panel from 640 px; below that a drawer `min(20rem, 85vw)` wide over a 40% black backdrop, with a 36 px send button.
- Phone: the same structure between the app's top bar and the tab bar, which both stay visible.

**11. Mini call window.** (**read**, `TutoringPiP.vue:105-173`.) Desktop: fixed 24 px from the bottom end corner, 336 px wide, 16:9 preview with a "LIVE" chip, the title, "n/n connected" and "Mic On"; a footer with "Mute", "Open" and a red "Leave", each 28 px tall. Phone: full width less 12 px margins, 96 px above the bottom edge, 16:7 preview.

### A.5 Cloud console

Shell (**read**): a 256 px sidebar and a content column up to 1600 px wide with 40 px top and 32 px side padding; 216 px sidebar at 1180 px and below; at 900 px and below the sidebar becomes a top block with a menu button and padding drops to 20 px and 16 px (`alexandria-cloud/web/src/styles.css:213-217,552-557,1468-1495`). Light and dark themes are token sets on `data-theme` (`styles.css:67-143`).

- **List** (`InterviewsView.vue:31-91`): eyebrow "Hiring", title "Interviews and offers" (serif, about 32 px), a lede; a four-cell summary strip ("Invitations sent", "Awaiting answer", "Accepted, not yet held", "Offers made"; two by two at 680 px and below); an "Interviews" table (Candidate, Role, Status, Chosen time, Sent, open arrow) and an "Offers" table, each in a scrolling wrapper; empty states "No interviews yet" and "No offers yet".
- **Invite** (`InterviewInvite.vue:89-131`): a card on the person and run pages holding one "Invite to interview" button that unfolds an inline form: Role, Message, Where, three proposed times, an optional meeting link, criteria (one per line), up to six panel rows of name and email, the integrity-check option, a paragraph, "Send invitation". After sending: "Invitation sent" and one row per panelist with the link and "Copy".
- **Interview page** (`InterviewDetailView.vue:98-243`): a back link, a header (eyebrow "{role} · In Alexandria", the candidate's name, a status pill), then full-width cards in one column: Invitation (a two-column facts list), Signed answer, Panel (a panelist table; a "Scorecards" table of criterion by panelist with "n / 4 · covered"; notes per panelist; an add-panelist row), Integrity check, Record the interview (outcome select, notes, save), Interview record, Make an offer, Offer.

## Part B: audit

Grades: **High** blocks or misleads a person mid-task, **Med** degrades a task or breaks a standing rule, **Low** is polish. Standing rules: (1) no zoom or pan button clusters, (2) content fills the space, (3) dialogs stand off the page, (4) dark mode, phone and desktop all work, (5) no AI-provider name in labels, (6) motion follows `motion-design-spec.md`.

### B.1 Interviewer and panelist: in-call workspace

| ID | Grade | Finding | Evidence |
|---|---|---|---|
| B-01 | High | Below a 1024 px viewport the video area has no height. The grid goes to one column of content-sized rows, the tile sizer measures a zero-height box and keeps every tile at 0×0; only the control bar shows above the transcript. **Reproduced** in Chromium at 500 px wide: grid height 0, tiles 0×0. This covers every phone, portrait tablets and narrow desktop windows. | `Session.vue:750-757`, `src/components/live/VideoGrid.vue:22-37`, `src/utils/videoGrid.ts:24-25` |
| B-02 | High | The workspace is `min-h`, not a fixed height, and its route is not in the shell's immersive list. The transcript and assistant lists therefore never scroll inside their columns; the page grows instead and the control bar leaves the screen. **Reproduced** at 1440×813 with twelve transcript segments: page 1,784 px tall, control bar starting 1,759 px down, no inner scrolling. | `Session.vue:606,750,825,855`, `src/layouts/AppLayout.vue:23,131-132` |
| B-03 | High | The three columns need 992 px; with the sidebar open the content area is narrower than that for windows from 1024 to about 1232 px, and the grid clips its last column. At 1100 px wide the assistant column loses about 147 px (**reproduced**). | `Session.vue:750` |
| B-04 | High | Two fixed side columns take 672 px, so video gets 368 px of a 1280 px window; tiles are then 344×193. Rule 2. | `Session.vue:750` |
| B-05 | High | Remote tiles always draw the "microphone on" badge: the tile's `muted` prop is never set for a peer, and the peer type has no audio field. | `Session.vue:758-768`, `LiveParticipantTile.vue:51-61`, `src/types/index.ts:1940-1945` |
| B-06 | Med | No one is marked as speaking; the only level shown is one combined incoming meter in the control bar. | `LiveSessionControls.vue:80-87` |
| B-07 | Med | Equal tiles for a two-person call: the self view is as large as the candidate, and comes last, the opposite order to the candidate's screen. | `Session.vue:757-783`, `src/pages/tutoring/Session.vue:690,786` |
| B-08 | Med | Control buttons are 40 px, under the 44 px used on the candidate's bar; header actions are 28 px; coverage rows 34 px; follow-up actions 28 px. | `LiveSessionControls.vue:34,53,68`, `Session.vue:626-631,865-867,876` |
| B-09 | Med | "Sentinel" and "Diagnostics" are first-level header buttons during a live interview and open raw JSON. They read as product features and crowd the header. | `Session.vue:626-627,945-953` |
| B-10 | Med | Chat is a centred modal that covers the video and transcript and must be closed to carry on; the candidate gets a side panel. It has no room for the keyboard on a phone: the modal is centred in the full viewport height and nothing tracks the visual viewport. | `Session.vue:910-921`, `AppModal.vue:38,44` |
| B-11 | Med | The private-notes box is the last item of the third column, under signals, follow-ups and coverage; on a one-column layout it is the last thing on the page. | `Session.vue:883-887` |
| B-12 | Med | Status reads as raw values: connection "Good / Fair / Poor / Ready / Offline", session status, participant role, criterion status and transcript source are printed from enums, some through `capitalize` or `replace('_',' ')`. | `Session.vue:152-158,614,624,685,820,836,879` |
| B-13 | Med | Hard-coded English: "Remote participant", "This device", "Interviewer", "End interview", "Sentinel", "Consent · {name}", "You", and every tooltip and screen-reader label on the control bar and the microphone badge. | `Session.vue:309-310,626,767,770,777,793,892,915`, `LiveSessionControls.vue:19,36,40,56,59,70,74`, `LiveParticipantTile.vue:53` |
| B-14 | Med | Right-to-left: `text-left` and `text-right` instead of logical alignment; the back chevron does not mirror, unlike Settings. | `Session.vue:609,673,876`, compare `src/pages/Settings.vue:566,575` |
| B-15 | Low | Type below 12 px in more than a dozen places (9.9 to 10.9 px) for status, source and hint lines. | `Session.vue:674,689,710,714,806,807,833,836,844,879`, `InterviewSignalFeed.vue:43,49,60,72` |
| B-16 | Low | Off-token colour: `text-red-300` on the muted glyph. | `LiveParticipantTile.vue:58` |
| B-17 | Low | The page's negative margin (32 px) exceeds the shell's top padding (24 px) from 1024 px, and its `4rem` allowance is less than the 76 px of top and status bars, so the page always overflows by a few pixels (**computed**; the overflow shows in the B-02 reproduction). | `Session.vue:606`, `AppLayout.vue:132` |
| B-18 | Low | Elapsed time has no reference to the planned length. | `Session.vue:160-167,616` |

### B.2 Interviewer and panelist: preparation, list, review

| ID | Grade | Finding | Evidence |
|---|---|---|---|
| B-19 | High | No device check before "Start interview": no preview, no level, and on phones no controls at all. | `Session.vue:735-742` |
| B-20 | High | On a phone "Start interview" is at the bottom of the longest page in the flow, after consent tiles and every criterion editor. | `Session.vue:664-746` |
| B-21 | High | The scorecard is a secondary 352 px card with 26 px selects and 12 px radio labels spaced 4 px apart; on a phone it sits under the 18-row summary. Criterion labels truncate with no way to read them in full. | `Review.vue:143-180` |
| B-22 | Med | After sending, the button reads "Sent" and stays active; there is no confirmation of what went, no time, and the state is lost on reload. | `Review.vue:27,57,177-179` |
| B-23 | Med | A panel seat has no home. Its back button leads to Settings → Organisations, which lists no seats; the interview list needs Instructor mode. | `Session.vue:608`, `Review.vue:118`, `src/router/index.ts:226-256` |
| B-24 | Med | The three list statistics and the four review statistics are decoration at phone width: stacked full-width cards ahead of the content. "Privacy posture" is a slogan in a stat slot. | `Index.vue:125-138`, `Review.vue:132-137` |
| B-25 | Med | Loading and not-found are one line of muted text with no way back; the list shows a blank area while loading. | `Session.vue:957`, `Review.vue:220`, `Index.vue:146-154` |
| B-26 | Med | Hard-coded English in the list: "Structured evidence-based interview", "Review", "Rejoin", "Open plan", the raw status badge and the default criteria. | `Index.vue:19,159,163,175` |
| B-27 | Med | Icon-only buttons are named by `title` alone: back (three places) and delete. | `Session.vue:608`, `Review.vue:118`, `Index.vue:165` |
| B-28 | Med | Review tabs are plain buttons with no tab roles or selected state. | `Review.vue:139-141` |
| B-29 | Low | Page titles differ from polished screens: 24 px semibold here, 30 px bold on Skills; Skills has a loading skeleton, these pages have none. | `Index.vue:117`, `src/pages/skills/Index.vue:134,148-159` |
| B-30 | Low | The preparation screen leads with privacy copy ("Consent before capture", four ready-check assurances) and has no line that says who, when and how long. | `Session.vue:666-676,728-734` |

### B.3 Candidate

| ID | Grade | Finding | Evidence |
|---|---|---|---|
| B-31 | High | The phone top bar cannot fit. Its fixed right group is about 229 px (191 px without the iOS audio button) and the left group about 129 px before the title; with both check chips the row needs about 568 px of a 358 px bar, so chips and buttons collide or clip (**computed**). | `src/pages/tutoring/Session.vue:505-670` |
| B-32 | High | The waiting room is a 576 px island on any window, with no preview, no level, no device controls on phones, and a 40 px primary button. Rule 2. | `CandidateRoom.vue:142,190-204` |
| B-33 | High | Interviews live three levels down in Settings. An accepted interview is a row inside a settings card; there is no interviews destination, no tab, and nothing on the home page. | `OrgRequests.vue:497-513`, `src/components/layout/MobileTabBar.vue:50-64` |
| B-34 | Med | Tutoring copy shown to a candidate: "Share the invite using the button above." (no such button in an interview), "Session Ended … Ask the host for a new session invite.", "You are not in this session", and "Tutoring preview" on the mini window. | `src/pages/tutoring/Session.vue:852-858,989-995,1008-1009`, `TutoringPiP.vue:120`, `src/locales/en/tutoring.json` |
| B-35 | Med | Video is cropped to 16:9 on the candidate's screen and letterboxed on the panel's. A portrait phone camera is cut to a middle strip for the candidate and shrunk to a narrow pillar for the panel. | `src/pages/tutoring/Session.vue:698,796,873,946`, `LiveParticipantTile.vue:33` |
| B-36 | Med | "Leave" appears twice (top bar and control bar); Chat and Captions sit in the top bar, out of thumb reach, while the bottom bar holds only three or four controls. | `src/pages/tutoring/Session.vue:629-669,1021-1133` |
| B-37 | Med | On a phone the shell keeps its top bar and tab bar during the call, and the page adds its own safe-area padding inside a shell that already applies the insets. On an iPhone that is at least 80 px of empty bands plus about 94 px of unrelated navigation (**computed**). | `src/pages/tutoring/Session.vue:502`, `AppLayout.vue:110,131`, `main.css:287-303` |
| B-38 | Med | Six dialogs are hand-built: no dialog role, no focus trap, no Escape. Two of them appear with no transition while the others fade. They do stand off the page (blurred scrim, `shadow-xl`). | `src/pages/tutoring/Session.vue:1256-1279,1290-1361,1375-1394,1408-1428,1442-1464,1475-1488` |
| B-39 | Med | Icon-only controls with no accessible name below 640 px, where the labels hide: back, chat, captions, top-bar leave, chat close, chat send. Others rely on `title`. | `src/pages/tutoring/Session.vue:507-515,629-669,1165-1172,1224-1232` |
| B-40 | Med | Top-bar targets are 28 to 30 px; chat close 24 px; chat send 36 px; mini-window buttons 28 px; integrity radios are 20 px rows. | `src/pages/tutoring/Session.vue:567-669,1166,1225`, `TutoringPiP.vue:148-170`, `CandidateRoom.vue:165-186` |
| B-41 | Med | Right-to-left: the chat drawer is anchored to the end edge but slides with a physical `translate-x-full`, so in Urdu it crosses the screen; `ml-6` indents; unmirrored back chevron. | `src/pages/tutoring/Session.vue:511,1155-1161`, `CandidateRoom.vue:169,176` |
| B-42 | Med | The invitation's time and note fields are plain 4 px-radius controls, unlike `.input`; the time is a select rather than visible choices; an answered request shows a raw status word. | `OrgRequests.vue:702-718,733` |
| B-43 | Med | The chat input has no keyboard handling on a phone: the drawer is full height, the input is at its bottom edge, and nothing follows the visual viewport. | `src/pages/tutoring/Session.vue:1161,1214-1233` |
| B-44 | Low | Off-token colours: level rings in `#22c55e`, `#f97316`, `#3b82f6`; `blue-400` speaker meters; `emerald-400`, `sky-400` and a fixed gradient in the mini window. | `src/pages/tutoring/Session.vue:733,831-842,968-979,1050,1111`, `TutoringPiP.vue:122,126,141` |
| B-45 | Low | Self and peer tiles use different radii (16 and 12 px) and different overlays; the mobile and desktop templates duplicate about 300 lines with small differences. | `src/pages/tutoring/Session.vue:690,789,865,939` |
| B-46 | Low | After the call the candidate lands on the waiting-room card again; there is no closing line about what happens next. | `src/pages/tutoring/Session.vue:287-293`, `src/utils/callKinds.ts:57-58` |

### B.4 Shared

| ID | Grade | Finding | Evidence |
|---|---|---|---|
| B-47 | High | The `interviews` catalog exists only for English, so every interviewer and panel label falls back to English in eight locales. | `src/locales/en/index.ts:23`, `src/locales/en/interviews.json` |
| B-48 | Med | The shared modal's card uses `--shadow-sm`; on a dimmed page, and most of all in dark mode, the dialog is separated by its border alone. The candidate's hand-built dialogs use `shadow-xl`, so the two roles see different dialog weights. Rule 3. | `AppModal.vue:44`, `main.css:93,173,682-687` |
| B-49 | Med | Radii and control sizes are mixed within one flow: 4, 6, 8, 12 and 16 px corners; 26, 28, 32, 40 and 44 px controls. | throughout; see B-08, B-21, B-40, B-42 |
| B-50 | Low | Motion: tokens are used throughout and the pulsing dot runs once by a global rule. No finding beyond B-38. Rule 1 and rule 5: no findings. | `main.css:211,1342` |

### B.5 Cloud console

| ID | Grade | Finding | Evidence |
|---|---|---|---|
| B-51 | High | The styled-input rule matches only `text`, `email`, `url` and `password` types, selects and text areas. Inputs with no `type`, `datetime-local` and `date` fall through to browser defaults: Role, all three proposed times, panelist names and the offer start date (**computed** from selectors; not viewed). | `alexandria-cloud/web/src/styles.css:1226-1239`, `InterviewInvite.vue:105,110,117`, `InterviewDetailView.vue:167,226` |
| B-52 | Med | The scorecard and panel tables sit directly in a card with no scrolling wrapper, so six panelists overflow the card at phone width. | `InterviewDetailView.vue:134-143,148-159` |
| B-53 | Med | The add-panelist row is a fixed three-column grid with no narrow rule. | `InterviewDetailView.vue:248` |
| B-54 | Med | The interview page is one column of full-width cards on a column up to 1600 px wide: facts lists and two-field forms stretch across the screen, and recording the outcome is five cards down. Rule 2. | `InterviewDetailView.vue:107-242`, `styles.css:552-557` |
| B-55 | Med | The invite form unfolds inline inside a card between unrelated sections of the person page; the scorecard comparison shows the recommendation below the grid rather than with each panelist's column. | `InterviewInvite.vue:103-129`, `InterviewDetailView.vue:146-163`, `CandidateDetailView.vue:71-72` |
| B-56 | Low | Raw values and loose copy: outcome printed as stored (`advance`, `hold`, `reject`); lower-case status labels; "Copy" is a 20 px button; the loading state is one 12 rem bar; inline styles in six places; both link notes say "desktop app". | `InterviewDetailView.vue:93,103,112,128,172,206,217,224`, `InterviewInvite.vue:92`, `alexandria-cloud/web/src/lib/hiring.ts:185-193`, `styles.css:1173-1178` |

## Part C: references

Pages were loaded on the research date unless marked. Quotes came through a summarising fetcher; check wording before quoting.

**Touch targets and sheets**

- Apple HIG, Buttons: a button needs a hit region of at least 44×44 pt. <https://developer.apple.com/design/human-interface-guidelines/buttons>. The Accessibility page lists 44×44 pt as the default control size on iOS and 28×28 pt as the minimum. <https://developer.apple.com/design/human-interface-guidelines/accessibility>
- Apple HIG, Sheets: detents are heights at which a sheet rests (medium is about half, large is full height, custom allowed); a grabber shows the sheet can be resized. <https://developer.apple.com/design/human-interface-guidelines/sheets>
- Apple HIG, Layout: respect the safe area so system UI and hardware do not obstruct content and controls. <https://developer.apple.com/design/human-interface-guidelines/layout>
- Apple HIG, Virtual keyboards: use the keyboard layout guide to keep important parts of the interface visible. <https://developer.apple.com/design/human-interface-guidelines/virtual-keyboards>
- Material 3, Bottom sheets: secondary content anchored to the bottom, in standard and modal types. Only the summary was readable; drag-handle guidance is **unverified**. <https://m3.material.io/components/bottom-sheets/overview>
- Android Accessibility Help: touch targets at least 48 dp wide and high. <https://support.google.com/accessibility/android/answer/7101858>
- Android, edge-to-edge and insets: handle system-bar, cutout and keyboard insets. <https://developer.android.com/develop/ui/views/layout/edge-to-edge>, <https://developer.android.com/develop/ui/views/layout/sw-keyboard>

**WCAG 2.2**

- 2.5.8 Target Size (Minimum), AA: 24×24 CSS px, with a spacing exception. <https://www.w3.org/WAI/WCAG22/Understanding/target-size-minimum.html>
- 2.5.5 Target Size (Enhanced), AAA: 44×44 CSS px. <https://www.w3.org/WAI/WCAG22/Understanding/target-size-enhanced.html>
- 1.4.11 Non-text Contrast, AA: 3:1 for components, their states and graphics. <https://www.w3.org/WAI/WCAG22/Understanding/non-text-contrast.html>
- 2.4.11 Focus Not Obscured (Minimum), AA: the focused control is not entirely hidden by author content; sticky bars and non-modal panels are the named cases. <https://www.w3.org/WAI/WCAG22/Understanding/focus-not-obscured-minimum.html>
- 2.4.7 Focus Visible and 4.1.2 Name, Role, Value (an icon button needs a programmatic name). <https://www.w3.org/WAI/WCAG22/Understanding/focus-visible.html>, <https://www.w3.org/WAI/WCAG22/Understanding/name-role-value.html>

**Device checks and the on-screen keyboard**

- MDN, `getUserMedia`: `NotAllowedError` (refused, or an insecure context), `NotFoundError` (no matching device), `NotReadableError` (granted, but the device could not be read). <https://developer.mozilla.org/en-US/docs/Web/API/MediaDevices/getUserMedia>
- web.dev, permissions best practices: never ask on load; explain first and prompt after the person acts. <https://web.dev/articles/permissions-best-practices>
- MDN, `env()` safe-area insets, the `viewport-fit` and `interactive-widget` viewport values, and `VisualViewport` (the keyboard can shrink the visual viewport without changing the layout viewport). <https://developer.mozilla.org/en-US/docs/Web/CSS/Reference/Values/env>, <https://developer.mozilla.org/en-US/docs/Web/HTML/Reference/Elements/meta/name/viewport>, <https://developer.mozilla.org/en-US/docs/Web/API/VisualViewport>

**How call products lay out a call (first-party help pages)**

- Google Meet: layouts are Auto, Tiled, Spotlight and Sidebar; in a two-person call the self view floats at the bottom corner and can be minimised (<https://support.google.com/meet/answer/9292748>). The bottom bar is always visible: microphone, camera, captions, present, more and hang up in the middle; people and chat at the right, opening a side panel (<https://support.google.com/meet/answer/10550593>). A "green room" self-check previews appearance and audio before joining (<https://support.google.com/meet/answer/10409699>).
- Zoom: speaker and gallery layouts, with a swipe between them on phones (<https://support.zoom.com/hc/en/article?id=zm_kb&sysparm_article=KB0063672>); the controls toolbar is at the bottom on desktop and mobile, and mobile shows Audio, Video, Chat, More and Leave (<https://support.zoom.com/hc/en/article?id=zm_kb&sysparm_article=KB0062674>); a video preview precedes joining (<https://support.zoom.com/hc/en/article?id=zm_kb&sysparm_article=KB0061118>).
- Greenhouse: the interview kit has Interview Prep, Job Details, Resume and Scorecard tabs, and the scorecard records feedback during and after the interview (<https://support.greenhouse.io/hc/en-us/articles/115002226826-Interviewer-guide-How-to-use-interview-kits>). A visibility option shows other scorecards "only after submitting their own" (<https://support.greenhouse.io/hc/en-us/articles/16187220652059-Scorecard-visibility-options>). The pages do not say the kit sits beside a video call.

## Part D: recommendation

All of this section is **proposal**.

### D.1 Direction

One call shell for both roles, and one lobby. The shell is a fixed-height, full-bleed surface with three regions: a slim status strip, a stage, and a bottom control bar. Everything else is a **panel**: one side panel on desktop, one bottom sheet on a phone. The role decides which panels exist. The candidate gets Chat; the interviewer gets Guide, Transcript, Notes, Chat and, on a panel seat, Signals. This removes the split between the two call screens, fixes B-01 to B-04 structurally, and matches the stage, bottom bar and side panel arrangement in the Meet and Zoom pages above.

### D.2 Target layouts

**Lobby (both roles).**

- Desktop: two columns filling the content area up to 1200 px. Left, 60%: a 16:9 preview tile (16 px radius) with a live microphone meter along its bottom edge and 44 px microphone and camera toggles overlaid; below it Camera, Microphone and Speaker selects in one row and a "Test sound" link. Right, 40%: a heading that says who and when ("{role} at {org}", date and time, planned length, the panel's names), one status line with a dot ("Waiting for the panel", "The panel is ready", "The candidate hasn't accepted yet"), the integrity or consent choices as a compact card, a full-width 44 px primary button ("Join interview" or "Start interview"), then the three privacy lines as muted text.
- Interviewer extras: a "Prepare" section under the two columns with the criteria and follow-up editor, the candidate's shared skills and integrity box. Consent becomes one row per participant with its three chips and an "Edit" action, not a tile grid.
- Refused permission: the preview tile becomes an explanation with the device's name for the setting, an "Open settings" action and "Join with audio only".
- Phone: the preview first at full width and 4:3 (about 390×293), the two toggles on it, a "Devices" row that opens a sheet; then the heading, status and choice card; the primary button in a bar pinned above the bottom inset so it is always in reach. The shell's tab bar is hidden (decision 3).

**In-call, interviewer.**

- Desktop, 1280 px and wider: a 44 px status strip (back, title, elapsed and planned time "12:34 / 45:00", connection pill, capture chips such as "Transcript on", and a "More" menu holding Devices, Diagnostics and Sentinel state). Stage at the left, never narrower than 480 px: in a two-person call the candidate fills the stage, letterboxed on black, with the self view as a 200×112 inset at the bottom end; with a panel, the candidate large and the panelists in a strip of 160×90 tiles. A 2 px success ring marks the speaker and a muted badge shows only when muted (both need per-person audio state from the backend). A 64 px control bar under the stage: Microphone, Camera, Share, Captions, a divider, Chat, Guide, a divider, End; 44 px targets. Right: one 400 px panel (resizable from 360 to 480 px) with tabs Guide, Transcript, Notes, Chat and Signals. Guide lists each criterion as a row: label, a three-state coverage control, the authored follow-ups, and the current suggestions under the criterion they belong to. Each tab scrolls inside the panel; the notes and chat inputs are pinned to the panel's bottom edge; Chat states its audience in its header ("Everyone in this call").
- Desktop, 1024 to 1279 px: the panel overlays the stage as a drawer from the end edge and is closed by default.
- Phone: no shell bars. A 40 px status strip (time, connection, one chip). The candidate fills the stage, cropped to portrait in a two-person call, with a 96×128 self view at the top end. A control bar pinned above the bottom inset with five 48 px controls: Microphone, Camera, Guide, Chat, End. Guide opens a bottom sheet with three detents: a 64 px peek showing the current criterion with previous and next, half height with the tabs, and full height for typing. With the keyboard up the sheet goes to full height and the input sits on the keyboard, driven by the visual viewport.
- Landscape phone and tablets: stage at 60%, the sheet becomes a 40% side panel.

**In-call, candidate.**

- Desktop: the same shell with no side panel by default. Status strip: "{role} at {org}", elapsed time, connection, and one "Checks on" chip that opens an explanation of the integrity and voice checks. Stage as above (panelists large, self inset). Control bar: Microphone, Camera, Share, Captions, Chat, a divider, Leave. Chat opens the 360 px side panel. Diagnostics moves to a "More" menu.
- Phone: status strip, stage, and a pinned control bar with Microphone, Camera, Captions, Chat and Leave at 48 px. Chat is a bottom sheet with half and full detents. One Leave, in the bar.
- Ended: a closing card in place of the stage: "The interview has ended", what was shared, and where the answer will appear.

**Scorecard.**

- Desktop: the review page opens on a Scorecard tab for a panel seat. Two panes: the scorecard at the left as the main surface, the evidence at the right (Transcript, Summary, Integrity, Notes as tabs, 400 px). Each criterion is a row with its full label, its coverage chip and a four-segment rating ("1 Weak", "2 Mixed", "3 Good", "4 Strong", 44 px tall, with "Not rated" as the cleared state). The recommendation is four large segments. Notes follow. A bar pinned to the bottom of the pane holds "Send to {org}"; after sending it reads "Sent at 14:02" with "Edit and send again".
- Phone: tabs Scorecard, Summary, Transcript, Privacy, with Scorecard first. Ratings are full-width four-segment rows; the send bar is pinned above the bottom inset.

**List and detail.**

- Interviewer, desktop: the list fills the width. A segmented control "Upcoming · In progress · Completed" replaces the stat cards; rows show title, candidate, time, status in words, coverage and one action. Panel seats appear in the same list with the organisation's badge (decision 2). Phone: 72 px rows, the same segments, "New interview" in the header.
- Candidate: an Interviews destination (decision 1) with the next interview as a hero row: organisation badge, role, a countdown ("Opens in 2 h"), then "Join interview". Invitations below as cards with the proposed times as a visible radio list, a note field using `.input`, and 44 px Accept and Decline. Offers follow in the same list. Settings → Organisations keeps the access and sharing controls.
- Cloud interview page: two columns from 1100 px. Main: Panel and a scorecard comparison whose header row carries each panelist's recommendation, then Integrity. A 352 px rail that stays in view: Invitation facts, the signed answer, Record the interview, Make an offer. At phone width the comparison becomes one card per panelist. The invite form becomes a dialog or its own page with styled fields and add or remove rows for times and panelists.

### D.3 Fix list

Effort: **S** up to a day, **M** two to four days, **L** a week or more.

| Order | Screen and role | Fix | Covers | Effort |
|---|---|---|---|---|
| 1 | In-call, interviewer | Make the workspace a fixed-height immersive route; give the stage a minimum height; stop the three-column clip | B-01, B-02, B-03, B-17 | S |
| 2 | In-call, both | Build the shared call shell: status strip, stage with self inset, one control bar, one panel or sheet | B-04, B-07, B-10, B-11, B-31, B-35, B-36, B-37, B-43, B-45 | L |
| 3 | Lobby, both | Shared lobby with preview, level meter, device controls on every platform, refused-permission state | B-19, B-20, B-30, B-32 | L |
| 4 | Scorecard, panelist | Scorecard-first review with segmented ratings and a real sent state | B-21, B-22, B-28 | M |
| 5 | All app screens | Translate the `interviews` catalog; move hard-coded strings and enum labels into it; interview copy for the candidate's call states | B-12, B-13, B-26, B-34, B-47 | M |
| 6 | In-call, both | Accessible names on every icon control; 44 px targets; logical alignment and a mirrored chevron and drawer | B-08, B-14, B-27, B-39, B-40, B-41 | M |
| 7 | In-call, both | Per-person audio state from the backend; speaking ring; honest mute badge | B-05, B-06 | M (backend) |
| 8 | Candidate | Interviews destination and redesigned invitation and offer cards | B-33, B-42, B-46 | M |
| 9 | Interviewer | List with segments, panel seats included, skeleton and not-found states | B-23, B-24, B-25, B-29 | M |
| 10 | Dialogs, both | Move the candidate's six dialogs to the shared modal; raise the modal's elevation | B-38, B-48 | S |
| 11 | In-call, interviewer | "More" menu for Devices, Diagnostics and Sentinel state; planned-length timer | B-09, B-18 | S |
| 12 | Cloud | Style every input type; table wrappers; narrow rule for the add row | B-51, B-52, B-53 | S |
| 13 | Cloud | Two-column interview page, comparison header, invite as a dialog | B-54, B-55, B-56 | M |
| 14 | All | Token clean-up: colours, radii, type floor of 12 px | B-15, B-16, B-44, B-49 | S |

Item 1 is worth shipping on its own before the larger work: it is a small change and it removes the three defects that make the panel's call screen unusable below 1024 px.

### D.4 Decisions for the owner

1. **Where the candidate's interviews live.** A new Interviews destination (and whether it earns a phone tab), a section on the home page, or the current place in Settings with a better card.
2. **Whether panel seats join the interview list**, and whether that list stays behind Instructor mode or opens to anyone holding a seat.
3. **Whether a call hides the shell** (top bar, tab bar, status bar) on phones, on desktop, or both. Hiding it gives the stage about 140 px more on a phone and removes navigation during a call; the mini window already covers leaving the page.
4. **Whether a panel seat is supported on phones.** The console tells panelists to use the desktop app; the code path runs on phones. Either design the phone seat as above or say plainly on a phone that the seat needs a computer.
5. **Two-person layout.** Candidate large with a self inset (proposed), or equal tiles as today.
6. **Ratings during the call.** Keep ratings on the review page only, or allow a quick 1 to 4 on each criterion in the Guide tab that pre-fills the scorecard.
7. **One call screen or two.** Merge the interviewer's and candidate's screens into one shell (proposed, large), or keep two and align them piece by piece.
8. **Who records each participant's choices on a panel seat.** Today the panelist records them for everyone on their own device before starting; the alternative is that each person answers on their own device in the lobby.
9. **Debug surfaces.** Whether Diagnostics and Sentinel state stay reachable in release builds, and for which role.
10. **Modal elevation.** Raising the shared modal's shadow changes every dialog in the app, not only these.
11. **Reschedule.** Whether the candidate can propose another time; today it is accept or decline.
12. **Cloud's invite form.** Dialog or its own page, and whether the console gets a schedule view of upcoming interviews.

## Limits of this research

- Nothing was viewed in the running app. Layout descriptions come from classes; "computed" widths assume the English strings and the default font.
- The two reproduced claims (B-01, B-02, and the widths in B-03) used a reduced copy of the layout classes in headless Chromium, with placeholder heights for the transcript and assistant content. WebKit, which the macOS and iOS apps use, was not checked.
- Dark mode was assessed from tokens, not from screenshots. Contrast ratios were not measured.
- Whether the interview list includes panel seats, and what the diagnostics view contains, were not traced.
