//! Profile vaults and the key material derived from them.

pub mod content_crypto;
pub mod family_unlock;
// Desktop uses the IOTA Stronghold-backed keystore; mobile (iOS/Android)
// swaps in the portable AES-256-GCM + Argon2id keystore. Same `Keystore`
// API either way.
#[cfg(not(any(target_os = "ios", target_os = "android")))]
pub mod keystore;
#[cfg(any(target_os = "ios", target_os = "android"))]
#[path = "keystore_portable.rs"]
pub mod keystore;
// The portable keystore is what mobile builds ship, but the test job runs on
// desktop — so its refusal and wrong-password tests never compiled anywhere,
// and a mobile target check only type-checks production code. Compiling it a
// second time under test keeps those tests running. Nothing outside its own
// tests uses it here, hence the allow.
#[cfg(all(test, not(any(target_os = "ios", target_os = "android"))))]
#[allow(dead_code)]
#[path = "keystore_portable.rs"]
mod keystore_portable_on_desktop;
pub mod wallet;

pub fn is_family_vault(dir: &std::path::Path) -> std::io::Result<bool> {
    family_unlock::exists(dir)
}
