# Owner review of the labelled set and margins

Triage: done
Type: task
Repos: alexandria-cloud
Part of: docs/small-models-spec.md
Blocked by: docs/small-models/12-cloud-reader-labelled-set.md

Spec: (b) Job-description reading in Cloud → Evaluation gate (reviewed by the owner); Further Notes (three steps need the owner).

## What to build

Needs the owner. Review ticket 12's held-out set, development split and margins file:

- Each description is public or purpose-written, with its source and licence recorded, and contains nothing that identifies a customer or a person.
- Each label follows the labelling guide and Bloom rubric; correct the ones that do not.
- The coverage and the languages listed are what the switch should rest on.
- The margins are acceptable as the bar for changing the default.

## Acceptance criteria

- [x] Corrections, if any, are committed to the set and listed in Notes.
- [x] A dated note approves the set and the margins as they stand, or sends them back to ticket 12 with reasons.

## Notes

- 2026-12-05: ticket written with the spec.

- 2026-12-05 — The owner approved the purpose-written English descriptions, agent-prepared labels, coverage and evaluation margins in Cloud commit `4a270dbe8e3af40d2adf51fcb499ce8b8d8476b7` as submitted. The review covered all 50 held-out and 15 development descriptions. The owner requested no corrections.
- The three reviewed files (`corpus/heldout.jsonl`, `corpus/dev.jsonl`, and `corpus/margins.md`) are identical at Cloud integration revision `f0c7cc4`. Ticket 14 may use the approved held-out set for the reader comparison once ticket 11 supplies the model setting and cached prefix. A change to the hosted default requires the owner's separate approval of the measured comparison.
