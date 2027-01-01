//! The app's Studio state for the active profile: the Optional AI checks
//! client, assistant grants and their broker, and running Studio jobs.
//!
//! `AppState` owns one. Unlocking a profile activates it; locking or
//! switching invalidates it, which blocks Studio work, drops the client and
//! grants, and aborts every job. The Studio, decisions and assistant broker
//! commands read and update it.

use std::collections::{HashMap, HashSet};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::Mutex;

pub struct StudioRuntime {
    /// The Optional AI checks client: profile epoch, settings revision, when
    /// its addresses were pinned, and the client.
    pub decisions: Mutex<Option<(u64, i64, std::time::Instant, alexandria_decisions::Client)>>,
    pub grants: Mutex<alexandria_studio::grants::Grants>,
    /// The assistant listener, present while a grant is live. Opened, closed
    /// and replaced only under the write side of `broker_gate`.
    #[cfg(all(desktop, unix))]
    pub broker: tokio::sync::Mutex<Option<tokio::task::JoinHandle<()>>>,
    pub broker_gate: tokio::sync::RwLock<()>,
    pub epoch: AtomicU64,
    pub blocked: AtomicBool,
    draft_sends: Mutex<HashSet<(u64, String)>>,
    pub jobs: Mutex<HashMap<String, (i64, tauri::async_runtime::JoinHandle<()>)>>,
}

impl Default for StudioRuntime {
    fn default() -> Self {
        Self {
            decisions: Mutex::new(None),
            grants: Mutex::new(alexandria_studio::grants::Grants::default()),
            #[cfg(all(desktop, unix))]
            broker: tokio::sync::Mutex::new(None),
            broker_gate: tokio::sync::RwLock::new(()),
            epoch: AtomicU64::new(0),
            blocked: AtomicBool::new(true),
            draft_sends: Mutex::default(),
            jobs: Mutex::new(HashMap::new()),
        }
    }
}

impl StudioRuntime {
    /// Hold this until the reply is recorded. Dropping a cancelled command also
    /// releases its reservation, so it can be retried without restarting.
    pub fn reserve_draft(&self, epoch: u64, id: &str) -> Result<DraftSend<'_>, String> {
        let key = (epoch, id.to_owned());
        if !self
            .draft_sends
            .lock()
            .map_err(|_| "storage_error")?
            .insert(key.clone())
        {
            return Err(alexandria_studio::Error::Conflict.to_string());
        }
        Ok(DraftSend { runtime: self, key })
    }

    pub fn activate(&self) {
        self.epoch.fetch_add(1, Ordering::SeqCst);
        self.blocked.store(false, Ordering::SeqCst);
    }
    pub fn invalidate(&self) {
        if let Ok(mut client) = self.decisions.lock() {
            *client = None;
        }
        if let Ok(mut grants) = self.grants.lock() {
            grants.clear();
        }
        self.blocked.store(true, Ordering::SeqCst);
        self.epoch.fetch_add(1, Ordering::SeqCst);
        if let Ok(mut jobs) = self.jobs.lock() {
            for (_, (_, job)) in jobs.drain() {
                job.abort();
            }
        }
    }
}

pub struct DraftSend<'a> {
    runtime: &'a StudioRuntime,
    key: (u64, String),
}

impl Drop for DraftSend<'_> {
    fn drop(&mut self) {
        if let Ok(mut sends) = self.runtime.draft_sends.lock() {
            sends.remove(&self.key);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_image_draft_has_one_request_in_flight_per_profile() {
        let runtime = StudioRuntime::default();
        let first = runtime.reserve_draft(0, "image-a").unwrap();
        assert!(runtime.reserve_draft(0, "image-a").is_err());
        assert!(runtime.reserve_draft(0, "image-b").is_ok());
        drop(first);
        assert!(runtime.reserve_draft(0, "image-a").is_ok());
    }
}
