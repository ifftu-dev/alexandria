# Interviews visual pass

Status: draft
Updated: 2026-12-05
Triage: ready-for-agent
Repos: alexandria, alexandria-cloud

Every interview screen is redrawn around one shared call screen, one lobby and a scorecard-first review, for the interviewer, the panelist and the candidate, on desktop and on phones, with matching changes to the organisation's interview pages in Alexandria Cloud. Background: [interviews-visual-pass-research.md](interviews-visual-pass-research.md) (inventory, audit findings `B-01` to `B-56`, references and target layouts), [interview-assistant.md](interview-assistant.md), [sentinel.md](sentinel.md#candidate-integrity-check) and the [glossary](../GLOSSARY.md).

## Problem Statement

An interview held in Alexandria has three kinds of people in it: an interviewer running their own interview, a panelist on a panel seat for an organisation, and a candidate. They do not get the same call, and on a phone some of them barely get one.

- **The interviewer's call has no video on a phone.** Below a 1024-pixel window the video area has zero height, so every phone, a portrait tablet and a narrow desktop window show a control bar and a transcript but no people. On any window the page grows with the transcript, so the call controls scroll off the screen, and between 1024 and about 1232 pixels the third column is cut off.
- **Two different call screens.** The interviewer and the panel seat use one screen; the candidate uses the tutoring call screen. Tiles, controls, chat, dialogs and labels differ. The interviewer sees themself as large as the candidate; the candidate reads tutoring wording ("Share the invite using the button above", "Session Ended") in the middle of an interview and sees Leave twice.
- **The candidate's phone call does not fit.** Its top bar needs about 568 pixels of a 358-pixel row, the app's own top bar and tab bar stay on screen during the call, and chat and captions sit out of thumb reach.
- **Nobody can check their camera or microphone first.** There is no preview and no level meter for either role, phones get no device controls before joining, and a refused permission shows as a raw error.
- **The candidate's interviews are hidden in Settings.** Invitations, upcoming interviews and offers are cards inside Settings → Organisations. Nothing on Home points at an interview that starts in an hour. A candidate who can make none of the proposed times can only decline.
- **The scorecard, the panel's main job after a call, is a side card.** It is 352 pixels wide with 26-pixel selects and truncated criterion labels, it sits below an 18-row summary on a phone, and after sending it only says "Sent" until the page reloads.
- **Preparation buries the start.** On a phone "Start interview" is about 1,100 pixels down, after consent tiles and every criterion editor.
- **Words and languages.** The interviewer's and panelist's labels exist only in English, about 25 further strings are hard-coded, status values are printed raw ("not_covered"), and in a right-to-left locale the chat drawer slides across the screen from the wrong side.
- **Dialogs do not stand off the page.** The shared dialog is separated from a dimmed page by its border alone, most visibly in dark mode, and the candidate's call uses six hand-built dialogs with no focus handling.
- **Cloud's interview page wastes a wide screen and breaks on a narrow one.** One column of full-width cards on a column up to 1,600 pixels wide, recording the outcome five cards down, scorecard tables that overflow at phone width, several fields in the browser's default style, and wording that tells panelists to use "the desktop app".

## Solution

One call shell, one lobby, one place for a candidate's interviews, and a review that opens on the scorecard.

- **Call shell.** Every interview call, for every role, and every tutoring call is the same full-height surface: a slim status strip, a stage, and a control bar at the bottom that never leaves the screen. Everything else lives in one panel: a side panel on desktop, a bottom sheet on a phone. The role decides which panels exist.
- **Stage.** In a two-person call the other person fills the stage and you are a small inset. With three or more people it is a grid on desktop and one large speaker with a strip of others on a phone.
- **Lobby.** Both roles pass through the same lobby: a camera preview, a microphone meter, device choice on every platform, the choices this person has to make, and one large Join or Start button that is always in reach.
- **Consent.** Each person answers for themself on their own device. The interviewer sees everyone's status and waits for it.
- **During the call the panel marks, afterwards it rates.** In the call: the Guide with "Mark asked", coverage and private notes. After the call: a full-width scorecard that opens first and remembers that it was sent.
- **Candidate's Interviews page.** The next interview, invitations, offers and history in one page, reached from a Home card, the avatar menu and notifications. Slot choice gains "None of these work".
- **Cloud.** The interview page becomes two columns with the scorecard comparison as the main surface, the invite form becomes a tidy dialog, and the wording says "Alexandria app".
- **Everywhere.** Every string translated, right-to-left correct, 44-pixel targets, named icon buttons, one stronger dialog style for the whole app.

