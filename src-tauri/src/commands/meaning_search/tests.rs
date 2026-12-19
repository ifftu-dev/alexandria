use super::*;
use crate::{
    db::{bundled, Database},
    model_packs::{
        meaning::Loaded,
        registry::{ModelFile, PackSpec, SEARCH_PACK},
    },
    profile::{lifecycle_tests::state_in, scope::ProfileLease},
};
use alexandria_studio::meaning_search::{cache, cosine, Layer, Vector};
use serde::Deserialize;
use sha2::{Digest, Sha256};
use std::{collections::BTreeMap, fs, net::TcpListener, path::Path};

const FIXTURES: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures/meaning-search");
const JUDGEMENTS: &str = concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../crates/alexandria-studio/tests/fixtures/search-relevance"
);

async fn profile(dir: &Path) -> (Arc<AppState>, ProfileLease) {
    let state = state_in(dir);
    let db = Database::open_in_memory().unwrap();
    db.run_migrations().unwrap();
    *state.db.lock().unwrap() = Some(db);
    state
        .profile_operations
        .activate(async { Ok(()) }, async { Ok(()) })
        .await
        .unwrap();
    let lease = state
        .profile_operations
        .admit(&state.profile_operations.session().unwrap())
        .unwrap();
    (state, lease)
}

fn populate(db: &Database, model: &Loaded) {
    while let Some(doc) = cache::pending(db.conn(), &model.revision).unwrap() {
        cache::save(
            db.conn(),
            &doc,
            &model.revision,
            &model.passage(&doc).unwrap(),
        )
        .unwrap();
    }
}

#[test]
fn indexing_skips_the_processed_prefix_and_sleeps_until_the_catalogue_changes() {
    use std::sync::atomic::{AtomicUsize, Ordering};
    let db = Database::open_in_memory().unwrap();
    db.run_migrations().unwrap();
    let conn = db.conn();
    conn.execute_batch(
        "INSERT INTO courses(id,title,author_address) VALUES ('a','One','x'), ('b','Two','x'), ('c','Three','x');
         CREATE TEMP VIEW meaning_documents AS
         SELECT document_id, kind, entry_id, title, count_visit(passage) AS passage FROM main.meaning_documents;"
    ).unwrap();
    let visits = Arc::new(AtomicUsize::new(0));
    let counter = visits.clone();
    conn.create_scalar_function(
        "count_visit",
        1,
        rusqlite::functions::FunctionFlags::SQLITE_UTF8,
        move |ctx| {
            counter.fetch_add(1, Ordering::Relaxed);
            ctx.get::<String>(0)
        },
    )
    .unwrap();
    let mut scan = cache::PendingScan::default();
    for id in ["a", "b", "c"] {
        visits.store(0, Ordering::Relaxed);
        let doc = scan.next(conn, "one").unwrap().unwrap();
        assert_eq!(doc.hit.id, id);
        assert_eq!(visits.load(Ordering::Relaxed), 1);
        cache::save(conn, &doc, "one", &[0.; 384]).unwrap();
        if id == "b" {
            conn.execute("UPDATE courses SET title='First' WHERE id='a'", [])
                .unwrap();
        }
    }
    let updated = scan.next(conn, "one").unwrap().unwrap();
    assert_eq!(updated.passage, "First");
    cache::save(conn, &updated, "one", &[0.; 384]).unwrap();
    assert!(scan.next(conn, "one").unwrap().is_none());
    visits.store(0, Ordering::Relaxed);
    assert!(scan.next(conn, "one").unwrap().is_none());
    assert_eq!(visits.load(Ordering::Relaxed), 0);
    conn.execute("UPDATE courses SET title='Third' WHERE id='c'", [])
        .unwrap();
    assert_eq!(scan.next(conn, "one").unwrap().unwrap().passage, "Third");
}

fn fixture_file(name: &'static str, url: &'static str) -> &'static ModelFile {
    let bytes = fs::read(Path::new(FIXTURES).join(name)).unwrap();
    Box::leak(Box::new(ModelFile {
        name,
        url,
        size: bytes.len() as _,
        sha256: Box::leak(hex::encode(Sha256::digest(bytes)).into_boxed_str()),
    }))
}

