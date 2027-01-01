# 03 Registry, settings and the ownership check

Triage: ready-for-agent
Type: task
Repos: alexandria
Part of: alexandria/docs/workspaces-spec.md
Blocked by: alexandria/docs/workspaces/01-mocks.md, alexandria/docs/workspaces/02-remove-old-workspaces.md

Spec: Decisions 1, 3, 8, 13; Implementation notes.

## What to build

- Add `src/workspaces/registry.ts` and `useWorkspace`.
- Give every navigation entry and route one owner, with the type requiring it.
- Add the new setting keys, rekey the layout settings by workspace, and drop `ui.active_mode`.
- A Rust test fails if any file outside `settings/` reads a `workspace.` key.

## Acceptance criteria

- [ ] A route without an owner fails `vue-tsc`.
- [ ] Test: what is added stays on the device; colour, order, tabs and start page sync.
- [ ] Test: a stored id the app does not know is ignored and kept.

## Pointers

`src/composables/useNavigationLayout.ts`, `src/composables/useMode.ts`, `src/router/index.ts`.
