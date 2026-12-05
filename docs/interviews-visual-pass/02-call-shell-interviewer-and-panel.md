# The call shell and the role-to-panels rule, for the interviewer and the panel seat

Triage: done
Type: task
Repos: alexandria
Part of: docs/interviews-visual-pass-spec.md
Blocked by: docs/interviews-visual-pass/01-call-fits-the-window.md

Spec: Implementation Decisions → Call shell (all but the phone sheet, the phone control bar and the app shell on phones); Further Notes (build order steps 2 and 11); Testing Decisions → Desktop UI suite, Vitest.

## What to build

The interviewer's and the panel seat's call move into one **call shell** component set with four regions: status strip, stage, control bar, panel host. The shared tile, controls and diagnostics components fold into it. This ticket builds the shell for desktop widths and moves only these two seats into it; the phone layout is ticket 03, the candidate and tutoring calls are ticket 04.

- **Role-to-panels rule.** A pure function of call kind and seat that returns the panels, the desktop control bar and the five-control phone bar for all four seats in the spec's table (interviewer, panelist, candidate, tutoring), so later tickets only consume it. Signals appears only when the candidate allowed voice checks. A panel seat has no Invite; Share is desktop-only.
- **Panels.** The three columns' contents become panels: Guide (each criterion with its three-state coverage control, its authored follow-ups and the current suggestions under it, "Mark asked"), Transcript (scrolls on its own), Notes (field pinned to the panel's bottom edge), Chat (replaces the chat dialog, header "Everyone in this call", field pinned), People, and Signals for a panel seat ("Mark question asked", "Live segment done"). No rating control anywhere in the call.
- **Panel host on desktop.** From 1280 pixels one side panel with tabs, 400 pixels by default, resizable from 360 to 480; each tab scrolls inside the panel. From 1024 to 1279 pixels a drawer from the inline-end edge, closed by default. Chat never covers the stage. Below 1024 pixels, keep ticket 01's guarantee (stage and control bar in view) with a simple stacked fallback until ticket 03 lands.
- **Stage.** A pure layout choice beside `videoGrid.ts`: two people, the other person fills the stage and self view is an inset at the inline end; three or more, a grid on desktop and the current speaker large with a strip of the others on a phone (the first remote participant counts as the speaker until ticket 05 supplies speaking state). A portrait source is shown whole, never cropped to a strip. Self and peer tiles share one radius and one overlay style.
- **Status strip.** Back (to the previous page, falling back to the call kind's home), title, elapsed time against the planned length where the plan has one ("12:34 / 45:00", from the plan's `duration_minutes`), connection in words ("Good", "Unstable", "Reconnecting"), capture chips, and **More** holding Devices, connection details and Sentinel state. No status is printed from a stored enum.
- **One End.** The only End control is in the control bar, with the existing confirmation. The dropped-call banner keeps "Rejoin call".
- **Desktop app shell.** The sidebar collapses to its rail when a call starts and returns to the person's previous state when it ends.
- New strings go into the English catalogs (translations are ticket 14). Controls are 44 pixels or more; colours, radii and durations come from the design tokens.
- Propose matching edits to interview-assistant.md (shared live-session UI) and wait for the owner's go-ahead.

## Acceptance criteria

- [x] Vitest: a table test for the role-to-panels rule beside `callKinds.test.ts` covers all four seats, Signals with and without voice checks, no Invite on a panel seat, and the phone bar's five controls per seat.
- [x] Vitest: the stage layout choice beside `videoGrid.test.ts` gives large-plus-inset for two, a grid for four on desktop and speaker-plus-strip for four on a phone.
- [x] `LiveSessionControls.test.ts` moves with the control bar and stays green; `Session.test.ts` keeps its existing cases green.
- [x] Desktop UI (call fixture), interviewer and panel seat, light and dark, at 1100×800 and 1440×900: panels and control-bar buttons match the rule; the panel is a drawer, closed by default, at 1100 and a side panel at 1440; opening Chat leaves the stage's box uncovered at 1440; there is exactly one End; no Invite button on a panel seat; the chat header reads "Everyone in this call".
- [x] Desktop UI: two participants give one large tile and an inset; four give a grid; with a long transcript and long notes the control bar stays inside the viewport and the notes field stays at the panel's bottom edge.
- [x] Desktop UI: ticket 01's stage and control-bar checks still pass at 390×844 and 360×800.
- [x] Desktop UI: More holds Devices, connection details and Sentinel state; the strip shows elapsed and planned time when the plan has a length.
- [x] Desktop UI: the sidebar is collapsed during the call and restored to its earlier state afterwards.
- [x] `vue-tsc -b --noEmit`, `npm test` and `npm run test:desktop-ui` pass.

## Notes

- 2026-12-05 — `13d3c9bd` adds the call shell for the interviewer and panel seat. The side panel resizes between 360 and 480 pixels. At narrow desktop widths Guide opens over the stage, Chat opens alongside it, and both leave the control bar accessible. Ending the fixture interview restores the saved sidebar preference.
- The four-seat rule and stage-layout tests failed before implementation. The first browser test found four controls where the interviewer needed seven. A later fixture found the Guide drawer extending 60 pixels into the control bar. All 104 interview-call checks passed in Chromium and WebKit on the implementation commit, including the drawer boundary, long notes and transcript, sidebar restoration and the two phone sizes.
- The shell expects an explicit `consent_voice` choice on the candidate record. It hides Signals when the choice is absent, declined or revoked. The fixture covers a candidate who allowed voice checks. The current host bundle omits the choice, so the production Signals tab depends on the own-device consent work in ticket 07. Confirm the field name when that work lands.
- `npx vue-tsc -b --noEmit`, `npm run check:tauri-commands`, `npm run i18n:parity`, `npm run i18n:no-raw-text` and `bash scripts/check-docs.sh` passed. `VITEST_MAX_WORKERS=2 npm test -- --testTimeout=30000` passed all 1,237 tests. An earlier concurrent run had timeouts and used the old session-test setup.
- The full gate `DESKTOP_UI_PORT=5372 npm run test:desktop-ui -- --workers=2 --max-failures=1 --retries=1` exited successfully with 975 passes, four skips and one Chromium settings-motion test that passed on retry. The 104 call checks passed separately without retries. All calls and media in the fixtures were simulated.
- The proposed edit to the shared live-session section of [Interview assistant](../interview-assistant.md) covers the desktop panels, More, the two-person stage and the End confirmation. It awaits owner approval.
