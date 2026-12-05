# Draft the labelled job-description set and its margins

Triage: done
Type: task
Repos: alexandria-cloud
Part of: docs/small-models-spec.md

Spec: (b) Job-description reading in Cloud → Evaluation gate; Further Notes (the labelled set is never used for tuning; a separate development split).

## What to build

- About 50 job descriptions, public or purpose-written only, never customer documents, each with its source and licence or "purpose-written" recorded. Labelled to Cloud's labelling guide and Bloom rubric, in the corpus format `corpus eval` reads, against the active taxonomy.
- A held-out set (the ~50) and a separate, smaller development split for prompt work. The two share no descriptions.
- Coverage that reflects real roles: a range of seniority, sectors, lengths and requirement counts, including descriptions with skills outside the taxonomy and some with no mappable skill. State the languages covered; languages not covered stay on the current model.
- A margins file, written before any model is run on the set: for skill recall, precision, level error and overstatement, quote validity and schema failures, the largest acceptable gap between the candidate and the current model.

## Acceptance criteria

- [x] `corpus stats` runs on both files and its output is in Notes.
- [x] Every example names its source and licence, or says purpose-written; a check (test or script) fails on an example without one and on any description present in both splits.
- [x] The margins file is committed, dated, and in Notes, before any model has scored the held-out set.
- [x] No model has been run on the held-out set; Notes say so.

## Pointers

- `corpus/LABELLING.md`, `docs/bloom-rubric.md`, `corpus/seed.jsonl`, `src/corpus.rs` (`Example`, `Provenance`), `src/bin/corpus.rs`.

## Notes

- 2026-12-05: ticket written with the spec. Ticket 13 is the owner's review of this set.

### 2026-12-05 — Cloud draft submitted for owner review

All 65 English descriptions are purpose-written. Each row records `source: "purpose-written"` for the text and `provenance: "agent_prepared"` for the draft labels. Ticket 13 remains the owner's review of the descriptions, labels, coverage and margins. Other languages stay on the current model.

Cloud commit `4a270db` first added `corpus/margins.md`, dated 2026-12-05, alongside both splits. Its pre-run record confirms that no model has scored the held-out or development split. The offline statistics below were collected at the verified Cloud head `f0c7cc4`.

The corpus tests reject examples with missing source information and descriptions shared between splits.

`corpus stats corpus/heldout.jsonl`

```text
50 example(s): 50 agent-prepared, 0 hand-labelled, 0 from corrections
94 requirement(s), 94 carrying an evidence span

Bloom levels
  remember       5  ██
  understand     7  ██
  apply         49  ████████████████████
  analyze       13  █████
  evaluate      12  █████
  create         8  ███

66 distinct skill(s) covered
  thin coverage (<3 examples): skill_accessibility, skill_anti_corruption_mechanisms, skill_auth, skill_big_o, skill_change_management, skill_ci_cd, skill_civic_tech_and_data, skill_coaching, skill_color_theory, skill_community_organizing, skill_concurrency, skill_conflict_resolution, skill_constitutional_literacy, skill_cpp, skill_db_design, skill_delegation, skill_design_systems, skill_distributions, skill_dns, skill_docker, skill_effective_meetings, skill_election_integrity, skill_embeddings, skill_english_conversation, skill_english_pronunciation, skill_english_reading, skill_english_tenses, skill_english_vocabulary, skill_english_writing, skill_etl, skill_giving_feedback, skill_goal_setting, skill_hash_crypto, skill_hiring_interviews, skill_html_css, skill_ia, skill_inference, skill_javascript, skill_k8s, skill_media_literacy_political, skill_ml_eval, skill_one_on_ones, skill_performance_reviews, skill_press_freedom, skill_prioritization, skill_public_accountability, skill_public_finance_literacy, skill_react, skill_regression, skill_rest_api, skill_rust, skill_separation_of_powers, skill_sorting, skill_streaming, skill_tcp_ip, skill_tls, skill_tokenization, skill_typescript, skill_user_research, skill_voting_systems, skill_vue, skill_wireframing
  A skill the corpus barely contains is one the model has no reason to read well.
```

`corpus stats corpus/dev.jsonl`

```text
15 example(s): 15 agent-prepared, 0 hand-labelled, 0 from corrections
21 requirement(s), 21 carrying an evidence span

Bloom levels
  remember       2  ███
  understand     2  ███
  apply         11  ████████████████████
  analyze        2  ███
  evaluate       2  ███
  create         2  ███

21 distinct skill(s) covered
  thin coverage (<3 examples): skill_accessibility, skill_color_theory, skill_conflict_resolution, skill_cpp, skill_db_design, skill_dns, skill_english_conversation, skill_english_vocabulary, skill_etl, skill_graphql, skill_graphs, skill_ia, skill_inference, skill_javascript, skill_media_literacy_political, skill_one_on_ones, skill_python, skill_regression, skill_sql, skill_typography, skill_user_research
  A skill the corpus barely contains is one the model has no reason to read well.
```

### 2026-12-05 — Integration and PostgreSQL checks

Cloud fast-forwarded to `f0c7cc4`. The implementer ran the full suite on fresh PostgreSQL 18 and 19 databases at this commit. Each run completed 68 suites with 733 tests passed, 0 failed and 2 ignored. The test that had failed intermittently on PostgreSQL 18 passed on the fresh run.

On the integrated Cloud head, all 14 corpus unit tests and both `corpus_set` tests passed. Formatting, all-target Clippy and the Cloud docs check passed. Offline `corpus stats` reproduced both outputs above. No model inference was run on either split.

The owner approved the English splits, labels, coverage and margins as submitted. [Ticket 13](13-cloud-reader-set-review.md) records the decision in app commit `2d9c622c`.
