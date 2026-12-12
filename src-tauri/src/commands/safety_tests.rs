use super::*;
use crate::db::Database;
use crate::domain::safety::appointment::{Appointment, Document, Endpoint};
use crate::p2p::network::{derive_libp2p_keypair, start_loopback_node_with_db, P2pNode};
use crate::profile::scope::Admission;
use alexandria_verify::org;
use rusqlite::params;
use std::{
    sync::{Arc, Mutex},
    time::Duration,
};
use tokio::{net::TcpListener, time::timeout};

type Store = Arc<Mutex<Option<Database>>>;

fn database() -> Store {
    let db = Database::open_in_memory().unwrap();
    db.run_migrations().unwrap();
    Arc::new(Mutex::new(Some(db)))
}

fn with<T>(store: &Store, work: impl FnOnce(&Connection) -> T) -> T {
    work(store.lock().unwrap().as_ref().unwrap().conn())
}

fn keys(
    seed: u8,
) -> (
    alexandria_verify::vc::sign::HybridSigningKey,
    x_wing::DecapsulationKey,
    libp2p::identity::Keypair,
    Endpoint,
) {
    let (signer, sealing_key) = crate::crypto::did::test_sealing_identity(seed);
    let key = derive_libp2p_keypair(&signer.ed25519().to_bytes(), &[7; 32]).unwrap();
    let endpoint = Endpoint {
        did: signer.short_did().as_str().into(),
        did_document: Some(signer.long_did().as_str().into()),
        peer: key.public().to_peer_id().to_string(),
        addresses: Vec::new(),
    };
    (signer, sealing_key, key, endpoint)
}

