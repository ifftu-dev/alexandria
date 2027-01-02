# Plugin downloads: plugins take space only while a course uses them

Status: draft
Updated: 2027-01-01
Triage: ready-for-agent
Repos: alexandria, website

Every built-in plugin ships inside the app binary today (about 59 MB) and, until recently, was copied to disk on every profile at first launch. This spec makes a plugin cost storage only while a course uses it, keeps MCQ as the only plugin built in and installed by default, and holds every plugin to every platform. Background: [plugins.md](plugins.md), [plugin-store-spec.md](plugin-store-spec.md), [network-profiles.md](network-profiles.md), [ADR 0007](adr/0007-did-key-never-rotates.md). Vocabulary: [GLOSSARY.md](../GLOSSARY.md).

## Problem Statement

- **Everyone pays for every plugin.** The code editors, Workout Assist, 3D Model Explorer and Language Lab add tens of megabytes to every install, whether or not the learner ever takes a course that uses them.
- **A plugin is pinned by the hash of its manifest.** Lessons, grants, consents and credentials point at that exact hash. Any manifest edit, including a description change, orphans every lesson that used the old one.
- **Network courses never install their graded plugins.** The signed course document carries a plugin reference only for authoring plugins, so a learner enrolling in a published course with an editor lesson gets nothing installed.
- **"All platforms" is a manifest line, not a fact.** Nothing tests a plugin on the platforms it claims.

## Solution

- **Only MCQ is built in.** Every other built-in plugin is course-scoped. Its screen (the HTML, JavaScript and assets in `ui/`) is not in the binary; the device downloads it when a course needs it.
- **Graders stay in the binary.** Apple's guideline 2.5.2 forbids downloading executable code outside WebKit, and graders run in wasmtime. Graders run straight from the binary's bytes, with no copy on disk. The credential rule (exact bundled manifest and grader bytes) is unchanged.
- **A lesson names its plugin, not a hash.** A lesson points at the plugin's name (publisher DID + slug) and a minimum version. The app uses the newest installed version with the same major version. The manifest hash stays the integrity check and is still recorded in every credential.
- **Screens arrive by hash.** The binary holds the BLAKE3 hash of every screen file of the release. The device fetches each file through the content resolver: its own store, then peers, then the web origins listed in the network profile (GitHub release assets for now). A file whose hash does not match is refused.
- **A plugin stays while it is used.** A plugin's files stay while an enrolled course uses it, a lesson the user edited uses it, or an assessment attempt with it is in progress. When none holds, its files are deleted. Files are stored once per device and shared across profiles.
- **Every platform, proven.** A plugin claims a platform only after a recorded test on it. A plugin on a device that lacks a camera or microphone says what is missing; it never hides.

## Decisions

Settled with the owner on 2026-12-03 (grilling rounds 1–5).

