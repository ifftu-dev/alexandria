# The top bar is the strip in the main app

Triage: ready-for-agent
Type: task
Repos: alexandria
Part of: docs/window-drag-regions-spec.md
Blocked by: docs/window-drag-regions/01-strip-on-screens-without-a-bar.md

Spec: Solution; Implementation Decisions → One shared drag strip (top bar), The three hand-written listeners go (app layout, top bar), No body drag, Height and placement, Surfaces opened from the strip opt out, Child components in the bar are covered, Windows, Linux, macOS, No frameless title bar, Integrity sessions, Dialogs; Testing Decisions → Desktop UI suite (main app).

## What to build

- `AppTopBar` uses the shared strip from ticket 01, so the whole 48-pixel bar is the drag region in its `deep` form. Empty space, the title and badges drag; Tauri stops at the bar's controls.
- Delete the app layout's document-wide mouse listener and the top bar's mouse listener, with their exclusion lists. Remove markers that only those listeners or nothing read (such as `data-no-drag`); keep any that another part of the app reads (`data-selectable` is styled in `main.css`).
- Menus, popovers and panels opened from the bar (theme menu, user menu, notifications, search results) are marked `data-tauri-drag-region="false"`, so the gaps between their rows never drag. Controls rendered by child components in the bar, such as `ModeSwitcher`, are excluded as well.
- Windows: the bar's `app-region: drag` applies on Windows only (today it applies everywhere), with a no-drag rule not scoped to one component that covers every control inside the strip. Native decorations stay on every platform; the macOS overlay title bar, traffic-light position and the bar's macOS padding stay as configured; accept-first-mouse stays off.
- Leave alone: the integrity session's display re-check on window move, the cmi5 unit window, and the dialog scrims (they cover the strip and do not drag).
- The desktop UI fixture gains a main-app state that mounts the production app layout with its top bar over the stubbed unlocked profile, with an ordinary route, a full-height route (the lesson player), a lesson body with text and code, and a dialog.
- Propose the doc edits and wait for the owner's go-ahead: the native checklist additions listed in the spec's Testing Decisions and a suite-list line in desktop-ui-validation.md, plus the frontend agent notes if they mention the drag listeners.

## Acceptance criteria

- [ ] Desktop UI suite, Chromium and WebKit: in the main app the strip is the top bar, 48 pixels tall and full width, on an ordinary route and on the lesson player.
- [ ] On both routes no element outside the strip is a drag region: no page body, sidebar, chat panel, scrim or dialog carries the attribute.
- [ ] Every control in the bar, including the mode switch, resolves as excluded from the region under Tauri's rule and responds to a click; every surface opened from the bar is marked out of the region and its rows respond to a click.
- [ ] Text in a lesson body, including part of a code block, can be selected with the pointer.
- [ ] A press on a dialog's scrim dismisses the dialog.
- [ ] In a 420-pixel tiled window some non-control part of the strip remains.
- [ ] The bar's drag strip adds no Tab stop and no accessible name; the bar's controls keep their Tab order.
- [ ] With the fixture's platform stubbed as Windows the bar carries the `app-region` drag rule and its controls the no-drag rule; with any other platform it does not.
- [ ] Checks where the strip is visible run in light and dark.
- [ ] `vue-tsc -b --noEmit`, `npm test`, `npm run test:desktop-ui` and `npm run check:tauri-commands` pass.