The first step ships alone: the interviewer and panel call shows video and keeps its controls on screen at every width.

## User Stories

Interviewer and panelist: finding and preparing

1. As an interviewer, I want my interview list to fill the window and group interviews as Upcoming, In progress and Completed, so that I find the one I need without reading statistics first.
2. As an interviewer on a phone, I want the list as compact rows with "New interview" in the header, so that the first interview is on the first screen.
3. As an interviewer, I want each row to say the title, candidate, time, status in plain words and one action, so that I know what pressing it will do.
4. As an interviewer, I want a loading skeleton and a "not found" state with a way back, so that I am never left on a blank page.
5. As a panelist, I want my panel seats listed on the Interviews page with the organisation's badge, so that a seat has a home I can return to.
6. As a panelist, I want the back button on a seat to return to where I came from, so that I do not land in Settings.
7. As a panelist on a phone, I want to open my join link and take my seat there, so that I do not need a computer to sit on a panel.
8. As an interviewer, I want the lobby to open with who, when and how long, so that I know I am in the right interview before anything else.
9. As an interviewer, I want the criteria and follow-up editor in a "Prepare" section below the lobby, so that preparing never pushes Start off the screen.
10. As a panelist, I want the organisation's brief, the candidate's shared skills and the integrity note in the lobby, so that I walk in informed.

Lobby, both roles

11. As an interviewer, I want to see my camera preview before I start, so that I know what the candidate will see.
12. As a candidate, I want to see my camera preview before I join, so that I can fix my framing and light first.
13. As any participant, I want a live microphone meter, so that I know I can be heard before I speak.
14. As any participant, I want to switch the microphone and camera on or off on the preview, so that I join the way I mean to.
15. As any participant on a phone, I want to choose my camera, microphone and speaker in a sheet, so that phones have the same control as desktops.
16. As any participant on desktop, I want Camera, Microphone and Speaker selects and a "Test sound" action, so that I can check the output too.
17. As any participant who refused a permission, I want a plain explanation with the name of the setting, an "Open settings" action and "Join with audio only", so that a refusal is not a dead end.
18. As a candidate, I want one status line ("Waiting for the panel", "The panel is ready for you"), so that I know whether to wait.
19. As a candidate, I want to turn on "Join when the panel opens the room", so that I do not have to watch the screen.
20. As a candidate, I want auto-join to use exactly the camera and microphone state I set in the lobby, so that nothing turns on by surprise.
21. As a candidate, I want the integrity-check choice as a compact card in the lobby with "Don't run it" as easy as "Run it", so that the choice is real.
22. As any participant on a phone, I want the Join or Start button pinned above the bottom edge, so that it is always under my thumb.
23. As an interviewer, I want Start to tell me why it is waiting ("Waiting for the candidate's choices"), so that I know what is holding the interview.

Consent

24. As a candidate, I want to give my own choices for transcript, integrity check, camera checks and voice checks on my own device, so that they are mine.
25. As a panelist, I want to give my own choices on my own device, so that nobody answers for me.
26. As an interviewer, I want one row per participant showing each choice as answered, declined or not answered yet, so that I can see who I am waiting for.
27. As an interviewer, I want a capability to stay off for a person until their own answer arrives, so that I never capture something they did not agree to.
28. As any participant, I want to change or withdraw a choice during the call from my own device, so that agreeing is not permanent.
29. As a participant in an in-person interview with no device of my own, I want to give my choices in a hand-over step on the interviewer's device that is recorded as such, so that an in-person interview still works.
30. As a candidate, I want one "Checks on" chip in the call that explains what is running, so that I can always see what I agreed to.

In the call: everyone

