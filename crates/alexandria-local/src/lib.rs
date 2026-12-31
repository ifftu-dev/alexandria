//! On-device state that the Tauri app (`app_lib`) and the developer CLI
//! share without either one linking the other's runtime: profile vaults,
//! identity wallet derivation, the public profile index and the credential
//! trust view both of them render.
//!
//! Nothing here touches Tauri, the network, the database or the chain.
//! `app_lib` re-exports these modules at their old paths (`crypto::keystore`,
//! `crypto::wallet`, `profile::index`, `domain::credential_trust`, ...), so
//! there is one implementation for both binaries.

pub mod credential_trust;
pub mod crypto;
pub mod private_files;
pub mod profile;
