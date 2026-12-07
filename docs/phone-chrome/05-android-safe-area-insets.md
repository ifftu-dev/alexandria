# Android safe-area insets from the native shell

Triage: ready-for-human
Type: task
Repos: alexandria
Part of: docs/phone-chrome-spec.md

Spec: Safe areas; Testing Decisions → Manual device checklist.

## What to build

- `MainActivity.kt` reads the window insets (system bars and display cutout) and sets `--sat`, `--sab`, `--sal` and `--sar` on the document root in CSS pixels, on start once the page exists and whenever the insets change (rotation, navigation mode). The stylesheet's `safe-area-*` utilities already prefer these variables over `env()`.
- The status bar stays hidden, so the top value is the cutout. The minimum Android version (API 28) does not change. iOS is untouched.
- The mobile build guide's "Safe-area insets" paragraph then describes real code. Check its wording against what was built; propose any edit to the owner and wait for the go-ahead.

## Acceptance criteria

- [ ] On an API 28 emulator image with a display cutout and three-button navigation: the tab bar, player footer and top bar clear the cutout and the navigation bar; after rotation the side insets follow. Noted in the ticket Notes. Layout was checked with the measured values, not on the device. See the 2026-12-06 Notes.
- [x] On an API 29 or later emulator image with a display cutout and fully gestural navigation: the same three surfaces clear the cutout and the gesture area; after rotation the side insets follow. Noted in the ticket Notes.
- [ ] On a current emulator image the four variables equal the WebView's own `env()` values (read over the WebView's DevTools protocol), so nothing is padded twice. Met for the cutout. For system bars, see the 2026-12-06 Notes.
- [x] The Android debug build succeeds with `minSdk` unchanged.

## Notes

### 2026-12-05

- `ed8d0c23` publishes cutout and system-bar insets on page startup and on inset changes. It leaves WebView inset dispatch intact and rounds up to whole CSS pixels as Chromium does. `ce44add5` excludes the hidden status bar on older Android. `70a2b6e6` applies the native values beyond the phone breakpoint and reserves the gesture inset below the landscape player controls.
- Measured the running debug WebView over DevTools. Each tuple below is in CSS pixels, ordered **top, right, bottom, left**. Rotations updated the existing document.

| Android and navigation | Orientation | Native properties | CSS environment |
|---|---|---|---|
| API 28, three buttons, no cutout | Portrait | 0, 0, 48, 0 | 0, 0, 0, 0 |
| API 28, three buttons, no cutout | Landscape | 0, 48, 0, 0 | 0, 0, 0, 0 |
| Android 16, tall cutout, gestures | Portrait | 52, 0, 24, 0 | 52, 0, 0, 0 |
| Android 16, tall cutout, gestures | Landscape | 0, 0, 24, 52 | 0, 0, 0, 52 |
| Android 16, tall cutout, three buttons | Portrait | 52, 0, 48, 0 | 52, 0, 0, 0 |
| Android 16, tall cutout, three buttons | Landscape | 0, 48, 0, 52 | 0, 0, 0, 52 |

- The API 28 controller failed twice while selecting a cutout. Its stock WebView 66 also rejected the production JavaScript bundle before Vue mounted, so the top bar, tab bar and player could not be inspected on this device. A symbol-stripped debug install was used to recheck the legacy fix. Stock fully gestural navigation starts at API 29. Owner decision requested on accepting separate API 28 three-button and later Android gesture coverage. [Android gesture navigation](https://developer.android.com/develop/ui/views/touch-and-input/gestures/gesturenav)
- Android 16 shipped with WebView 133 on this emulator. The environment values tracked the cutout but omitted the navigation bar. In portrait, the rendered onboarding layout had 52 px top and 48 px bottom padding with three buttons. Full parity still needs a WebView with system-bar environment insets. The proposed guide edit would qualify the opening sentence under “Safe-area insets” to say that older Android WebViews may report zero for system bars. [Chromium WebView inset support](https://chromium.googlesource.com/chromium/src/+/HEAD/android_webview/docs/insets.md)
- All ten Android JVM tests passed. The conversion tests caught fractional cutout rounding, and both landscape layout tests failed before their fixes. After integrating the compact top bar and player footer in `17311262`, all 108 safe-area, phone-shell, phone-player and phone-top-bar tests passed across Chromium and WebKit. All 11 player unit tests passed. The debug APK manifest reports minimum SDK 28 and target SDK 36.

### 2026-12-05 (later)

- The owner approved the corrected test matrix: three-button navigation on API 28, and fully gestural navigation on API 29 or later, since full gesture navigation starts at API 29. The acceptance criteria above now say this.

### 2026-12-06

- Rebuilt the debug APK from `6602cc5d`, which has the integration tip `43faa884` merged in. Installed it on both emulators. Measured over the WebView's DevTools protocol. Each tuple below is in CSS pixels, ordered **top, right, bottom, left**.

| Android and navigation | Orientation | Native properties | CSS environment | Rendered layout |
|---|---|---|---|---|
| API 28, three buttons, tall cutout | Portrait | 48, 0, 48, 0 | not rendered | WebView 66 cannot run the app |
| API 28, three buttons, tall cutout | Both landscapes | 0, 48, 0, 48 | not rendered | WebView 66 cannot run the app |
| Android 16, gestures, tall cutout | Portrait | 52, 0, 24, 0 | 52, 0, 0, 0 | Top bar starts at 52. Tab bar ends at 915 with 24 bottom padding. Player footer has 26 bottom padding (2 + 24). |
| Android 16, gestures, tall cutout | Landscape | 0, 0, 24, 52 | 0, 0, 0, 52 | Top bar starts at x 52. Player footer is 52 from the left with 36 bottom padding (12 + 24). |
| Android 16, gestures, tall cutout | Back to portrait | 52, 0, 24, 0 | 52, 0, 0, 0 | Same as the first portrait row. |

- On API 28 the app does not run, so the layout was checked another way. The stock WebView 66 stops at `SyntaxError: Unexpected token ?` in the main bundle, so Vue never mounts. The bundle uses newer syntax and the stylesheet uses cascade layers (`CSSLayerBlockRule` is undefined there). The image has no Play Store to update the WebView. The native shell still published the right values on that device. Three new cases in `tests/desktop-ui/android-safe-area.spec.ts` apply them at its 412 × 846 viewport. In portrait the top bar starts at 48 and the tab buttons and player Next end at or above 798. In landscape the top bar spans 48 to 798. All 10 cases in the spec passed in Chromium and WebKit. Each new case failed when its CSS or player padding was mutated to zero.
- Inset parity on Android 16 (WebView 133): the cutout values match `env()` exactly in both orientations. The navigation-bar value does not, because this WebView reports zero for system bars in `env()`. The closest valid check is that nothing is padded twice. The viewport (412 × 915) covers the whole display, so the WebView does not inset itself. The stylesheet uses `var(--sab, env(…))`, so only one source applies. The rendered padding was 24, not 48. The emulator has no newer WebView.
- The emulator's System UI crashed once when API 28 rotated to landscape with the tall cutout. Dismissing the dialog was enough, and the measurements above were taken afterwards.

- Native follow-up remains open. Check the rendered top bar, tab bar and player footer in portrait and landscape on API 28 with a cutout, three-button navigation and a WebView that can run the app. On a current emulator whose WebView exposes system-bar insets, compare all four native properties with their CSS environment values over DevTools.
