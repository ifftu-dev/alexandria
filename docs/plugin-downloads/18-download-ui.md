# 18 Download states in the app

Triage: done
Type: task
Repos: alexandria
Part of: alexandria/docs/plugin-downloads-spec.md
Blocked by: 12, 16, 17

Spec: Decisions 10, 12, 13.

## What to build

- Build the mocked states: enrolment dialog shows download size; on mobile data over 20 MB waits for Wi-Fi with "Download now"; downloading progress; needs a connection; needs space; update arriving; practice-only on an old screen.
- Strings in all nine locales. Check light/dark, phone/desktop.

## Acceptance criteria

- [x] vitest for each state's rendering and the Wi-Fi gate threshold.
- [x] Screenshots against the signed-off mocks in the notes.
- [x] vue-tsc, i18n parity pass.

## Pointers

Mocks from ticket 12, `PluginHost.vue`, enrolment dialog.

## Notes

### 2026-12-03

Built:

- Enrolment dialog ("Before you enroll"): each activity's download size, "On this device" for plugins already here (installed, or files another profile downloaded), and the total. Sizes now leave out files the device store holds. On mobile data over 20 MB it says the download waits for Wi-Fi, with "Download now" and the primary "Enroll, download on Wi-Fi"; under 20 MB it downloads at once.
- "Enroll, download on Wi-Fi" enrolls and queues the course download (`useCourseDownloads`), which starts by itself once the connection is unmetered (rechecked every 15 s and on `online`).
- Enrolment no longer fails on a download that runs out of space or finds no source; the activity says why instead (spec Decision 10).
- In the activity (`PluginDownloadState` in `PluginHost`): downloading with progress (`plugin-download-progress`), waiting for Wi-Fi with "Download now" (starts by itself on Wi-Fi), connect to the internet (retries on `online` and every 30 s), and not enough space with the exact extra bytes and "Try again". The gate uses the activity's own size from `plugin_download_state`.
- Backend: `fetch_files_with_progress`; download failures carry a `plugin-download:need-space:<bytes>` or `plugin-download:unavailable:` mark; `plugin_download_state` reports name, bytes still to download and whether an update is downloading.
- Update arriving: a quiet banner over the running activity. On a graded activity it is the warning-coloured "Practice only" banner, shown up front rather than only after a grade; it replaces ticket 17's after-grade notice.
- Strings in all nine locales. Vitest for each state, the 20 MB threshold, deferred downloads and the error marks; Rust tests for progress, the marks and the download state.
- Screenshots (WebKit, light/dark × 390/1280, eight states) were checked against the signed-off mocks.

Deviations:

- Copy keeps the app's US spelling ("enroll") where the mocks wrote "enrol".
- Progress moves per file, not per byte: sources return whole files.
- A course download deferred to Wi-Fi is held for the app session. After a restart each activity waits for Wi-Fi on its own.

### 2026-12-04

The owner approved the download screens (all eight states, light/dark, phone/desktop) as built.
