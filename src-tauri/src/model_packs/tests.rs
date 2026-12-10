use super::*;
use registry::ModelFile;
use std::future::Future;

#[tokio::test]
async fn absent_pack_reports_download_size_without_creating_files() {
    let root = tempfile::tempdir().unwrap();
    let store = SearchPackStore::new(root.path().to_owned(), registry::SEARCH_PACK);
    let status = store.status().await.unwrap();
    assert_eq!(status.state, PackState::Absent);
    assert_eq!(status.size_bytes, 135_137_323);
    assert_eq!(root.path().read_dir().unwrap().count(), 0);
}

const FILE: ModelFile = ModelFile {
    name: "graph",
    url: "http://127.0.0.1:9/graph",
    size: 3,
    sha256: "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad",
};
pub(crate) const FIXTURE: PackSpec<'static, 2> = PackSpec {
    id: "test-pack",
    revision: "test-revision",
    files: [
        &FILE,
        &ModelFile {
            name: "tokenizer",
            ..FILE
        },
    ],
};

#[tokio::test]
async fn metered_install_waits_for_explicit_consent_before_fetch_or_storage() {
    crate::install_tls_provider();
    let root = tempfile::tempdir().unwrap();
    let store = SearchPackStore::new(root.path().into(), FIXTURE);
    let outcome = store
        .install(&reqwest::Client::new(), false, || Some(true))
        .await
        .unwrap();
    assert_eq!(outcome, InstallOutcome::NeedsConsent);
    let unknown = store
        .install(&reqwest::Client::new(), false, || None)
        .await
        .unwrap();
    assert_eq!(unknown, InstallOutcome::UnknownCost);
    assert_eq!(store.status().await.unwrap().state, PackState::Absent);
    assert_eq!(root.path().read_dir().unwrap().count(), 0);
}

async fn server() -> (tokio::net::TcpListener, PackSpec<'static, 2>) {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let pack = PackSpec {
        files: FIXTURE.files.map(|file| {
            let url = format!("http://{addr}/{}", file.name).leak();
            &*Box::leak(Box::new(ModelFile { url, ..*file }))
        }),
        ..FIXTURE
    };
    (listener, pack)
}

// A rejected request or a lock regression should fail the fixture promptly.
async fn exercise<T>(operation: impl Future<Output = T>, server: impl Future<Output = ()>) -> T {
    tokio::time::timeout(std::time::Duration::from_secs(10), async {
        tokio::join!(operation, server).0
    })
    .await
    .expect("pack operation timed out")
}

async fn respond(listener: &tokio::net::TcpListener, body: &str) {
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    let (mut conn, _) = listener.accept().await.unwrap();
    let mut request = [0u8; 1024];
    assert!(conn.read(&mut request).await.unwrap() > 0);
    let reply = format!(
        "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
        body.len()
    );
    conn.write_all(reply.as_bytes()).await.unwrap();
}

#[tokio::test]
async fn failed_second_file_leaves_no_pack_and_retry_installs_both_files() {
    crate::install_tls_provider();
    let (listener, pack) = server().await;
    let root = tempfile::tempdir().unwrap();
    let store = SearchPackStore::new(root.path().into(), pack);
    let client = reqwest::Client::new();
    for body in ["ab", "xyz", "abc"] {
        let result = exercise(store.install(&client, true, || Some(true)), async {
            respond(&listener, "abc").await;
            respond(&listener, body).await;
        })
        .await;
        if body == "abc" {
            assert_eq!(result.unwrap(), InstallOutcome::Installed);
            assert_eq!(store.status().await.unwrap().state, PackState::Ready);
            let license = std::fs::read_to_string(root.path().join("test-pack/LICENSE")).unwrap();
            assert!(license.contains("Copyright (c) Microsoft Corporation"));
        } else {
            assert!(result.is_err());
            assert_eq!(store.status().await.unwrap().state, PackState::Absent);
            assert_eq!(root.path().read_dir().unwrap().count(), 0);
        }
    }
}

#[tokio::test]
async fn cancel_or_remove_during_a_stalled_download_waits_for_cleanup() {
    crate::install_tls_provider();
    for remove in [false, true] {
        let root = tempfile::tempdir().unwrap();
        let (listener, pack) = server().await;
        let store = SearchPackStore::new(root.path().into(), pack);
        let client = reqwest::Client::new();
        let result = exercise(store.install(&client, false, || Some(false)), async {
            respond(&listener, "abc").await;
            let (_stalled, _) = listener.accept().await.unwrap();
            assert_eq!(store.status().await.unwrap().state, PackState::Downloading);
            assert!(store.install(&client, true, || Some(true)).await.is_err());
            if remove {
                store.remove().await.unwrap();
            } else {
                store.cancel().await;
            }
            assert_eq!(root.path().read_dir().unwrap().count(), 0);
        })
        .await;
        assert_eq!(result.unwrap(), InstallOutcome::Cancelled);
        assert_eq!(store.status().await.unwrap().state, PackState::Absent);
    }
}

#[tokio::test]
async fn interrupted_replacement_restores_previous_pack_and_retry_failure_preserves_it() {
    let root = tempfile::tempdir().unwrap();
    let (listener, pack) = server().await;
    let store = SearchPackStore::new(root.path().into(), pack);
    let previous = root.path().join(".test-pack.previous");
    std::fs::create_dir(&previous).unwrap();
    std::fs::write(previous.join("revision"), "old").unwrap();
    let incoming = root.path().join(".test-pack.incoming");
    std::fs::create_dir(&incoming).unwrap();
    std::fs::write(incoming.join("graph"), "partial").unwrap();
    assert_eq!(
        store.status().await.unwrap().state,
        PackState::WrongRevision
    );
    let client = {
        crate::install_tls_provider();
        reqwest::Client::new()
    };
    let result = exercise(
        store.install(&client, false, || Some(false)),
        respond(&listener, "bad"),
    )
    .await;
    assert!(result.is_err());
    assert_eq!(
        store.status().await.unwrap().state,
        PackState::WrongRevision
    );
    assert_eq!(root.path().read_dir().unwrap().count(), 1);
    store.remove().await.unwrap();
    assert_eq!(root.path().read_dir().unwrap().count(), 0);
}
