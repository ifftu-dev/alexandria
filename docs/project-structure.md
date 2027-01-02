# Project Structure

Status: live
Updated: 2027-01-01

## Top Level

The [Cargo workspace](../Cargo.toml) lists the Rust app, CLI and shared crates.
For build instructions, see [Building](building.md). For decisions that span
components, start with the [architecture guide](architecture.md) and [ADRs](adr/README.md).

## Rust Backend (`src-tauri/`)

To trace a frontend call, find its registration in [lib.rs](../src-tauri/src/lib.rs),
then open its domain in the [command module list](../src-tauri/src/commands/mod.rs).
When changing a response shape, update the [Rust domain types](../src-tauri/src/domain/)
and their [TypeScript counterparts](../src/types/index.ts) together.
The [backend conventions](../src-tauri/src/AGENTS.md) cover profile lifecycle,
network configuration and bundled data.

## Vue Frontend (`src/`)

Start with the [router](../src/router/index.ts) to find the page for a URL.
Pages use [composables](../src/composables/) for shared state and call the
backend through [useLocalApi](../src/composables/useLocalApi.ts).
See the [frontend conventions](../src/AGENTS.md) for profile state, settings
and shared controls. Menus, phone tabs, colours and start pages come from the
[workspace registry](../src/workspaces/registry.ts); every route names the
workspace it belongs to.

## Learning standards (SCORM, cmi5, xAPI)

Parsing, attempt rules and the statement builder are in the studio crate's
[package](../crates/alexandria-studio/src/package/) and
[xapi](../crates/alexandria-studio/src/xapi/) modules. The app adds
[packages](../src-tauri/src/packages/) (storage, attempts, previews, cmi5
sessions), [package_serving](../src-tauri/src/package_serving/) (the `package`
scheme), [learning_records](../src-tauri/src/learning_records/) and
[record_sending](../src-tauri/src/record_sending/), with commands in
`commands/package_*.rs`, `packages.rs`, `learning_records.rs` and
`record_destinations.rs`. The vendored run-time library is in
[resources/scorm-again](../src-tauri/resources/scorm-again/) and the player in
[components/course/package](../src/components/course/package/). Page limits
shared with plugins are in `untrusted_page.rs` and `content_limits.js`, and
`unit_window.rs` opens cmi5 windows, all in `src-tauri/src/`.

## Developer CLI (`cli/`)

Start with the [CLI guide](../cli/README.md) for usage. Follow a command from
[argument parsing and dispatch](../cli/src/main.rs) to its
[implementation](../cli/src/commands/).
