//! End-to-end integration tests for the VC-first credential protocol.
//!
//! Covers cross-subsystem and multi-node flows described in
//! `alexandria-credential-reputation-protocol-v1.md`:
//!
//!   - `did` — did:key verification ignores stale `key_registry` rows
//!   - `aggregation` — §26 worked example end-to-end aggregation check
//!   - `anchor` — §12.3: auto-anchor credential hash to Cardano
//!   - `offline_peer_fetch` — offline peer fetch fallback
//!   - `p2p_did_status` — two-node: DID announcement + status list propagation
//!   - `p2p_vc_fetch` — two-node pull-based credential retrieval over libp2p
//!   - `p2p_survival` — subject offline, PinBoard pinner serves
//!   - `pinning` — 5-tier eviction precedence
//!
//! All helper code lives in `mod common` below (Rust integration tests
//! can't share `tests/common/` modules without per-file `mod common;`
//! declarations — consolidating into one binary avoids that friction).

// `#[path]` keeps the submodules inside `tests/e2e_vc/` so they don't
// leak into sibling-test namespaces. Without the attribute, Rust's
// integration-test module resolution would look for these files at
// `tests/<name>.rs`.

#[allow(dead_code)]
#[path = "e2e_vc/common.rs"]
mod common;

#[path = "e2e_vc/aggregation.rs"]
mod aggregation;
#[path = "e2e_vc/anchor.rs"]
mod anchor;
#[path = "e2e_vc/did.rs"]
mod did;
#[path = "e2e_vc/offline_peer_fetch.rs"]
mod offline_peer_fetch;
#[path = "e2e_vc/p2p_did_status.rs"]
mod p2p_did_status;
#[path = "e2e_vc/p2p_survival.rs"]
mod p2p_survival;
#[path = "e2e_vc/p2p_vc_fetch.rs"]
mod p2p_vc_fetch;
#[path = "e2e_vc/pinning.rs"]
mod pinning;
