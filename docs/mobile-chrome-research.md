# Mobile chrome and content navigation research

Status: reference research; proposes options and open decisions, nothing decided or built.

**Researched:** 2026-12-05
**Scope:** How much of a phone screen the app's own chrome takes (top bar, tab bar, sub-headers, floating buttons, safe areas), how a learner moves through course content on a phone today, and what the platforms and comparable apps do. Research only; no application code was changed.
**Method:** Code read at commit `a6b317e0` of the main line. Pixel figures are **computed** from the stylesheets (Tailwind classes and CSS variables resolved at a 16 px root, `box-sizing: border-box`); none were measured on a device. External claims are marked **verified** (read on the cited page; Apple pages through the site's JSON data endpoints) or **unverified** (memory or a search snippet). Material 3's own site did not render for the fetcher, so its facts come from the Material Components and AndroidX sources and Android developer docs.

Goal from the owner: on phones, cut the space app chrome and navigation take, and make content and content navigation delightful.

## Summary

- Ordinary pages spend **95 px** of app chrome (48 top bar + 47 tab bar). The lesson player spends **203 px**, and Settings and live calls spend **245–308 px**, because they stack a second header and, outside the player, leave an **89 px empty band** above the tab bar.
- On an iPhone 15 the lesson player shows content in about 548 of 844 px (65%).
- Nothing in the shell reacts to scrolling. There is no swipe between lessons, no scroll restore, no per-lesson history entry, no edge-swipe back on iOS, no pull-to-refresh and no haptics.
- Recommended: clean the static chrome first (option A), then make the lesson player a full-screen reader with tap or scroll-up to reveal (option C). App-wide hide-on-scroll (option B) buys less and risks more.

## Part A: what the app does today

### How a phone is detected

Two independent switches, which usually agree on a phone:

- **Platform:** `isMobilePlatform` is true when Tauri reports `ios` or `android` (`src/composables/usePlatform.ts:26`). It removes the sidebar and its toggle (`src/layouts/AppLayout.vue:124`, `src/components/layout/AppTopBar.vue:213`).
- **Width:** Tailwind `md` (768 px) and `@media (max-width: 767px)` (`src/assets/css/main.css:279`) show the tab bar and apply safe-area padding. The player switches at `lg` (1024 px), the top bar's search label at 640 px, the skill graph at 700 px.

The viewport meta sets `viewport-fit=cover` and disables zoom (`index.html:5`). `html`, `body` and `#app` are fixed-height with `overflow: hidden` and `overscroll-behavior: none` (`src/assets/css/main.css:232`), so every screen scrolls inside its own element, never the document.

### Shell structure on a phone

`AppLayout` (`src/layouts/AppLayout.vue:109`) is a full-height flex column on `--app-background` with `safe-area-top` and `safe-area-lr` padding. Top to bottom:

| Piece | Size | Colours | Notes |
|---|---|---|---|
| Safe-area top | device inset | `--app-background` | Padding on the shell root (`AppLayout.vue:111`). |
| `AppTopBar` | 48 px, including a 1 px bottom border | `--app-background`, border `--app-border` | `AppTopBar.vue:532`. Side padding 12 px, gap 8 px. |
| `UnreviewedLocaleBanner` | about 44 px or more | amber tint | Only for machine-translated locales, dismissible (`AppLayout.vue:119`). |
| `<main>` | rest | `--app-background` | Scrolls; inner padding 16 px sides, 24 px top, 32 px bottom; plus 136 px + bottom inset of end padding (`main.css:321`). |
| Chat button (`GlobalChatHost`) | 48×48 px circle, floating | `--app-primary` | 16 px from the end edge, 68 px + inset from the bottom; 112 px + inset in the player (`GlobalChatHost.vue:117`, `:139`). Absent during assessments. |
| `MobileTabBar` | 47 px + bottom inset, fixed | `--app-card`, top border `--app-border` | `MobileTabBar.vue:50`. |

`AppBottomBar` (network status) is desktop-only (`AppBottomBar.vue:62`). A mode strip, a 3 px inset band in `--mode-instructor-accent` or `--mode-guardian-accent`, is drawn at the very top of the shell for instructors and parents (`main.css:1326`).

**Top bar contents on a phone, start to end** (`AppTopBar.vue:208`):

1. Back, 36×32 px, disabled when history has no earlier entry.
2. Forward, 36×32 px.
3. "Alpha" badge (warning colours), then an "Instructor" or "Guardian" badge when that applies.
4. Search trigger, flexible width, about 38 px tall, showing a magnifier and the word "Search". It opens the full-screen search. Estimated width is about 90 px at 390 px and about 60 px at 360 px, less with a mode badge.
5. Notification bell, 36×32 px, with a red count.
6. Theme menu, 36×32 px.
7. Avatar, 32×32 px, opening the user menu (profile, sponsor, reputation, Sentinel, activity log, settings, diagnostics, switch user, lock).

Hidden on a phone: the sidebar toggle, the learner/instructor switch (below 640 px), the connection status and the chat button (below 768 px).

**Tab bar contents** (`MobileTabBar.vue:16`): four equal tabs: Home, Live Tutoring, Classrooms, Skill Graph. Each is a 20 px outline icon over a 9.6 px medium label, 8 px above and 4 px below, so 46 px plus the border. The active tab uses `--app-primary` with a 56×28 px pill at 12% primary behind the icon; the rest use `--app-muted-foreground`. Each tab is about 97×46 px at 390 px wide. Courses, credentials, goals, discussions, notifications and settings are not tabs; a phone reaches them from Home, search, the bell or the avatar menu.

**Duplicated chrome:**

- Back appears in the top bar and again in the player header, the settings section header and the live-call header.
- In the player, course progress appears three times (header count and 2 px bar, the element header's bar, the footer's "n / N"), and chapter and lesson title twice.
- Search has a top-bar trigger, while Settings, the skill graph and the Browse tab add their own search fields.

**Touch targets below the platform minimums** (44 pt on iOS, 48 dp on Android; see Part B): top-bar buttons 36×32 px; the player's back-to-course button 24×24 px (`Player.vue:1047`); tab labels at 9.6 px.

### Safe areas and the keyboard

- The utilities `safe-area-top`, `safe-area-bottom` and `safe-area-lr` read `var(--sat, env(safe-area-inset-top))` and its siblings (`main.css:296`).
- **Finding:** the stylesheet comment and [the mobile build guide](building-mobile.md) say the Android activity injects `--sat`, `--sab`, `--sal` and `--sar`. No code sets them anywhere in the repository. On Android the insets therefore come only from the WebView's own `env()` support (see Part B for the versions).
- Android runs edge-to-edge with the **status bar hidden** (`src-tauri/gen/android/app/src/main/java/org/alexandria/node/MainActivity.kt:296`, `:306`), so the top inset there is the camera cutout only.
- iOS keyboard: `src/utils/keyboardViewport.ts`, installed on iOS only (`src/main.ts:39`), sizes the app to the visual viewport, sets `html.keyboard-open`, hides the tab bar and chat button and drops the end padding to 16 px (`main.css:306`). Android has no equivalent handling in the web layer.
- Some surfaces add the safe area a second time inside the shell: the live-call page pads its own top and bottom and sets `height: calc(100dvh - 4rem)` (`src/pages/tutoring/Session.vue:502`). The search overlay is `fixed inset-0` with 6vh of top padding (`src/components/omni/OmniSearch.vue:124`), about 51 px on an 844 px screen, which is less than a Dynamic Island inset; whether it clears the island needs a device check.

### Vertical budget

Device assumptions, both to be measured on hardware:

- **iPhone 15, 390×844:** 59 px top inset and 34 px bottom inset (unverified, from memory): 93 px of system space.
- **Android, 360×800:** status bar hidden; assumed 32 px camera cutout and 24 px gesture bar: 56 px. A three-button navigation bar is about 48 px instead of 24.

"App chrome" is what stays on screen while content scrolls.

| Screen | Persistent app chrome | Content on iPhone 15 | Content on Android |
|---|---|---|---|
| Home, Courses, Course detail, Credentials, Notifications, Skill Graph, assessments | 48 + 47 = **95 px** | 656 px (78%) | 649 px (81%) |
| Lesson player, course (text, quiz, video, plugins) | 48 + 59 + 49 + 47 = **203 px** | 548 px (65%) | 541 px (68%) |
| Lesson player, tutorial | 48 + 49 + 47 = **144 px** | 607 px (72%) | 600 px (75%) |
| Settings, section list | 48 + 124 + 89 + 47 = **308 px** | 443 px (52%) | 436 px (55%) |
| Settings, one section | 48 + 61 + 89 + 47 = **245 px** | 506 px (60%) | 499 px (62%) |
| Live call | 48 + 49 + 69 + 89 + 47 = **302 px** or more | 449 px at most; not resolved | 442 px at most |
| Search | full-screen overlay; shell covered | field starts 6vh down | same |
| AI chat | sheet over 94% of the height; 14 px handle + 58 px header + composer | about 793 px sheet | about 752 px sheet |
| Any screen, iOS keyboard open | 48 px; tab bar hidden | visual viewport − 48 − 59 | not handled |

Notes per screen:

- **Ordinary pages** scroll their own titles away, but the first screen is heavy. The Skill Graph page puts a 30 px title, a subtitle, three tabs, the graph heading, a full-width view switch and a Reset button above the graph: roughly 300–400 px (estimate) before any graph shows.
- **Skill graph views** (`src/components/skills/SkillAtlasExplorer.vue`): Simple sizes to its content and scrolls with the page. Detailed is a fixed 520 px map (`atlasLayout.ts:28`). Web is `clamp(280px, 55dvh, 540px)` on a phone (`:1234`), about 464 px on an 844 px screen. Detailed and Web set `touch-action: none` (`:1052`, `:1100`), so a drag on the map pans the graph and cannot scroll the page; with a 520 px map in a 656 px viewport there is little left to scroll from. The inspector is a sticky bottom sheet capped at 32dvh (`:1236`).
- **Lesson player** (`src/pages/learn/Player.vue`): below 1024 px it shows a compact header (`:1044`): back to course, a button with chapter and lesson title that opens the outline sheet, a "done/total" count and a 2 px progress bar; 59 px in all. The footer (`:1487`) holds Previous, Feedback, a centre action (Mark complete, Enrol, or "n / N") and Next or Finish; 49 px, then 52 px reserved for the tab bar. The larger element header (breadcrumb, title, type badge, progress bar, skill chips; about 146 px) scrolls away for text lessons and is hidden for video, plugin and package elements (`:1355`). Code-editor and Chart Maker lessons are plugin elements, so they get the 203 px frame and whatever header the plugin host adds.
- **Two floating buttons in text lessons:** the chat button at 112 px + inset, and, when the course enables the tutor, a second button at a fixed 80 px from the bottom with no inset (`src/components/course/LearnerTutor.vue:177`). Computed position puts the tutor button over the footer's Next button on a phone. Needs a device check.
- **The 89 px band:** Settings, classrooms, live calls and interview calls are "immersive" routes that manage their own scrolling (`AppLayout.vue:24`). They still receive the 136 px end padding meant for scrolling pages, while the tab bar is 47 px, so 89 px of blank background (holding only the chat button) sits permanently above the tab bar. The player opts out of this padding (`AppLayout.vue:30`).
- **Assessments** (`AssessmentRunner.vue`, `HostedAttempt.vue`) are ordinary scrolling pages. The top bar and tab bar stay visible and tappable during an attempt; the chat button is removed.
- **Live call:** the page's own header is 49 px (`Session.vue:505`) and its control bar 69 px with 44 px buttons (`:1021`). Its doubled safe-area padding and viewport-based height make the real figure uncertain.

### Content navigation in a course today

| Capability | State | Evidence |
|---|---|---|
| Next and previous lesson | Footer buttons; Left and Right arrow keys | `Player.vue:857`, `:884` |
| Outline | Bottom sheet, up to 80vh, chapters as accordions, progress bar on top | `Player.vue:1605` |
| Progress | Count and bars as listed above | `Player.vue:1074`, `:1423` |
| Auto-advance | After "Mark complete", except plugin and package elements | `Player.vue:827` |
| Resume | Opens the first incomplete lesson, not the last one viewed; no position within a lesson | `Player.vue:472` |
| Lesson in the URL | Read from `?element=` on entry only; changing lesson does not touch history | `Player.vue:292`, `:621` |
| Swipe between lessons | None; no touch or gesture handlers in the player | — |
| Scroll restore | None. The router has no `scrollBehavior`, the scroller is `<main>` rather than the window, and nothing resets or saves its position on navigation | `src/router/index.ts:4`, `AppLayout.vue:132` |
| Route transitions | None; a bare `<router-view>`, with a settle-in on the new page | `src/App.vue:282`, `AppLayout.vue:32` |
| Pull-to-refresh | None; overscroll is disabled | `main.css:239` |
| iOS edge-swipe back | Not wired. The only back control is the top bar button | — |
| Android back | The framework default: web history back, else leave the app. Because lessons are not history entries, Back in lesson 7 leaves the player | Tauri 2.11.5 in `Cargo.lock` |
| Haptics | None; no haptics plugin is installed | `src-tauri/Cargo.toml` |

### Motion system to fit into

From [the motion specification](motion-design-spec.md) and [its research](motion-design-research.md):

- Durations and easing are tokens: `--duration-fast` 120 ms, `--duration-base` 200 ms, `--duration-slow` 320 ms, `--ease-settle` (`main.css:107`). Two tests reject literal durations and unmarked looping animations.
- The `ui.motion` setting and the OS preference resolve to `data-motion` on the root: `full`, `reduced` or `off`. Reduced and Off hold every transition at 0.01 ms (`main.css:386`, `:1335`); scripted effects read the same policy through `useMotion`.
- Shared building blocks: `.pressable`, `.selection-indicator`, `motion-fade`, `motion-pop`, `motion-rise`, `MotionList`, `useSettleIn`.
- Rules that bind this work: reading stays calm; new input wins over a running animation; scroll, focus and media state are preserved; Reduced and Off keep all information.

Any hiding or revealing of chrome must therefore snap under Reduced and Off, use the tokens, and never run while the learner is only reading.

## Part B: primary sources

### Apple Human Interface Guidelines

- **Tab bars** (verified, https://developer.apple.com/design/human-interface-guidelines/tab-bars): no fixed tab count, but "it's generally easier to navigate among fewer tabs"; label every tab, single words where possible; "Make sure the tab bar is visible when people navigate to different sections of your app. If you hide the tab bar, people can forget which area of the app they're in", with modal views as the exception; use a tab bar for navigation, not actions.
- **Minimise on scroll** (verified, https://developer.apple.com/documentation/swiftui/tabbarminimizebehavior): `TabBarMinimizeBehavior` has `automatic`, `never`, `onScrollDown` and `onScrollUp`, from version 26.0, on iPhone only. The guideline describes the tab bar shrinking as a person scrolls down and returning when they tap a tab or scroll to the top. An accessory view sits above the bar and moves inline when it minimises (https://developer.apple.com/documentation/swiftui/view/tabviewbottomaccessory(content:)).
- **Top bars** (verified, https://developer.apple.com/design/human-interface-guidelines/toolbars): a large title shrinks to a standard title as content scrolls and grows back at the top; "Consider temporarily hiding toolbars for a distraction-free experience" while offering a reliable way to bring them back; keep titles under 15 characters. `hidesBarsOnSwipe` hides bars on a swipe up and shows them on a swipe down, off by default (https://developer.apple.com/documentation/uikit/uinavigationcontroller/hidesbarsonswipe).
- **Full screen** (verified, https://developer.apple.com/design/human-interface-guidelines/going-full-screen): hide toolbars and navigation to prioritise content, let people restore them with a familiar tap or swipe, and keep controls visible when they are essential.
- **Safe areas** (verified, https://developer.apple.com/design/human-interface-guidelines/layout): respect the safe area; extend backgrounds under bars.
- **Targets** (verified, https://developer.apple.com/design/human-interface-guidelines/buttons): "a button needs a hit region of at least 44x44 pt".
- **Gestures** (verified, https://developer.apple.com/design/human-interface-guidelines/gestures): do not conflict with system gestures; keep a visible Back button beside any back swipe; a custom gesture must not be the only way to do something. From iOS 26 a back swipe can start anywhere in the content, not only at the edge (https://developer.apple.com/documentation/uikit/uinavigationcontroller/interactivecontentpopgesturerecognizer), which collides with horizontal swipes inside content.
- Bar heights (44 pt bar, 49 pt tab bar, 34 pt home-indicator inset, 59 pt top inset) are **unverified**; the guidelines give no point sizes.

### Material 3 and Android

- **Navigation bar** (verified, https://github.com/material-components/material-components-android/blob/master/docs/components/BottomNavigation.md and https://developer.android.com/develop/ui/compose/components/navigation-bar): three to five destinations of equal importance; height moved from 80 dp to 64 dp in the expressive update. That it may hide on scroll down, but not while a screen reader is active, is **unverified** (search snippet of https://m3.material.io/components/navigation-bar/guidelines).
- **Top app bar** (verified, https://developer.android.com/develop/ui/compose/components/app-bars): small 64 dp, medium 112 dp, large 152 dp. Scroll behaviours: pinned (never moves), enter-always (leaves on scroll down, returns on any scroll up), exit-until-collapsed (expands only at the top).
- **Bottom app bar** (verified, https://developer.android.com/reference/kotlin/androidx/compose/material3/BottomAppBarDefaults): its hide-on-scroll behaviour is "automatically disabled when a touch exploration service (e.g. TalkBack) is active".
- **Targets** (verified, https://developer.android.com/guide/topics/ui/accessibility/apps): at least 48×48 dp.
- **Edge-to-edge** (verified, https://developer.android.com/develop/ui/views/layout/edge-to-edge and https://developer.android.com/about/versions/16/behavior-changes-16): enforced from target SDK 35; the opt-out is disabled at target SDK 36, which this app targets. Keep touch targets out of the gesture insets (https://developer.android.com/design/ui/mobile/guides/foundations/system-bars).
- **Predictive back** (verified, same Android 16 page and https://developer.android.com/guide/navigation/custom-back/predictive-back-gesture): at target SDK 36 on Android 16 the system animations are on by default, and they do not run while the app holds an enabled back callback.

### Web platform, for the two webviews

The app's minimums are iOS 16.4 (`src-tauri/tauri.conf.json:69`) and Android API 28 (`src-tauri/gen/android/app/build.gradle.kts:35`). Version numbers below are from MDN's browser compatibility data unless another source is given; its webview entries mirror Safari and Chrome.

| Feature | iOS WKWebView | Android WebView | Consequence |
|---|---|---|---|
| `dvh`, `svh`, `lvh` | 15.4 | 108 | Safe to use. With no browser bars all three are equal (inference). The keyboard does not change them (verified, https://web.dev/blog/viewport-units). |
| `env(safe-area-inset-*)` | 11 | Fullscreen webviews from 136; all webviews from 144 (verified, https://chromium.googlesource.com/chromium/src.git/+/HEAD/android_webview/docs/insets.md). A Tauri issue reports zeros until 140.0.7339.51 (https://github.com/tauri-apps/tauri/issues/14240). | Older Android webviews report zero, and nothing in this app fills the gap. |
| Keyboard resizing | Slides the web view; handled in `keyboardViewport.ts` | Visual viewport resizes from 139 (same Chromium doc); a Tauri issue reports `visualViewport` not tracking the keyboard under enforced edge-to-edge (https://github.com/tauri-apps/tauri/issues/10631) | Android keyboard behaviour needs its own check. |
| `interactive-widget` | 27.3 beta only (verified, https://developer.apple.com/documentation/safari-release-notes/safari-27_3-release-notes) | Chrome 108; whether the webview honours it is unverified | Do not depend on it. |
| Scroll-driven animations (`animation-timeline`) | 26.0; off-main-thread from 26.4 (verified, https://developer.apple.com/documentation/safari-release-notes/safari-26_4-release-notes) | 115 | Absent on iOS 16.4–18. A hide-on-scroll bar needs a scripted path; CSS timelines can only be an enhancement. |
| `scrollend` | 26.2 | 114 | Needs a timer fallback. |
| `scroll-state()` queries | none | 133 | Not usable. |
| View Transitions, same document | 18.0 | 111 | Usable as an enhancement behind feature detection; absent on iOS 16.4–17. |
| `overscroll-behavior` | 16 | supported (version unverified) | In use. |
| `scroll-snap-type`, `scroll-snap-stop` | 11, 15 | 69, 75 | A swipe pager can be built on scroll snap. |
| `content-visibility` | 18.0 | 85 | Enhancement only. |

Other platform facts:

- **Android 9 devices stop at Chromium 138** (verified for Chrome, https://groups.google.com/a/chromium.org/g/chromium-dev/c/vEZz0721rUY; that the webview stops there too is an inference). Those devices therefore lack reliable safe-area values and the keyboard viewport change. The device used for motion testing ran WebView 155.
- **iOS back swipe:** the webview's built-in back gesture is not exposed on iOS by the webview library ("Android / iOS: Unsupported", verified, https://github.com/tauri-apps/wry/blob/dev/src/wkwebview/mod.rs), and WebKit skips history entries pushed by script without a user interaction (https://bugs.webkit.org/show_bug.cgi?id=248303). An edge swipe needs a native plugin or a scripted gesture.
- **Android back:** `onBackButtonPress` exists from the Tauri API 2.9.0 and takes over the default (verified, https://v2.tauri.app/release/@tauri-apps/api/v2.9.0/). Tauri 2.13.0 enables its back callback only while there is somewhere to go back to, so Android 16 can play its back-to-home animation (reported from the 2.13.0 release notes, https://github.com/tauri-apps/tauri/releases; confirm before relying on it); this app resolves Tauri 2.11.5.
- **Haptics:** the official plugin offers `vibrate`, `impactFeedback`, `notificationFeedback` and `selectionFeedback` on iOS and Android only, and warns that cheaper Android phones may not respond (verified, https://v2.tauri.app/plugin/haptics/). Its documented minimum Rust version should be checked against this repository's toolchain. `navigator.vibrate` does not exist in iOS WebKit.

### Research on hiding chrome

- Sticky headers (verified, https://www.nngroup.com/articles/sticky-headers/): keep them small to protect the content-to-chrome ratio; a "partially persistent" header that hides on scroll down and returns on any scroll up is a recommended compromise; animate it in about 300–400 ms; targets at least 1 cm.
- Hidden navigation (verified, https://www.nngroup.com/articles/hamburger-menus/): hiding main navigation roughly halves its discoverability and slows people on mobile; with four or fewer destinations, show them.
- Content-to-chrome ratio (verified, https://www.nngroup.com/articles/content-chrome-ratio/): "Out of sight is truly out of mind".
- WCAG 2.2 (verified): targets at least 24×24 CSS px at AA (https://www.w3.org/WAI/WCAG22/Understanding/target-size-minimum.html) and 44×44 at AAA; anything done by a swipe or drag needs a single-tap alternative (https://www.w3.org/WAI/WCAG22/Understanding/pointer-gestures.html, https://www.w3.org/WAI/WCAG22/Understanding/dragging-movements.html).

### How reading and learning apps handle chrome

| App | Persistent chrome while consuming | Reveal | Next unit | Progress |
|---|---|---|---|---|
| Apple Books (verified, https://support.apple.com/guide/iphone/read-books-iphc1af7c57/ios) | Almost none | Tap the page | Tap the margin or swipe; vertical scrolling is a setting | Slider at the bottom |
| Kindle (verified for the reveal, https://www.amazon.com/gp/help/customer/display.html?nodeId=GLD8QTCF6CVEPT34; the rest unverified) | None | Tap the centre of the screen | Tap or swipe | Footer location or time left |
| YouTube (verified, https://support.google.com/youtube/answer/72689 and https://support.google.com/youtube/answer/7509567) | None in full screen | Tap (unverified); controls auto-hide | Swipe up for full screen, down to leave; double-tap to seek | Scrubber |
| Duolingo (unverified, from memory) | Close button and progress bar on top, one action button at the bottom; no tab bar | Always visible | The bottom button | Top bar fills |
| Khan Academy, Coursera, Medium (unverified, from memory) | Lessons full-screen; Medium's bars hide on scroll down | Scroll up or tap | Next-item control | Varies |

The common pattern: entering content is a full-screen task without the app's tab bar; a tap or a scroll up brings a slim bar back; progress is one thin indicator; moving on is one obvious control.

## Part C: options and recommendation

### Option A: compact static chrome

No scroll behaviour. Remove duplication and dead space.

- Phone top bar keeps Back, a page title or search, the bell and the avatar. Forward, the Alpha badge and the theme menu move into the avatar menu. Targets grow to 44 px wide without changing the 48 px bar.
- The player becomes a full-screen task: the global top bar and tab bar are not shown; one 56 px header (back, lesson title opening the outline, progress) and the 49 px footer remain. The element header's duplicate title and progress go.
- Immersive routes stop receiving the 136 px end padding (the 89 px band). Settings uses the top bar for its section title and back.
- The chat button stops reserving a shelf: it moves into the top bar or the tab bar, or floats over content without padding.

### Option B: hide on scroll, app-wide

The top bar leaves on scroll down and returns on any scroll up; the tab bar shrinks or hides the same way, as on iOS 26.

### Option C: immersive lesson reader

Built on A's full-screen player. In text lessons the header and footer hide on scroll down and return on scroll up or a tap; a thin progress rail stays. Video and plugin lessons toggle chrome on a tap outside the content's own controls. Assessments keep static chrome.

### What each saves

Persistent app chrome in px; the saving against today is in brackets.

| Screen | Today | A | B (while scrolled) | A + C (while reading) |
|---|---|---|---|---|
| Ordinary pages | 95 | 95 (0) | 0–47 (48–95) | 95 (0) |
| Lesson player, course | 203 | 105 (98) | about 108 (95) | 4 for the rail (199) |
| Lesson player, tutorial | 144 | 105 (39) | about 49 (95) | 4 (140) |
| Settings, section list | 308 | 163 (145) | 213 or more (95) | 163 (145) |
| Settings, one section | 245 | 95 (150) | 150 or more (95) | 95 (150) |
| Live call | 302+ | 118 for header and controls (184+) | not applicable | 118 |

On an iPhone 15 the lesson player's content area goes from 548 px to about 646 px under A and about 747 px while reading under A + C.

### Risks

| Risk | A | B | C |
|---|---|---|---|
| Accessibility | Low. Larger targets help | High. Material disables hiding under a screen reader, and a webview cannot detect one; needs a setting and focus-based reveal | Medium. Tap-to-reveal needs a visible, focusable alternative; a swipe may never be the only way |
| Discoverability | Low. Losing the tab bar in the player follows the guideline's modal exception, with a clear close control | Medium. Four tabs is the case where research says keep them visible | Medium. Mitigated by showing chrome on entry, at the end of a lesson and on any scroll up |
| Webview jank | None | High. Many separate scrollers (page, lesson body, settings, sheets), no CSS scroll timelines before iOS 26, so scripted transforms on every page | Medium. One scroller, one screen |
| Keyboard | None | Medium. Must not fight the iOS keyboard handling | Low. Chrome stays revealed while a field has focus |
| Safe areas | Low. Should include the Android inset fallback | Medium. Hidden bars still owe the insets | Medium. Same, on one screen |
| Plugins and assessments | None | Low | Medium. Plugin content runs in a frame, so its scrolling and taps are invisible to the shell; keep chrome static there unless the plugin reports scroll. Assessments stay static |
| Motion rules | None | Must snap under Reduced and Off | Same |

### Recommendation

**A first, then C. Not B.**

- A is nearly all gain: 98 px back in every lesson and 145–184 px in Settings and calls, with no new behaviour to learn and no scroll code. It also fixes the band, the duplicate progress and the small targets.
- C puts the remaining effort where the owner's goal points, the reading experience, on one scroller the app fully controls. It matches what Books, Kindle and the guidelines' full-screen advice describe.
- B's best case is 95 px on list pages that are browsed, not read, and it carries the worst risks: accessibility, many scrollers, and no native scroll timelines on the minimum iOS. If wanted later, a top-bar-only version (enter-always) is the safe subset; the four-tab bar should stay put.

### Content navigation delight candidates

| Candidate | What it is | Cost |
|---|---|---|
| Single progress rail | One segmented rail (a segment per lesson, grouped by chapter) replacing the three progress displays; tap opens the outline | S |
| Lesson in the URL | Write `?element=` on every lesson change so deep links, restore and Back work per lesson | S |
| Larger targets | 44 px minimum for back, outline, top-bar buttons; tab labels to 11 px or more | S |
| End-of-lesson card | A "Next: lesson title" card with the centre action at the end of each lesson, in place of a permanent footer | S |
| Reading position bar | A thin bar showing position within the current lesson, scripted with a CSS timeline as enhancement | S |
| Resume where you left off | Remember the last lesson and scroll offset per course; Home's hero continues there | M |
| Scroll restore and reset | New pages start at the top; Back returns to the previous position in lists | M |
| Outline sheet polish | Drag to dismiss, open scrolled to the current lesson, chapter progress, search in long courses | M |
| Android inset fallback | Inject the four inset variables natively, as the docs already describe, for webviews below 144 | M |
| Predictive back on Android | Move to a Tauri release with the back-callback fix; register a handler only where a sheet must close first | M |
| Lesson change transition | A short directional slide or cross-fade, as a View Transition where supported, off under Reduced and Off | M |
| Haptics | Selection tick on tab and lesson change, success on completion, behind the motion setting or its own | M |
| Swipe between lessons | A horizontal pager on scroll snap, with the buttons kept. Conflicts with the iOS 26 whole-screen back swipe, wide code blocks and plugin frames | L |
| iOS edge-swipe back | A native plugin or scripted edge gesture, since the webview library does not expose it on iOS | L |
| Pull-to-refresh | Not recommended: content is local-first and overscroll is deliberately off | — |

## Open decisions for the owner

1. **Player as a full-screen task:** may the lesson player hide the global top bar and tab bar entirely?
2. **Hide on scroll:** nowhere, in lessons only (recommended), or across the app?
3. **Tap to reveal:** acceptable in text lessons, or scroll-up only?
4. **Phone top bar:** which of Forward, the Alpha badge and the theme menu may move into the avatar menu? Search as a field or an icon?
5. **Chat entry:** keep the floating button (and its reserved space), or move it into a bar?
6. **Tab bar membership:** Home, Live Tutoring, Classrooms and Skill Graph today, with no Courses or learning tab. Is that the right four?
7. **Swipe between lessons:** wanted, given the iOS 26 back-swipe conflict?
8. **Back inside a course:** should Back step through lessons, or leave the course in one step?
9. **Resume:** per lesson or to the exact position, and should it follow the learner across devices?
10. **Assessments:** keep app navigation visible during an attempt, or lock the screen down to the attempt?
11. **Older devices:** is progressive enhancement acceptable (View Transitions and scroll timelines only on newer systems), and should Android 9 get the native inset fallback or a raised minimum?
12. **Android status bar:** keep it hidden, which saves its height but hides the clock and battery?
13. **Haptics:** wanted, and with its own setting?

## Limits of this research

- All sizes are computed from source, not measured. The live-call layout, the tutor button overlap, the search overlay's top edge and the system insets need a device pass on both platforms.
- Whether `<main>` keeps a stale scroll offset between pages was not observed, only inferred from the absence of any reset.
- Material 3 guideline text on hiding bars, bar heights on iOS, and the Duolingo, Khan Academy, Coursera and Medium rows are unverified.
- The `interactive-widget` support in Safari is in a beta release at the time of writing.
