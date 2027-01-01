# Window drag regions research

Status: research snapshot; no application changes. Code was read, not run: every runtime claim below is marked.

**Researched:** 2026-12-05
**Scope:** Where the desktop window can be dragged from, why onboarding differs from the main shell, and what each platform expects. Covers macOS, Windows and Linux; notes iPadOS and Android windowing.
**Method:** **Local observation** is code read at commit `f9a9d680` (the default-branch tip `a6b317e0` has the same code within a few lines). **Documented** is a primary source, linked. **Inference** is reasoning from the two that nobody has exercised in a running build. **Proposal** is a design choice for the owner.

## Summary

- Onboarding drags from anywhere because `src/layouts/BlankLayout.vue:8-34` listens for every `mousedown` on the document and calls `startDragging()` unless the press lands on a button, input, link or option. No element carries a drag attribute.
- The main shell has the same kind of listener (`src/layouts/AppLayout.vue:54-101`) with a longer exclusion list, plus a second one on the top bar (`src/components/layout/AppTopBar.vue:89-100`, bound at `:208`). The shell is wall-to-wall buttons, links, scroll areas and selectable text, so in practice only the top bar and a few gutters respond.
- No platform's guidance makes the window body a drag surface for a resizable main window with a title bar. The top strip is the convention on all three desktops.
- **Proposal:** remove both document-level listeners and the hand-written top bar listener. Use one top drag strip on every screen, built on Tauri's own `data-tauri-drag-region`, with `app-region: drag` on Windows only.

## Part A: what the code does

### Window configuration

**Local observation:**

- One configured window, `main` (`src-tauri/tauri.conf.json:18-35`): `hiddenTitle: true` (`:21`), `titleBarStyle: "Overlay"` (`:22`), `trafficLightPosition` 20/24 (`:23-26`). These three keys are macOS-only. `macOSPrivateApi` is on (`:16`).
- No `decorations`, `transparent` or `acceptFirstMouse` key, so all take defaults: native decorations on, opaque, first click on an inactive window only activates it.
- The platform override files (`src-tauri/tauri.desktop.macos.conf.json`, `tauri.desktop.windows.conf.json`, `tauri.desktop.linux.conf.json`) change build features and bundling only. None touches the window.
- So Windows and Linux keep the native title bar and show the in-app top bar beneath it. macOS has no visible title bar: the web page runs to the top edge with the traffic lights floating over it.
- No Rust code builds or restyles the main window, and no vibrancy or overlay plugin is used. The one secondary window is the cmi5 unit window (`src-tauri/src/commands/package_cmi5.rs:107-120`): default native decorations, external content, and outside the capability below.
- `src-tauri/capabilities/default.json:5-11` grants `core:default` and `core:window:allow-start-dragging` to `main` only.
- Pinned versions (`Cargo.lock`): tauri 2.11.5, tauri-runtime-wry 2.11.4, wry 0.55.1, tao 0.35.3. tao is the in-tree copy under `patches/tao` (`Cargo.toml:119`); its drag code is unmodified upstream code. wry is the in-tree copy under `patches/wry`; its drag code is unmodified too.

### Every drag mechanism in the frontend

**Local observation:** `data-tauri-drag-region` appears nowhere. There are three hand-written listeners and one CSS rule.

| Where | Trigger | Excluded from dragging |
|---|---|---|
| `src/layouts/BlankLayout.vue:18-34` | `mousedown` anywhere in the document | `button, input, textarea, select, a, [role="option"]` (`:22`); the right 16px of a vertical scroll area (`:24-28`) |
| `src/layouts/AppLayout.vue:66-101` | `mousedown` anywhere in the document | The above plus `video, audio, iframe, [role="slider"], [role="dialog"], [contenteditable="true"], .plugin-iframe` (`:73-77`); right and bottom 16px of scroll areas (`:82-88`); `.lesson-body, .prose, pre, code, [data-selectable]` (`:91`) |
| `src/components/layout/AppTopBar.vue:89-100` | `mousedown` on the `<header>` (`:208`) | `button, input, select, a, [role="option"]` (`:94`) |
| `src/components/layout/AppTopBar.vue:540-541` | CSS `app-region: drag` on `.topbar` | `app-region: no-drag` on buttons, inputs, options, `.user-menu`, `.theme-toggle` (`:625-632`); also `src/components/layout/AppBottomBar.vue:131-132` |

