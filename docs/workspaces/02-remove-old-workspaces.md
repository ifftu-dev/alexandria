# 02 Remove the old Workspaces feature

Triage: ready-for-agent
Type: task
Repos: alexandria
Part of: alexandria/docs/workspaces-spec.md
Blocked by: none

Spec: Decision 6.

## What to build

- Delete `useWorkspaces.ts`, `components/workspaces/`, `WorkspacesPanel.vue`, the top bar menu, and the filters on Home, Learn, Live, Goals and Classes.
- Delete the `workspaces.list` and `workspaces.active_id` settings with their sync, backup and policy entries, and their strings in every locale.

## Acceptance criteria

- [ ] `git grep -i "PrivateWorkspace\|workspaces\."` finds nothing in `src` or `src-tauri`.
- [ ] Test: a profile or backup that still holds the two settings opens and syncs without an error.
- [ ] Home, Learn, Live, Goals and Classes show everything, with no empty gap where the menu was.

## Pointers

`src/composables/useWorkspaces.ts`, `src-tauri/src/settings/registry.rs`, `src-tauri/src/settings/policy.rs`, `src-tauri/src/p2p/sync_backup.rs`.
