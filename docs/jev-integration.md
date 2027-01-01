# Optional Jev integration

Status: live
Updated: 2027-01-01

Jev classifies supplied material for existing features. The app uses the active profile’s configured decision-service key. The tutor and Studio use their own selected text models to write replies and drafts. The [shared model task table](../crates/alexandria-learning-contracts/src/model_tasks.rs) lists each task’s model tier, whose key it uses and which content fields it may send.

## App configuration

Open **Teach → AI settings → Suggestions** to enter a key or change processing preferences. New profiles select reviewed suggestions for all six tasks. Existing profiles keep their saved mode, task selections and hosted-processing choice. The key is kept in the profile’s SQLCipher-backed Studio secret store. **Remove saved key** erases it. An eligible task runs automatically when its normal action occurs. With no usable key, local matching, search, editing and tutor replies remain available.

- **Goals and document skills.** **Find skills** reviews the submitted learning goal, pasted job description or extracted document. Quoted evidence appears in the ordinary skill list. Additional suggestions start unchecked. Editing the source invalidates the review. Job links use local resolution.
- **Studio.** When a completed run reaches draft review, selecting an output or finishing a text edit checks the saved course context and the draft. For an author under 13, Studio skips the hosted review even when a key is configured. The author can still review and edit the draft locally. Specific editing prompts appear for criteria that need attention. The instructor controls applying the draft.
- **Search.** Local results appear immediately. The ranking check can reorder retrieved candidates until the learner starts navigating. It uses up to 20 candidates per domain.
- **Tutor.** After the chosen tutor returns a new reply, the decision service checks the current local lesson text and the last exchange. A grounding concern directs the learner back to the lesson. Opening history does not send old conversations. Assessment, age and tutor access rules apply.

Assist requires a reviewed task-specific evaluation and the operator environment variable `ALEXANDRIA_JEV_APPROVED_TASKS` (comma-separated `job_description,learning_goal,document_claim,studio_review,search,tutor`). This is an operator attestation, not an automatic claim that evaluation passed. Enable only tasks and source languages covered by the approved report. No task is approved by this change. Shadow checks return no model-derived changes to the UI.

Profile changes and settings revisions invalidate pending responses. Learning checks verify that candidate definitions still match the bundled snapshot before returning a provider result. Source edits invalidate the visible review. No database lock spans network I/O. Model input excludes credential records and assessment keys.

## Development override

**Settings → Developer → Use local decisions only** bypasses Jev for this app
profile on this device, including when a key is configured or shadow comparisons
are enabled. Goals, job descriptions and document claims use local skill
matching. Search keeps its local order, Studio keeps its normal draft review,
and the tutor returns the selected model’s reply without a Jev follow-up.
Switch it off to resume the profile’s saved processing preferences. Production
app builds use those preferences directly.

Cloud and the monitoring observer each read their own configuration at startup.
Set `ALEXANDRIA_JEV_MODE=off` for a Cloud deployment to skip the optional review
of job-description extraction. Set `MONITOR_JEV_MODE=off` for an observer to
collect relay observations without classifying incidents through Jev. The app
switch controls only calls originating in the app.

## Local learning shadow comparisons

Storage is a separate profile opt-in, off for existing and new settings. Enable **Keep local learning shadow comparisons** to retain JD, learning-goal and document-claim comparisons in the SQLCipher profile database (`decision_shadow_samples`). Each sample includes submitted source text, candidate IDs, local matcher suggestions, validated provider response/usage, the source/taxonomy-bound record, and elapsed time. Search, Studio and tutor shadow results are not retained.

At most 100 samples remain. Seven-day expiry is enforced on settings reads, decision preparation, saving and export; a locked or unused profile is not decrypted by a background retention worker. Turning mode off, disabling cloud permission or retention deletes the samples. **Delete learning comparisons** also invalidates pending checks so an old request cannot repopulate the table. Samples are local only, outside synced settings and the audit chain. Deleting the profile removes its database.

**Export learning comparisons** produces a local JSON download with `schema_version: 1`, `independently_labelled: false` and `samples`. It contains source text. Exported files are outside app retention and must be deleted separately. They are review material, not a labelled evaluation corpus: preserve the taxonomy digest, add independent human labels and the evaluation split/manifest before converting to the evaluator's JSONL. Local matcher suggestions are raw baseline output, not ground truth. No hosted evaluation is triggered by export.

The new goal entry and retention controls currently use English fallback pending translation review. Assist task/language approvals remain unchanged.

## Shared Cloud/app vocabulary

`alexandria-learning-contracts` is an I/O-free crate defining exact Bloom values, versioned taxonomy snapshots, byte-offset evidence, probability validation, and source/taxonomy-bound decision records. `alexandria-verify` 0.2.0 uses its Bloom ordering. Cloud consumes identical release-candidate source snapshots, with checksum validation; packages have not been published.

Export the same snapshot the app uses:

```sh
cargo run -p alexandria-learning-contracts --example export_taxonomy -- \
  src-tauri/resources/networks/preprod.json bootstrap/public_taxonomy.json > taxonomy.json
```

The exporter takes the network ID from the profile, retains canonical IDs and prerequisite edges, uses `bundled-v3` (the revision changes whenever bundled skills or prerequisites change, which changes the digest), sorts the content, and computes a SHA-256 digest. Review authority and redistribution terms before activating an artifact in Cloud. Cloud's documented import requires its exact digest and network ID. Do not map `skill_kubernetes` to `skill_k8s`, or any other legacy ID, automatically. Existing signed talent records stay byte-for-byte intact.

## Transport and evaluation

`alexandria-decisions` is separate from the contract and text provider. It pins `jev-1.13.0` and `learning-v1`; validates Choice, Score and Noul responses; limits encoded requests to 32,000 bytes and 128 questions; permits four in-flight calls per client; and conservatively reserves at most 200,000 input-budget units per scope/hour. The budget uses encoded bytes plus overhead, not measured billing tokens. Requests have a five-second total deadline, two-second connection deadline, no redirects and no automatic retries. Oversize, unavailable, malformed, or contradictory results fall back to local behavior. There is no cross-profile result cache. An API key/settings change creates a new client budget; these limits are process-local admission controls, not a billing ledger.

Offline evaluation never sends data:

```sh
cargo run -p alexandria-decisions --example evaluate -- manifest.json taxonomy.json examples.jsonl
```

The manifest fields are `dataset_id`, `provenance`, `split` (`development`, `held_out`, or `synthetic`), `independently_labelled`, `language`, `task`, `taxonomy_digest`, `model`, `rubric_version`, and preselected `thresholds`. Each JSONL example supplies `id`, `source`, `candidates`, human `expected` labels, `baseline` labels, a saved `response` or `record`, and `latency_ms`. Labels contain `skill_id`, `relation`, and nullable canonical `bloom`. Missing responses count as failures and missed positives. Reports contain candidate recall counts, precision/recall counts, necessity errors, Bloom overstatement/absolute error, threshold coverage counts, token usage when available, and latency percentiles. They always return `rollout_approved: false`.

Human held-out data, task/language calibration, measured production latency/cost, and owner rollout approval remain required. The [live English smoke comparison](small-models/02-jev-pin-1-14.md) exercised both pinned versions on three purpose-written descriptions through the system HTTPS client. The Rust client timed out on the test host. Packaged-app transport verification remains open.

API and model references: https://docs.typesafe.ai/api and https://docs.typesafe.ai/models (checked 2026-09-30).
