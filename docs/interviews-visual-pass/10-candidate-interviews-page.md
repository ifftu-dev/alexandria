# The candidate's Interviews page, invitation cards and the ways in

Triage: ready-for-agent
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

- [ ] Vitest for the page: the hero row shows the next interview with its countdown and Join only when the room is open; invitations, offers, panel seats and history render from backend data; an empty state when there is nothing.
- [ ] Vitest for the invitation card: times are a radio list; "None of these work" cannot be sent without a note and sends the decline with the reason and the note; answered invitations read in words.
- [ ] Vitest: the Home card is absent with no invitation or upcoming interview and present otherwise; `useNotifications.test.ts` routes the two interview notifications to the invitation and to the lobby.
- [ ] Vitest: Settings → Organisations no longer lists invitations or offers and links to the Interviews page.
- [ ] Desktop UI, light and dark, at 390×844 and 1440×900: the page has no horizontal scroll, the hero's Join is inside the viewport on a phone, and the avatar menu's Interviews entry opens the page.
- [ ] `vue-tsc -b --noEmit`, `npm test`, `npm run test:desktop-ui` and, if a command was added, `npm run check:tauri-commands` with the Rust checks pass.
