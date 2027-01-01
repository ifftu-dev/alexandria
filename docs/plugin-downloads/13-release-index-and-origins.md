# 13 Release screen index and download origins

Triage: done
Type: task
Repos: alexandria
Part of: alexandria/docs/plugin-downloads-spec.md
Blocked by: 09, 10, 11

Spec: Decisions 7, 9.

## What to build

- Build step: generate an index of every built-in screen file (plugin name, version, path, BLAKE3 hash, size) and embed it in the binary. Graders and MCQ stay embedded.
- Release workflow uploads each screen file as a release asset named by hash.
- Network profile gains a list of web origins for plugin files (GitHub release assets for now).
- First-party plugins are exempt from the community per-file cap.

## Acceptance criteria

- [x] Test: the embedded index matches the files in `plugins/builtin/` (hashes and sizes).
- [x] Release workflow change reviewed in a dry run (`act` or workflow lint); no secrets added.
- [x] Network profile parses with the origin list; `check-docs.sh` and profile tests pass.

## Pointers

`src-tauri/build.rs`, `.github/workflows/` release workflow, `src-tauri/resources/networks/preprod.json`, `src-tauri/src/network_profile.rs`, `src-tauri/src/plugins/registry.rs` (caps ~26-30, ~320).

## Notes

### 2026-12-03

Built:

- `crates/alexandria-plugin-screens` (workspace member, not published): the one rule for what a screen file is: every file under `ui/` except `*.test.*` and dotfiles, plus `icon.svg`, `README.md` and `screenshots/`, for every plugin whose manifest says `"scope": "course"`. MCQ (global) and graders are not indexed. `index` returns plugin id, version, slug, path, BLAKE3 and size; `stage` copies each file to a directory named by its hash (once per hash) with `plugin-screen-index.json` beside it. Binary: `alexandria-plugin-screens stage <plugins/builtin> <out-dir>`.
- `build.rs` writes the index to `OUT_DIR`; `plugins::screen_index` embeds it (`all`, `files_of`, `release_tag` = `v` + app version). Today: 79 files, about 42 MB.
- Tests: the index equals the embedded `ui_files` of every course-scoped built-in (path, hash, size) and has nothing for MCQ; every indexed file hashes and sizes the same on disk.
- Release: `desktop-shared.yml` job `plugin-screens` (release mode, after `prepare`) stages the files and uploads them to the draft release with `gh release upload --clobber`. Uses the workflow's `GITHUB_TOKEN`; no secrets added. Reviewed with `actionlint`: the new job is clean (its existing findings are in other jobs).
- Network profile: `plugin_file_origins` (unique public HTTPS addresses, no trailing `/`, query or fragment; may be empty), `plugin_file_urls(tag, hash)` = `{origin}/{tag}/{hash}`. Preprod lists the GitHub release-download address; `profile_revision` 4 → 5. `docs/network-profiles.md` updated.
- `registry::max_file_bytes(author_did)`: `None` (no per-file cap) for a first-party publisher, the 16 MiB cap otherwise. `install_from_directory` checks the other limits first, then the per-file cap once the signature proves the author; copy, re-check, file verification and grader read use the same limit. The 32 MiB aggregate cap still applies.

Deviations:

- The index is built by a small shared crate rather than inside `build.rs`, so the release job stages exactly the files the binary indexes without building the app.
- Only the desktop release uploads the screen files. A mobile-only release run (TestFlight first) gets them when the desktop release runs for the same tag.
- Renamed since: `plugin_file_origins` is now `release_file_origins`, because example course videos use it too.
