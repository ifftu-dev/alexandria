# Studio drafts, first kind: summary with key terms

Triage: done
Type: task
Repos: alexandria
Part of: docs/small-models-spec.md

Spec: (d) Studio drafts → When and with what, Structured output, Review, Result; Shared → Provenance label, Content-hash cache, What may leave, Age rules are unchanged, Attempt gate is unchanged; Testing Decisions → Rust tests in the app, Desktop UI suite (Studio draft review panel); User Stories 31, 33 to 38.

## What to build

The tracer bullet for author drafts, end to end with one kind.

- While editing a lesson, the author can ask for a draft summary with key terms. The request uses the author's own connection, hosted or on their own machine or network, and is made only on request; before a hosted call the author sees its destination.
- Structured output: `alexandria-ai` adapters ask the provider to enforce the draft's output schema where they can, and every reply is validated locally. A reply that fails validation is discarded and the lesson is untouched.
- The draft goes through Studio's existing review-and-apply step with Keep, Edit and Discard. Machine-made text carries a reviewed flag, the same idea as the unreviewed-translation flag on locales, shown as "Machine-made · review" until the author keeps or edits it. A course with unreviewed machine-made content cannot be published.
- Kept drafts are ordinary course content: they travel with the course and need no model on the learner's device.
- Drafts are keyed by the hash of their input plus the model, inside one profile.
- No draft request is ever made for a learner. Age rules and the attempt gate (`Surface::StudioRun`) apply as for Studio runs.
- The draft payload has one building function with a test pinning its fields. Add its row to the task table (ticket 01) if it has merged.

## Acceptance criteria

- [x] Adapter tests: the schema is sent to providers that support enforcing it and not to the others; a reply that breaks the schema is rejected locally either way.
- [x] Command-boundary tests (in-memory database, a stub connection): a malformed reply leaves the lesson byte-identical; Keep and Edit store the content as reviewed; Discard stores nothing; publishing refuses a course with unreviewed machine-made content; a repeated request with the same input and model reuses the stored draft.
- [x] Under 13 no hosted draft request is made; 13 to 17 follows guardian approval; during an attempt the request is refused.
- [x] Payload pin test for the draft request.
- [x] Desktop UI suite (course-editor fixtures): the review panel with its machine-made label and Keep, Edit and Discard, by mouse and by keyboard, light and dark, desktop and phone width. New strings go into all nine locale catalogues.
- [x] fmt, clippy, `cargo test`, `vue-tsc -b --noEmit`, `npm run check:tauri-commands` pass.

## Pointers

- `crates/alexandria-studio/src/store.rs` (`apply_run`, `validate_output`), `src-tauri/src/commands/studio.rs`, `src/components/composer/StudioRunPanel.vue`; `src/locales/meta.ts` (`reviewed`).
- `crates/alexandria-ai/src/` adapters; `tests/desktop-ui/courseEditorBackend.ts`.

## Notes

- 2026-12-05: ticket written with the spec.
- 2026-12-06: built on `feat/small-models-18`.
  - **Adapters** (`alexandria-ai`): `ChatRequest.output_schema: Option<OutputSchema>`. The OpenAI-compatible adapter sends it as a strict `response_format` JSON schema; the Anthropic adapter as `output_config.format`; the Responses plan route never sends it (that route takes a fixed field set). Whatever a provider promised, every reply is validated locally (`DraftKind::validate`).
  - **Drafts** (`alexandria-studio::drafts`, host gates in `src-tauri/src/studio_drafts.rs`): a draft is a `StudioRun` with `draft: Some(DraftMeta { kind, reviewed, edited })`, stored with the other runs, so there is no new table and no migration. Its id is the hash of the kind, the payload, and the connection id, endpoint and model, so the same lesson text and model reuse the stored draft. Lifecycle: `prepared` (destination and payload shown, nothing sent), then `review` (a valid reply) or `failed` (reply discarded, lesson untouched), then `applied` via `keep` (Keep or Edit; reviewed). `discard` deletes it; `store::undo_run` undoes a kept one. `store::apply_run` refuses draft runs. Publishing refuses while any draft for the course is in `review` (`drafts::unreviewed`, error code `unreviewed_drafts`). Preparing a course for local enrolment is not publishing and is allowed. Every phase asks `no_attempt_in_progress(Surface::StudioRun)`; prepare and send ask `may_use`. Drafts are only made for the course's author.
  - **Payload**: `drafts::summary_payload(lesson_title, lesson_text)` is the one builder; its test pins the two fields. Ticket 01 has not merged, so there is no task-table row yet. Add `studio_draft_summary` (tier: local or cheap, key: author, fields: `lesson_title`, `lesson_text`) when it does.
  - **Kept summary**: written at the end of the lesson as Markdown (`## Summary`, then `### Key terms` as a `- **term**: definition` list), under headings the author's UI language supplies (`DraftLabels`), so it travels with the course as ordinary text.
  - **Commands**: `studio_prepare_draft`, `studio_send_draft`, `studio_keep_draft`, `studio_discard_draft`, `studio_list_drafts`.
  - **Interface for tickets 19 and 20.** Backend: add a `DraftKind` variant (`model.rs`), then give it `instructions()`, `schema()` (strict: all properties required, `additionalProperties: false`), `validate()` (local, canonicalises) and `apply()` (where kept content lands; a quiz or hint ladder will need its own target instead of appending to the lesson), plus its own payload builder and the match arm in `drafts::prepare`. Frontend: `components/composer/drafts/StudioDraftPanel.vue` takes `draft: StudioDocument<StudioRun>` and `draftDirty?: boolean`, and emits `changed(draft | null)`, `applied()` and `close()`. It owns the machine-made label, the state line, the destination for prepared or failed drafts, and Keep, Edit, Discard and Undo. It renders a per-kind body chosen by `draft.kind`: add a `Draft<Kind>Body.vue` with props `value` and `editing` and emit `update:value`, as `DraftSummaryBody.vue` does. `StudioDraftSetup.vue` (props `courseId`, `elementId`, `kind`) picks the connection, shows the destination and asks. Composer shows the selected lesson's open draft and adds the publish blocker.
  - **Deviation**: unreviewed machine-made text never enters the lesson. It waits as a draft in `review`, and "a course with unreviewed machine-made content" means a course with such a draft. A draft request sends no course brief or sources, only the lesson title and text.
  - **Tests** (all pass): `cargo test -p alexandria-ai` (schema sent for compatible and Anthropic, not the plan route); `cargo test -p alexandria-studio --lib drafts` (5: payload pin, validation, strict schema, rendering); `cargo test -p alexandria-node --lib studio_drafts unreviewed` (13 command-boundary tests plus the publish refusal); `npx playwright test tests/desktop-ui/studio-draft-review.spec.ts` (10 tests × Chromium and WebKit: light and dark at 1280, 390 and 360 px, keyboard Edit, Escape, Keep edits and Discard, the publish blocker, a malformed reply); the course-editor package spec still passes.

