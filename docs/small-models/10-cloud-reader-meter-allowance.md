# Job-description reading: meter and monthly allowance

Triage: done
Type: task
Repos: alexandria-cloud
Part of: docs/small-models-spec.md
Blocked by: docs/small-models/09-cloud-reader-stub-deadlines-results.md

Spec: (b) Job-description reading in Cloud → Meter, Cap, Defined results (allowance reached), Self-hosting (meter and cap apply to a self-hosted server); Testing Decisions → Cloud HTTP integration tests; User Stories 42, 45, 46, 50.

## What to build

- Each reading attempt that reaches the model writes one usage record with its own usage kind: organisation, model, input, cached and output token counts as the backend reports them, and outcome. Counts only: no document text, keys or candidate identities. The records are append-only by grant, like `metered_events`, and invoices do not read them.
- Read cached-input counts from both backends where reported; a backend that reports none records none, never an invented zero.
- A monthly allowance per organisation: a deployment default plus a per-organisation override that only the operator can set. It is enforced from the stored records, so it holds across server instances and restarts. A reading over the allowance gets the fifth defined result, `allowance_reached`: "Your organisation has used this month's job-description reading allowance. You can still create the role by hand." The model is not called.
- Organisation admins see this month's use against the allowance in the console.
- Propose the doc edit adding the usage kind, the allowance setting and `allowance_reached` to Cloud's billing and contract docs.

## Acceptance criteria

- [x] HTTP integration tests: one usage record per reading, for success and for each failure outcome, with counts and the model name and no document text (the stored row is checked for the source text); the allowance holds across two server instances sharing one database; a reading over it returns `allowance_reached` and the stub records no call.
- [x] The record cannot be updated or deleted by the request role (no UPDATE or DELETE grant, as for `metered_events`); invoice tests are unchanged.
- [x] A self-hosted backend (the stub) is metered and capped the same way.
- [x] Console test: admins see use against the allowance; other roles do not.
- [x] fmt, clippy, migrations and `vue-tsc -b --noEmit` pass.

## Pointers

- `migrations/0011_billing.sql`, `migrations/0026_metered_events_are_append_only.sql`, `src/billing.rs`, `src/invoice.rs`, `src/llm/mod.rs` (`Usage`); `tests/subscriptions.rs`, `tests/invoice.rs`; `web/src/views/BillingView.vue`.

## Notes

- 2026-12-05: ticket written with the spec. The allowance's unit (tokens or readings) is the implementer's choice; record it here and in the doc proposal.

### 2026-12-06 — Meter and allowance

Cloud commit `2d2bd9e` on `t3/small-models-ticket-10`, with the integration tip merged at `d3a4625`.

- Unit: readings. The allowance counts readings admitted to the model, failed and unconfirmed ones included. The deployment default comes from `ALEXANDRIA_LLM_MONTHLY_READINGS_PER_ORG`. It is 100 when unset, and 0 when the value is not a whole number. The operator sets a per-organisation override with `provision org reading-allowance --org <uuid> --monthly <count|default>`; the request role has no write grant on it. Months are UTC calendar months.
- Records: migration `0071_jd_reading_usage.sql`. Admission writes an attempt row (`jd_reading_attempts`, with the requested model) and commits before the model call. The call's result writes one row (`jd_reading_results`: reported model, input, cached and output counts as the backend reports them, outcome). The `jd_reading_usage` view joins them with the usage kind `job_description_reading`. An attempt with no result shows as `unconfirmed`, for example after a lost connection or an aborted request. The request role has SELECT and INSERT only on both tables. No document text, keys or candidate identities are stored, and invoices do not read these tables. Cached input is read from `cache_read_input_tokens` (Messages) and `prompt_tokens_details.cached_tokens` (chat completions). A count the backend leaves out is stored as null, never as 0.
- Enforcement: admission takes a per-organisation advisory lock and counts this month's attempts with a READ COMMITTED statement, whatever the session default. Over the allowance, the endpoint returns HTTP 429 `allowance_reached` with the ticket's copy, and the model is not called. The console shows the same copy and keeps the manual form available.
- Console: `/api/billing` returns `readingUsage` (`used`, `allowance`) to admins only and `null` to other roles. The Plan and usage page shows it as its own section. Two existing lines on that page changed because readings are not invoiced or audited per person: the lede no longer says that everything below is auditable down to the person, and the invoices subtitle says "One per closed period with billable activity."
- Deviation: each reading has two append-only rows and a view, not one row. The attempt row must commit before the call so the cap holds across replicas and restarts.

Test evidence: the `tests/jd_reader.rs` HTTP suite against the stub has 8 tests. It covers one record per reading for success, `model_refused`, `reply_invalid` (malformed and schema-breaking replies) and `model_unavailable` (deadline). The stored rows are checked for the source text. A partial usage report stores null and 0 correctly, and reader use adds no `metered_events` rows. Two server instances racing for the last slot get one admission and one `allowance_reached`, with REPEATABLE READ forced as the session default. The cap still holds after a restart with an unconfirmed attempt. The stub records no call when over the allowance. Previous-month use is not counted. Operator override and reset work through the `provision` binary. `has_table_privilege` checks find no UPDATE, DELETE or TRUNCATE grant for the request role. Another tenant cannot see the rows. Admins see `readingUsage` and members do not. A unit test covers Messages usage parsing. Console: `BillingView.test.ts` (admin sees "3 of 7", member sees no section) and the `JdExtractor` copy case for `allowance_reached`.

Checks at `d3a4625`:
- `cargo fmt --check`: pass.
- `cargo clippy --all-targets -- -D warnings`: pass.
- Full `cargo test --no-fail-fast` with `CI=1` on a fresh PostgreSQL 18.7 database: 742 passed, 0 failed.
- The same run on PostgreSQL 19.0: 741 passed and 1 failed. The failure was a pool timeout in `hosted_attempts` under machine load. The suite passed 29/29 on rerun, along with `jd_reader`, `invoice` and `subscriptions`.
- Console `vue-tsc -b --noEmit`: pass. `vitest`: 178 passed.
- `scripts/check-docs.sh`, `scripts/check-vendor.py` and `scripts/check-commit-messages.sh feat/small-models HEAD`: pass.
- `invoice` tests are unchanged and pass.
- The two rate-limit tests reported as failing on Cloud branches (`a_scan_of_the_public_index_is_cut_off`, `a_caller_cannot_escape_their_bucket_by_forging_a_header`) passed in both full runs here. One PG19 run had a separate failure in `status_lists::uploads_past_the_burst_are_refused_while_reads_continue`, which then passed in the next two full runs. It is timing-sensitive under load, so it was not chased.
- 2026-12-06 visual check, against a fixture API during ticket 11: the billing section renders legibly in light and dark at 390 px and 1280 px, with no horizontal scroll. It is a plain heading and figure below the plan card, without the progress bar the seat and verification meters have.

Doc proposal (not made): add the `job_description_reading` usage kind, `ALEXANDRIA_LLM_MONTHLY_READINGS_PER_ORG`, the `provision org reading-allowance` override and the `allowance_reached` result (HTTP 429) to `docs/billing.md`, `docs/jev-contracts.md`, `docs/deployment.md` and `docs/self-hosting-the-model.md`. The default model is unchanged.
