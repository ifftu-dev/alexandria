//! Which camera and microphone captures the user has granted, and to which
//! plugin. On macOS and iOS `media_delegate` answers WebKit from it.
//!
//! Recording a grant takes two steps, because the database is asked in
//! between: [`revoke`] ends whatever was granted and gives a generation, and
//! [`grant`] stores only under the newest one. Any revoke that comes between,
//! for whatever reason, therefore stands.

use std::sync::{Mutex, MutexGuard};

/// What the user has consented to for the plugin currently mounted.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MediaGrant {
    pub plugin_cid: String,
    pub camera: bool,
    pub microphone: bool,
}

/// One cell rather than a map: one plugin frame is mounted at a time, and the
/// host revokes on teardown (see `PluginHost.vue`).
struct Grants {
    generation: u64,
    granted: Option<MediaGrant>,
}

impl Grants {
    const fn new() -> Self {
        Self {
            generation: 0,
            granted: None,
        }
    }

    fn revoke(&mut self) -> u64 {
        self.generation += 1;
        self.granted = None;
        self.generation
    }

    fn grant(&mut self, generation: u64, granted: MediaGrant) -> bool {
        let newest = self.generation == generation;
        if newest {
            self.granted = Some(granted);
        }
        newest
    }
}

static GRANTS: Mutex<Grants> = Mutex::new(Grants::new());

fn grants() -> MutexGuard<'static, Grants> {
    GRANTS.lock().unwrap_or_else(|broken| broken.into_inner())
}

/// Ends every grant and gives the generation the next one is stored under.
pub fn revoke() -> u64 {
    grants().revoke()
}

/// Stores a grant if nothing was revoked since `generation` was given. Says
/// whether it did.
pub fn grant(generation: u64, granted: MediaGrant) -> bool {
    grants().grant(generation, granted)
}

#[cfg(any(target_os = "macos", target_os = "ios"))]
pub fn current() -> Option<MediaGrant> {
    grants().granted.clone()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn camera(cid: &str) -> MediaGrant {
        MediaGrant {
            plugin_cid: cid.into(),
            camera: true,
            microphone: false,
        }
    }

    #[test]
    fn a_grant_is_stored_under_the_newest_generation_only() {
        let mut grants = Grants::new();
        let first = grants.revoke();
        assert!(grants.grant(first, camera("a")));
        assert_eq!(grants.granted, Some(camera("a")));
        // The same generation again: the plugin is granted more.
        assert!(grants.grant(first, camera("a")));
    }

    #[test]
    fn a_revoke_while_the_database_is_asked_stands() {
        let mut grants = Grants::new();
        let asked = grants.revoke();
        // The plugin is unmounted, or the profile locked, meanwhile.
        grants.revoke();
        assert!(!grants.grant(asked, camera("a")));
        assert_eq!(grants.granted, None);
    }

    #[test]
    fn an_earlier_plugins_late_grant_does_not_replace_the_next_plugins() {
        let mut grants = Grants::new();
        let earlier = grants.revoke();
        let next = grants.revoke();
        assert!(grants.grant(next, camera("b")));
        assert!(!grants.grant(earlier, camera("a")));
        assert_eq!(grants.granted, Some(camera("b")));
    }
}
