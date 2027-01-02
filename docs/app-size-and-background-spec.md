# Smaller installs and less background work

Status: draft
Updated: 2027-01-01
Triage: ready-for-agent
Repos: alexandria

Demo course videos ship inside every install, and tutoring checks the database every ten seconds whether or not anyone uses it. This spec moves the videos out of the binary, makes unused features sit still, and adds CI checks that keep both true. It is the first of four pieces of work: this, [workspaces](workspaces-spec.md), [credit and copying checks](copying-checks-spec.md), then [research and peer review](research-and-peer-review-spec.md). Background: [plugin-downloads-spec.md](plugin-downloads-spec.md), [releasing.md](releasing.md).

## Problem Statement

- **Everyone carries the demo videos.** 56 clips, about 43 MB, are compiled into the app with `include_bytes!`. They were about a quarter of the v0.14.0 Android APK (46.4 of 182.5 MB). Only people who load the example courses ever play them.
- **Tutoring never rests.** Its presence job wakes every 10 seconds for the whole time a profile is open and queries the database, even for a person who has never joined a session.
- **The assistant connection opens for everyone.** On macOS and Linux the app starts listening for outside AI assistants at launch, before anyone connects one.
- **Nothing stops either from growing back.** App sizes are recorded after each build but never fail one, and a new background job needs no approval.

## Solution

- **Videos download when played.** The binary keeps each clip's BLAKE3 hash and size. Opening a lesson fetches its clip through the same verified path as plugin screens: this device, then peers, then the web origins in the network profile.
- **A feature wakes when it is used.** Tutoring presence runs only while the profile has an active session. The assistant connection opens only once an assistant has been granted access.
- **CI holds the line.** A build over its size limit fails. A background job that is not on one list does not compile.

## Decisions

Settled with the owner on 2026-12-31.

1. Demo videos leave the binary on every platform. Thumbnails stay, because course lists show them offline.
2. A clip is fetched when its lesson is opened, one clip at a time. Loading the example courses downloads no video.
3. Offline, or with every source failing, the lesson says the video needs a connection and offers a retry. The rest of the lesson works.
4. A file whose hash or size does not match is refused.
5. Tutoring presence is fixed first. The learning-record sender stays as it is: it makes one small check a minute.
6. The size limit comes from the first real build without the videos, not from an estimate. Raising it needs the owner's approval in the pull request that raises it.
7. Graders stay in the binary ([plugin-downloads-spec.md](plugin-downloads-spec.md), decision 3).

## Implementation notes

- `commands/demo_resources.rs` holds the `media!` list. Replace the bytes with a generated index of `(id, extension, hash, size)`, in the style of `plugins/screen_index.rs`. A test hashes the files in `demo-world/content/videos` and fails when the index is stale.
- `plugins/files.rs` already has the device store, parallel fetch, resume, and origin fallback. Generalise it to take any indexed file; do not write a second fetcher. Its `plugin_file_origins` list serves both, so rename it to fit and bump the profile revision. Done: it is now `release_file_origins`.
- `.github/workflows/plugin-screens.yml` publishes files as release assets named by hash. Add the videos to the same step.
- `media_bytes` is also read by `dev_seeds.rs`, `dev_seed_reset.rs` and tests. Seeding and reset need only the hash and size. Debug builds read clips from `demo-world/` on disk.
- The fetched clip goes into the profile's content store, so the video player, its range requests and peer sharing work as they do now.
- `tutoring/presence.rs` runs one 10-second loop. Wait on a notification instead while there is no row with `status = 'active'` and a ticket; creating, joining and restoring a session wake it. The 10-second heartbeat is unchanged while a session is active, and so is expiry 30 seconds after start.
- `commands/studio_mcp.rs::start` binds the socket at launch. Grants live in memory only, so bind it at the first grant and close it when the last one is revoked. A last grant that expires instead closes it the next time settings loads the access list, or when the profile locks.
- Profile jobs start through `ProfileOperations::spawn_job`. Give it a `ProfileJob` enum argument. The enum's variants, each with one line on what it does when idle, are the approved list.
- `scripts/ci/app_sizes.py` already measures sizes. Keep it as telemetry and add a separate check against `scripts/ci/size-limits.json`, for artifacts the build itself produces. Sizes that Apple reports later cannot gate a build.

## Tickets

- [01 Demo videos leave the binary](app-size-and-background/01-videos-leave-binary.md)
- [02 Fetch a demo video when its lesson opens](app-size-and-background/02-fetch-on-open.md)
- [03 Tutoring presence rests when unused](app-size-and-background/03-tutoring-rests.md)
- [04 The assistant connection opens on first grant](app-size-and-background/04-assistant-connection.md)
- [05 Approved list of background jobs](app-size-and-background/05-background-job-list.md)
- [06 Size limits in CI](app-size-and-background/06-size-limits.md)

01 and 02 ship in one pull request. 03 to 05 are independent of them. 06 comes last, because it needs a build without the videos.

## Out of scope

- Downloading graders, or making graders smaller.
- Bundling courses for offline schools. That gets its own spec after workspaces.
