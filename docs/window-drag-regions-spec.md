# Window drag regions

Status: draft
Updated: 2026-12-05
Triage: ready-for-agent
Repos: alexandria

The desktop window moves from one place on every screen: a strip across the top, 48 pixels tall. Nothing in the body of a page moves the window. Background, platform guidance and the options that were weighed: [window-drag-regions-research.md](window-drag-regions-research.md).

## Problem Statement

A person using Alexandria on a desktop cannot predict where the window can be grabbed.

- **Onboarding and the profile picker drag from almost anywhere.** A press on any text, card or empty area moves the window. The main app does not behave that way, so the habit learned in the first five minutes stops working once the person reaches Home.
- **The main app seems to drag only from the top bar.** The rest of the window is covered in buttons, links, scroll areas and lesson text, which do not drag, so the few gaps that do are a surprise.
- **A stray press can move the window while doing something else.** Panning the skill graph, resizing the chat panel, reordering an outline or pressing the dimmed area around a dialog can start a window move on the same press.
- **Some screens cannot be moved at all on macOS.** The lock screen and the startup screen have nothing to grab, because macOS shows no title bar for this window.
- **Platform habits are not met.** On macOS and Linux a double-click on the top bar does nothing. On Windows, touch and pen cannot move the window from the in-app bar except where the system already handles it.

No desktop platform's guidance makes the body of a resizable main window a drag surface. All three expect a strip along the top.

## Solution

One drag strip, the same on every screen. It spans the top 48 pixels of the window on onboarding, the profile picker, the lock screen, the startup screen and the main app, where it is the top bar. Empty space, the title and badges in the strip move the window; buttons, fields, menus and links in it work as controls and never move it. Nothing below the strip moves the window.

Each platform keeps its own conventions. On macOS the strip is the only way to move the window, and a double-click on it zooms the window. On Windows and Linux the system title bar stays, and empty space in the in-app bar beneath it also drags, with the system's own double-click, right-click menu and snap behaviour on Windows. Phones and tablets are unchanged: the system moves windows there.

## User Stories