31. As an interviewer on a phone, I want to see the candidate's video, so that I can hold an interview from a phone at all.
32. As any participant, I want the control bar always on screen, so that I can always mute or leave.
33. As any participant in a two-person call, I want the other person large and myself as a small inset, so that the screen is about them.
34. As any participant in a call of three or more on desktop, I want a grid, so that I see everyone.
35. As any participant in a call of three or more on a phone, I want the current speaker large with the others in a strip, so that faces stay readable.
36. As any participant, I want a ring on whoever is speaking, so that I can follow a panel.
37. As any participant, I want a muted badge only on people who really are muted, so that the badge means something.
38. As any participant, I want a portrait phone camera shown whole and not cut to a strip, so that people look like themselves.
39. As any participant, I want one Leave or End control, in the bar, with a confirmation, so that I neither hunt for it nor press it by accident.
40. As any participant on a phone, I want the app's top bar and tab bar hidden during the call, so that the stage gets the screen.
41. As any participant on desktop, I want the sidebar to collapse when the call starts and return to how I had it afterwards, so that the stage gets the width.
42. As any participant, I want chat to open beside the video and never over it, so that I can read a message and keep watching.
43. As any participant, I want the chat header to say "Everyone in this call", so that I know who reads what I type.
44. As any participant on a phone, I want the message field to sit on the keyboard while I type, so that I can see what I am writing.
45. As any participant, I want a clear banner and "Rejoin call" when my connection drops, so that I can recover.
46. As any participant, I want the connection shown in words ("Good", "Unstable", "Reconnecting"), so that I can tell a bad line from a bad answer.
47. As any participant, I want to change camera, microphone or speaker during the call from a "More" menu, so that a dead headset does not end the interview.
48. As any participant who leaves the call page, I want the mini call window to use interview wording and comfortable buttons, so that it is clearly my interview.
49. As any participant, I want captions in the control bar, so that I can turn them on without searching.

In the call: interviewer and panelist

50. As an interviewer, I want a Guide panel listing each criterion with its coverage, its authored follow-ups and the current suggestions, so that the plan is one glance away.
51. As an interviewer, I want "Mark asked" on a question, so that the record shows what was covered.
52. As an interviewer, I want private notes with the field pinned at the bottom of the panel, so that I can type a note at any moment.
53. As an interviewer, I want the transcript as a panel tab that scrolls on its own, so that a long transcript never moves the video or the controls.
54. As a panelist, I want the live signals in their own tab with "Mark question asked" and "Live segment done", so that the interview signal feed is at hand and out of the way.
55. As an interviewer on a phone, I want the Guide as a bottom sheet that peeks with the current criterion and previous and next, so that I can follow the plan with the candidate still visible.
56. As an interviewer on a phone, I want the sheet at half height for tabs and full height for typing, so that one sheet serves reading and writing.
57. As an interviewer, I want elapsed time against the planned length ("12:34 / 45:00"), so that I can pace the interview.
58. As an interviewer, I want Devices, connection details and Sentinel state under "More", so that the strip shows only what I need during an interview.
59. As an interviewer, I want no rating controls during the call, so that I listen first and judge afterwards.
60. As a panelist on a window between 1024 and 1279 pixels, I want the panel as a drawer over the stage, closed by default, so that nothing is cut off.

In the call: candidate

61. As a candidate, I want the strip to read "{role} at {organisation}", so that I know which interview I am in.
62. As a candidate on a phone, I want Microphone, Camera, Captions, Chat and Leave as five large controls at the bottom, so that everything is in reach.
63. As a candidate, I want only interview wording, never tutoring wording, so that nothing reads like the wrong product.
64. As a candidate, I want a closing card when the interview ends that says it has ended, what I shared and where the answer will appear, so that I am not dropped back into a waiting room.
65. As a candidate, I want to see none of the panel's surfaces (guide, transcript, notes, coverage, scorecard, my evidence), so that the call is a conversation.

Tutoring calls

66. As a tutor, I want my tutoring call in the same shell with its invite, chat and captions where they were, so that nothing I rely on moves away.
67. As a learner in a tutoring call on a phone, I want the same pinned control bar and chat sheet, so that tutoring gets the same improvement.

After the call