async fn receiver(
    seed: u8,
) -> (
    P2pNode,
    Store,
    alexandria_verify::vc::sign::HybridSigningKey,
    x_wing::DecapsulationKey,
    Endpoint,
) {
    let store = database();
    let (key, sealing_key, transport, mut endpoint) = keys(seed);
    let (events, mut rx) = tokio::sync::mpsc::channel(32);
    tokio::spawn(async move { while rx.recv().await.is_some() {} });
    let node = start_loopback_node_with_db(transport, events, Some(store.clone()))
        .await
        .unwrap();
    endpoint.addresses = timeout(Duration::from_secs(5), async {
        loop {
            let addresses = node.status().await.unwrap().listening_addresses;
            if !addresses.is_empty() {
                break addresses;
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    })
    .await
    .unwrap();
    (node, store, key, sealing_key, endpoint)
}

#[tokio::test(flavor = "multi_thread")]
async fn prehandover_refresh_only_dials_the_chosen_appointment_and_lock_closes_the_transport() {
    let admission = Admission::default();
    let session = admission.begin_start(&admission.revision()).unwrap();
    assert!(admission.open(&session));
    let lease = admission.admit(&session).unwrap();
    let ordinary = Arc::new(tokio::sync::Mutex::new(None));
    let ward = database();
    let db = DatabaseExecutor::new(ward.clone());
    let (wkey, wseal, transport, w) = keys(1);
    let (mut org_node, issuer, ikey, iseal, i) = receiver(2).await;
    let (mut recipient_node, recipient, rkey, rseal, mut r) = receiver(3).await;
    let recipient_port: u16 = r
        .addresses
        .iter()
        .filter_map(|address| {
            address
                .parse::<libp2p::Multiaddr>()
                .ok()?
                .iter()
                .find_map(|part| match part {
                    libp2p::multiaddr::Protocol::Tcp(port) => Some(port),
                    _ => None,
                })
        })
        .next()
        .unwrap();
    let relay = TcpListener::bind("127.0.0.1:0").await.unwrap();
    r.addresses = vec![format!(
        "/ip4/127.0.0.1/tcp/{}",
        relay.local_addr().unwrap().port()
    )];
    let (connectivity, online) = tokio::sync::watch::channel(true);
    let relay_task = tokio::spawn(async move {
        while let Ok((mut incoming, _)) = relay.accept().await {
            if *online.borrow() {
                tokio::spawn(async move {
                    if let Ok(mut recipient) =
                        tokio::net::TcpStream::connect(("127.0.0.1", recipient_port)).await
                    {
                        let _ = tokio::io::copy_bidirectional(&mut incoming, &mut recipient).await;
                    }
                });
            }
        }
    });
    let other = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let unselected = keys(4).3;
    with(&ward, |conn| {
        conn.execute("INSERT INTO local_identity(id,stake_address,payment_address,activation_state) VALUES(1,'fixture','fixture','pending_guardian')",[]).unwrap();
        conn.execute(
            "INSERT INTO guardian_links(id,side,peer_did,peer_peer_id,shared_key,status)
            VALUES('other','ward',?1,?2,?3,'active')",
            params![unselected.did, unselected.peer, [9u8; 32].as_slice()],
        )
        .unwrap();
        let address = format!("/ip4/127.0.0.1/tcp/{}", other.local_addr().unwrap().port());
        conn.execute(
            "INSERT INTO peers(peer_id,addresses,last_seen) VALUES(?1,?2,CURRENT_TIMESTAMP)",
            params![unselected.peer, serde_json::to_string(&[address]).unwrap()],
        )
        .unwrap();
    });
    let mut profile = network().unwrap().clone();
    let desc = org::OrgDescriptor {
        format: org::DESCRIPTOR_FORMAT.into(),
        domain: "school.example".into(),
        name: "Fixture school".into(),
        keys: vec![i.did.clone()],
    };
    profile
        .safety_organisation_domains
        .push(desc.domain.clone());
    let issue = |enabled| {
        with(&issuer, |conn| {
            appointment::issue(
                conn,
                &profile,
                &desc,
                &ikey,
                &iseal,
                i.clone(),
                appointment::Decision {
                    learner: w.clone(),
                    recipient: r.clone(),
                    recipient_name: "Fixture listener".into(),
                    enabled,
                },
                now(),
            )
            .unwrap()
        })
    };
    let doc = issue(true);
    let own = learner_endpoint(&wkey, &[7; 32]).unwrap();
    assert_eq!(w, own);
    let sign = |a: &Appointment, key: &alexandria_verify::vc::sign::HybridSigningKey| Document {
        appointment: a.clone(),
        proof: org::sign(
            &serde_json::to_value(a).unwrap(),
            &desc.domain,
            key,
            &crate::clock::now_rfc3339(),
        )
        .unwrap(),
    };
    with(&ward, |conn| {
        let install = |doc: &Document| {
            appointment::install_learner(
                conn,
                &profile,
                &desc,
                doc,
                &wkey,
                &wseal,
                &own.peer,
                now(),
            )
        };
        for action in [
            "issue_appointment",
            "replace_contact",
            "disable_appointment",
            "read_inbox",
            "sign",
        ] {
            assert!(serde_json::from_value::<LearnerHelpAction>(
                serde_json::json!({"kind":action,"code":"fixture"})
            )
            .is_err());
        }
        assert!(serde_json::from_value::<LearnerHelpAction>(serde_json::json!({"kind":"install_learner_appointment","code":"fixture","recipient":"other"})).is_err());
        assert!(serde_json::from_value::<LearnerHelpAction>(
            serde_json::json!({"kind":"open_help_directory","url":"https://unlisted.example"})
        )
        .is_err());
        assert!(parse_appointment("invalid code").is_err());
        assert!(appointment::install_learner(
            conn,
            &profile,
            &desc,
            &doc,
            &wkey,
            &wseal,
            &unselected.peer,
            now()
        )
        .is_err());
        assert!(appointment::install_learner(
            conn,
            &profile,
            &desc,
            &doc,
            &rkey,
            &rseal,
            &r.peer,
            now()
        )
        .is_err());
        assert!(appointment::install_learner(
            conn,
            &profile,
            &desc,
            &doc,
            &ikey,
            &iseal,
            &i.peer,
            now()
        )
        .is_err());
        let mut changed = doc.appointment.clone();
        changed.network_id = "different-network".into();
        assert!(install(&sign(&changed, &ikey)).is_err());
        changed = doc.appointment.clone();
        changed.enabled = false;
        assert!(install(&sign(&changed, &wkey)).is_err());
        changed = doc.appointment.clone();
        changed.expires = now() - 1;
        assert!(install(&sign(&changed, &ikey)).is_err());
        install(&parse_appointment(&serde_json::to_string(&doc).unwrap()).unwrap()).unwrap();
        crate::org_trust::store(conn, &desc, now()).unwrap();
        assert!(safety::view(conn, now()).unwrap().contacts.is_empty());
        assert!(safety::queue(conn, &doc.route(), "premature", now()).is_err());
        for table in [
            "guardian_activity_items",
            "guardian_outbox",
            "notifications",
            "safety_inbox",
        ] {
            let sql = format!("SELECT COUNT(*) FROM {table}");
            assert_eq!(conn.query_row(&sql, [], |r| r.get::<_, i64>(0)).unwrap(), 0);
        }
    });
    for (store, key, seal, peer) in [
        (&issuer, &ikey, &iseal, &i.peer),
        (&recipient, &rkey, &rseal, &r.peer),
    ] {
        with(store, |conn| {
            appointment::install(conn, &profile, &desc, &doc, key, seal, peer, now())
        })
        .unwrap();
    }
    let route = doc.route();
    let refresh = || {
        refresh_selected(
            &db,
            &lease,
            &ordinary,
            route.clone(),
            std::future::ready(Ok(transport.clone())),
            &profile,
        )
    };
    refresh().await.unwrap();
    let id = with(&ward, |conn| {
        safety::queue(conn, &route, "only this listener", now()).unwrap()
    });
    let background_tick = || {
        sync(
            &db,
            &lease,
            &ordinary,
            std::future::ready(Ok(transport.clone())),
            &profile,
        )
    };
    connectivity.send(false).unwrap();
    background_tick().await.unwrap();
    assert_eq!(
        with(&ward, |conn| safety::view(conn, now()).unwrap().requests[0]
            .status
            .clone()),
        "waiting_for_connection"
    );
    connectivity.send(true).unwrap();
    background_tick().await.unwrap();
    assert_eq!(
        with(&ward, |conn| safety::view(conn, now()).unwrap().requests[0]
            .status
            .clone()),
        "delivered"
    );
    assert_eq!(
        with(&recipient, |conn| safety::read(conn, &route, &id).unwrap()),
        "only this listener"
    );
    background_tick().await.unwrap();
    assert_eq!(
        with(&ward, |conn| safety::view(conn, now()).unwrap().requests[0]
            .status
            .clone()),
        "seen"
    );
    recipient_node.shutdown().await;
    let offline = with(&ward, |conn| {
        safety::queue(conn, &route, "offline fixture", now()).unwrap()
    });
    refresh().await.unwrap();
    assert_eq!(
        with(&ward, |conn| safety::view(conn, now())
            .unwrap()
            .requests
            .into_iter()
            .find(|r| r.id == offline)
            .unwrap()
            .status),
        "waiting_for_connection"
    );
    assert!(timeout(Duration::from_millis(80), other.accept())
        .await
        .is_err());
    assert!(ordinary.lock().await.is_none());
    assert_eq!(
        with(&ward, |conn| conn
            .query_row("SELECT activation_state FROM local_identity", [], |r| {
                r.get::<_, String>(0)
            })
            .unwrap()),
        "pending_guardian"
    );

    let mut removed = profile.clone();
    removed.safety_organisation_domains.clear();
    with(&ward, |conn| {
        appointment::retire_outside_policy(conn, &profile).unwrap();
        assert!(safety::view(conn, now())
            .unwrap()
            .contacts
            .iter()
            .any(|c| c.id == route));
        appointment::retire_outside_policy(conn, &removed).unwrap();
        assert!(safety::view(conn, now()).unwrap().contacts.is_empty());
        assert!(safety::queue(conn, &route, "removed organisation", now()).is_err());
        assert!(appointment::install_learner(
            conn,
            &profile,
            &desc,
            &doc,
            &wkey,
            &wseal,
            &w.peer,
            now()
        )
        .is_err());
    });
    with(&ward, |conn| {
        let withdrawn = issue(false);
        appointment::install_learner(
            conn,
            &profile,
            &desc,
            &withdrawn,
            &wkey,
            &wseal,
            &w.peer,
            now(),
        )
        .unwrap();
        assert_eq!(
            safety::view(conn, now())
                .unwrap()
                .requests
                .into_iter()
                .find(|r| r.id == offline)
                .unwrap()
                .status,
            "recipient_unavailable"
        );
        assert!(appointment::install_learner(
            conn,
            &profile,
            &desc,
            &doc,
            &wkey,
            &wseal,
            &w.peer,
            now()
        )
        .is_err());
        assert!(safety::view(conn, now()).unwrap().contacts.is_empty());
        assert!(safety::queue(conn, &route, "withdrawn", now()).is_err());
    });
    // The previously unselected listener now holds a connection mid-handshake;
    // closing the profile must release that socket as well as command admission.
    let pending = refresh_selected(
        &db,
        &lease,
        &ordinary,
        "family:other".into(),
        std::future::ready(Ok(transport)),
        &profile,
    );
    tokio::pin!(pending);
    let (mut socket, _) = tokio::select! {
        result=&mut pending=>panic!("unexpected early completion: {result:?}"),
        socket=timeout(Duration::from_secs(5),other.accept())=>socket.unwrap().unwrap()
    };
    admission.close();
    assert!(timeout(Duration::from_secs(2), pending)
        .await
        .unwrap()
        .is_err());
    use tokio::io::AsyncReadExt;
    let mut bytes = Vec::new();
    let _closed = timeout(Duration::from_secs(2), socket.read_to_end(&mut bytes))
        .await
        .expect("profile close drops pending transport socket");
    assert!(ordinary.lock().await.is_none());
    relay_task.abort();
    org_node.shutdown().await;
}
