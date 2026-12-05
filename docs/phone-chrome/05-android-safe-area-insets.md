# Android safe-area insets from the native shell

Triage: ready-for-agent
Type: task
Repos: alexandria
Part of: docs/phone-chrome-spec.md

Spec: Safe areas; Testing Decisions → Manual device checklist.

## What to build

- `MainActivity.kt` reads the window insets (system bars and display cutout) and sets `--sat`, `--sab`, `--sal` and `--sar` on the document root in CSS pixels, on start once the page exists and whenever the insets change (rotation, navigation mode). The stylesheet's `safe-area-*` utilities already prefer these variables over `env()`.
- The status bar stays hidden, so the top value is the cutout. The minimum Android version (API 28) does not change. iOS is untouched.
- The mobile build guide's "Safe-area insets" paragraph then describes real code. Check its wording against what was built; propose any edit to the owner and wait for the go-ahead.

## Acceptance criteria

- [ ] On an API 28 emulator image with a display cutout, with gesture and with three-button navigation: the tab bar, player footer and top bar clear the cutout and the navigation bar; after rotation the side insets follow. Noted in the ticket Notes.
- [ ] On a current emulator image the four variables equal the WebView's own `env()` values (read over the WebView's DevTools protocol), so nothing is padded twice.
- [ ] The Android debug build succeeds with `minSdk` unchanged.