#[tokio::test]
async fn command_falls_back_and_sends_zero_bytes_in_every_pack_state() {
    // Both registry addresses point at the listening test endpoint. Even a
    // failed or accidental background download opens a connection here.
    let endpoint = TcpListener::bind("127.0.0.1:0").unwrap();
    endpoint.set_nonblocking(true).unwrap();
    let url = Box::leak(format!("http://{}/", endpoint.local_addr().unwrap()).into_boxed_str());
    let files = [
        fixture_file("test-encoder.onnx", url),
        fixture_file("test-tokenizer.json", url),
    ];
    let pack = PackSpec {
        id: "test",
        revision: "one",
        files,
    };
    let temp = tempfile::tempdir().unwrap();
    let dir = temp.path().join("test");
    let store = SearchPackStore::new(temp.path().into(), pack);
    let (state, lease) = profile(temp.path()).await;
    assert_eq!(
        store.offer_size_if_absent().unwrap(),
        Some(pack.size_bytes())
    );
    let with_db = |f: &dyn Fn(&Database)| f(state.db.lock().unwrap().as_ref().unwrap());
    with_db(&|db| {
        db.conn()
            .execute(
                "INSERT INTO courses(id,title,author_address) VALUES ('g','Geometry','a')",
                [],
            )
            .unwrap();
    });
    let lookup = |enabled| {
        run(
            &state.db_executor,
            lease.clone(),
            &store,
            "Geom".into(),
            vec![KeywordHit {
                kind: "catalog".into(),
                id: "s".into(),
                title: "Substring".into(),
            }],
            enabled,
        )
    };
    let lower = [Layer::Keyword, Layer::Substring];
    let layers = |r: Results| {
        assert!(!r.used_meaning);
        r.hits.into_iter().map(|h| h.layer).collect::<Vec<_>>()
    };
    assert_eq!(layers(lookup(true).await.unwrap()), lower);
    fs::create_dir(&dir).unwrap();
    for file in files {
        fs::copy(Path::new(FIXTURES).join(file.name), dir.join(file.name)).unwrap();
    }
    assert_eq!(store.offer_size_if_absent().unwrap(), None);
    fs::write(dir.join("revision"), "one").unwrap();
    assert_eq!(layers(lookup(true).await.unwrap()), lower); // loading
    let model = store.refresh_encoder().unwrap();
    with_db(&|db| populate(db, &model));
    assert_eq!(layers(lookup(false).await.unwrap()), lower); // rollout gate
    let meaning = run(
        &state.db_executor,
        lease.clone(),
        &store,
        "Geomtery".into(),
        vec![],
        true,
    )
    .await
    .unwrap();
    assert!(meaning.used_meaning);
    assert_eq!(meaning.hits[0].layer, Layer::Meaning);
    assert_eq!(meaning.corrected_query.as_deref(), Some("Geometry"));

    let (other, other_lease) = profile(temp.path()).await;
    assert!(run(
        &other.db_executor,
        other_lease,
        &store,
        "Geomtery".into(),
        vec![],
        true
    )
    .await
    .unwrap()
    .hits
    .is_empty());

    with_db(&|db| {
        let conn = db.conn();
        let before: Vec<u8> = conn
            .query_row("SELECT input_hash FROM meaning_vectors", [], |r| r.get(0))
            .unwrap();
        conn.execute("UPDATE courses SET title='Biology' WHERE id='g'", [])
            .unwrap();
        let late = cache::pending(conn, &model.revision).unwrap().unwrap();
        conn.execute("UPDATE courses SET title='Shapes' WHERE id='g'", [])
            .unwrap();
        cache::save(conn, &late, &model.revision, &model.passage(&late).unwrap()).unwrap();
        assert!(
            cache::nearest(conn, &model.revision, &model.query("Biology").unwrap())
                .unwrap()
                .is_empty()
        );
        populate(db, &model);
        let after: Vec<u8> = conn
            .query_row("SELECT input_hash FROM meaning_vectors", [], |r| r.get(0))
            .unwrap();
        assert_ne!(before, after);
        assert!(
            cache::nearest(conn, "another revision", &model.query("Shapes").unwrap())
                .unwrap()
                .is_empty()
        );
        conn.execute("UPDATE courses SET title='Geometry' WHERE id='g'", [])
            .unwrap();
        populate(db, &model);
    });
    fs::write(dir.join("revision"), "old").unwrap();
    assert!(store.refresh_encoder().is_none());
    assert_eq!(layers(lookup(true).await.unwrap()), lower);
    fs::write(dir.join("revision"), "one").unwrap();
    for size in [1, files[0].size as usize] {
        fs::write(dir.join(files[0].name), vec![0; size]).unwrap();
        assert!(store.refresh_encoder().is_none());
        assert_eq!(layers(lookup(true).await.unwrap()), lower);
    }
    crate::model_payload_tests::Fields::default()
        .assert_task(alexandria_learning_contracts::model_tasks::ModelTask::SemanticSearch);
    assert_eq!(
        endpoint.accept().unwrap_err().kind(),
        std::io::ErrorKind::WouldBlock
    );
}

#[test]
fn optimized_scalar_left_attention_mask_has_positive_pads() {
    use tract_onnx::prelude::*;
    let model = tract_onnx::onnx()
        .model_for_path(Path::new(FIXTURES).join("scalar-left.onnx"))
        .unwrap()
        .into_optimized()
        .unwrap()
        .into_runnable()
        .unwrap();
    let mask = Tensor::from_shape(&[1, 4], &[1f32, 1., 0., 0.]).unwrap();
    let out = model.run(tvec!(mask.into())).unwrap();
    assert_eq!(out[0].as_slice::<f32>().unwrap(), [0., 0., 1., 1.]);
}

