# 14 Plugin file fetcher and per-device store

Triage: done
Type: task
Repos: alexandria
Part of: alexandria/docs/plugin-downloads-spec.md
Blocked by: 13

Spec: Decisions 7, 8, 13.

## What to build

- Fetch each screen file by hash through the content resolver: local store, peers, then the profile's origins in order. Verify the hash; refuse a mismatch.
- Resume: files already present are skipped; a partial file restarts.
- Store plugin files once per device, keyed by hash, shared across profiles; each profile's plugin directory points at them.
- Debug builds read from `plugins/builtin/` on disk instead.
- Report needed bytes when space is short; never evict.

## Acceptance criteria

- [x] Tests with a fake resolver: peer first, origin fallback, hash mismatch refused, resume skips present files.
- [x] Test: two profiles installing the same plugin store its files once.
- [x] Test: out-of-space returns the needed byte count.
- [x] fmt, clippy pass.

## Pointers

`src-tauri/src/content_store/resolver.rs` (~500-585), `content_store/fetch.rs`, `src-tauri/src/profile/manager.rs` (~84).

## Notes

### 2026-12-03

Built (`src-tauri/src/plugins/files.rs`):

- `DeviceStore`: `<app data>/plugin-files/<BLAKE3>`, one file per hash for the whole device. A file is written as `<hash>.part` and renamed once verified, so a present file of the indexed size is complete. `link_into` places a plugin's files in a profile's plugin directory as hard links to the stored copies, falling back to a copy where links are refused; it refuses absolute or `..` paths.
- `fetch_files(store, files, sources)`: one fetch per hash; files already stored are skipped; a leftover `.part` is deleted and the file fetched from the start. Before downloading, free space is compared with the bytes still missing and `FilesError::NeedSpace { needed }` gives the extra bytes required; a write that fails with a full disk reports the same. Nothing is evicted.
- Sources are tried in order and every candidate is checked against the indexed BLAKE3 and size; a mismatch is logged and refused, and the next source is tried. `ResolverSources`: in debug builds `plugins/builtin/<slug>/<path>` first, then the content resolver (this profile's store, then peers, bounded and unretained), then each `plugin_file_origins` entry as `{origin}/{release tag}/{hash}`.
- `ContentResolver::fetch_origin_bounded`: HTTPS only, follows redirects under the client's public-address policy, stores and maps nothing.
- Free space: `statvfs` on Unix (macOS, Linux, iOS, Android).
- Tests with a fake source: peer before origin, origins in order, mismatch refused (a tampered peer copy falls through to the origin; no matching source stores nothing), resume skips present files and restarts a partial one, two profiles store one copy (same inode on Unix), short of space returns the extra bytes and fetches nothing. Plus: debug builds read the source tree first, and the real sources serve indexed files from it.

Deviations:

- Nothing calls the fetcher yet: installing a course plugin switches to it in ticket 15, when screens leave the binary.
- Windows has no free-space probe; a fetch there learns it is short of space only when a write fails, and then reports the remaining bytes as the amount needed.
- Peer fetches do not keep a copy in the profile's content store; announcing and serving stored plugin files is ticket 19.

### 2026-12-04

- Windows has a free-space probe (`GetDiskFreeSpaceExW`), so a fetch there reports a shortfall before downloading, as on Unix.
- Renamed since: `plugin_file_origins` is now `release_file_origins`, because example course videos use it too.
