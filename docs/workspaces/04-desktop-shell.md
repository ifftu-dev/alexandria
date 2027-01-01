# 04 Sidebar, top bar and colour

Triage: ready-for-agent
Type: task
Repos: alexandria
Part of: alexandria/docs/workspaces-spec.md
Blocked by: alexandria/docs/workspaces/03-registry-and-settings.md

Spec: Solution; decisions 5, 6, 8.

## What to build

- One sidebar: the current workspace open, the others on one line.
- Remove `ModeSwitcher.vue`. Turn `[data-mode]` into `[data-workspace]` and set the accent tokens there.
- Learner menu as decided, with Opportunities and Community in search and More.

## Acceptance criteria

- [ ] At 1280×800 with every workspace added, nothing overlaps or is cut off.
- [ ] Keyboard and screen reader: the sidebar is one navigation landmark, and a collapsed workspace is a button that says its state.
- [ ] Contrast tests pass for every colour in both themes.

## Pointers

`src/components/layout/AppSidebar.vue`, `AppTopBar.vue`, `src/layouts/AppLayout.vue`, `src/assets/css/main.css`.
