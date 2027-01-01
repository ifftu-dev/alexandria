# 01 Demo videos leave the binary

Triage: ready-for-agent
Type: task
Repos: alexandria
Part of: alexandria/docs/app-size-and-background-spec.md
Blocked by: none

Spec: Decisions 1, 4.

## What to build

- Replace the `media!` bytes with a generated index of id, extension, BLAKE3 hash and size. Generate it with a script beside `generate-demo-videos.py`.
- Move `media_cid`, `media_info` and the size fields of the demo course builder onto the index.
- Point `dev_seeds.rs` and `dev_seed_reset.rs` at the index. A debug build reads the clip from `demo-world/content/videos`.
- Publish every indexed clip as a release asset named by its hash, in the existing plugin-screens workflow.

## Acceptance criteria

- [x] The index always matches the files on disk.
- [x] `git grep include_bytes` finds no video.
- [x] Test: loading and resetting the example courses works with no network and downloads no video.
- [ ] The release binary is smaller by the size of the clips; the before and after figures are in the pull request.

## Pointers

`src-tauri/src/commands/demo_resources.rs`, `src-tauri/src/plugins/screen_index.rs`, `.github/workflows/plugin-screens.yml`.

## Notes

The app's build script writes the index from the clips, so there is no second file to regenerate and nothing that can fall out of step. That replaces the planned generator and the test for a stale index.
