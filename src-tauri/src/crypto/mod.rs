pub mod did;
pub mod group_key;
pub mod guardian;
pub mod hash;
pub mod key_registry;
pub mod pairing;
pub mod seal;
pub mod shamir;
pub mod signing;

// Vaults, wallet derivation and the content cipher live in `alexandria-local`
// so the developer CLI can open a profile without linking the app runtime.
// Re-exported here so app code keeps its `crate::crypto::*` paths.
pub(crate) use alexandria_local::crypto::family_unlock;
pub use alexandria_local::crypto::{content_crypto, is_family_vault, keystore, wallet};