`App.vue` picks the layout from route metadata (`src/App.vue:111-115`). `BlankLayout` serves `/profiles`, `/onboarding`, `/incompatible-data` and `/guardian-gate` (`src/router/index.ts:9-35`); everything else, including not-found (`:453-457`), uses `AppLayout`.

### Why onboarding drags from anywhere

**Local observation:** The `BlankLayout` listener was added on purpose, to make the pre-home screens movable on macOS, where the Overlay title bar leaves no native strip to grab. Onboarding is a full-bleed page with no top bar (`src/pages/Onboarding.vue:485`, `:1157-1166`) and most of its surface is plain `div`s and text, which the short exclusion list lets through. The global `user-select: none` on `body` (`src/assets/css/main.css:246-249`) means a press on text never starts a selection either, so nothing competes with the drag.

### Why the shell appears to drag only from the top bar

**Local observation:** The shell listener is live code with the same intent ("drag the window from any non-interactive, non-scrollbar area", `src/layouts/AppLayout.vue:65`). Three things hide it:

1. **Density.** Home's stat cards, goal cards and course cards are `<button>` or `<router-link>` (`src/pages/Home.vue:331-379`, `:540`), the sidebar is all buttons, and lesson text is `.prose` / `.lesson-body`. Those are all excluded.
2. **The top bar has two mechanisms stacked.** A press there fires both the header listener and the document listener, and on Windows the CSS rule as well.
3. **Late attachment.** The shell attaches its listener only after `await useSettings().initialize()` (`src/layouts/AppLayout.vue:54-59`). If that call rejects, the listener is never attached for the life of the layout. If the layout unmounts before it resolves, the listener is attached after `onUnmounted` ran and is never removed.

**Not verified:** nobody ran the app for this research. By the code, pressing a page heading or a gutter in the shell should move the window. If it does not, cause 3 is the first thing to check. The recommendation is the same either way.

### What the top bar does per platform

**Local observation:**

- **macOS:** the bar is 48px tall (`src/components/layout/AppTopBar.vue:529-542`) with 5rem of physical left padding for the traffic lights (`:544-548`). Dragging comes from the listener only.
- **Windows:** WebView2 honours `app-region: drag`, because wry switches the setting on (`wry` 0.55.1 `src/webview2/mod.rs:600-602`). The in-app bar therefore behaves as a second native title bar beneath the real one.
- **Linux:** the listener only, beneath the native title bar.
- **No custom window controls on any platform.** Windows and Linux use the system's.
- **Double-click:** no handler anywhere. On macOS and Linux a double-click on the top bar does nothing. On Windows the CSS region maximises.
- **Stale markers:** `data-no-drag` at `:274` and `:278` is read by nothing. The comment at `:538-539` says Tauri recognises the CSS property; that is true on Windows only (see Part B).

**Inference, not run on Windows:** the scoped rule `.topbar button { app-region: no-drag }` only matches buttons in `AppTopBar`'s own template. `ModeSwitcher` renders its buttons inside a child component (`src/components/layout/ModeSwitcher.vue:23`, mounted at `AppTopBar.vue:299`), so they stay inside the drag region and mouse clicks on the Learner / Instructor switch may be swallowed as title-bar drags.

### Other surfaces with the same inconsistency

| Surface | Code | Behaviour today |
|---|---|---|
| Profile picker, incompatible-data, guardian gate | `BlankLayout` routes | Drag from anywhere, same as onboarding |
| Lock / locking screen | `src/App.vue:265-278` | Rendered outside both layouts: no listener. On macOS nothing drags (inference) |
| Startup status and opening mark | `src/App.vue:264`, `:279` | Same: no listener |
| Modal scrims | `src/components/ui/AppModal.vue:35-40` | The scrim sits outside `[role="dialog"]` (`:46`), so pressing it starts a window drag in the shell |
| Hand-rolled modals | e.g. `src/pages/tutoring/Session.vue:1259`, `:1375` | No `role="dialog"`: the dialog body itself drags the window |
| Dialogs on blank-layout screens | `BlankLayout.vue:22` | `[role="dialog"]` is not excluded: dialog bodies drag |
| Skill map panning | `src/components/skills/SkillAtlasExplorer.vue:628` | `pointerdown` pans; the document `mousedown` also fires and is not excluded |
| Chat panel resize handle | `src/components/chat/GlobalChatHost.vue:94-100` | Same conflict |
| Composer outline reordering | `src/components/composer/OutlinePanel.vue:178`, `:209` | HTML drag-and-drop on elements the listener does not exclude |
| Lessons, calls, classrooms, assessments | Immersive routes inside `AppLayout` (`src/layouts/AppLayout.vue:23`) | Shell listener applies. No separate windows |
| Sentinel sessions | `src-tauri/src/lib.rs:800-805`, `src/composables/useSentinel.ts:1395` | Every window move triggers a display-topology resample, so an accidental body drag during a session is not free |
| cmi5 unit window | `src-tauri/src/commands/package_cmi5.rs:107` | Native title bar only. Consistent |

