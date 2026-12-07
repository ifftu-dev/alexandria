# Revised desktop and phone interactive prototype for paired family walkthrough

Status: implemented
Triage: done
Repos: alexandria
Part of: ../guardian-family-learning-spec.md

## Work

Revise the interactive desktop and phone mock (`guardian-view.prototype.html` at the workspace root) to resolve the three pilot gaps noted in the parent spec so it accurately supports the paired uncoached family walkthrough:

- **Open on the children's notebooks by default**, surfacing a received help request first or recent shared work, and add an opt-in "Start in Week planner" setting for homeschooling families.
- **Record independent per-child outcomes on shared family activities**: end the kitchen-table session once (keeping the single 15-minute family calendar count) while letting each child finish separately (for example, Mira marks her role finished while Theo chooses "Come back later" and his remaining work stays findable for tomorrow).
- **Separate child notebook sessions from the guardian view and add two distinct linked adult views**:
  - Remove inline `"Try <name>'s view"` shortcuts inside guardian cards and planner rows so an adult view cannot directly enter a child's private notebook; place the session switcher strictly in the clearly labelled prototype pilot bar (`Mira's notebook`, `Sam (linked adult)`, `Jo (linked adult)`).
  - Provide two distinct linked adult recipient views (`Sam` and `Jo`) so the child can predict and verify what each adult receives for a shared assessment, a private saved question, and a drawing addressed solely to `Sam` (with zero trace in `Jo`'s view).
  - Clearly label simulated pilot behaviours (such as simulated delivery receipts) so reviewers distinguish them from production guarantees.

## Tests

- Verify the revised `guardian-view.prototype.html` loads cleanly with zero console/runtime errors at phone (390px) and desktop (1200px) widths, and walk through all three walkthrough tasks (plan together + separate completion, predict audience across Sam & Jo, act on learning with openable evidence).

## Verification

On 2026-12-06, an automated Chrome walkthrough exercised the sample family mock at 1200px and 390px. Both widths opened on the notebooks, honoured the planner preference and surfaced a received help request first. The shared session counted 15 minutes once, with one child finished and the other’s role findable on Wednesday. Both adults saw the shared assessment, neither saw the private question, and only the selected adult saw the drawing. The recommended activity opened its supporting evidence and shared submission. Both runs completed with zero console or runtime errors and no horizontal overflow.

The paired, uncoached family walkthrough is a separate review and remains pending.
