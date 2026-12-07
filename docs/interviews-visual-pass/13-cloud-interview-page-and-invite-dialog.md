# Cloud: the interview page in two columns, the invite dialog and styled fields

Triage: done
Type: task
Repos: alexandria-cloud
Part of: docs/interviews-visual-pass-spec.md
Blocked by: docs/interviews-visual-pass/09-no-time-works-decline.md

Spec: Implementation Decisions → Cloud; Lists and the candidate's Interviews page (Cloud's side of "None of these work"); Further Notes (build order steps 12 and 13); Testing Decisions → Cloud HTTP integration tests (the console's `InterviewInvite.test.ts`).

## What to build

All in Cloud's web console (`web/src/`). Steps 12 and 13 of the build order share the same files, so they are one ticket.

- **Fields.** The console's input style covers every input type the forms use, including inputs with no `type`, `date` and `datetime-local`.
- **Interview page** (`InterviewDetailView.vue`). From 1100 pixels two columns: a main column (Panel, the scorecard comparison with each panelist's recommendation in the header row, Integrity) and a 352-pixel rail that stays in view (Invitation, the signed answer, Record the interview, Make an offer). Below 1100 pixels one column, and the comparison becomes one card per panelist. Tables sit in scrolling wrappers; the add-panelist row has a narrow layout.
- **Invite dialog** (`InterviewInvite.vue`). The inline form becomes a dialog with add and remove rows for proposed times and panelists (keeping today's limits), styled fields and the join links shown once afterwards.
- **"None of these work".** An interview the candidate declined with ticket 09's reason reads "Asked for other times" with their note, not as turned down, and offers "Invite again", which opens the invite dialog with the role, criteria and panel carried over and creates a new interview record.
- **Words.** Outcomes and statuses are shown as words ("Advance", "Hold"), never stored values. The join-link notes say panelists open the link in the Alexandria app, on a computer or a phone.
- Propose the matching wording edit to Cloud's organisations guide ("desktop app") and wait for the owner's go-ahead.

## Acceptance criteria

- [x] `InterviewInvite.test.ts`: the form opens as a dialog; times and panelists can be added and removed up to the limits; the body sent matches what the rows hold; the link note says "Alexandria app".
- [x] `InterviewDetailView.test.ts`: each panelist's recommendation appears with their column; outcomes and statuses render as words; a "no time works" decline shows "Asked for other times" and the note; "Invite again" opens the dialog with role, criteria and panel filled; an ordinary decline reads as before.
- [x] `hiring.test.ts`: the status and outcome labels for every stored value.
- [x] Every input the invite and offer forms use matches the console's input style in light and dark (a test or a style rule covering each type).
- [x] The console's `vue-tsc -b --noEmit` and tests pass; Cloud's `cargo fmt --check`, `cargo clippy -- -D warnings` and HTTP integration suite still pass.

## Notes

2026-12-06. Built in Cloud's console on `feat/interviews-visual-pass-13`: Cloud `f2e6fc5` feat(console): interview page in two columns with an invite dialog, `da7c94f` fix(console): lead the interview rail with the answer; tidy narrow layouts. No Rust or API changes.

- **Fields.** The shared input rule in `web/src/styles.css` now also covers inputs with no `type`, `date`, `datetime-local` and `time`. A `styled-fields` marker comment sits on the rule, and a test helper (`web/src/testing/styledFields.ts`) reads its selector and checks every field the invite dialog, the record form, the add-panelist row and the offer form render. The rule also reaches the other type-less inputs in the console (person page, pilot pages, Talent's skill filter). Search and number inputs were left alone because their screens style them separately.
- **Interview page.** From a 1100-pixel viewport: a main column (Panel, Scorecards, Integrity check) and a 22rem (352-pixel) sticky rail. Each panelist's name and recommendation head their column in the comparison. Below 1100 pixels there is one column and one scorecard card per panelist. The panel and comparison tables scroll inside their cards. The add-panelist row stacks below 600 pixels. Copy buttons are full size ("Copy link"), the inline styles are gone and the loading state shows the page outline.
- **Invite dialog.** `InterviewInvite.vue` opens in `WorkspaceDialog`. It has rows you can add and remove for proposed times (1 to 3, as the form allowed before) and panelists (1 to 6), a sticky Cancel / Send footer, and the join links shown once in the same dialog afterwards. A `draft` prop starts the form from an earlier interview (`reinviteDraft` in `lib/hiring.ts`), and `bare` gives just the button.
- **"None of these work".** When `declineReason` is `no_time_works`, the status pill reads "Asked for other times" (wait tone) on the page and in the Interviews list. The answer card shows `declineNote` and offers "Invite again", which posts a new interview carrying over the role, message, mode, meeting link, criteria, panel, integrity-check choice and cited run, but no times. An ordinary decline reads as before.
- **Words.** Statuses are sentence case ("Awaiting answer", "Interview recorded"). Outcomes read Advance / Hold / Do not proceed (`OUTCOMES`, `outcomeLabel`), and the record form's select uses the same words. Both join-link notes say "in the Alexandria app, on a computer or a phone".

Deviations: when the candidate has answered, the signed answer leads the rail, above the Invitation. That keeps "Invite again" and the record form near the top instead of below the six-row invitation facts. Sending from the dialog closes it when no links come back (as before, it opens the new interview). The proposed-times limit stays at the form's three, though the server accepts up to eight.

Test evidence (red, then green): `hiring.test.ts` failed on the lowercase labels and the missing `askedForOtherTimes`/`outcomeLabel`. `InterviewInvite.test.ts` failed on the dialog, rows, draft and styled-field cases (the style check listed `input[no type]`, `input[datetime-local]`). `InterviewDetailView.test.ts` failed on the column headers, cards, decline and Invite-again cases. All passed after.

Checks: console `npx vue-tsc -b --noEmit` passed, and `npx vitest run` passed 182 tests in 23 files. Cloud `cargo fmt --check` and `cargo clippy --all-targets -- -D warnings` passed. `cargo test --no-fail-fast` against a fresh PostgreSQL 19 container passed 729 with 2 ignored. An earlier fail-fast run hit the timing-dependent `ratelimit` failures that ticket 09 recorded, plus `guessing_record_store_credentials_is_cut_off`. They passed on the re-run, and this ticket touches no Rust. `scripts/check-docs.sh` passed. Screenshots at viewport size, light and dark, at 1440×900, 1100×800, 390×844 and 360×800 (accepted with three scorecards, asked for other times with the dialog open and after sending, and recorded) showed no horizontal page overflow. Not run: PostgreSQL 18, and `console-walkthrough.mjs` against a live server (its labels "Invite to interview", "Proposed time 1", "Panelist 1 name" and "Send invitation" are unchanged).

Proposed, awaiting owner go-ahead (not made): in Cloud `docs/organisations.md` (around "the panel joins from the desktop app"), say the panel joins from the Alexandria app on a computer or a phone, and mention "Asked for other times" with "Invite again". Make the same wording change in the doc comments in Cloud `src/interview_panel.rs` (lines 5 and 111, "Alexandria desktop app").