The three conflict rows are **inference**: the code predicts them, nobody reproduced them.

## Part B: what the platforms and Tauri say

### Tauri, wry and tao

- **Documented:** with `TitleBarStyle::Overlay`, "You need to define a custom drag region to make your window draggable, however due to a limitation you can't drag the window when it's not in focus". [docs.rs: TitleBarStyle](https://docs.rs/tauri/2.11.5/tauri/enum.TitleBarStyle.html). The limitation is [tauri#4316](https://github.com/tauri-apps/tauri/issues/4316), still open. `acceptFirstMouse` works around it but makes every click on an inactive window act on the page, which the issue calls unconventional.
- **Documented:** `data-tauri-drag-region` "will only work on the element to which it is directly applied", and `core:window:allow-start-dragging` is required. [Tauri: Window Customization](https://v2.tauri.app/learn/window-customization/).
- **Local observation, newer than that page:** the script shipped in the pinned tauri 2.11.5 (`src/window/scripts/drag.js`) also accepts `data-tauri-drag-region="deep"` (the whole subtree drags) and `"false"` (opt out), and stops at any `a`, `button`, `input`, `select`, `textarea`, `label`, `summary`, focusable or interactive-role element on the way up. Added upstream by [tauri#15062](https://github.com/tauri-apps/tauri/pull/15062). [Source](https://github.com/tauri-apps/tauri/blob/dev/crates/tauri/src/window/scripts/drag.js).
- **Local observation:** the same script handles double-click: maximise on `mousedown` on Windows and Linux, and on `mouseup` on macOS so that moving the pointer cancels it ([tauri#8306](https://github.com/tauri-apps/tauri/issues/8306)). It always toggles maximise; it does not read the macOS system preference. The command it uses is already in `core:window:default`.
- **Documented:** "On Windows, if you just want a title bar that doesn't need custom interactions, you can use `app-region: drag`" to make it "work with touch and pen inputs". [Tauri: Window Customization](https://v2.tauri.app/learn/window-customization/). A `mousedown` listener does not cover touch or pen.
- **Documented:** WebView2 treats `app-region: drag` areas "like the window's title bar, supporting dragging of the entire WebView and its host app window; the system menu shows upon right click, and a double click will trigger maximizing/restoration". Off by default. [Microsoft: CoreWebView2Settings](https://learn.microsoft.com/en-us/microsoft-edge/webview2/reference/winrt/microsoft_web_webview2_core/corewebview2settings).
- **Not verified:** no WebKit source was found saying WKWebView or WebKitGTK honour `app-region`. Treated here as unsupported there.
- **Local observation:** tao notes that AppKit's background-move flag does not work under a web view: "When wkwebview is set on NSWindow, `WindowBuilder::with_movable_by_window_background` is not working" (`patches/tao/src/platform_impl/macos/window.rs:440-445`). So every drag on macOS goes through `performWindowDragWithEvent:` with whatever `NSApp.currentEvent` is when the request reaches the main thread (`:931-961`).
- **Documented:** that AppKit call "returns right away, and a mouse-up event may not get sent". [Apple: performDrag(with:)](https://developer.apple.com/documentation/appkit/nswindow/performdrag%28with:%29). **Inference:** a press that starts a window drag can leave page code waiting for a `mouseup` or `click` that never arrives. That is the mechanism behind the scrim, map and resize-handle conflicts above.
- **Local observation:** on Windows tao hands the drag to the system as a caption drag (`patches/tao/src/platform_impl/windows/window.rs:556-558`); on Linux it calls GTK's `begin_move_drag` (`patches/tao/src/platform_impl/linux/event_loop.rs:336-345`). No upstream Wayland drag-region issue was found.
- **Documented:** frameless windows on Windows lose the snap-layout flyout unless the maximise button answers the system's hit test; [tauri#4531](https://github.com/tauri-apps/tauri/issues/4531) is still open. This applies only if Alexandria ever removes native decorations.

### macOS

- **Documented:** "A macOS window consists of a frame and a body area. People can move a window by dragging the frame". The frame "can include window controls and a toolbar". [Apple HIG: Windows](https://developer.apple.com/design/human-interface-guidelines/windows).
- **Documented:** "the toolbar resides in the frame at the top of a window, either below or integrated with the title bar". [Apple HIG: Toolbars](https://developer.apple.com/design/human-interface-guidelines/toolbars).
- **Documented:** "Avoid creating custom window UI... Doing so without perfectly matching the system's look and behavior can make your app feel broken." [Apple HIG: Windows](https://developer.apple.com/design/human-interface-guidelines/windows).
- **Documented:** moving by the background exists but is opt-in: `isMovableByWindowBackground` is "movable by clicking and dragging anywhere in its background", on by default only for the old textured window style. [Apple: isMovableByWindowBackground](https://developer.apple.com/documentation/appkit/nswindow/ismovablebywindowbackground). SwiftUI's equivalent defaults to letting "the system... determine the best suitable behavior based on the configuration" of the scene. [Apple: windowBackgroundDragBehavior](https://developer.apple.com/documentation/swiftui/scene/windowbackgrounddragbehavior%28_:%29).
- **Not verified:** no primary source lists which Apple apps use it. That it suits small fixed windows with a hidden title bar (About boxes, sign-in panels) is general knowledge, not a citation.
- **Documented:** what a title-bar double-click does is a user setting (fill, zoom, minimise or nothing). [Apple: Desktop & Dock settings](https://support.apple.com/guide/mac-help/mchlp1119).
- **Documented:** the onboarding guidance has no window-specific advice for macOS. [Apple HIG: Onboarding](https://developer.apple.com/design/human-interface-guidelines/onboarding).

### Windows

- **Documented:** "All empty space in the title bar or space taken up by non-interactive elements like the window title should be draggable." Right-click on it shows the system window menu; double-click toggles maximise. Standard height is 32px; "Increase the size of the title bar to 48px when you include a searchbox." [Microsoft: Title bar design](https://learn.microsoft.com/en-us/windows/apps/design/basics/titlebar-design).
- **Documented:** "you can define any part of your UI as a drag region. However, placing drag regions in different places might make it difficult for your users to discover them." And: "Do define a drag region along the top edge of the app canvas." [Microsoft: Title bar customization](https://learn.microsoft.com/en-us/windows/apps/develop/title-bar).
- **Documented:** interactive controls in the bar must be marked as pass-through, and a small strip should stay "always draggable even when the window is resized" (48px in the sample). Same page.
- **Documented:** the system keeps the caption buttons, and snap layouts appear "when a user hovers the mouse over the window's maximize button" as long as that button is the system's. [Microsoft: Snap layouts](https://learn.microsoft.com/en-us/windows/apps/desktop/modernize/ui/apply-snap-layout-menu).

### Linux

- **Documented (GNOME):** header bars "allow windows to be dragged"; "Always ensure that there is some blank space in the header bar to allow it to be dragged." [GNOME HIG: Header bars](https://developer.gnome.org/hig/patterns/containers/header-bars.html). The widget behind it "can be dragged to move the window, and it implements the right click, double click and middle click behaviors that are expected of a titlebar". [GTK: WindowHandle](https://docs.gtk.org/gtk4/class.WindowHandle.html).
- **Documented (KDE):** Breeze has three window-drag modes and ships the middle one (`WD_MINIMAL`, title bar plus menu bar and toolbars), not drag-from-all-empty-areas (`WD_FULL`). [Breeze configuration schema](https://invent.kde.org/plasma/breeze/-/raw/master/kstyle/breeze.kcfg).
- **Inference:** a web view cannot join either desktop's native handle. The realistic choice is to keep the native title bar (as today) and, at most, let the in-app bar's empty space drag as well, which matches KDE's default and does no harm on GNOME.

### iPadOS and Android

- **Documented:** on iPadOS windows are freely resizable and "include window controls at the leading edge of the toolbar"; apps should "move them inward when the window controls appear". The system moves the window; apps define no drag region. [Apple HIG: Windows](https://developer.apple.com/design/human-interface-guidelines/windows).
- **Documented:** on Android desktop windowing "all apps... have a header bar, even in immersive mode", drawn by the system. [Android: Support desktop windowing](https://developer.android.com/develop/adaptive-apps/guides/support-desktop-windowing).
- **Local observation:** all three listeners already skip mobile. Drag regions are not needed there.
- **Not verified:** the iOS build targets iPad. Whether the top bar's leading controls sit under the iPadOS window controls when windowed was not checked on a device. That is a layout question, not a drag question.

## Part C: recommendation

### Per platform

| Platform | Drags the window | Does not drag | Double-click on the strip | Onboarding, picker, lock, startup |
|---|---|---|---|---|
| macOS | The 48px top strip: empty space, badges, title text | Body, sidebar, scrims, dialogs, any control | Maximise toggle on mouse-up (Tauri built-in); honouring the system setting is a decision below | The same strip, invisible, across the top. Body does not drag |
| Windows | Native title bar. In-app bar's empty space via `app-region: drag`, which also gives the system menu, snap and touch/pen | Body, sidebar, scrims, dialogs, any control | Maximise / restore (system) | Native title bar only. No in-page strip needed |
| Linux | Native title bar. In-app bar's empty space via `data-tauri-drag-region` | Same | Maximise toggle (Tauri built-in) | Native title bar only |
| iPadOS, Android | Nothing: the system moves windows | Everything | Not applicable | Not applicable |

**Proposal:** drag-anywhere on onboarding is a bug to fix, not a feature to keep. It is the same resizable main window with standard controls, not a small fixed panel; it is the one place the app behaves that way; and it puts the window move on the same press as form controls, dialogs and cards.

### Options

**A. Smallest change.** Delete the two document listeners. Keep the top bar listener. Add a plain strip with the same listener to `BlankLayout` and the layout-less screens on macOS.
- For: a few lines; fixes the inconsistency and the in-page conflicts.
- Against: keeps hand-written drag code, no double-click on macOS or Linux, touch and pen still unsupported on Windows outside the CSS region, the scoped no-drag gap stays.

**B. One shared drag strip on Tauri's built-in region (pick).** A single small component or directive that sets `data-tauri-drag-region="deep"` and, on Windows, `app-region: drag` with a global `no-drag` rule for controls inside it. Use it for the top bar, for a transparent strip in `BlankLayout`, and for the lock and startup screens on macOS. Delete all three listeners and the stale `data-no-drag` markers.
- For: one definition of "where the window drags"; interactive children excluded by Tauri rather than by three diverging selector lists; double-click handled per platform; system behaviour on Windows; removes the late-attach and leak defects.
- Against: relies on behaviour newer than Tauri's own guide page (present in the pinned version; re-check on upgrades). Dropdown panels opened from the bar need `data-tauri-drag-region="false"`. Needs a manual pass on all three desktops.

**C. Native-style unified title bar.** Remove native decorations on Windows (and optionally Linux) and draw caption buttons in the 48px bar.
- For: the most polished result on Windows; removes the doubled bar.
- Against: custom caption buttons, resize borders and the snap-layout problem (upstream issue open), plus a per-desktop Linux story. Large for what it buys now.

**Rejected: drag from anywhere everywhere.** Cheapest way to be consistent, but it collides with map panning, panel resizing, reordering and scrim dismissal, contradicts Microsoft's and GNOME's guidance, and makes every stray press during an assessment a possible window move.

### Decisions for the owner

1. Remove body dragging everywhere (pick), or keep it on macOS for the chromeless screens only?
2. On Windows and Linux, should the in-app bar drag at all, given the native title bar directly above it? (Pick: yes on empty space; it is harmless and expected on KDE.)
3. macOS double-click on the strip: Tauri's maximise toggle (pick, no native code), follow the system setting (needs a small native command), or nothing?
4. Chromeless screens on macOS: is an invisible 48px strip enough, or should the onboarding rail also drag?
5. While a Sentinel session is running, should window dragging stay available?
6. Inactive window on macOS: accept "first click focuses, second drags" (pick), or turn on `acceptFirstMouse` and accept click-through for the whole page?
7. Is option C wanted later, and should B be built so it does not get in its way?

### Checks before building

Each takes a minute in a running desktop build and settles what this document could not:

- In the shell on macOS, press a page heading and drag. Does the window move?
- Pan the skill map, resize the chat panel and press a modal scrim. Does the window move, and does the press still finish?
- On Windows, click the Learner / Instructor switch in the top bar with a mouse.
- On macOS, try to move the window from the lock and startup screens.
- On an iPad in windowed mode, check the top bar against the window controls.
