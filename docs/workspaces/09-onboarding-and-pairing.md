# 09 Onboarding and pairing

Triage: ready-for-agent
Type: task
Repos: alexandria
Part of: alexandria/docs/workspaces-spec.md
Blocked by: alexandria/docs/workspaces/08-add-offer-remove.md

Spec: Decisions 4, 11.

## What to build

- Replace the role cards in onboarding with an optional "What else will you do here?" step that can be skipped.
- Pairing offers the other device's workspaces, ticked or unticked by device kind.

## Acceptance criteria

- [ ] Test: skipping leaves Learn alone.
- [ ] Test: computer to computer is ticked, phone to computer and back is unticked.
- [ ] After pairing, a change on one device leaves the other's list alone.

## Pointers

`src/components/onboarding/`, `src/pages/dashboard/Sync.vue`.
