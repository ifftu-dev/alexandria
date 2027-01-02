# Vendored third-party crates

Three bodies of third-party code live under `crates/`: the iroh-live derived
media crates (the bulk of this file) and, each with its own section at the end,
the mobile push plugin and Studio's speech engine.

`crates/iroh-moq`, `crates/moq-media` and `crates/live` are **not original
Alexandria work**. They derive from [`n0-computer/iroh-live`][upstream], which is
Copyright (C) 2025 N0, INC and licensed `MIT OR Apache-2.0`.

Alexandria distributes them under the **Apache License 2.0**, a copy of which sits
in each of those three directories as `LICENSE-APACHE`. (Upstream offers a dual
grant, but its `LICENSE-MIT` file is byte-identical to `LICENSE-APACHE` — only the
Apache text is actually supplied — so electing Apache-2.0 is the unambiguous
reading. Apache-2.0 is compatible with the AGPL-3.0-or-later that covers the rest
of this repository.)

This file exists because Apache-2.0 §4 requires it in substance: recipients get
the licence, modified files say they were modified, and upstream's copyright and
attribution notices are retained rather than quietly absorbed.

## Provenance chain

| Step | Where | Reference |
|---|---|---|
| Upstream | `github.com/n0-computer/iroh-live` | Copyright (C) 2025 N0, INC |
| Alexandria's working copy | `github.com/ifftu-dev/iroh-live` | standalone repo, created 2026-03-05 |
| Revision vendored from | `ifftu-dev/iroh-live` | `a7e3e0fa8c073021d7e140813197705eb0f670fd` (2026-03-26) |
| Vendored into this repo | commit `19bb430` | *"feat(storage): iroh 1.0 P2P storage layer + in-tree MoQ crates"* |

`ifftu-dev/iroh-live` is a clone rather than a GitHub fork, so the platform
records no parent link. The upstream relationship is real regardless, and this
table is the record of it.

Upstream ships no `NOTICE` file, so Apache-2.0 §4(d) has nothing to propagate.

## What is upstream's and what is ours

**The per-file `// Copyright 2025 N0, INC` header is the authority.** A file
carrying it is N0's work, whether or not Alexandria has since edited it. Those
headers must not be removed.

- **`crates/iroh-moq`** — N0's, with `src/lib.rs` modified in place. Alexandria
  wrote `src/membership.rs`, the proof that both ends of a media connection
  belong to the same call.
- **`crates/moq-media`** (~10,300 lines) — overwhelmingly N0's: the MoQ
  container and catalog plumbing, the ffmpeg codec layer, Opus, the audio
  backends, and the VideoToolbox codecs. Alexandria wrote `src/android/mod.rs`
  and `src/android/camera.rs` (the NDK Camera2 backend, ~870 lines, written
  because no Rust capture crate supports Android), `src/preview.rs` (JPEG
  encoding of video frames for the webview) and `tests/live_latency.rs` (an
  end-to-end check that a slow receiver does not build up delay), and has
  modified a number of N0's files in place.
- **`crates/live`** (~930 lines) — Alexandria's, and it *replaced* the vendored
  `iroh-live` crate rather than wrapping it (commit `19d3293`). It is listed here
  anyway because `src/rooms.rs` is a port of N0's room layer rather than a
  clean-room implementation, which makes it a derivative work.

Do not compare this tree against upstream's current `main` to infer authorship.
Upstream restructured after the March 2026 fork point — `pipeline/`,
`adaptive.rs`, `transport.rs` and others do not correspond to anything here — so
a path-level diff reports N0's own files as though they were new.

## Modifications

Alexandria has modified this code in two phases, and only the second is visible
in this repository's history:

1. **In `ifftu-dev/iroh-live`, before `19bb430`.** Not enumerable from here. The
   clearest surviving trace is `src/videotoolbox/camera.rs`, which arrived at
   import already containing `AlexandriaFrameDelegate` and an
   `org.alexandria.camera` dispatch queue.
2. **In this repository, since `19bb430`.** `git diff 19bb430 HEAD --
   crates/moq-media crates/iroh-moq` is authoritative. As of this writing, in
   `crates/moq-media`: `Cargo.toml`, `src/lib.rs`, `src/audio.rs`, `src/av.rs`,
   `src/capture.rs`, `src/publish.rs`, `src/subscribe.rs`, `src/ffmpeg/mod.rs`,
   `src/ffmpeg/video/decoder.rs`, `src/ffmpeg/video/encoder.rs`,
   `src/ffmpeg/video/util.rs`, `src/ffmpeg/video/util/rescaler.rs`,
   `src/videotoolbox/mod.rs`, `src/videotoolbox/camera.rs`,
   `src/videotoolbox/decoder.rs`, `src/videotoolbox/encoder.rs`, and the
   Alexandria-authored `src/android/`, `src/preview.rs` and
   `tests/live_latency.rs`; in `crates/iroh-moq`: `Cargo.toml`,
   `src/lib.rs` and the Alexandria-authored `src/membership.rs`. Each modified N0 file carries a *Modified by Pratyush Pundir*
   line under N0's header.

