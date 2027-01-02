//! Community plugin system runtime.
//!
//! Phase 1 — local-file install of iframe-sandboxed interactive plugins.
//! Phase 2 — deterministic Wasmtime grader runtime for credential-bearing
//! assessments.
//!
//! Public surface:
//! - [`manifest`] — parse + validate the signed `manifest.json`.
//! - [`verifier`] — verify Ed25519 signatures against the author's DID-Key
//!   and compute the content-addressed `plugin_cid`.
//! - [`identity`] — how stored data names a plugin (manifest id + minimum
//!   version) and which installed version satisfies that name.
//! - [`registry`] — on-disk bundle store + SQLite-backed install/list/uninstall
//!   and per-plugin capability grants.
//! - [`settings`] — validate manifest-declared plugin settings and store their
//!   values per plugin id in `app_settings`.
//! - [`asset_protocol`] — `plugin://` URI scheme handler with per-plugin CSP.
//! - [`wasm_runtime`] — Wasmtime-backed grader runtime configured for
//!   reproducible execution. Phase 2.

pub mod asset_protocol;
pub mod builtins;
pub mod capabilities;
pub mod catalog;
pub mod files;
pub mod guides;
pub mod identity;
pub mod irl_review;
pub mod lifecycle;
pub mod manifest;
pub mod publisher;
pub mod registry;
pub mod screen_index;
pub mod settings;
pub mod sharing;
pub mod verifier;
// The grade envelope is platform-independent, so this module is always compiled.
pub mod grade_contract;
// The grader runtime runs on every platform (`grader` cfg, emitted
// unconditionally by build.rs). Desktop and Android use the Cranelift JIT;
// iOS uses Wasmtime's Pulley bytecode interpreter because the platform forbids
// JIT — the interpreter/JIT choice lives entirely in `grader_config`. Wasmtime
// supports aarch64-linux-android directly. Native built-in graders (MCQ, essay)
// also work everywhere.
#[cfg(grader)]
pub mod wasm_runtime;

pub mod irl_attempts;
