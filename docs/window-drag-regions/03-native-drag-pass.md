# Native drag pass on macOS, Windows and Linux

Triage: ready-for-human
Type: task
Repos: alexandria
Part of: docs/window-drag-regions-spec.md
Blocked by: docs/window-drag-regions/01-strip-on-screens-without-a-bar.md, docs/window-drag-regions/02-top-bar-is-the-strip.md

Spec: Testing Decisions → Native checklist; Further Notes → Checks worth a minute before building.

## What to build

Real window dragging cannot run in a browser engine, so this pass runs on packaged builds of the integration branch, on each OS, following the native checklist in desktop-ui-validation.md as extended by ticket 02. Record the package, commit, OS and architecture, display scale and evidence with each pass, as that doc asks.

## Acceptance criteria

- [ ] On each OS the window moves from the strip on onboarding, the profile picker, the lock screen, the startup screen, the main app and a full-height route.
- [ ] On each OS a press on a page heading, a card, a gutter, the skill graph, the chat panel edge and a dialog scrim does not move the window.
- [ ] Double-click on the strip: zoom and restore on macOS; maximise on Windows and on Linux.
- [ ] Windows: right-click on empty space in the bar shows the system window menu; snap works from the bar; touch or pen moves the window where a device is available; the mode switch takes a mouse click.
- [ ] macOS: the first click on an inactive window only brings it forward; the traffic lights stay clear of the bar's contents.
- [ ] Linux: one GNOME and one KDE session, on Wayland where available.
- [ ] Results recorded under `## Notes` here; any failure becomes a new ticket.