#[derive(Deserialize)]
struct Entry {
    id: String,
    name: String,
    #[serde(rename = "type")]
    kind: String,
}
#[derive(Deserialize)]
struct Judgement {
    id: String,
    language: String,
    query: String,
    relevant_ids: Vec<String>,
}

fn records<T: serde::de::DeserializeOwned>(name: &str) -> Vec<T> {
    fs::read_to_string(Path::new(JUDGEMENTS).join(name))
        .unwrap()
        .lines()
        .map(|line| serde_json::from_str(line).unwrap())
        .collect()
}

#[test]
#[ignore = "requires the pinned offline pack in ALEXANDRIA_SEARCH_PACK"]
fn offline_search_evaluation() {
    let dir = std::path::PathBuf::from(std::env::var_os("ALEXANDRIA_SEARCH_PACK").unwrap());
    for f in SEARCH_PACK.files {
        assert_eq!(fs::metadata(dir.join(f.name)).unwrap().len(), f.size);
        assert_eq!(
            crate::model_packs::download::file_sha256(&dir.join(f.name)).unwrap(),
            f.sha256
        );
    }
    let model = crate::model_packs::meaning::load(&dir, SEARCH_PACK).unwrap();
    assert!(
        model.revision.ends_with(":bundled"),
        "bundled vector canary failed"
    );
    let db = Database::open_in_memory().unwrap();
    db.run_migrations().unwrap();
    let c = db.conn();
    bundled::install_foundation(c).unwrap();
    c.execute("INSERT INTO local_identity(id,stake_address,payment_address) VALUES (1,'learner','payment')",[]).unwrap();
    c.execute(
        "INSERT INTO app_settings(key,value) VALUES ('identity.local_did','learner')",
        [],
    )
    .unwrap();
    for e in records::<Entry>("catalogue.jsonl") {
        if e.kind == "course" {
            c.execute(
                "INSERT INTO courses(id,title,author_address) VALUES (?1,?2,'author')",
                [&e.id, &e.name],
            )
            .unwrap();
        } else {
            c.execute(
                "INSERT INTO classrooms(id,name,owner_did) VALUES (?1,?2,'owner')",
                [&e.id, &e.name],
            )
            .unwrap();
            c.execute(
                "INSERT INTO classroom_members(classroom_id,did) VALUES (?1,'learner')",
                [&e.id],
            )
            .unwrap();
        }
    }
    populate(&db, &model);
    assert_eq!(
        c.query_row("SELECT count(*) FROM meaning_vectors", [], |r| r
            .get::<_, i64>(0))
            .unwrap(),
        149
    );
    for split in ["development", "held-out"] {
        let mut scores: BTreeMap<String, [usize; 3]> = BTreeMap::new();
        for j in records::<Judgement>(&format!("{split}.jsonl")) {
            let vector = model.query(&j.query).unwrap();
            if j.id == "development-bn-cross-language-1" {
                let values: Vec<f32> = serde_json::from_str(include_str!(
                    "../../../tests/fixtures/meaning-search/development-bn-cross-language-1.json"
                ))
                .unwrap();
                let reference: &Vector = values.as_slice().try_into().unwrap();
                let agreement = cosine(reference, &vector);
                println!("reference cosine {agreement}");
                assert!(agreement >= 0.99);
            }
            let counts = scores.entry(j.language).or_default();
            counts[0] += 1;
            for (i, embedding) in [None, Some((model.revision.as_str(), &vector))]
                .into_iter()
                .enumerate()
            {
                let result = search(c, &j.query, embedding, vec![]);
                counts[i + 1] += usize::from(
                    result
                        .hits
                        .iter()
                        .take(5)
                        .any(|h| j.relevant_ids.contains(&h.entry.id)),
                );
            }
        }
        assert_eq!(scores.len(), 9);
        for (lang, [total, keyword, fused]) in scores {
            assert_eq!(total, 6);
            println!("{split} {lang} {total} {keyword} {fused}");
        }
    }
}

#[test]
fn offer_claim_survives_reopen_and_stays_in_one_local_profile() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("learner.db");
    let open = || {
        let db = Database::open(&path).unwrap();
        db.run_migrations().unwrap();
        db
    };
    let db = open();
    assert!(claim_offer(db.conn()).unwrap());
    assert!(!claim_offer(db.conn()).unwrap());
    assert!(SettingsStore::list_syncable(db.conn())
        .unwrap()
        .iter()
        .all(|(key, _, _)| key != UI_SEARCH_PACK_OFFER_SEEN.key));
    drop(db);
    assert!(!claim_offer(open().conn()).unwrap());
    let other = Database::open_in_memory().unwrap();
    other.run_migrations().unwrap();
    assert!(claim_offer(other.conn()).unwrap());
}