68. As a panelist, I want the review to open on the scorecard at full width, so that the job I came to do is the first thing I see.
69. As a panelist, I want each criterion's full label, its coverage and a four-step rating I can tap ("1 Weak" to "4 Strong", clearable), so that rating is fast and readable.
70. As a panelist, I want the recommendation as four large choices, so that I cannot mis-tap it on a phone.
71. As a panelist, I want the transcript, summary, integrity result and my notes beside the scorecard on desktop and as tabs on a phone, so that I rate from evidence.
72. As a panelist, I want "Send to {organisation}" pinned at the bottom, so that it is in reach however long the scorecard is.
73. As a panelist, I want "Sent at 14:02" with "Edit and send again" to still be there after I reload or reopen the app, so that I know my scorecard arrived.
74. As an interviewer of my own interview, I want the review to open on the summary with no scorecard, so that I am not asked for something nobody receives.
75. As a keyboard user, I want the review tabs to be real tabs with a selected state, so that I can move through them.

Candidate: invitations and the Interviews page

76. As a candidate, I want an Interviews page, so that my interviews are not inside Settings.
77. As a candidate, I want a card on Home for my next interview with a countdown and "Join interview", so that I cannot miss it.
78. As a candidate, I want Interviews in the avatar menu, so that I can reach the page from anywhere.
79. As a candidate, I want an invitation notification to open the invitation and a room-opened notification to open the lobby, so that one tap takes me to the right place.
80. As a candidate, I want the proposed times as a visible list of choices, so that I compare them without opening a menu.
81. As a candidate, I want "None of these work" beside the times, with a note asking for others, so that I can say I am interested but unavailable.
82. As a candidate, I want my answered invitation in plain words ("You accepted Tuesday 14:00", "You asked for other times"), so that I can see what I sent.
83. As a candidate, I want offers and past interviews on the same page, so that the whole hiring thread is in one place.
84. As a candidate, I want Settings → Organisations to keep access and sharing controls and a link to Interviews, so that settings stay settings.

Cloud

85. As an organisation admin, I want the interview page in two columns, so that a wide screen is used.
86. As an organisation admin, I want the scorecard comparison as the main surface with each panelist's recommendation at the top of their column, so that I can compare the panel at a glance.
87. As an organisation admin, I want the invitation, the candidate's signed answer, recording the outcome and making an offer in a rail that stays in view, so that the next action is never five cards down.
88. As an organisation admin on a phone, I want one scorecard card per panelist, so that nothing overflows.
89. As an organisation admin, I want the invite form as a dialog with properly styled fields and add and remove rows for times and panelists, so that sending an invitation is tidy.
90. As an organisation admin, I want an invitation the candidate answered with "None of these work" to say so and show their note, so that I know to offer other times and not that I was turned down.
91. As an organisation admin, I want to start a new invitation from that interview with the role, criteria and panel filled in, so that proposing new times takes a minute.
92. As an organisation admin, I want outcomes and statuses in words ("Advance", "Hold"), so that the page does not show stored values.
93. As an organisation admin, I want the join-link note to say panelists open it in the Alexandria app, on a computer or a phone, so that I do not tell a panelist they need a computer.

Across all screens

94. As a person using a non-English locale, I want every interview label in my language, with the unreviewed-translation banner where a native speaker has not checked it, so that I am not switched to English mid-flow.
95. As a person reading right-to-left, I want the chat drawer to come from the correct side and the back arrow mirrored, so that the layout reads naturally.
96. As a person using dark mode, I want every interview screen and dialog to be legible and clearly layered, so that dark mode is not second-rate.
97. As a screen-reader user, I want every icon button to have a name and every dialog to be a real dialog, so that I can take part in a call.
98. As a keyboard user, I want every dialog to hold focus, close on Escape and return focus, so that I never lose my place.
99. As anyone on a phone, I want every control at least 44 pixels, so that I do not mis-tap during an interview.
100. As anyone using the app, I want every dialog to stand off the page with a visible shadow, border and scrim, so that I can tell what is in front.

## Implementation Decisions

Order and slices

- **Slice 1 ships alone.** The interviewer and panel call routes join the shell's full-height (immersive) routes, the workspace takes a fixed height, the stage gets a minimum height at every width, each column scrolls inside itself and nothing clips. No other change rides with it.
- The remaining slices follow the build order in Further Notes. Each slice is its own pull request and leaves both roles working.

Call shell

