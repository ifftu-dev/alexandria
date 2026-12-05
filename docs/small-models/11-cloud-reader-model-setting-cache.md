# Job-description reading: the model as a setting, and a cached catalogue

Triage: done
Type: task
Repos: alexandria-cloud
Part of: docs/small-models-spec.md
Blocked by: docs/small-models/09-cloud-reader-stub-deadlines-results.md

Spec: (b) Job-description reading in Cloud → Same pipeline, Model, Prompt caching, Self-hosting; Testing Decisions → Cloud HTTP integration tests (self-hosted-only, stored reading names its model); User Stories 40, 43, 47, 48.

## What to build

- The hosted model is a deployment setting. Its default stays the current model; this ticket changes no default.
- Instructions and the skill catalogue form a stable prefix, marked for provider caching on the hosted backend; the job description comes after it. The prefix bytes depend only on the active taxonomy. The self-hosted backend gets no cache marker and nothing else extra.
- Each stored reading keeps the model that produced it (`jd_extractions.model`), shown to the operator.
- With the self-hosted-only setting on, the hosted reader stays unreachable whatever hosted model is configured.
- Schema-constrained extraction, quote validation, demotion of unsupported requirements, the optional decision check and human acceptance are unchanged.
- Propose the doc edit for the new setting in the self-hosting guide and deployment doc.

## Acceptance criteria

- [x] Unit tests on the request builders: the hosted request carries the cache marker on the instructions-and-catalogue prefix and not on the document; two requests under one taxonomy have byte-identical prefixes; a taxonomy change changes the prefix; the self-hosted request has no marker.
- [x] Backend resolution tests: the hosted model setting is used when set and the current model otherwise; self-hosted-only with no base URL resolves to not configured with any hosted model set.
- [x] HTTP integration test (stub server): the stored reading names the stub's model; the extraction-binding cases in `tests/learning_contract.rs` pass unchanged.
- [x] fmt and clippy pass.

## Pointers

- `src/llm/mod.rs` (`Backend`, `Resolution::from_env_values`, `ANTHROPIC_MODEL`), `src/llm/jd.rs` (`extract_raw`), `migrations/0008_jd_extraction.sql`; `docs/self-hosting-the-model.md`.

## Notes

- 2026-12-05: ticket written with the spec.

### 2026-12-06 — Model setting and cached catalogue

Cloud commit `e632930` on `t3/cloud-small-models-ticket-11`, with Cloud `feat/small-models` (ticket 10, `d3a4625`) merged at `4cdf911`.

- Setting: `ALEXANDRIA_LLM_HOSTED_MODEL` names the hosted model. It is trimmed, and an unset or blank value falls back to the current `ANTHROPIC_MODEL`. The default is unchanged. The setting applies only to the hosted backend. With `ALEXANDRIA_LLM_SELF_HOSTED_ONLY` set and no base URL, the reader resolves to not configured whatever hosted model is named.
- Cache: one request builder (`Prompt::request_body`) makes both backends' bodies. On the hosted backend, the instructions and the skill catalogue form one system block marked `cache_control: {type: ephemeral}`. The job description follows as the user message. The prefix bytes depend only on the instructions and the active taxonomy. The self-hosted request gets no marker and keeps its plain shape: instructions as the system message, catalogue then document in the user message. Ticket 10's meter already stores the provider's cache-read count as `cached_input_tokens`.
- Stored model: `jd_extractions.model` already records the model the backend reports, or the configured model when none is reported. The console now shows "Read by <model>" on each draft before it is accepted. An operator can see each stored reading's model in `jd_extractions.model` and per attempt in ticket 10's `jd_reading_usage` view. No new operator screen was built; "shown to the operator" was read as these.
- Merge: ticket 10's metering (`structured_measured`, `extract_measured`, `ModelReport`) now takes the ticket 11 `Prompt`. The backend helpers take the prebuilt body. No migration was added.
- Unchanged: schema-constrained extraction, quote validation, demotion, the optional decision check and human acceptance. `tests/learning_contract.rs` has no changes.

Test evidence:
- Request builders: `hosted_readings_cache_the_instructions_and_catalogue_up_to_the_document`. It covers the marker on the prefix only, exactly one marker, byte-identical prefixes for two documents under one taxonomy, a changed prefix after a taxonomy change, and the document outside the prefix. `self_hosted_readings_keep_the_plain_chat_request` checks the exact body with no marker.
- Resolution: `hosted_model_setting_applies_only_to_the_hosted_reader` covers unset and blank (current model), a set value, self-hosted-only without a base URL (not configured), and self-hosted-only with a base URL (self-hosted model).
- HTTP against the stub: `jd_reader` checks that the stored `jd_extractions.model` is the stub's reported model. The unconfigured case also sets a hosted model.
- Console: a `JdExtractor` case shows the model before acceptance.

Checks at `4cdf911`:
- `cargo fmt --check`: pass.
- `cargo clippy --all-targets -- -D warnings`: pass.
- Full `cargo test --no-fail-fast` with `CI=1` on fresh PostgreSQL 18.7 and 19.0 databases: 745 passed and 0 failed on each, including `learning_contract`, the 8 `jd_reader` tests and both rate-limit tests.
- Console `vue-tsc -b --noEmit`: pass. `vitest`: 179 passed.
- `scripts/check-docs.sh`, `scripts/check-vendor.py` and `scripts/check-commit-messages.sh feat/small-models HEAD`: pass.
- Visual check against a fixture API, in light and dark, at 390 px phone width and 1280 px desktop:
  - The "Read by" line wraps a long model id inside the card at phone width, with no horizontal scroll.
  - Ticket 10's "Job-description readings this month" section renders legibly in light and dark at both widths.
  - That section is a plain heading and figure below the plan card. It has no progress bar like the seat and verification meters.

Doc proposal (not made): add `ALEXANDRIA_LLM_HOSTED_MODEL` (hosted only, default unchanged, ignored under self-hosted-only) and the cached-prefix behaviour to `docs/self-hosting-the-model.md` and `docs/deployment.md`.