1. As a new learner on onboarding, I want the window to move only when I press the top strip, so that pressing a card or a paragraph does what I expect and nothing else.
2. As a new learner on onboarding, I want to be able to move the window from the top edge, so that I can place it next to the page I am copying details from.
3. As a learner who has just finished onboarding, I want the window to move the same way on Home as it did a minute ago, so that I do not have to relearn it.
4. As a person choosing a profile, I want the profile picker to move from the top strip, so that the first screen I see behaves like the rest of the app.
5. As a learner on macOS waiting at the lock screen, I want to move the window, so that a locked app is not stuck where I left it.
6. As a learner on macOS watching the app start, I want to move the window during startup, so that I can get it out of the way while it loads.
7. As a parent at the guardian gate, I want the same top strip, so that the gate does not behave differently from the screens around it.
8. As a learner whose profile data cannot be opened, I want to move the window on that message screen, so that I can read instructions elsewhere while it is showing.
9. As a learner in the main app, I want any empty part of the top bar to move the window, so that I do not have to hunt for a gap between controls.
10. As a learner, I want the search field, the mode switch, the notification bell and my avatar in the top bar to work on the first press, so that the strip never swallows a click meant for a control.
11. As a learner, I want a menu opened from the top bar to behave as a menu everywhere inside it, so that pressing the space between two menu rows does not move the window.
12. As a learner reading a lesson, I want to select and copy text, so that a press on a paragraph starts a selection and not a window move.
13. As a learner reading code in a lesson, I want to select part of a code block, so that I can copy it into my own editor.
14. As a learner exploring the skill graph, I want a press-and-drag on the graph to pan it, so that the window stays still while the graph moves.
15. As a learner, I want to resize the chat panel by dragging its edge, so that the window does not move under my pointer.
16. As an instructor, I want to reorder chapters and elements by dragging them in the outline, so that a reorder never turns into a window move.
17. As a learner, I want to scroll with a scrollbar anywhere in the app, so that grabbing a scrollbar never moves the window.
18. As a learner, I want a press on the dimmed area around a dialog to dismiss the dialog and nothing else, so that closing a dialog does not shift the window.
19. As a learner, I want pressing inside a dialog to do nothing to the window, so that dialogs feel fixed to the app.
20. As a learner in a lesson, a classroom, a live tutoring session, an interview call or Settings, I want the top strip to stay where it is, so that the full-height screens move the same way as the rest.
21. As a learner in a live call, I want a press on a video tile to act on the call, so that I never drag the window while trying to pin a speaker.
22. As a learner taking an assessment, I want presses on the question and its answers to never move the window, so that a slip of the pointer does not disturb an integrity session.
23. As a learner taking an assessment, I want to be able to move the window from the top strip, so that I can make room on my screen without the app seeming broken.
24. As a sponsor relying on an integrity session, I want a deliberate window move to be re-checked as it is today, so that allowing the strip to drag costs nothing in evidence.
25. As a learner on macOS, I want a double-click on the top strip to zoom the window and a second one to restore it, so that the strip behaves like a title bar.
26. As a learner on macOS, I want the traffic lights to stay clear of the strip's contents, so that close, minimise and zoom are never covered.
27. As a learner on macOS returning to an inactive Alexandria window, I want the first click to bring it forward without acting on the page, so that I do not press a button by accident.
28. As a learner on Windows, I want the system title bar and its buttons unchanged, so that snap layouts, the system menu and keyboard window shortcuts work as in any other app.
29. As a learner on Windows, I want empty space in the in-app bar to behave like the title bar above it, so that double-click maximises and right-click shows the system window menu.
30. As a learner on a Windows touch or pen device, I want to move the window from the in-app bar with a finger or a pen, so that I do not need a mouse.
31. As a learner on Linux, I want the system title bar unchanged and empty space in the in-app bar to drag as well, so that the app matches my desktop's habits.
32. As a learner on Linux, I want a double-click on empty space in the in-app bar to maximise the window, so that the bar behaves like the title bar above it.
33. As a learner with the window tiled to a narrow column, I want some part of the strip to stay grabbable, so that a crowded top bar never leaves me unable to move the window.
34. As a learner with a short window, I want the strip to keep its height, so that the place to grab does not shrink away.
35. As a keyboard user, I want every control in the top bar to keep its place in the Tab order, so that the drag strip changes nothing about reaching controls.
36. As a keyboard user, I want the system's own window-moving shortcuts to keep working, so that I can move the window without a pointer.
37. As a screen reader user, I want the strip to add nothing to what is announced, so that an invisible drag area is never read out as content.
38. As a learner on a phone or tablet, I want nothing to change, so that touches on the top of the screen are never treated as window moves.
39. As a learner in light or dark theme, I want the strip to look the same as the bar or background it sits on, so that an invisible strip stays invisible.
40. As a maintainer, I want one definition of where the window drags, so that a new screen gets correct behaviour by mounting one piece.
41. As a maintainer, I want the suite to fail when a page body gains drag behaviour, so that drag-anywhere cannot return unnoticed.

## Implementation Decisions

- **One shared drag strip.** A single small component (or directive) defines the drag region. The top bar uses it, the blank layout uses it, and the lock and startup screens, which render outside both layouts, use it. No other code decides where the window drags.
- **Built on Tauri's own drag region.** The strip carries Tauri's drag-region attribute in its `deep` form, so the whole strip drags and Tauri itself stops at links, buttons, fields, labels and anything focusable or with an interactive role. This form is present in the pinned Tauri version. The window capability already permits starting a drag; no capability change is needed.
- **The three hand-written listeners go.** The document-wide mouse listeners in the blank layout and the app layout and the mouse listener on the top bar are deleted, with their exclusion lists. Markers that only those listeners or nothing read are removed with them.
- **No body drag on any screen, onboarding included.** Nothing outside the strip carries the attribute. A page, card, rail, sidebar, scrim or dialog never moves the window.
- **Height and placement.** The strip is 48 pixels tall and spans the full width at the top of the window. In the main app it is the top bar. On screens with no bar it is transparent, takes no layout space and sits beneath any control that reaches into the top 48 pixels, so it never covers or intercepts a control.
- **Surfaces opened from the strip opt out.** Menus, popovers and panels that open from the top bar are marked as not part of the drag region, including the gaps between their rows.
- **Child components in the bar are covered.** The rule that controls never drag holds for controls rendered by child components inside the bar, such as the mode switch, not only for controls in the bar's own template.
- **Windows.** Native decorations stay. The in-app bar also carries the CSS `app-region: drag` property, applied on Windows only, so the system treats its empty space as a title bar: system menu, double-click, snap, touch and pen. A matching no-drag rule that is not scoped to one component covers every control inside the strip.
- **Linux.** Native decorations stay. Empty space in the in-app bar drags through the Tauri region. No custom window controls.
- **macOS.** The overlay title bar and traffic-light position stay as configured. Tauri's defaults are accepted: a double-click on the strip toggles zoom and does not read the system's title-bar preference; the first click on an inactive window only brings it forward. The accept-first-mouse window option stays off.
- **No frameless title bar.** No platform loses its native decorations and the app draws no caption buttons.
- **Mobile.** The strip adds no drag behaviour on iOS or Android.
- **Integrity sessions.** Dragging from the strip stays allowed while an integrity session runs. The existing display re-check on window move is unchanged.
- **Dialogs.** A scrim covers the strip like the rest of the window and does not drag. On macOS the window therefore stays put while a modal dialog is open.
- **Secondary windows.** The cmi5 unit window keeps its native title bar and is not touched.

