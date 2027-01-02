//! The device-wide cache holds the public encoder and bundled skill vectors.
//! Each indexing job reads and writes only through its own profile lease.
use super::{inspect, PackState, SearchPackStore};
use crate::jobs::{spawn_app_job, AppJob};
use crate::{db::bundled::taxonomy_snapshot, db::executor::DatabaseWorkload, AppState};
use alexandria_studio::meaning_search::{cache, skills::SkillVectors, Encoder, Vector, RUNTIME};
use std::{
    fs,
    path::Path,
    sync::{Arc, Mutex},
    time::{Duration, Instant, SystemTime},
};
use tauri::Manager;

#[derive(Clone, PartialEq, Eq)]
struct Stamp([(u64, SystemTime); 3]);

pub(crate) struct Loaded {
    encoder: Encoder,
    querying: Mutex<()>,
    skills: Option<SkillVectors>,
    pub revision: String,
}
impl Loaded {
    pub fn query(&self, text: &str) -> Option<Vector> {
        // Overlapping keystrokes should get lexical results immediately,
        // rather than each allocating another transformer execution state.
        let _query = self.querying.try_lock().ok()?;
        self.encoder.query(text).ok()
    }

    pub(crate) fn passage(&self, doc: &cache::Document) -> anyhow::Result<Vector> {
        if doc.hit.kind == "skill" {
            if let Some(vector) = self.skills.as_ref().and_then(|s| s.get(&doc.passage)) {
                return Ok(*vector);
            }
        }
        self.encoder.passage(&doc.passage)
    }
}

#[derive(Default)]
pub(super) struct Memory {
    // None for a verified failure at this stamp (do not hash 135 MB on retry).
    inspected: Mutex<Option<(Stamp, Option<Arc<Loaded>>)>>,
    last_query: Mutex<Option<Instant>>,
}

impl SearchPackStore {
    pub(super) fn unload_encoder(&self) {
        if let Ok(mut inspected) = self.memory.inspected.lock() {
            *inspected = None;
        }
    }

    fn stamp(&self) -> Option<Stamp> {
        if self.files.active.lock().ok()?.is_some() {
            return None;
        }
        let dir = &self.files.directory.live;
        let stamp = |name: &str| {
            let meta = fs::metadata(dir.join(name)).ok()?;
            Some((meta.len(), meta.modified().ok()?))
        };
        Some(Stamp([
            stamp("revision")?,
            stamp(self.pack.files[0].name)?,
            stamp(self.pack.files[1].name)?,
        ]))
    }

    pub(crate) fn ready_encoder(&self) -> Option<Arc<Loaded>> {
        let stamp = self.stamp()?;
        let inspected = self.memory.inspected.lock().ok()?;
        let (known, loaded) = inspected.as_ref()?;
        (known == &stamp).then(|| loaded.clone()).flatten()
    }

    pub(crate) fn record_query(&self) {
        if let Ok(mut time) = self.memory.last_query.lock() {
            *time = Some(Instant::now());
        }
    }

    // Called only by the single background worker, never a typing command.
    pub(crate) fn refresh_encoder(&self) -> Option<Arc<Loaded>> {
        let stamp = self.stamp();
        {
            let mut memory = self.memory.inspected.lock().ok()?;
            if let Some((known, cached)) = &*memory {
                if Some(known) == stamp.as_ref() {
                    return cached.clone();
                }
            }
            *memory = None;
        }
        let stamp = stamp?;
        let dir = &self.files.directory.live;
        let loaded =
            if inspect(dir, self.files.revision, &self.files.files).ok()? == PackState::Ready {
                load(dir, self.pack).map(Arc::new)
            } else {
                None
            };
        if self.stamp().as_ref() != Some(&stamp) {
            return None;
        }
        *self.memory.inspected.lock().ok()? = Some((stamp, loaded.clone()));
        loaded
    }
}

pub(crate) fn load(dir: &Path, pack: super::registry::PackSpec<'_, 2>) -> Option<Loaded> {
    let [graph, vocabulary] = pack.files;
    let encoder = Encoder::load(&dir.join(graph.name), &dir.join(vocabulary.name)).ok()?;
    let skills = taxonomy_snapshot().ok().and_then(|snapshot| {
        let skill = snapshot.skills.first()?;
        let text = format!("{}. {}", skill.name, skill.description);
        SkillVectors::verified(
            include_bytes!("../../../bootstrap/skill_vectors.json"),
            &snapshot.digest,
            pack.revision,
            &text,
            &encoder,
        )
    });
    let source = if skills.is_some() { "bundled" } else { "local" };
    Some(Loaded {
        encoder,
        querying: Mutex::new(()),
        skills,
        revision: format!("{}:{RUNTIME}:{source}", pack.revision),
    })
}

pub(crate) fn start_worker(app: tauri::AppHandle) {
    spawn_app_job(AppJob::MeaningIndex, async move {
        let mut pause = Duration::from_secs(5);
        let mut scan = cache::PendingScan::default();
        let mut scan_owner = None;
        loop {
            tokio::time::sleep(pause).await;
            pause = Duration::from_secs(3);
            let state = app.state::<AppState>();
            let store = app.state::<SearchPackStore>();
            let Some(session) = state.profile_operations.session() else {
                store.unload_encoder();
                continue;
            };
            if store
                .memory
                .last_query
                .lock()
                .is_ok_and(|ts| ts.is_some_and(|t| t.elapsed() < Duration::from_secs(2)))
            {
                continue;
            }
            let loader = app.clone();
            let Ok(Some(model)) = tokio::task::spawn_blocking(move || {
                loader.state::<SearchPackStore>().refresh_encoder()
            })
            .await
            else {
                continue;
            };
            let Ok(lease) = state.profile_operations.admit(&session) else {
                continue;
            };
            let owner = (session, model.revision.clone());
            if scan_owner.as_ref() != Some(&owner) {
                scan = cache::PendingScan::default();
                scan_owner = Some(owner);
            }
            let revision = model.revision.clone();
            let mut resume = std::mem::take(&mut scan);
            let result = state
                .db_executor
                .execute(
                    DatabaseWorkload::Background,
                    lease.clone(),
                    "meaning.pending",
                    move |db| {
                        let doc = resume
                            .next(db.conn(), &revision)
                            .map_err(|e| e.to_string())?;
                        Ok((resume, doc))
                    },
                )
                .await;
            let Ok((resume, doc)) = result else { continue };
            scan = resume;
            let Some(doc) = doc else { continue };
            let worker = model.clone();
            let Ok(Ok((doc, vector))) =
                tokio::task::spawn_blocking(move || worker.passage(&doc).map(|v| (doc, v))).await
            else {
                continue;
            };
            if store
                .ready_encoder()
                .is_some_and(|current| Arc::ptr_eq(&current, &model))
            {
                let result = state
                    .db_executor
                    .execute(
                        DatabaseWorkload::Background,
                        lease,
                        "meaning.store",
                        move |db| {
                            cache::save(db.conn(), &doc, &model.revision, &vector)
                                .map_err(|e| e.to_string())
                        },
                    )
                    .await;
                if result.is_ok() {
                    pause = Duration::from_millis(100);
                }
            }
        }
    });
}
