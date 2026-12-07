# Haptics for lesson completion and tab changes

Triage: done
Type: task
Repos: alexandria
Part of: docs/phone-chrome-spec.md
Blocked by: docs/phone-chrome/01-full-screen-task-routes.md

Spec: Haptics (stage 2); Further Notes (plugin build and Android silence); Testing Decisions → Rust command tests, Vitest.

## What to build

- Add the official Tauri haptics plugin on iOS and Android only: the Rust plugin registered under `#[cfg(mobile)]`, the JS package, and a mobile-only capability permission. First check it builds on the repository's pinned Rust toolchain.
- A device-scoped boolean setting in the settings registry, on by default, shown as a switch in `MotionSettings` on mobile platforms and absent on desktop.
- A small gate composable: mobile platform and the switch on. It ignores the motion level (Reduced motion does not silence haptics).
- Two events: a success notification when `Player.vue` completes a lesson, and a selection tick when `MobileTabBar` changes tab. Nothing else vibrates.
- If the plugin fails to build, or is not silent with Android's system haptics off, ship haptics on the platform where they work and hide the switch elsewhere; record which in the ticket Notes.
- New strings go in every locale catalog.

## Acceptance criteria

- [x] Rust registry test: the haptics setting is device-scoped and on by default (prior art: `motion_preference_is_a_device_setting`).
- [x] Vitest: the gate stays silent with the switch off and on desktop, fires under Reduced motion with the switch on, and sends a success notification for completion and a selection tick for a tab change.
- [x] Desktop UI: the switch is absent from the Motion settings at desktop.
- [x] iOS simulator and Android emulator: the app builds and runs with the plugin and the switch shows in Motion settings. (iOS as written. Android builds and runs without the plugin or the switch, under the fallback rule above; see Notes.)
- [x] `cargo fmt --check`, `cargo clippy -- -D warnings`, `cargo check` for iOS with `--features tutoring-video-ios`, `vue-tsc` and Vitest pass.

## Notes

### 2026-12-06

- **Outcome: haptics ship on iOS only; Android has no plugin and no switch.** The fallback in "What to build" applied, because the plugin is not silent on Android with system haptics off.
- **Options surveyed.** The official `tauri-plugin-haptics` is the only maintained Tauri 2 haptics plugin. `navigator.vibrate` does not exist in iOS WebKit, and on Android it would need the same system-setting handling. Capacitor Haptics only runs inside Capacitor. A plugin of our own was not needed for iOS.
- **Toolchain fit.** Plugin 2.4.x needs `tauri` 2.12, and this app resolves 2.11.5. So the crate is held on `~2.3.3` (needs `tauri` 2.10) with the JS package on `~2.3.3`. The lockfile adds only the plugin, with no `tauri` bump. 2.3.3 and 2.4.2 have the same Android source, and their Swift differs only in formatting and a `public` modifier. It builds on the pinned 1.91.0 toolchain. Checked: desktop clippy, `cargo check` for `aarch64-apple-ios` with `tutoring-video-ios`, the iOS simulator `.app` (the plugin's Swift symbols are linked in), and a debug Android APK.
- **Android with system haptics off (Android 16 emulator).** The plugin was installed and both commands were called over WebView DevTools, with Touch feedback first on and then off (Settings › Vibration & haptics). `dumpsys vibrator_manager` showed:
  - The selection tick (one 50 ms step) is reclassified as usage `TOUCH`. It played with Touch feedback on and was `ignored_for_settings` with it off.
  - The success pattern has four steps, so the system does not treat it as touch feedback. It stays usage `UNKNOWN` and `finished` (played for 257 ms) with Touch feedback off.
  - Cause: the plugin calls `Vibrator.vibrate` with no vibration attributes. Android only maps such a call to touch feedback when the effect is a short, simple haptic, so the success pattern is not mapped. Android 9 (the API 28 image) was not run, because this app cannot run on its stock WebView (ticket 05). Its vibrator service also ignores the Touch vibration switch for such calls. The Touch feedback setting was restored afterwards.
- **What shipped.** The `ui.haptics` registry key is device-scoped, a bool, and on by default. `useHaptics()` is the gate: haptics run only on iOS with the switch on, the motion level is ignored, and plugin failures are swallowed. It exposes only `lessonCompleted()`, a success notification, and `tabChanged()`, a selection tick. The switch sits in `MotionSettings` only where the gate is available. `Player.vue` calls it once, when `markComplete` completes an element that was not already completed. `MobileTabBar` calls it only when the tab actually changes. The plugin is registered under `#[cfg(target_os = "ios")]`, and the `ios` capability (`platforms: ["iOS"]`) grants only `notification-feedback` and `selection-feedback`. Android therefore also gets no `VIBRATE` permission. Strings are in all nine catalogs.
- **Device evidence.**
  - iPhone 18 Pro simulator (iOS 27): the switch shows under Motion, on by default, and turning it off persists. Changing tab logs UIKit `UISelectionFeedbackGenerator` calls. They show "cannot play" (`enabled=0`) because the simulator has no haptic engine, but they prove the native path and permission work. UIKit feedback generators already respect the iOS System Haptics setting.
  - Android 16 emulator, rebuilt APK with the final code: the plugin classes are absent from the APK, the Motion settings have no switch, and changing tab records no vibration.
  - Not run: lesson-completion haptics end to end on a device (covered by Vitest), and anything on a real phone (ticket 11).
- **Tests.**
  - Rust: `haptics_preference_is_a_device_setting_on_by_default`. It failed before the key existed, then passed. All 43 `settings::` tests pass.
  - Vitest: `useHaptics.test.ts`, 9 cases. Covered: success on completion, tick on tab change, silent with the switch off, silent on macOS, Windows, Linux and Android, fires under Reduced and Off, the switch writes `set_setting`, and errors are swallowed. The Android case failed before the change to iOS only. Full suite: 1,246 passed.
  - Desktop UI: `haptics-setting.spec.ts`, 5 cases on Chromium and WebKit. The switch is absent on macOS, Windows, Linux and Android. On iOS it shows, and the tab tick is silent when the switch is off and sends one `selection_feedback` when it is on. Adding macOS to the gate made the macOS case fail. The related motion, phone, reading-mode and Android Back specs pass: 248 tests.
- **Follow-up proposal (owner).** Android haptics could return with a small upstream fix that passes touch vibration attributes (or uses `performHapticFeedback`) for the success pattern. Then remove `'android'` from the gate's exclusion and register the plugin under `cfg(mobile)` again. Not done here, because the ticket chose the fallback.
- **Commits.** `448c6f90` adds the switch, gate, strings and tests. `14c4d3f9` registers the plugin. `9f65e1f7` restricts haptics to iOS. `1057ec1e` merges the integration tip.