## Testing Decisions

A good test here checks what a person can observe: where the drag region is, that controls inside it still work, and that page content behaves as content. It does not assert on listener wiring or on which Tauri call is made.

- **Desktop UI suite (Playwright, Chromium and WebKit, production components over the stubbed fixture).** This is the main seam. It asserts that:
  - the strip exists, 48 pixels tall and full width, on onboarding, the profile picker, the lock screen, the startup screen and the main app, including a full-height route;
  - no element outside the strip is a drag region, on each of those screens;
  - every control in the top bar, including the mode switch, and every surface opened from the bar is excluded from the region and still responds to a click;
  - text in a lesson body can be selected with the pointer;
  - a press on a dialog's scrim dismisses the dialog;
  - in a narrow tiled window some non-control part of the strip remains;
  - the strip adds no Tab stop and no accessible name.
  The fixture may need the lock and startup screens added as reachable states. Checks run in light and dark where the strip is visible.
- **Prior art.** The suite's existing checks for the goal picker in a 420-pixel tiled window, for a dialog covering compact navigation and dismissing from the backdrop only, for onboarding keyboard focus, and for the skill graph under the mouse and by keyboard alone.
- **Native checklist (manual).** Real dragging cannot be exercised in a browser engine. The native checklist in [desktop-ui-validation.md](desktop-ui-validation.md) gains, per OS: move the window from the strip on each screen above; confirm a press on a page heading, a card, a gutter, the skill graph, the chat panel edge and a scrim does not move it; double-click on the strip; on Windows, right-click on the bar, snap from the bar, and drag with touch or pen where available; on macOS, first click on an inactive window; on Linux, one GNOME and one KDE session, on Wayland where available.
- **No new unit tests.** There is no logic to test below the screen once the listeners are gone.

## Out of Scope

- A frameless window or app-drawn caption buttons on Windows or Linux.
- Following the macOS system preference for a title-bar double-click, which needs native code.
- Acting on the first click in an inactive macOS window.
- Moving the window while a modal dialog is open on macOS.
- Blocking or limiting window moves during an integrity session, and any change to the display re-check.
- The iPadOS windowed layout of the top bar against the system's window controls. It is a layout question and belongs with the phone chrome work.
- The contents and height of the top bar on phones.
- The cmi5 unit window.

## Further Notes

- **Re-check on Tauri upgrades.** The `deep` form of the drag region is newer than Tauri's own window customisation guide. It is in the pinned version; confirm it still behaves the same whenever Tauri is bumped.
- **Lost mouse-up on macOS.** A press that starts a window drag may never deliver its mouse-up to the page. Keeping every drag inside the strip, away from page content, is what removes the conflicts with panning, resizing, reordering and scrims.
- **Checks worth a minute before building**, in a running desktop build: whether a press on a page heading moves the window today, and whether the mode switch takes a mouse click on Windows. Neither changes this spec; both tell the implementer which symptoms to confirm fixed.
- **Documentation to update**, proposed with the code: the native checklist in the desktop UI validation doc, and the frontend notes for agents if they mention the drag listeners.

## Tickets

| Ticket | Repos | Title |
|---|---|---|
| [01](window-drag-regions/01-strip-on-screens-without-a-bar.md) | alexandria | The shared drag strip on screens without a bar |
| [02](window-drag-regions/02-top-bar-is-the-strip.md) | alexandria | The top bar is the strip in the main app |
| [03](window-drag-regions/03-native-drag-pass.md) | alexandria | Native drag pass on macOS, Windows and Linux |
