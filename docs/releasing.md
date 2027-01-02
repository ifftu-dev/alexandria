# Releasing Alexandria

Status: live
Updated: 2027-01-02

How the CI/CD workflows are laid out, how to cut a release, and the secrets
they need.

## Workflows

| Workflow | File | Trigger | Publishes |
| :--- | :--- | :--- | :--- |
| CI | [`ci.yml`](../.github/workflows/ci.yml) | every push and pull request | no |
| Validate (Desktop) | [`validate-desktop.yml`](../.github/workflows/validate-desktop.yml) | manual, with an immutable tag | no (artifacts on the run) |
| Validate (Mobile) | [`validate-mobile.yml`](../.github/workflows/validate-mobile.yml) | manual, with an immutable tag | no (artifacts on the run) |
| Release (Desktop) | [`release-desktop.yml`](../.github/workflows/release-desktop.yml) | push of a `v*` tag, or manual | GitHub release + updater metadata |
| Release (Mobile) | [`release-mobile.yml`](../.github/workflows/release-mobile.yml) | push of a `v*` tag, or manual | GitHub release, TestFlight, Google Play internal track |
| Release Cache Warm | [`release-cache-warm.yml`](../.github/workflows/release-cache-warm.yml) | dependency or build-workflow change on the default branch, daily schedule, or manual | no (build caches only) |

