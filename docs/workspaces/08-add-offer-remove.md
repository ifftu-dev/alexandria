# 08 Adding, offering and removing

Triage: done
Type: task
Repos: alexandria
Part of: alexandria/docs/workspaces-spec.md
Blocked by: alexandria/docs/workspaces/04-desktop-shell.md, alexandria/docs/workspaces/05-phone-shell.md

Spec: Decisions 7, 9, 10.

## What to build

- Settings lists the workspaces with a line on what each holds, and adds or removes them at once.
- Opening a screen from a workspace that is not added shows one small offer, which can be dismissed for good.
- Removing shows pending work by count and kind, with links, and goes ahead on confirm.
- Adding Teach or Family sets the role underneath. Removing leaves the role and all data.

## Acceptance criteria

- [x] Test: accepting a co-teaching, panel or guardian invitation adds nothing by itself.
- [x] Test: after removal, a new submission still notifies and opens.
- [x] Test: remove then add restores the same colour, order, tabs and start page.

## Pointers

`set_account_roles` in `src-tauri/src/commands/identity.rs`, `src/composables/useAccountStatus.ts`.

## Notes

Accepting an invitation changes what a person may do and never the list of workspaces. Notifications do not read a workspace setting, which a Rust test enforces.
