# Haptics for lesson completion and tab changes

Triage: ready-for-agent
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

- [ ] Rust registry test: the haptics setting is device-scoped and on by default (prior art: `motion_preference_is_a_device_setting`).
- [ ] Vitest: the gate stays silent with the switch off and on desktop, fires under Reduced motion with the switch on, and sends a success notification for completion and a selection tick for a tab change.
- [ ] Desktop UI: the switch is absent from the Motion settings at desktop.
- [ ] iOS simulator and Android emulator: the app builds and runs with the plugin and the switch shows in Motion settings.
- [ ] `cargo fmt --check`, `cargo clippy -- -D warnings`, `cargo check` for iOS with `--features tutoring-video-ios`, `vue-tsc` and Vitest pass.