Because phase 1 cannot be enumerated precisely, **treat every file in
`crates/moq-media` as potentially modified from upstream.** That is the honest
position and the one this notice takes.

## If you are adding to these crates

Keep N0's copyright headers. Add a modification notice beneath the existing
header rather than replacing it. New files that contain no upstream code get an
`Pratyush Pundir <pratyush@alexandria.ifftu.dev>` copyright header instead,
as `src/android/` does.

Taking an upstream fix requires reconciling by hand — there is no shared history
with `n0-computer/iroh-live` to rebase onto.

[upstream]: https://github.com/n0-computer/iroh-live

## `crates/tauri-plugin-mobile-push`

**Not original Alexandria work.** Vendored from
[`muni-town/tauri-plugin-mobile-push`](https://github.com/muni-town/tauri-plugin-mobile-push)
(itself a fork of `yanqianglu/tauri-plugin-mobile-push`), Copyright (C) Yanqiang
Lu and contributors, licensed `MIT OR Apache-2.0`. Alexandria distributes it
under the **Apache License 2.0**; both licence texts are kept in the crate
directory as upstream shipped them.

| Step | Where | Reference |
|---|---|---|
| Upstream | `github.com/yanqianglu/tauri-plugin-mobile-push` | crate version 0.2.0 |
| Fork vendored from | `github.com/muni-town/tauri-plugin-mobile-push` | commit of 2026-10-12, "fix(ios): install the notification-center delegate at plugin init" |
| Vendored into this repo | branch `feat/notifications`, 2026-10-20 | |

Why vendored rather than depended on: the crate is not on crates.io, its
`links` key means only one copy may exist in the build, and the iOS half
injects methods into the tao-generated `AppDelegate` at runtime — a thing
Alexandria already patches (`patches/tao`), so the two have to be reviewed
together.

### Modifications

- `Cargo.toml`: `publish = false`.
- `guest-js/` dropped. Alexandria drives the plugin from Rust; nothing in the
  webview calls it.
- `src/events.rs`: a Rust listener registry (`subscribe`) beside the JS
  channel registry, fed by the same `emit`; a sticky tap is replayed to a Rust
  subscriber exactly as to a JS listener.
- `src/lib.rs`: `request_permission` and `get_token` exported as plain Rust
  functions over the command bodies, and `subscribe` re-exported.
- `ios/Package.swift`, `ios/Sources/MobilePushPlugin.swift`: the token is a
  Firebase Cloud Messaging registration token on iOS as on Android. The
  plugin still obtains the APNs token by method injection, then hands it to
  `FirebaseMessaging` (a new SwiftPM dependency on `firebase-ios-sdk`) and
  reports the FCM token Firebase issues for it; token refreshes come from
  `MessagingDelegate`. Firebase is configured from `GoogleService-Info.plist`
  in the app bundle and is simply off without it. The app sets
  `FirebaseAppDelegateProxyEnabled` to false so Firebase does not swizzle
  the same methods. Minimum iOS raised to 15 (Firebase 13). FCM token diagnostics
  omit token material.
- `android/src/main/java/app/tauri/mobilepush/MobilePushPlugin.kt`: forwards
  native receipt/token/tap events to Rust, filters notification tap extras,
  and reports unavailable Firebase configuration through the token command.
- `android/build.gradle.kts` and `android/src/test/`: add a JVM regression
  test for the real native token command with Firebase configuration absent.
- Rust and Swift event handling retain recipient-bound tap data across native
  startup until the application subscribes; the app owns recipient validation.

Taking an upstream change requires reviewing and reapplying these modifications
alongside the change notices in the modified source files.

## `crates/alexandria-voice`

Studio's text to speech: the Kokoro part of [`any-tts`](https://crates.io/crates/any-tts)
0.2.0 (commit `39154d2174185665c7b7e8e47eec7063e5a09b7e`), licensed
`MIT OR Apache-2.0` and distributed here under Apache-2.0 (`LICENSE-APACHE`).
Its English dictionary lookup, `src/kokoro/g2p/`, comes from `voice-g2p` 0.2.2
and keeps its own licence files and notice.

It is vendored because the published crate brings every model it supports, a
second copy of candle and a 43 MB binary. What changed:

- Only Kokoro is left, without Japanese, whose dictionary alone is larger than
  the rest of the crate.
- It uses the app's candle version. Weights load from safetensors: that
  version's reader for PyTorch files misreads Kokoro's recurrent layers.
- The dictionaries are stored compressed.
- `src/lib.rs` is Alexandria's own: one model, its voices, and `speak`.

The model itself is not in this repository. It is downloaded as a pinned pack
(`src-tauri/src/model_packs/voice.rs`).
