# The shared drag strip on screens without a bar

Triage: ready-for-agent
Type: task
Repos: alexandria
Part of: docs/window-drag-regions-spec.md

Spec: Solution; Implementation Decisions → One shared drag strip, Built on Tauri's own drag region, The three hand-written listeners go (blank layout), No body drag, Height and placement, Mobile; Testing Decisions → Desktop UI suite (screens without a bar).

## What to build

- One small shared component (or directive) that is the only definition of where the window drags: a 48-pixel, full-width strip at the top of the window carrying Tauri's `data-tauri-drag-region="deep"`. On a screen with no bar it is transparent, takes no layout space and sits beneath any control that reaches into the top 48 pixels. It adds no Tab stop and no accessible name. On iOS and Android it adds no drag region.
- The blank layout mounts the strip, so onboarding, the profile picker, the guardian gate and the incompatible-data screen get it. The lock screen and the startup screen, which `App.vue` renders outside both layouts, mount it too.
- Delete the blank layout's document-wide mouse listener and its exclusion list. Nothing in a page body, card, rail or scrim on these screens carries the drag attribute.
- The desktop UI fixture gains the lock screen and the startup screen as reachable states, using the production markup (move the lock screen out of `App.vue` into a component if that is what makes it mountable). Onboarding and the profile picker are already reachable.
- The app layout, the top bar and their listeners are left for ticket 02.
- Propose a line for the suite list in desktop-ui-validation.md and wait for the owner's go-ahead.

## Acceptance criteria

- [ ] Desktop UI suite, Chromium and WebKit: on onboarding, the profile picker, the lock screen and the startup screen the strip exists, is 48 pixels tall and spans the viewport width.
- [ ] On each of those screens no element outside the strip is a drag region (no other element carries the attribute).
- [ ] On onboarding, a control that reaches into the top 48 pixels sits above the strip and responds to a click.
- [ ] The strip adds no Tab stop (the onboarding keyboard-focus check still passes with the same order) and has no accessible name or role in the accessibility tree.
- [ ] In light and dark theme the strip renders no visible background of its own.
- [ ] With the fixture's platform stubbed as iOS or Android, the strip carries no drag region.
- [ ] `vue-tsc -b --noEmit`, `npm test` and `npm run test:desktop-ui` pass.
