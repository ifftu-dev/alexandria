# 10 Personalization per workspace

Triage: ready-for-agent
Type: task
Repos: alexandria
Part of: alexandria/docs/workspaces-spec.md
Blocked by: alexandria/docs/workspaces/04-desktop-shell.md, alexandria/docs/workspaces/05-phone-shell.md

Spec: Decision 8.

## What to build

- Settings → Workspaces, right after Account, opens each workspace's own page with its highlight, menu order, phone tabs and start page.
- Personalization keeps only what is app-wide: theme, text size, accessibility.

## Acceptance criteria

- [ ] Test: changing Teach's colour leaves Learn's alone, and both reach a second device.
- [ ] Reset restores one workspace's defaults without touching the others.

## Pointers

`src/components/settings/NavigationPersonalizationPanel.vue`, `PersonalizationSection.vue`.
