# 05 Phone tabs and More

Triage: done
Type: task
Repos: alexandria
Part of: alexandria/docs/workspaces-spec.md
Blocked by: alexandria/docs/workspaces/03-registry-and-settings.md

Spec: Solution; decision 5.

## What to build

- Tabs come from the current workspace.
- The first workspace added takes Live's tab in Learn, unless the person has set their own tabs.
- More lists the other workspaces and whatever the bar does not hold.

## Acceptance criteria

- [x] Test: a custom tab bar is never changed by adding a workspace.
- [x] The bar holds three to five tabs in every case, with and without the Ask tab.
- [x] Checked on a small iPhone and a 360-wide Android phone, in Hindi and English.

## Pointers

`src/components/layout/MobileTabBar.vue`, `src/layouts/phoneNavigation.ts`.

## Notes

The bar was measured in the browser tests at 375×667 and 360×800, in Hindi and English. Real devices are checked with the release build.