The validate and release entrypoints are thin wrappers over two reusable
workflows, [`desktop-shared.yml`](../.github/workflows/desktop-shared.yml) and
[`mobile-shared.yml`](../.github/workflows/mobile-shared.yml). In release mode
both call [`plugin-screens.yml`](../.github/workflows/plugin-screens.yml), which
publishes the [plugin screens](#plugin-screens-and-the-prerelease).

### Dispatch defaults

| Workflow | Default platforms | Notes |
| :--- | :--- | :--- |
| Validate (Desktop) | macOS, Linux x86_64, Windows | Linux ARM64 is opt-in. `dev_seeding` is off by default |
| Validate (Mobile) | Android | iOS is opt-in so the macOS runner is only used intentionally. iOS export defaults to `debugging`. Android uses a temporary CI keystore |
| Release (Desktop) | macOS, Linux x86_64, Windows | Linux ARM64 is opt-in. Updater artifacts are signed |
| Release (Mobile) | Android, iOS | iOS export defaults to `app-store-connect` |

A tag push runs both release workflows with these defaults. Dispatch a workflow
by hand from the **Actions** tab to override them or to re-run against an
existing tag.

## Cutting a release

1. Make sure the `Release Readiness` CI job is green (see below).
2. Create and push a tag. **It must start with `v`**; that prefix is what the
   release workflows trigger on, so a tag without it publishes nothing.

   ```bash
   git tag v0.0.1-alpha.2
   git push origin v0.0.1-alpha.2
   ```

3. `Release (Desktop)` and `Release (Mobile)` start automatically. The GitHub
   release is a public prerelease while they build, and becomes the latest
   release when the desktop workflow finishes.

To validate a build without publishing:

1. Push the commit and an immutable tag for it. Use a tag that does **not**
   start with `v` (for example `0.6.1-dev-seeds.20261003.1`) so the release
   workflows do not fire.
2. Run `Validate (Desktop)` and/or `Validate (Mobile)` with that tag.

To build a commit that has no tag, set `source_sha` to its full SHA. `tag` then
only names the version and does not have to exist.

Validation builds may set `dev_seeding=true` to enable **Settings → Developer →
Test data** (see [demo setup](demo/setup.md#development-test-data-picker)).
Release workflows never enable `dev-seeding`. Validation artifacts are attached
to the workflow run and are never uploaded to the app stores.

### Plugin screens and the prerelease

Built-in plugin screens are not in the app. Devices download them from the
tag's GitHub release, so they must be public before a store build is. Each
release workflow does this before the mobile builds start:

1. Creates a draft release for the tag, or reuses the existing release as it is.
2. Uploads the screen files that are missing or different.
3. Turns a draft into a public prerelease and checks that a screen file
   downloads without signing in.

The desktop workflow's `finalize` job then marks the release as the latest one,
once the screens and every selected desktop build have succeeded. It runs only
with `sign_updater` on. The updater follows the latest release, so it does not
offer a prerelease.

Either workflow can run alone or again. To ship to TestFlight first, cancel the
desktop run and re-run it later; the release stays a prerelease until then.

If a build fails, the prerelease stays public without all its installers.
Re-run the failed workflow to complete it: **Re-run failed jobs** and **Re-run
all jobs** both work. A run for some platforms keeps the others in
`latest.json` if their installers are still on the release, are of this
version, and all three signatures verify. Delete the release only if no store
build of that tag was uploaded, because those builds download their screens
from it.

### Validation vs release builds

Validation is tuned for fast feedback, so a passing validation run is not a
byte-for-byte rehearsal of a release.

**Compiler settings.** The validate workflows take a `release_profile` input,
applied as `CARGO_PROFILE_RELEASE_LTO` and `CARGO_PROFILE_RELEASE_CODEGEN_UNITS`
to the app and CLI builds (desktop) and the native builds (mobile). Plugin
screens, the wasm verifier and the updater signer always keep `Cargo.toml`'s
settings.

| `release_profile` | LTO, codegen units | Use |
| :--- | :--- | :--- |
| `auto` (mobile validation default) | per platform, below | Fast mobile checks |
| `thin-8` (desktop validation default) | thin, 8 | Desktop and iOS validation |
| `fat-4` | fat, 4 | Android validation |
| `fat-1` | fat, 1 | Production parity: the same compiler settings releases ship |

With `auto`, Validate (Mobile) uses `fat-4` for Android and `thin-8` for iOS,
even when both platforms build in the same run. Choose a named profile to
apply it to both platforms. Select `fat-1` to match release compiler settings.
Validate (Desktop) defaults to `thin-8` and offers only named profiles.

Release workflows pin `fat-1`, which is `Cargo.toml`'s `[profile.release]`.
[`scripts/ci/release_build.py`](../scripts/ci/release_build.py) refuses any
other profile in release mode. Choose `fat-1` when validating speed, binary
size or a compiler-sensitive change before tagging.

**Signing and packaging.**

| Platform | Validation | Release (`sign_updater` on, the default) |
| :--- | :--- | :--- |
| macOS | Ad-hoc signed (`-`), not notarized, no updater archive | Developer ID signed and notarized, signed updater archive |
| Windows | Unsigned installer | Authenticode-signed when `WINDOWS_CERTIFICATE` is set |
| Linux | No updater signatures | Updater signatures on the AppImage and `.deb` |
| Android | Signed after the build with a throwaway key made on the runner | Signed after the build with `ANDROID_KEYSTORE`. The run fails if a signing secret is missing |
| iOS | `debugging` (default): unsigned simulator build. `release-testing` and `app-store-connect`: distribution-signed, never uploaded | Distribution-signed. `app-store-connect` (default) also uploads to TestFlight |

Validation desktop builds use a config with updater artifacts switched off
(the `desktop-validation` mode of
[`prepare-tauri-config.mjs`](../scripts/prepare-tauri-config.mjs)).

### Native build caches

Rust caches, and Android's Gradle dependency cache, are keyed by platform and
the profile the platform builds (`auto` resolves first). A build only reuses
entries made with the same compiler settings. The shared workflows take a `rust_cache` mode:

| `rust_cache` | Restores | Saves |
| :--- | :--- | :--- |
| `restore-only` (validation default) | yes | never |
| `warm` | yes | only from validation runs on the default branch |
| `cold` | no | never, for clean timings |

Manual validation defaults to `restore-only`, so a validation run never adds
entries to the repository's cache budget. Pick `warm` explicitly to save the
entries a run builds. Release runs restore but never save. Tag runs cannot
share caches with other tags, and release runs carry signing material.

`Release Cache Warm` keeps `fat-1` entries on the default branch so tag builds
start warm. It runs in these cases:

- A push to the default branch that changes `Cargo.lock`, a `Cargo.toml`,
  `.cargo/`, the Rust toolchain file, `patches/`, Android Gradle build files,
  or the cache or shared build workflows. It rebuilds every warmed platform.
- A daily schedule, which rebuilds only platforms whose entries were evicted
  (unused for 7 days, or pushed out of the repository's cache budget).
- A manual dispatch, where `force` rebuilds platforms that already have
  entries.

It builds `fat-1` only, for macOS, Linux x86_64 and ARM64, and Android. It
never warms iOS, whose release build needs signing secrets the warm job does
not get. It does not warm Windows either, because its large entry saves only a
couple of minutes. An Android build that fails saves no Rust entry, since an
incomplete one would block the complete one. The warm job uploads no build
artifacts and skips the per-device size reports described below. `thin-8` and
`fat-4` entries come only from validation runs dispatched on the default branch
with `rust_cache=warm`. Those entries share the cache budget with the release
entries, and the daily warm run rebuilds any release entry they push out.

### Build metrics and sizes

Every desktop and mobile build job that reaches its build step uploads a
`build-metrics-<platform>` artifact (kept 30 days) and writes a table to the
run summary. It covers phase durations, cache hits, the compiler settings used
and the sizes of the job's outputs. Sizes are read from the files on the
runner and labelled by kind:

| Kind | Meaning | Examples |
| :--- | :--- | :--- |
| build | Intermediate output, not shipped as is | Main binary, CLI sidecar, Rust libraries, iOS `.app` |
| archive | Store upload that devices never download as is | `.aab`, `.ipa` |
| download | The file users or the updater download | `.dmg`, macOS updater archive, `.AppImage`, `.deb`, Windows installer, `.apk` |
| install | Installed footprint | macOS `.app`, and the `Installed-Size` a `.deb` declares |

A size reads `not produced` when the build made no such file, for example the
macOS updater archive in validation. A build that did not use `fat-1` says so
under its table, because its sizes and timings are not release figures. The
Windows installer is measured before Authenticode signing. Windows has no
measured install size.

Mobile validation and release jobs also upload
`build-metrics-<platform>-device-sizes`, a per-device size report. It runs
after everything else in the job, so it never delays publishing and never
fails the build. When sizes cannot be produced, the report is marked
unavailable with the reason, shown as a warning in the run.

- **Android sizes are estimates.** A pinned, checksum-verified `bundletool`
  rebuilds split APKs from the `.aab` in scratch space, signed with a debug key
  or not at all rather than the release key. It reports the download size
  range across all devices and for three representative devices listed in
  [`scripts/ci/android-device-specs.json`](../scripts/ci/android-device-specs.json).
  Download sizes estimate what Google Play would serve a fresh install. The
  installed column shows the split APKs a device keeps as a lower bound (`≥`),
  which leaves out ART-compiled code and app data.
- **iOS sizes are Apple's figures**, available only for release runs with
  `ios_export_method=app-store-connect`. After TestFlight processing the job
  asks App Store Connect for the download and install size Apple computed per
  device model, with App Thinning applied. It waits up to 10 minutes for Apple
  to publish them. Other runs are marked unavailable, because validation
  builds are never uploaded and Apple reports nothing for them. The `.ipa` and
  `.app` sizes in the build metrics are universal and unthinned, not what a
  device downloads or installs.

To compare runs, download their metrics and run the compare command:

```bash
gh run download <run-id> -p 'build-metrics-*' -D metrics/<run-id>
python3 scripts/ci/release_build.py compare metrics/
```

It prints one table per platform with each profile's timings and sizes against
`fat-1`, warning when a platform's builds come from different commits. Then it
prints the per-device size ranges.

## Gates

### App size limits

Every release file has a size limit in bytes in
[`scripts/ci/size-limits.json`](../scripts/ci/size-limits.json). A `fat-1`
build fails when a file is larger than its limit, or has no limit, before
anything is published. The log shows the limit, the size and the largest
entries inside the file. Other profiles and iOS simulator builds are not
checked, because their sizes are not what releases ship.

When a build fails:

1. Look at the largest entries for something that should not be in the app.
   Large media belongs on the release, like the
   [plugin screens](#plugin-screens-and-the-prerelease).
2. If the growth is wanted, raise the limit in a pull request that says what
   grew and why. Use the new size plus 3%. The owner has to approve the new
   number.

To measure a branch first, run the validate workflows with
`release_profile=fat-1` and read the sizes in the run summary. For the `.ipa`,
also set `include_ios` and `ios_export_method=app-store-connect`.

### Release Readiness

Releases target macOS, Linux, Windows, Android and iOS. The `Release Readiness`
job in CI ([`scripts/check-release-readiness.mjs`](../scripts/check-release-readiness.mjs))
fails unless:

- the version matches across `package.json`, `package-lock.json`,
  `src-tauri/Cargo.toml` and `src-tauri/tauri.conf.json`;
- the updater public key is set (not `PLACEHOLDER_PUBKEY`);
- Android no longer routes tutoring through the stubs, and its build config
  enables `tutoring-video-android`;
- Windows uses `tutoring-video` without `tutoring-video-aec`;
- `Release (Mobile)` includes iOS and `Release (Desktop)` includes macOS by
  default.

### Desktop regression gates

Frontend changes run the Chromium/WebKit UI regression suite in CI. Desktop
packaging also runs a Windows startup smoke test against the extracted NSIS
payload before uploading artifacts: it requires successful network-profile
validation, completed app setup, a visible window, and no native menu bar.
Hash-verified resources and built-in plugins must keep their exact bytes on
Windows checkouts; the `.gitattributes` regression checks this with
`core.autocrlf`. The Mac validation job launches the packaged app and checks
that it survives startup. See [Desktop UI validation](desktop-ui-validation.md)
for commands, coverage limits, the native VM checklist, and the Omarchy
AppImage workaround.

### Pinned build inputs

What a release build downloads outside the lockfiles is fixed to exact bytes
or an exact version, apart from the last item below.
`scripts/test_release_inputs.py` checks the workflows for it.

- [`scripts/ci/release_inputs.py`](../scripts/ci/release_inputs.py) lists the
  downloaded files with their SHA-256: FFmpeg for Windows, libsodium and the
  AppImage tools. To move one to a new version, change its address and hash
  together.
- [`scripts/ci/setup_libsodium.py`](../scripts/ci/setup_libsodium.py) prepares
  libsodium for every desktop build.
- App Store Connect tools install from
  `scripts/ci/store-requirements.txt`, with hashes.
- The Gradle distribution has a checksum in `gradle-wrapper.properties`.
  Firebase for iOS and the Java version are exact.
- Homebrew and apt packages and the runner images follow their publishers.

Signing steps run after everything is compiled. The exception is iOS, where
Xcode compiles and signs in one command.

### Cost controls

- CI uses change detection to skip Rust work for frontend-only changes and
  frontend work for backend-only changes.
- The security audit job only runs when Cargo, Rust, patch or workflow files
  changed.
- Publish workflows require an immutable tag, so validation and publishing do
  not compete.
- Every workflow sets `concurrency.cancel-in-progress`, so stale runs are
  cancelled.

## Setup

### Prerequisites

- An Apple Developer Program membership for macOS and iOS signing. The App
  Store Connect API key used for iOS must hold the **App Manager** role so CI
  can mint provisioning profiles.
- Administrator access to the GitHub repository.
- Rust and Cargo locally, to generate the updater signing key.

`iroh-live`, `iroh-moq` and `moq-media` are vendored under `crates/` as
path-referenced workspace members, so no private repository, git dependency,
`[patch]` entry or `CROSS_REPO_PAT` secret is needed.

### GitHub secrets

Set these under **Settings → Secrets and variables → Actions**.

| Secret | Description | How to obtain |
| :--- | :--- | :--- |
| `APPLE_MAC_CERTIFICATE` | macOS **Developer ID Application** certificate (.p12) | Export from Keychain Access; `base64 -i cert.p12 \| pbcopy` |
| `APPLE_MAC_CERTIFICATE_PASSWORD` | Password for the macOS .p12 | Set when exporting |
| `APPLE_MAC_SIGNING_IDENTITY` | macOS certificate name | Keychain Access, e.g. "Developer ID Application: Name (TEAMID)" |
| `APPLE_IOS_CERTIFICATE` | iOS **Apple Distribution** certificate (.p12) | Export from Keychain Access; `base64 -i ios_cert.p12 \| pbcopy`. Required for signed iOS exports |
| `APPLE_IOS_CERTIFICATE_PASSWORD` | Password for the iOS .p12 | Set when exporting |
| `APPLE_KEYCHAIN_PASSWORD` | Temporary keychain password on the runner | Any string |
| `APPLE_TEAM_ID` | Apple Developer Team ID | Apple Developer account → Membership. Optional; the mobile workflow falls back to a built-in default |
| `APPLE_API_ISSUER_ID` | App Store Connect API issuer ID | App Store Connect → Users and Access → Integrations → App Store Connect API |
| `APPLE_API_KEY_ID` | App Store Connect API key ID | Same page (e.g. "ABC123DEF4") |
| `APPLE_API_KEY_P8` | Raw contents of the `.p8` key, including the BEGIN/END lines | Download from App Store Connect |
| `TAURI_SIGNING_PRIVATE_KEY` | Tauri updater private key (minisign / Ed25519) | `cargo tauri signer generate` |
| `TAURI_SIGNING_PRIVATE_KEY_PASSWORD` | Password for that key | Set when generating |
| `ALEXANDRIA_UPDATE_SLHDSA_SECRET_KEY` | Post-quantum updater signing key (`slhdsa-sha2-192s-sk1:...`) | `cargo run --release -p alexandria-update-sign -- keygen` |
| `FIREBASE_IOS_PLIST` | Raw contents of `GoogleService-Info.plist` for iOS releases | Download the Apple app configuration from Firebase project settings |
| `FIREBASE_ANDROID_JSON` | Raw contents of `google-services.json` for Android releases | Download the Android app configuration from the same Firebase project |
| `ANDROID_KEYSTORE` | Android signing keystore (.jks) | `keytool`; `base64 -i release.jks \| pbcopy` |
| `ANDROID_KEYSTORE_PASSWORD` | Keystore password | Set when generating |
| `ANDROID_KEY_ALIAS` | Key alias in the keystore | Set when generating (e.g. "release-key") |
| `WINDOWS_CERTIFICATE` | Windows code-signing certificate (.pfx/.p12) | Base64 encode the file. Signs the Windows installer |
| `WINDOWS_CERTIFICATE_PASSWORD` | Password for it | Set when exporting |
| `GOOGLE_PLAY_SERVICE_ACCOUNT_JSON` | Google Play service account key (optional) | Google Cloud Console → IAM → Service Accounts; grant "Release Manager" in Play Console → API access |

### Auto-updater

Desktop updates require Tauri's minisign (Ed25519) signature in `latest.json`
and two detached `SLH-DSA-SHA2-192s` signatures:

- `<artifact_url>.slhdsa.sig`, over the file.
- `<artifact_url>.release.slhdsa.sig`, over its version, updater platform and
  SHA-512.

The app builds the second statement from the version it was offered and its own
platform. It refuses the update if any signature is missing or does not match,
or if `PINNED_UPDATE_PUBLIC_KEY` is not set.

**Minisign (Tauri built-in):**

1. Generate keys: `cargo tauri signer generate -w ~/.tauri-signer`.
2. Put the public key in `src-tauri/tauri.conf.json` under
   `plugins.updater.pubkey`.
3. Store the private key and its password as `TAURI_SIGNING_PRIVATE_KEY` and
   `TAURI_SIGNING_PRIVATE_KEY_PASSWORD`.
4. Check the updater endpoint in `tauri.conf.json` is
   `https://github.com/ifftu-dev/alexandria/releases/latest/download/latest.json`.

**Detached `SLH-DSA-SHA2-192s` (`crates/alexandria-update-sign`):**

1. Generate a keypair:
   `cargo run --release -p alexandria-update-sign -- keygen`.
2. Paste the printed `slhdsa-sha2-192s-pk1:...` public key into
   `PINNED_UPDATE_PUBLIC_KEY` in `crates/alexandria-update-sign/src/lib.rs`.
3. Store the printed `slhdsa-sha2-192s-sk1:...` secret key in the repository
   CI secret `ALEXANDRIA_UPDATE_SLHDSA_SECRET_KEY`.
4. During `Release (Desktop)`, `desktop-shared.yml` runs a preflight
   `alexandria-update-sign check-key` + sign/verify check before building. The
   `finalize` job then runs
   [`scripts/ci/updater_manifest.py`](../scripts/ci/updater_manifest.py). It
   takes the installers from this run's own build jobs, and checks that the
   release serves the same bytes, that the minisign signature verifies and that
   they are of this version. It then adds `<artifact>.slhdsa.sig` and
   `<artifact>.release.slhdsa.sig`, verifies them against
   `PINNED_UPDATE_PUBLIC_KEY`, and writes `latest.json`. Every release needs
   both files.

### iOS code signing (manual)

iOS uses **manual** signing. Automatic signing on CI falls back to Apple's
cloud signing service, which mints a placeholder `Apple Distribution: Tauri
(unset)` certificate and cannot use a locally installed profile. Before
`tauri ios build`, `mobile-shared.yml`:

1. **Probes App Store Connect credentials**, so a bad key, an unregistered App
   ID or a missing profile fails in about a minute rather than 27 minutes into
   the archive.
2. **Ensures an App Store provisioning profile**: enables the
   `associated-domains` capability (needed for universal links) on the App ID,
   then mints and installs an ACTIVE distribution profile named `Alexandria iOS
   App Store (CI)`. It reuses an existing ACTIVE profile and only ever deletes
   that CI-owned name, so hand-made profiles are untouched.
3. **Forces manual code signing** by patching the generated Xcode project to
   `CODE_SIGN_STYLE = Manual`, bound to that profile.

The build step gets `APPLE_IOS_CERTIFICATE`, `APPLE_IOS_CERTIFICATE_PASSWORD`,
`IOS_MOBILE_PROVISION` (the minted profile) and `APPLE_DEVELOPMENT_TEAM`. The
`APPLE_API_*` secrets are deliberately withheld from it, because supplying them
would re-select cloud signing.

### Store uploads

- **TestFlight (iOS):** uploaded with `xcrun altool` when `ios_export_method`
  is `app-store-connect`. The build appears after Apple's processing (5–15
  minutes). Needs `APPLE_API_KEY_ID`, `APPLE_API_ISSUER_ID` and
  `APPLE_API_KEY_P8`.
- **Google Play (Android):** the AAB goes to the **internal testing** track via
  `r0adkll/upload-google-play`, which needs `GOOGLE_PLAY_SERVICE_ACCOUNT_JSON`.
  Promote to other tracks in the Play Console.

## Troubleshooting

| Symptom | Check |
| :--- | :--- |
| Notarization fails | The Apple API key needs the "App Manager" or "Admin" role. The workflow log shows `notarytool`'s error code |
| Linux build: "No space left on device" | The Linux jobs free disk space and move `RUSTUP_HOME`, `CARGO_HOME`, `CARGO_TARGET_DIR` and `TMPDIR` to `/mnt` (see `desktop-shared.yml`). Check whether the runner's disk layout or `/mnt` size changed |
| Linux ARM64 job never starts | It runs on `ubuntu-22.04-arm`, which GitHub's free tier offers only to public repositories. A private fork needs a self-hosted or paid runner |
| "unresolved import" in `src/tutoring/manager_mobile.rs` on a mobile check | `crates/iroh-live` re-exports the in-tree `moq-media` crate as `iroh_live::media`, feature-gated behind `video` (desktop/Android, ffmpeg) and `video-ios` (VideoToolbox). Pass the matching feature, as CI does (below) |

```bash
cargo check -p alexandria-node --target aarch64-apple-ios --features tutoring-video-ios
cargo check -p alexandria-node --target aarch64-linux-android --features tutoring-video-android
```
