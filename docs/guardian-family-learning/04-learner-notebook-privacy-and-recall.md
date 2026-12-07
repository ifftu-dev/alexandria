# Learner private notebook, recall questions, selective sharing, and pre-assessment disclosure

Status: implemented
Updated: 2026-12-06
Triage: done
Repos: alexandria
Part of: ../guardian-family-learning-spec.md
Blocked by: 01-per-recipient-guardian-protocol.md

## Work

Give every learner a clear, predictable notebook inside their own profile where they can save private recall questions, choose how to share selected work with specific adults, see concrete disclosure previews before answering an assessment, inspect who receives updates with read-aloud support, and pause any linked adult independently.

- Add Rust commands, domain types, and composable support for private **"Ask me again"** saved recall questions (save a question linked to a lesson/element, revisit later to recall aloud, reopen the lesson, keep or retire privately). Guarantee saved questions never appear in guardian payloads, sync tables, notifications, or adult recommendations.
- Build the Learner Notebook UI (accessible only inside the learner's own profile, never reachable from `/guardian`):
  - **"Ask me again"** recall queue with lesson link and keep/retire actions.
  - **"Show my work"** selective sharing flow: pick one item (drawing, note, or prior private attempt), optionally choose `"Let me try first"` or `"Work it out with me"` or add words, select exact named adults, preview the exact payload each recipient will receive, and send (leaving zero trace for unselected adults).
  - **Learner activity responses**: choose `"Come back later"`, `"Ask for help"`, or `"I'm done for today"` (optional reason) with an inline preview of what the named adult will see before confirming.
  - **"Who can see this?"** transparency panel (and updated `GuardianPanel.vue`): label ongoing recipients as `"linked adult"`, show a concrete example of what each adult sees vs what stays private, offer Web Speech read-aloud for younger learners, display accurate local-access wording (`"This stays in your notebook. It won't be sent to your guardian."` on adult-managed profiles; `"Only you can open this"` only when the learner's own unlock enforces sole local access), and provide per-adult **Pause / Resume** controls with notice preview and private optional reason.
- Update `src/pages/learn/AssessmentRunner.vue` to show a concrete pre-assessment disclosure preview (named recipients + example outcome/feedback they will see) before the learner submits their first answer, locking that attempt's audience via the Ticket 01 disclosure command while keeping personal practice and retries private.
- Update all 9 locale catalogs, regenerate `tauri-commands.ts` and `i18n/keys.d.ts`, and satisfy `i18n:parity` and `i18n:no-raw-text`.

## Tests

- Rust unit tests confirming saved recall questions and private pause reasons never leak into guardian payloads or adult suggestions, and pre-assessment disclosure locks per attempt.
- Vitest tests for the learner notebook, `"Show my work"` preview/recipient selection, `"Who can see this?"` copy accuracy (adult-managed vs self-managed unlock), read-aloud button, pause notice preview, and `AssessmentRunner` pre-attempt disclosure gate.

## Notes

2026-12-06 — Closed after verifying the learner profile and lesson entry points, private recall, named-recipient previews, per-adult pause and resume, and the audience gate before the first quiz or assessment answer. The implementer reported 51 passing guardian Rust unit tests, five passing guardian end-to-end tests, and 716 passing Vitest tests. Type checking, i18n checks, Clippy, and the 320 px browser check also passed in that run.

When ticket 02 merges, verify that opening a received drawing in the adult’s child notebook displays the same grid the learner previewed. The learner preview and the adult evidence view use the drawing title and six-row summary from the selected share.