- One **call shell** component set replaces the interviewer's call workspace and the tutoring call screen's own layout. It has four regions: status strip, stage, control bar, and one panel host. The existing shared tile, controls and diagnostics components fold into it; the duplicated phone and desktop templates in the tutoring screen go.
- The shell is used for the call kinds tutoring, interview assistant, interview panel and interview candidate. Classroom and plugin calls keep their own screens and may adopt the shell later.
- A single **role-to-panels rule**, a pure function of call kind and seat, decides the panels and the control bar:

| Seat | Panels | Control bar |
|---|---|---|
| Interviewer (own interview) | Guide, Transcript, Notes, Chat, People | Microphone, Camera, Share, Captions, Chat, Guide, End |
| Panelist (panel seat) | Guide, Transcript, Notes, Chat, People, Signals | the same |
| Candidate | Chat, People | Microphone, Camera, Share, Captions, Chat, Leave |
| Tutoring | Chat, People, and the invite it has today for open tutoring | as today, in the shell's bar |

- Signals appears only when the candidate allowed voice checks. On a phone the bar holds five controls (interviewer: Microphone, Camera, Guide, Chat, End; candidate: Microphone, Camera, Captions, Chat, Leave); the rest move to "More". Share stays desktop-only.
- **Panel seats have no Invite control**; inviting belongs to open tutoring only, as the call-kind helper already states. **Chat's header reads "Everyone in this call"** for every role.
- **Diagnostics.** Raw connection diagnostics and the Sentinel state view sit under "More" for the interviewer and panelist. They are not offered to a candidate in release builds; the candidate's "Checks on" chip opens a plain explanation.
- **Panel host.** Desktop from 1280 pixels: one side panel, 400 pixels by default, resizable from 360 to 480, with tabs; each tab scrolls inside the panel and the notes and chat fields are pinned to its bottom edge. From 1024 to 1279 pixels the panel is a drawer from the inline-end edge, closed by default. On a phone it is a bottom sheet with three rests: a peek (the Guide's current criterion with previous and next), half height, and full height; with the on-screen keyboard up it goes to full height and the field follows the visual viewport. Landscape phones and tablets use a 60/40 stage and side panel.
- **Stage.** Two people: the other person fills the stage, self view is an inset at the inline end. Three or more: a grid on desktop; on a phone the current speaker is large with a strip of the others. Video is never cropped to a strip: a portrait source is shown whole. Self and peer tiles share one radius and one overlay style.
- **Per-person audio state.** Each device announces its microphone state and speaking activity over the call's existing encrypted room channel; the peer record gains those two fields. The muted badge shows only for a person whose device says muted; a ring marks the current speaker. Until a device has announced, no badge is drawn.
- **Status strip.** Back, title (candidate: "{role} at {organisation}"), elapsed time against the planned length where a plan has one, connection in words, capture chips, and "More". Status values are never printed from stored enums.
- **One Leave.** The only Leave or End control is in the control bar, with the existing confirmation.
- **App shell around a call.** On phones the app top bar and tab bar are hidden for the lobby and the call, and the call owns the safe-area insets once (the same rule the phone chrome spec sets for immersive routes). On desktop the top strip and status bar stay, and the sidebar collapses to its rail when a call starts and returns to the person's previous state when it ends.
- **Mini call window.** Wording comes from the call kind, never "Tutoring" for an interview; its buttons are 44 pixels on a phone.

Lobby

- One **lobby** replaces the interviewer's preparation screen and the candidate's waiting room. Desktop: two columns up to 1200 pixels (preview, toggles and device selects on one side; who, when, how long, status, choices and the primary button on the other). Phone: preview first, then the heading, status and choices, with the primary button pinned above the bottom inset.
- The preview starts only after the person acts on the lobby (never on page load), uses the existing device picker's choices on every platform including phones, and passes the chosen devices and on/off state into the call.
- Permission outcomes map to three states: refused (explanation, "Open settings", "Join with audio only"), no device found, and device busy.
- **Auto-join** is a per-interview switch in the candidate's lobby, off by default. When on, the lobby joins as soon as the panel opens the room, with the preview's current state. It needs the candidate's choices to be answered first.
- Interviewer extras sit in a "Prepare" section under the lobby: criteria and follow-up editor, shared skills, integrity note. Consent is one row per participant with status chips.

Consent

- **Each person's choices are accepted only from that person's own device.** A participant answers in their own lobby; the answer travels to the others over the encrypted room channel, signed by the sending device like the interview signal feed, and each host records it against the matching participant. The interviewer's and panelist's screens show status only.
- A capability for a participant stays off until their answer is recorded. Start is enabled once the interviewer's own choices are made. A remote participant's answers apply from the moment they arrive.
- A participant with no device of their own in the call (an in-person interview) answers in a hand-over step on the interviewer's device; the record stores where each choice was given.
- A participant can change a choice during the call from the "Checks on" chip or "More"; the change is sent and recorded the same way.
- This adds one message kind to the room channel and a provenance field to the stored consent. Because every device in a call must understand it, the change ships in one app release; pre-launch data needs no migration path.

Review and scorecard

- No rating control exists during a call. The Guide offers "Mark asked", the three-state coverage control and private notes.
- For a panel seat the review opens on a Scorecard tab: the scorecard is the main pane; Transcript, Summary, Integrity and Notes are the evidence pane (beside it on desktop, tabs on a phone). Ratings are four-segment rows with "not rated" as the cleared state, the recommendation is four large segments, the send bar is pinned.
- The app stores the last scorecard it sent and when, with the local session, so "Sent at …" and "Edit and send again" survive a reload and work offline. Sending again replaces the scorecard in Cloud, as it does today.
- A local interview's review has no scorecard and opens on Summary. Review tabs are real tabs.

Lists and the candidate's Interviews page

- The interviewer's list replaces its statistic cards with an Upcoming / In progress / Completed control, gains a skeleton and a not-found state, and stays in Instructor mode.
- A new **Interviews page** needs no Instructor mode. It shows the next interview as a hero row with a countdown and Join, then invitations, offers, panel seats held on this device, and history. A Home card (shown only when there is an invitation or an upcoming interview), an avatar-menu entry and the two interview notifications lead to it. It is not a phone tab.
- Settings → Organisations keeps access grants and sharing controls, the place to paste a panel link, and a link to the Interviews page.
- Invitation cards use the app's standard inputs, show proposed times as a radio list, and offer Accept, "None of these work" and Decline.
- **"None of these work"** is a decline that carries a machine-readable reason and a required note. The signed interview response gains an optional decline reason with the one value "no time works"; the app's and Cloud's copies of the wire structure and the format version change together. Cloud stores the answer as declined, shows "Asked for other times" with the note, and offers "Invite again" which opens the invite dialog with the role, criteria and panel carried over. A new invitation is a new interview record; nothing reopens the old one.

Shared

- **Dialog elevation** changes once in the shared modal and its tokens: an overlay-level shadow, a visible border and a stronger scrim, tuned separately for dark mode. Every dialog in the app inherits it. The candidate's six hand-built call dialogs move to the shared modal and so gain the dialog role, focus containment, Escape and the standard transition.
- **Strings.** Every interview and call-shell string lives in the locale catalogs; the hard-coded strings and enum labels move in; the interview and caption-consent exemptions leave the locale parity check; all eight non-English locales are filled by the existing machine-plus-review process and keep the unreviewed banner until checked. Consent wording is translated first. No label names an AI provider.
- **Right-to-left.** Logical alignment and insets throughout; drawers and sheets animate from their logical edge; back chevrons mirror.
- **Sizes and tokens.** Controls are 44 pixels or more on touch layouts (48 in the phone control bar); text is 12 pixels or more; colours, radii and durations come from the design tokens and [motion-design-spec.md](motion-design-spec.md). No zoom or pan button clusters appear anywhere.

Cloud

- The interview page is two columns from 1100 pixels: a main column (Panel, scorecard comparison with each panelist's recommendation in the header row, Integrity) and a 352-pixel rail that stays in view (Invitation, signed answer, Record the interview, Make an offer). Below that it is one column and the comparison becomes one card per panelist.
- The invite form is a dialog with add and remove rows for proposed times and panelists. The console's input style covers every input type the forms use, including date and date-time fields.
- Tables sit in scrolling wrappers; the add-panelist row has a narrow layout; outcomes and statuses are shown as words; the join-link notes say "Alexandria app"; the Cloud organisations guide changes its "desktop app" wording to match.

## Testing Decisions

A good test here drives what a person sees or what a command returns: a region's box on screen, a control's accessible name, a panel that exists or does not, a recorded choice. It does not assert class names, component structure or which composable was called.

- **Desktop UI suite (main seam).** Playwright over Chromium and WebKit with production components, as described in [desktop-ui-validation.md](desktop-ui-validation.md). A **new call fixture** supplies fake participants (names, placeholder video, microphone state, speaking state) and a fake room channel; it opens no camera, no microphone and no network. For interviewer, panelist, candidate and tutoring, at 390×844, 360×800, 1100×800 and 1440×900, in light and dark:
  - the stage has non-zero height and the control bar's box is fully inside the viewport, including with a long transcript;
  - the panels and control-bar buttons match the role-to-panels table; a panel seat has no Invite; a candidate has no Guide, Transcript, Notes or diagnostics entry;
  - the panel is a bottom sheet on phones, a drawer at 1100 and a side panel at 1440; chat never covers the stage on desktop;
  - two participants give a large tile and an inset; four give a grid on desktop and speaker-plus-strip on a phone;
  - in the right-to-left locale the drawer enters from the logical edge;
  - the chat header reads "Everyone in this call"; there is exactly one Leave or End;
  - the lobby's primary button is inside the viewport on a phone, and the three permission states render;
  - the review opens on the scorecard for a panel seat, and the sent state is still shown after a reload;
  - the shared dialog's shadow, border and scrim in both themes, extending the existing dialog checks.
  Prior art: `player-chapter-sheet.spec.ts` (phone sheet against desktop card by bounding box), `controls.spec.ts` and `confirm-dialog.spec.ts` (dialog focus, Escape, scrim), `skill-atlas.spec.ts` (phone sheet, both themes).
- **Vitest.** The role-to-panels rule as a table test beside `callKinds.test.ts`; stage layout choice beside `videoGrid.test.ts`; the interview page tests `Session.test.ts`, `CandidateRoom.test.ts` and `Review.test.ts` are extended (auto-join, own-device choices, scorecard-first, sent state) and keep their existing cases green; `LiveSessionControls.test.ts` moves with the control bar.
- **Rust command tests** (in-memory database plus migrations, in the style of `transcript_requires_active_participant_consent`): a choice is recorded only for the participant whose device sent it; a capability stays off until that participant's choice exists; a withdrawn choice stops further capture; provenance is stored; the signed response for "None of these work" verifies and a response with an unknown reason is refused; the sent scorecard is stored and returned.
- **Cloud HTTP integration tests** (the existing suite against Postgres, beside `hiring.rs` and `interview_panel.rs`): a decline with the "no time works" reason is stored as declined with its reason and note, is returned to the console, and requires the note; an ordinary decline is unchanged. The console's `InterviewInvite.test.ts` is extended for the dialog and its rows.
- **Locale checks.** The parity check passes with the interview exemptions removed, and the raw-text check finds no hard-coded interview strings.
- **Manual device checklist, not automated.** Real camera and microphone preview, the level meter, switching devices mid-call, a refused system permission, the on-screen keyboard over the chat sheet, safe areas, and a two-device call on a poor connection. Automation never starts a live room.

## Out of Scope

- True rescheduling: a candidate proposing times, or an organisation changing the times of an existing invitation.
- Ratings, scores or scorecard entry during a call.
- Recording audio or video, and any change to what is transcribed or stored.
- A host admitting people from a waiting room.
- A dedicated screen-share layout; a shared screen still takes its owner's tile.
- An Interviews tab in the phone tab bar; the tab set is unchanged.
- Classroom and plugin calls adopting the call shell.
- Any machine-written text in hiring (interview kits, scorecard summaries); that belongs to the small-models work.
- A schedule view of upcoming interviews in Cloud, and a control for removing a panelist in the console.
- Changes to Sentinel signals, the integrity check's content or the interview signal feed's content. Only where they are shown changes.

## Further Notes

- **Build order** (from the research fix list; S is up to a day, M two to four days, L a week or more):
  1. Call height, stage minimum and column clipping for the interviewer and panel call (S; `B-01`, `B-02`, `B-03`, `B-17`). Ships alone.
  2. Shared call shell with role-to-panels rule (L; `B-04`, `B-07`, `B-10`, `B-11`, `B-31`, `B-35`, `B-36`, `B-37`, `B-43`, `B-45`).
  3. Shared lobby and own-device consent (L; `B-19`, `B-20`, `B-30`, `B-32`).
  4. Scorecard-first review with a stored sent state (M; `B-21`, `B-22`, `B-28`).
  5. Strings, translations and interview wording (M; `B-12`, `B-13`, `B-26`, `B-34`, `B-47`).
  6. Accessible names, target sizes, right-to-left (M; `B-08`, `B-14`, `B-27`, `B-39`, `B-40`, `B-41`).
  7. Per-person audio state (M; `B-05`, `B-06`).
  8. Candidate's Interviews page, invitation cards, "None of these work", closing card (M; `B-33`, `B-42`, `B-46`).
  9. Interviewer list, panel seats' home, loading and not-found states (M; `B-23`, `B-24`, `B-25`, `B-29`).
  10. Shared modal elevation and moving the hand-built dialogs (S; `B-38`, `B-48`).
  11. "More" menu and planned-length timer (S; `B-09`, `B-18`).
  12. Cloud input styles, table wrappers, narrow rows (S; `B-51`, `B-52`, `B-53`).
  13. Cloud two-column page, comparison header, invite dialog, wording (M; `B-54`, `B-55`, `B-56`).
  14. Token clean-up (S; `B-15`, `B-16`, `B-44`, `B-49`).
- Steps 3 and 8 change what travels between devices or to Cloud (the consent message, the decline reason). Everything else is presentation.
- The research measured layouts from stylesheets and reproduced two claims in headless Chromium; nothing was checked in WebKit or on a device. Slice 1 should confirm the zero-height stage in the desktop UI suite before fixing it, so the test is seen to fail first.
- When a slice lands, [interview-assistant.md](interview-assistant.md) (user flow, routes, shared live-session UI, consent), [sentinel.md](sentinel.md), the database schema guide and Cloud's organisations guide need matching edits.
- Mocks for the interviewer, panel, candidate, scorecard and Cloud layouts were reviewed with the owner on 2026-12-05; the target layouts in part D of the research note are their written form.

## Tickets

| Ticket | Repos | Title |
|---|---|---|
| [01](interviews-visual-pass/01-call-fits-the-window.md) | alexandria | The interviewer and panel call fits the window |
| [02](interviews-visual-pass/02-call-shell-interviewer-and-panel.md) | alexandria | The call shell and the role-to-panels rule, for the interviewer and the panel seat |
| [03](interviews-visual-pass/03-call-shell-on-phones.md) | alexandria | The call shell on phones: bottom sheet, pinned bar and no app chrome |
| [04](interviews-visual-pass/04-candidate-and-tutoring-calls-in-the-shell.md) | alexandria | The candidate's and the tutoring call in the shell |
| [05](interviews-visual-pass/05-per-person-audio-state.md) | alexandria | Per-person microphone and speaking state |
| [06](interviews-visual-pass/06-shared-lobby.md) | alexandria | One lobby for the interviewer, the panel seat and the candidate |
| [07](interviews-visual-pass/07-own-device-consent.md) | alexandria | Each person gives their own choices on their own device |
| [08](interviews-visual-pass/08-scorecard-first-review.md) | alexandria | The review opens on the scorecard and remembers that it was sent |
| [09](interviews-visual-pass/09-no-time-works-decline.md) | both | "None of these work" on the wire and in Cloud's store |
| [10](interviews-visual-pass/10-candidate-interviews-page.md) | alexandria | The candidate's Interviews page, invitation cards and the ways in |
| [11](interviews-visual-pass/11-interviewer-list.md) | alexandria | The interviewer's list: segments, rows and a loading state |
| [12](interviews-visual-pass/12-dialog-elevation.md) | alexandria | Every dialog stands off the page |
| [13](interviews-visual-pass/13-cloud-interview-page-and-invite-dialog.md) | alexandria-cloud | Cloud: the interview page in two columns, the invite dialog and styled fields |
| [14](interviews-visual-pass/14-translations-right-to-left-and-sweep.md) | alexandria | Translations, right-to-left and the cross-screen sweep |
| [15](interviews-visual-pass/15-device-pass.md) | alexandria | Real-device pass with a live call |
