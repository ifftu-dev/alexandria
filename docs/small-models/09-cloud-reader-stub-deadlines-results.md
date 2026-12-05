# Job-description reading: stub model server, deadlines and defined results

Triage: done
Type: task
Repos: alexandria-cloud
Part of: docs/small-models-spec.md

Spec: (b) Job-description reading in Cloud → Deadlines, Defined results, Self-hosting (deadlines apply to a self-hosted server); Testing Decisions → Cloud HTTP integration tests; User Stories 41, 45, 50.

## What to build

- A stub model server binary, beside `mock-idp`, that speaks the OpenAI-compatible chat surface Cloud already supports and can be told per request to answer with a fixed extraction, stall, refuse, or return a malformed or schema-breaking reply. It reports a configurable model name and token counts.
- Every model call has a connection deadline and a total deadline, both deployment settings with defaults; each organisation has a limit on reading calls in flight, and a request over it gets Cloud's existing rate-limit response without touching the model. Inference is never retried automatically.
- One stable result per case, each with a code in the response body, an HTTP status, and console copy in the job-description reader that keeps the manual role form available:
  - `not_configured`: "Job-description reading isn't set up here. You can still create the role by hand."
  - `model_unavailable` (unreachable or timed out): "The reader didn't answer in time. Try again, or create the role by hand."
  - `model_refused`: "The reader couldn't read this description. You can create the role by hand."
  - `reply_invalid` (failed the schema): "The reader's answer couldn't be used. Try again, or create the role by hand."
  - The fifth case, allowance reached, comes with ticket 10.
- Propose, do not make, the doc edit that lists the same cases in the same words on Cloud's contract page and in the self-hosting guide.

## Acceptance criteria

- [x] HTTP integration tests (Postgres, stub server as the configured backend): a stalled reply ends at the total deadline with `model_unavailable`; each defined result returns its code and status; a second organisation's reading proceeds while the first is at its in-flight limit.
- [x] The stub is told how many times it was called: no case makes more than one model call per reading.
- [x] Console unit test (`JdExtractor`): each code shows its copy and the manual role form stays reachable.
- [x] `tests/route_authorisation.rs` still passes; fmt, clippy and `vue-tsc -b --noEmit` pass.

## Pointers

- `src/llm/mod.rs` (`Llm`, `LlmError`), `src/llm/jd.rs`, `src/http/talent.rs` (`extract_from_text`), `src/ratelimit.rs`, `src/bin/mock-idp.rs`.
- `web/src/components/JdExtractor.vue`, `web/src/components/ManualRole.vue`; `tests/learning_contract.rs` for extraction binding.

## Notes

- 2026-12-05: ticket written with the spec. Lands before any model change.

### 2026-12-05 — Reader integration

Cloud commits `1827e39` and `03dfa37` added the console fallback and bounded reader calls. The defaults are 5 seconds to connect, 90 seconds total and two concurrent reads per organisation per server process. An over-limit request gets HTTP 429 before the reader calls the backend. A reading makes at most one backend call. Manual role entry stays available after each reader error, for pasted and uploaded descriptions.

Before the corpus merge, the implementer ran the full Cloud suite against PostgreSQL 18 and 19. Each run passed 732 tests. After merging ticket 12 into the reader at `8971a5d`, the implementer reran the corpus fixtures, reader HTTP and route authorisation tests, formatting, Clippy, docs, vendor and commit-subject checks. The reader tests used the stub. No live inference ran and the default model stayed the same.

At the integrated Cloud head, all five reader HTTP tests and both route authorisation tests passed on fresh PostgreSQL 18.7 and 19.0 databases. All 14 corpus unit tests and both split tests passed. Offline corpus statistics matched the ticket 12 record on both splits.

The integrated console passed `vue-tsc -b --noEmit` and all 175 tests. The npm high-severity audit gate passed with six moderate findings. Both dependency lockfiles match the Cloud base. The Rust dependency audit still reports the nine existing Wasmtime advisories.
