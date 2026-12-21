//! The public profile index and per-profile directory layout. Profile
//! lifecycle (create, delete, network gate) stays in the app.

pub mod index;
pub mod paths;

pub use index::{Avatar, ManagementMode, ProfileIndex, ProfileSummary, UnlockMode};
pub use paths::{InvalidProfileId, ProfileId, ProfilePaths, PROFILES_DIRNAME};