1. MCQ is the only global plugin and the only one whose screen is in the binary. Every other built-in is `"scope": "course"`.
2. A plugin installs on enrolment, when an author saves a lesson with it, when its activity is opened (preview, instructor review), or when a hosted attempt needs it. Picking it in the editor's dropdown does not install it.
3. Graders stay embedded on all five platforms and run from embedded bytes. Only the compiled `.cwasm` cache is written to disk.
4. Lessons, grants, consents and course documents reference plugins by name + minimum version. Lessons accept newer versions within the same major. Built-ins never ship a breaking major version; a built-in upgrades old lesson data itself. Community plugins may keep two majors side by side. Existing CID-keyed data is reset, not migrated (pre-launch).
5. Credentials record the exact manifest hash and grader hash that produced them.
6. Built-ins are published under one first-party publisher listed in the network profile's trust roots.
7. Screen files are fetched one by one by BLAKE3 hash. Sources in order: local store, peers, then the network profile's list of web origins (GitHub release assets for now). Downloads resume file by file.
8. Debug builds read plugin files from `plugins/builtin/` on disk.
9. First-party plugins are exempt from the community 16 MiB per-file cap.
10. Enrolment never blocks on a missing plugin. Offline, the activity says it needs a connection and downloads once one returns.
11. After an app update, the old screen keeps working until the new one is downloaded and verified, then swaps at once. A graded activity on an old screen allows practice; no credential is issued until the screen matches.
12. The enrolment dialog shows the download size. On mobile data, downloads over 20 MB wait for Wi-Fi unless the learner taps "Download now".
13. An enrolled plugin is never evicted automatically. Short of space, the app says how much it needs and waits.
14. Camera and microphone consent carries to a new version that asks for no new capability.
15. Devices share plugin files with peers; phones only on Wi-Fi.
16. Community plugins must declare all five platforms, backed by a test record that store review checks. The app refuses to install one that does not declare all five.
17. A store licence binds to the plugin's name and covers all its versions.
18. The website publishes a plugin index, generated from the manifests at each release (App Store guideline 4.7.4). Built-ins count as first-party. The `window.alex` bridge's capability list is written down for App Review; Apple is asked about 4.7.2 only if review raises it.
19. Workout Assist mirrors only the learner's camera; the coach video plays as recorded and is compared as a mirror image.
20. The Thunder pose model replaces Lightning as one file, unless it runs under about 15 fps on the owner's phone.

## Tickets

Three pull requests from one integration branch, in order, plus one in the website repository.

**Storage on use (PR 1)**

- [01 Hosted attempts install dependencies](plugin-downloads/01-hosted-attempt-dependencies.md)
- [02 Install failures are visible](plugin-downloads/02-visible-install-failures.md)
- [03 The editor installs on save](plugin-downloads/03-install-on-save.md)
- [04 Startup refresh and catalog cleanup](plugin-downloads/04-startup-refresh-and-catalog.md)
- [05 Graders run from the binary](plugin-downloads/05-graders-from-binary.md)
- [06 Music Instrument Trainer follows the app theme](plugin-downloads/06-music-trainer-theme.md)
- [07 Workout Assist mirrors the learner only](plugin-downloads/07-workout-mirroring.md)
- [08 Platform test record and PR 1 docs](plugin-downloads/08-platform-record-and-docs.md)

**Plugin identity (PR 2)**

- [09 Lessons reference plugins by name and version](plugin-downloads/09-plugin-identity.md)
- [10 Course documents carry every plugin reference](plugin-downloads/10-course-document-plugins.md)
- [11 Consent and first-party publisher](plugin-downloads/11-consent-and-publisher.md)

**Downloads (PR 3)**

- [12 Download screen mocks](plugin-downloads/12-mocks.md) (owner sign-off)
- [13 Release screen index and origins](plugin-downloads/13-release-index-and-origins.md)
- [14 Plugin file fetcher and device store](plugin-downloads/14-fetcher-and-device-store.md)
- [15 Screens leave the binary](plugin-downloads/15-screens-leave-binary.md)
- [16 Keep, delete and space](plugin-downloads/16-lifecycle.md)
- [17 Updates swap when verified](plugin-downloads/17-updates.md)
- [18 Download states in the app](plugin-downloads/18-download-ui.md)
- [19 Sharing plugin files with peers](plugin-downloads/19-peer-sharing.md)
- [20 Thunder pose model](plugin-downloads/20-thunder.md)
- [21 Community plugins declare every platform](plugin-downloads/21-community-platforms.md)
- [22 PR 3 docs, store spec and review notes](plugin-downloads/22-docs.md)

**Website**

- [23 Plugin index page](plugin-downloads/23-website-index.md)

## Out of scope

- Downloading graders. Revisit only if Apple's position changes.
- The plugin store (see [plugin-store-spec.md](plugin-store-spec.md)). Every plugin is free.
- Pitch accuracy and Thunder frame rate on real phones: the owner checks these by hand.
