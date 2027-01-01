# 07 Hiring becomes a workspace

Triage: ready-for-agent
Type: task
Repos: alexandria
Part of: alexandria/docs/workspaces-spec.md
Blocked by: alexandria/docs/workspaces/06-route-rights.md

Spec: Solution; decision 7.

## What to build

- Move interviews, candidate review and related destinations into Hiring.
- Interviewers reach them without the instructor role. Panel, candidate room and applications stay reachable by link for anyone invited.

## Acceptance criteria

- [ ] Test: a person with Hiring and no instructor role can run an interview they are entitled to run.
- [ ] Test: a candidate and a panelist complete their part with Learn alone.
- [ ] Teach no longer shows interviews.

## Pointers

`/interviews/*`, `/panel/*` and `/my-interviews` in `src/router/index.ts`; `src/components/interviews/`.
