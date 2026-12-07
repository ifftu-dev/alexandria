# The candidate's Interviews page, invitation cards and the ways in

Triage: done
Type: task
Repos: alexandria
Part of: docs/interviews-visual-pass-spec.md
Blocked by: docs/interviews-visual-pass/09-no-time-works-decline.md

Spec: Implementation Decisions → Lists and the candidate's Interviews page (all but the interviewer's list); Further Notes (build order step 8); Testing Decisions → Vitest, Desktop UI suite.

## What to build

- **Interviews page.** A new page that needs no Instructor mode, on its own route distinct from the interviewer's `/interviews` list. It shows the next interview as a hero row (organisation badge, role, a countdown such as "Opens in 2 h", "Join interview" when the room is open), then invitations, offers, panel seats held on this device (with the organisation's badge, opening the seat's lobby), and history. It is not a phone tab.
- **Invitation cards.** Built from the app's standard inputs; proposed times as a visible radio list; Accept, "None of these work" (a required note asking for other times, sent with ticket 09's reason) and Decline. An answered invitation reads in plain words ("You accepted Tuesday 14:00", "You asked for other times"), never a raw status.
- **Offers** keep their Accept and Decline, restyled to match.
- **Ways in.** A Home card shown only when there is an invitation or an upcoming interview, with a countdown and "Join interview"; an Interviews entry in the avatar menu; the `interview_invited` notification opens the invitation on the page and `interview_room_opened` opens the lobby.
- **Settings → Organisations** keeps access grants, sharing controls and the place to paste a panel link, and gains a link to the Interviews page; the interview and offer cards leave it.
- Panel seats come from the local sessions that carry a panel link; check whether the existing interview list command already returns them and add a command only if not.
- New strings into the English catalogs; targets 44 pixels; dark mode and right-to-left correct.
- Propose matching edits to interview-assistant.md (user flow, routes) and wait for the owner's go-ahead.

## Acceptance criteria

- [x] Vitest for the page: the hero row shows the next interview with its countdown and Join only when the room is open; invitations, offers, panel seats and history render from backend data; an empty state when there is nothing.
- [x] Vitest for the invitation card: times are a radio list; "None of these work" cannot be sent without a note and sends the decline with the reason and the note; answered invitations read in words.
- [x] Vitest: the Home card is absent with no invitation or upcoming interview and present otherwise; `useNotifications.test.ts` routes the two interview notifications to the invitation and to the lobby.
- [x] Vitest: Settings → Organisations no longer lists invitations or offers and links to the Interviews page.
- [x] Desktop UI, light and dark, at 390×844 and 1440×900: the page has no horizontal scroll, the hero's Join is inside the viewport on a phone, and the avatar menu's Interviews entry opens the page.
- [x] `vue-tsc -b --noEmit`, `npm test`, `npm run test:desktop-ui` and, if a command was added, `npm run check:tauri-commands` with the Rust checks pass.

## Notes

### 2026-12-06

Built:

- **Interviews page** `/my-interviews` (route `candidate-interviews`, `pages/interviews/Mine.vue`, no Instructor mode, not a phone tab). Hero row for the next accepted interview (organisation mark, role, time, countdown "Opens in 2 h", "Join interview" once the room is open, which opens `/interview-room/:id`), more upcoming interviews under it, then invitations, offers, panel seats and history. Skeleton on first load, empty state, problem lines. `?invite=<id>` / `?offer=<id>` ring and scroll to that card.
- **Invitation card** (`components/interviews/InvitationCard.vue`): times as a radio list (44 px rows), `AppTextarea` note, Accept / "None of these work" / Decline. "None of these work" opens a required note; "Ask for other times" stays disabled until the note is non-blank and sends `hiring_interview_respond` with `decision: 'decline'`, `declineReason: 'no_time_works'` and the note (ticket 09's command argument). Answered invitations read "You accepted {time}", "You asked for other times", "You declined". **Offer card** restyled the same way.
- **Shared state** `composables/useCandidateInterviews.ts` (module singleton) and pure rules in `utils/candidateInterviews.ts` (upcoming, join window, countdown, answer words).
- **Ways in:** Home card (`components/interviews/HomeInterviewCard.vue`, only with an invitation or an interview ahead, countdown and Join); "Interviews" in the avatar menu; notifications: the backend now records `interview_invited` rows (and taps) with `/my-interviews?invite=<id>` and `offer_sent` with `/my-interviews?offer=<id>`. Cloud's wire route is unchanged (`/settings/organisations`) and pushes are still held to it; only the local destination changed (`notifications::cloud_destination`). `interview_room_opened` already opened the lobby (`/interview-room/:id`).
- **Settings → Organisations** links to the page; `OrgRequests` keeps access and assessment requests only (its interview, offer, upcoming and history parts and their catalog keys went, in all locales).
- **Panel seats:** `interview_list` returns no panel information, so a new command `interview_panel_seats` (`commands/interview_panel.rs`) lists unexpired local sessions with a panel link (organisation, title, status, scorecard-sent time).

Deviations and decisions:

- "Room open" is the existing join window (15 minutes before the chosen time to 3 hours after), not a Cloud call per render; the lobby keeps checking for the panel's ticket as before.
- The hero, panel seats and history show an organisation mark (initial and name) rather than `OrgBadge`, since those rows hold no domain proof; invitation and offer cards keep `OrgBadge`.
- Offer notifications follow invitations to the page because offers left Settings.
- Page strings are under `interviews.candidate.*` (English only, covered by the `interviews.` pending prefix for ticket 14). The new `nav.userMenu.interviews` and `organisations.settings.interviews*` keys are written in all nine locales.

Test evidence: `InvitationCard.test.ts`, `Mine.test.ts` and `HomeInterviewCard.test.ts` failed first (no component), the Settings link and OrgRequests tests failed before the change, and the Rust `held_panel_seats_are_listed_with_their_organisation_and_own_interviews_are_not` failed to compile before the command existed. `invitations_and_offers_open_on_the_candidate_interviews_page` covers the notification destinations; `cloud_pull` and `push_tests` expectations moved with it.

Checks: `npm test` (158 files, 1254 tests), `npx vue-tsc -b --noEmit`, `npm run check:tauri-commands`, `npm run i18n:parity`, `npm run i18n:no-raw-text`, `bash scripts/check-docs.sh`, `DESKTOP_UI_PORT=5517 npx playwright test tests/desktop-ui/candidate-interviews.spec.ts motion.spec.ts motion-step4.spec.ts notification-links.spec.ts` (88 passed, Chromium and WebKit, light and dark, 390×844 and 1440×900, plus Urdu right-to-left), `cargo fmt --check`, `cargo test -p alexandria-node --lib --features personhood-lab,dev-seeding -- interview_panel notifications::` and Clippy without the video crates (Homebrew ffmpeg 9.1). The iOS `cargo check` was not run: no iOS-gated code changed.

Proposed, awaiting owner go-ahead (not made): in `docs/interview-assistant.md`, add `/my-interviews` to the routes table, and in "The candidate" say invitations are answered on the Interviews page (Home card, avatar menu, notifications) with "None of these work", and that upcoming interviews show there; in "Opening the link" note that panel seats are listed on the Interviews page. `docs/deeplink/README.md` line about pasting under Settings → Organisations stays true.
