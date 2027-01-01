//! Room-scoped signed attendance leases. Observers never count as attendees.
use std::collections::HashMap;
use std::sync::Arc;
use std::time::Duration;

use bytes::Bytes;
use ed25519_dalek::{Signature, VerifyingKey};
use futures::StreamExt;
use iroh::Endpoint;
use iroh_gossip::{Event, Gossip, GossipSender, TopicId};
use live::rooms::RoomTicket;
use rusqlite::{params, Connection, OptionalExtension};
use serde::{Deserialize, Serialize};
use tokio::sync::mpsc;
use tokio::task::JoinSet;
use tokio::time::Instant;

use super::manager::CallManager;
use super::media::MediaDevices;
use crate::db::executor::DatabaseWorkload;
use crate::jobs::ProfileJob;
use crate::p2p::inbound::InboundDatabase;
use crate::profile::scope::ProfileState;
use crate::AppState;

pub const EMPTY_SECONDS: i64 = 300;

#[derive(Debug, Clone, Serialize, Deserialize)]
struct Presence {
    room: String,
    node: String,
    present: bool,
    at: i64,
    signature: String,
}
fn room_id(ticket: &RoomTicket) -> String {
    hex::encode(ticket.topic_id.as_bytes())
}
fn topic(room: &str) -> TopicId {
    TopicId::from_bytes(
        *blake3::hash(format!("alexandria-tutoring-presence-v1:{room}").as_bytes()).as_bytes(),
    )
}
fn bytes(p: &Presence) -> Vec<u8> {
    format!(
        "alexandria-tutoring-presence-v1\n{}\n{}\n{}\n{}",
        p.room, p.node, p.present, p.at
    )
    .into_bytes()
}
fn validate(p: &Presence, room: &str, now: i64) -> Result<(), String> {
    if p.room != room || p.at > now + 10 || p.at < now - 45 {
        return Err("stale room presence".into());
    }
    let key: [u8; 32] = hex::decode(&p.node)
        .map_err(|e| e.to_string())?
        .try_into()
        .map_err(|_| "invalid room node")?;
    let key = VerifyingKey::from_bytes(&key).map_err(|e| e.to_string())?;
    let sig = Signature::from_slice(&hex::decode(&p.signature).map_err(|e| e.to_string())?)
        .map_err(|e| e.to_string())?;
    key.verify_strict(&bytes(p), &sig)
        .map_err(|e| e.to_string())
}
fn apply(conn: &Connection, p: &Presence) -> Result<(), String> {
    conn.execute("INSERT INTO tutoring_presence(room_id,node_id,present,seen_at) VALUES(?1,?2,?3,?4) ON CONFLICT(room_id,node_id) DO UPDATE SET present=excluded.present,seen_at=excluded.seen_at WHERE seen_at<excluded.seen_at",params![p.room,p.node,p.present,p.at]).map_err(|e|e.to_string())?;
    // Departure starts the grace period too; another attendee's next heartbeat
    // keeps the room alive. The observer itself never renews this timestamp.
    conn.execute("UPDATE tutoring_sessions SET last_occupied_at=MAX(COALESCE(last_occupied_at,0),?2) WHERE room_id=?1 AND status='active'",params![p.room,p.at]).map_err(|e|e.to_string())?;
    Ok(())
}
pub(crate) fn expire(conn: &Connection, now: i64) -> Result<(), String> {
    // Classroom calls end through the classroom, not through attendance leases.
    conn.execute("UPDATE tutoring_sessions SET status='ended',ended_at=datetime(?1,'unixepoch') WHERE status='active' AND kind<>'classroom' AND COALESCE(last_occupied_at,unixepoch(created_at),0)<=?1-?2",params![now,EMPTY_SECONDS]).map_err(|e|e.to_string())?;
    Ok(())
}

pub(crate) async fn check_join(
    state: &ProfileState<'_, AppState>,
    ticket: &str,
) -> Result<(), String> {
    let parsed: RoomTicket = ticket
        .parse()
        .map_err(|e| format!("invalid room ticket: {e}"))?;
    let room = room_id(&parsed);
    let lookup = room.clone();
    let known=state.db_executor.execute(DatabaseWorkload::Learner,state.profile_lease(),"tutoring.check-join",move|db| {
        db.conn().query_row("SELECT status,COALESCE(last_occupied_at,unixepoch(created_at),0) FROM tutoring_sessions WHERE room_id=?1 ORDER BY created_at DESC LIMIT 1",[lookup],|r|Ok((r.get::<_,String>(0)?,r.get::<_,i64>(1)?))).optional().map_err(|e|e.to_string())
    }).await?;
    if let Some((status, last)) = &known {
        if status != "active" {
            return Err(
                "SESSION_ENDED: This tutoring session has ended. Ask for a new session invite."
                    .into(),
            );
        }
        if *last > chrono::Utc::now().timestamp() - EMPTY_SECONDS {
            return Ok(());
        }
    }
    // An unfamiliar ticket is not permission to create a new empty room.
    // Wait for a signed attendance heartbeat before opening camera or mic.
    let gossip = state
        .content_node
        .gossip()
        .await
        .ok_or("gossip not available")?;
    let subscription = gossip
        .subscribe(topic(&room), parsed.bootstrap)
        .await
        .map_err(|e| e.to_string())?;
    let (_sender, mut receiver) = subscription.split();
    let found = tokio::time::timeout(Duration::from_secs(22), async {
        while let Some(Ok(event)) = receiver.next().await {
            if let Event::Received(message) = event {
                if message.content.len() > 2048 {
                    continue;
                }
                if let Ok(p) = serde_json::from_slice::<Presence>(&message.content) {
                    if p.present && validate(&p, &room, chrono::Utc::now().timestamp()).is_ok() {
                        return true;
                    }
                }
            }
        }
        false
    })
    .await
    .unwrap_or(false);
    if found {
        Ok(())
    } else {
        Err("SESSION_UNAVAILABLE: No participant is reachable. This session may have ended; ask the host for a current invite.".into())
    }
}

pub(crate) fn register(conn: &Connection, id: &str, ticket: &str) -> Result<(), String> {
    let parsed: RoomTicket = ticket
        .parse()
        .map_err(|e| format!("invalid room ticket: {e}"))?;
    conn.execute(
        "UPDATE tutoring_sessions SET room_id=?2,last_occupied_at=unixepoch() WHERE id=?1",
        params![id, room_id(&parsed)],
    )
    .map_err(|e| e.to_string())?;
    Ok(())
}

/// Whether the profile has a session whose room presence should be attended.
fn has_active_session(conn: &Connection) -> Result<bool, String> {
    conn.query_row(
        "SELECT EXISTS(SELECT 1 FROM tutoring_sessions WHERE status='active' AND ticket IS NOT NULL)",
        [],
        |r| r.get(0),
    )
    .map_err(|e| e.to_string())
}

pub(crate) async fn start(state: &AppState) -> Result<(), String> {
    let endpoint = state
        .content_node
        .endpoint()
        .await
        .ok_or("iroh endpoint unavailable")?;
    let gossip = state
        .content_node
        .gossip()
        .await
        .ok_or("iroh gossip unavailable")?;
    // Read before admission opens, so no command can record a session between
    // this answer and the job's first wait.
    let attending = {
        let guard = state.db.lock().map_err(|e| e.to_string())?;
        has_active_session(guard.as_ref().ok_or("database not initialized")?.conn())?
    };
    let db = InboundDatabase::pin_on_first_use(
        state.db_executor.clone(),
        state.profile_operations.clone(),
    );
    state
        .profile_operations
        .spawn_job(
            ProfileJob::TutoringPresence,
            run(db, state.tutoring.clone(), endpoint, gossip, attending),
        )
        .await;
    Ok(())
}

/// Attend the profile's active sessions, and rest while it has none: no timer
/// and no query until the call manager records a session.
async fn run<M: MediaDevices>(
    db: InboundDatabase,
    calls: Arc<CallManager<M>>,
    endpoint: Endpoint,
    gossip: Gossip,
    mut attending: bool,
) {
    let started = Instant::now();
    loop {
        // The wake is stored when nothing waits for it, so a session recorded
        // while `attend` was deciding to return is not missed.
        if !attending {
            calls.session_recorded().notified().await;
        }
        attend(&db, &calls, &endpoint, &gossip, started).await;
        attending = false;
    }
}

/// The profile's active sessions that have a room, newest first.
fn active_rooms(conn: &Connection) -> Result<Vec<(String, String)>, String> {
    let mut stmt = conn
        .prepare("SELECT id,ticket FROM tutoring_sessions WHERE status='active' AND ticket IS NOT NULL ORDER BY created_at DESC")
        .map_err(|e| e.to_string())?;
    let rows = stmt
        .query_map([], |r| Ok((r.get(0)?, r.get(1)?)))
        .map_err(|e| e.to_string())?;
    rows.collect::<Result<_, _>>().map_err(|e| e.to_string())
}

/// Heartbeat every ten seconds until no active session is left. Returning
/// drops the room subscriptions and their listeners.
async fn attend<M: MediaDevices>(
    db: &InboundDatabase,
    calls: &CallManager<M>,
    endpoint: &Endpoint,
    gossip: &Gossip,
    started: Instant,
) {
    let mut subscriptions: HashMap<String, (GossipSender, bool, tokio::task::AbortHandle)> =
        HashMap::new();
    let mut listeners = JoinSet::new();
    let (tx, mut rx) = mpsc::channel::<Presence>(128);
    let mut tick = tokio::time::interval(Duration::from_secs(10));
    loop {
        tokio::select! {
            Some(p)=rx.recv()=> {
                let _=db.run("tutoring.presence",move|db|apply(db.conn(),&p)).await;
            },
            _=tick.tick()=> {
                let active=calls.status().await;
                let active_room=active.as_ref().and_then(|s|s.ticket.parse::<RoomTicket>().ok()).map(|t|room_id(&t));
                let active_id=active.as_ref().map(|s|s.session_id.clone());
                let reconcile_expiry=started.elapsed()>=Duration::from_secs(30);
                let rooms=db.run("tutoring.presence-rooms",move|db| {
                    let conn=db.conn();
                    // A profile waiting for its guardian is in no room.
                    if !crate::outbound::active(conn)? {return Ok((true,active_rooms(conn)?));}
                    if let Some(id)=active_id {conn.execute("UPDATE tutoring_sessions SET last_occupied_at=unixepoch() WHERE id=?1 AND status='active'",[id]).map_err(|e|e.to_string())?;}
                    let rows=active_rooms(conn)?;
                    for (id,ticket) in &rows {
                        if let Ok(parsed)=ticket.parse::<RoomTicket>() {conn.execute("UPDATE tutoring_sessions SET room_id=?2,last_occupied_at=COALESCE(last_occupied_at,unixepoch(created_at)) WHERE id=?1",params![id,room_id(&parsed)]).map_err(|e|e.to_string())?;}
                    }
                    if reconcile_expiry {expire(conn,chrono::Utc::now().timestamp())?;}
                    let rows=rows.into_iter().filter(|(id,_)|conn.query_row("SELECT status='active' FROM tutoring_sessions WHERE id=?1",[id],|r|r.get::<_,bool>(0)).unwrap_or(false)).collect::<Vec<_>>();
                    Ok((false,rows))
                }).await;
                // A refused or failed read says nothing about sessions: stay awake and retry.
                let Ok((waiting,rooms))=rooms else{continue};
                if waiting {
                    for (_,(_,_,task)) in subscriptions.drain() {task.abort();}
                    if active.is_some() {
                        if let Err(error)=calls.shutdown().await {log::warn!("tutoring: leaving the room: {error}");}
                    }
                }
                // Stay awake for a session that outlasts the wait for a guardian.
                if rooms.is_empty() {return;}
                if waiting {continue;}
                let wanted:std::collections::HashSet<String>=rooms.iter().filter_map(|(_,ticket)|ticket.parse::<RoomTicket>().ok()).map(|t|room_id(&t)).collect();
                subscriptions.retain(|room,(_,_,task)| {if wanted.contains(room) {true} else {task.abort();false}});
                for (_,ticket) in rooms {
                    let Ok(parsed)=ticket.parse::<RoomTicket>() else{continue};
                    let room=room_id(&parsed);
                    if subscriptions.contains_key(&room) {continue;}
                    let Ok(subscription)=gossip.subscribe(topic(&room),parsed.bootstrap).await else{continue};
                    let (sender,mut receiver)=subscription.split();let tx=tx.clone();let observed=room.clone();
                    let task=listeners.spawn(async move {
                        while let Some(Ok(event))=receiver.next().await {
                            if let Event::Received(message)=event {
                                if message.content.len()>2048 {continue;}
                                if let Ok(p)=serde_json::from_slice::<Presence>(&message.content) {
                                    if validate(&p,&observed,chrono::Utc::now().timestamp()).is_ok() {let _=tx.try_send(p);}
                                }
                            }
                        }
                    });
                    subscriptions.insert(room,(sender,false,task));
                }
                for (room,(sender,was_present,_)) in &mut subscriptions {
                    let here=active_room.as_ref()==Some(room);
                    if here || *was_present {
                        if here {
                            if let Some(active)=&active {
                                let peers=active.peers.iter().filter_map(|p|p.node_id.parse().ok()).collect();
                                let _=sender.join_peers(peers).await;
                            }
                        }
                        let mut p=Presence{room:room.clone(),node:endpoint.id().to_string(),present:here,at:chrono::Utc::now().timestamp(),signature:String::new()};
                        p.signature=hex::encode(endpoint.secret_key().sign(&bytes(&p)).to_bytes());
                        if let Ok(json)=serde_json::to_vec(&p) {let _=sender.broadcast(Bytes::from(json)).await;}
                        let _=db.run("tutoring.own-presence",move|db|apply(db.conn(),&p)).await;
                    }
                    *was_present=here;
                }
                while listeners.try_join_next().is_some() {}
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn empty_rooms_expire_at_five_minutes_and_presence_keeps_occupied_rooms_alive() {
        let db = crate::db::Database::open_in_memory().unwrap();
        db.run_migrations().unwrap();
        db.conn().execute_batch("INSERT INTO tutoring_sessions(id,title,status,room_id,last_occupied_at) VALUES('empty','Empty','active','room',100),('occupied','Occupied','active','other',100);").unwrap();
        expire(db.conn(), 399).unwrap();
        let status = |id: &str| {
            db.conn()
                .query_row(
                    "SELECT status FROM tutoring_sessions WHERE id=?1",
                    [id],
                    |r| r.get::<_, String>(0),
                )
                .unwrap()
        };
        assert_eq!(status("empty"), "active");
        apply(
            db.conn(),
            &Presence {
                room: "other".into(),
                node: "peer".into(),
                present: true,
                at: 399,
                signature: String::new(),
            },
        )
        .unwrap();
        expire(db.conn(), 400).unwrap();
        assert_eq!(status("empty"), "ended");
        assert_eq!(status("occupied"), "active");
        expire(db.conn(), 699).unwrap();
        assert_eq!(status("occupied"), "ended");
    }
    #[test]
    fn presence_is_room_bound_signed_and_short_lived() {
        let key = iroh::SecretKey::generate();
        let mut p = Presence {
            room: "room".into(),
            node: key.public().to_string(),
            present: true,
            at: 100,
            signature: String::new(),
        };
        p.signature = hex::encode(key.sign(&bytes(&p)).to_bytes());
        assert!(validate(&p, "room", 110).is_ok());
        assert!(validate(&p, "other", 110).is_err());
        assert!(validate(&p, "room", 146).is_err());
        p.present = false;
        assert!(validate(&p, "room", 110).is_err());
    }

    use crate::db::executor::DatabaseExecutor;
    use crate::db::Database;
    use crate::profile::operations::ProfileOperations;
    use crate::tutoring::call_kind::{record_session, CallKind};
    use crate::tutoring::events::RecordedEvents;
    use crate::tutoring::manager_tests::{request, Node};
    use crate::tutoring::media::synthetic::SyntheticMedia;
    use crate::tutoring::records::ProfileRecords;

    /// An open profile with the presence job running on a loopback node.
    struct Profile {
        db: Arc<std::sync::Mutex<Option<Database>>>,
        operations: ProfileOperations,
        records: ProfileRecords,
        calls: Arc<CallManager<SyntheticMedia>>,
        node: Node,
    }

    impl Profile {
        async fn open(sessions: &[&str]) -> Self {
            let database = Database::open_in_memory().unwrap();
            database.run_migrations().unwrap();
            database
                .conn()
                .execute(
                    "INSERT INTO local_identity (id,stake_address,payment_address) VALUES (1,'stake','pay')",
                    [],
                )
                .unwrap();
            for id in sessions {
                insert_session(database.conn(), id);
            }
            let attending = has_active_session(database.conn()).unwrap();
            let db = Arc::new(std::sync::Mutex::new(Some(database)));
            let operations = ProfileOperations::default();
            operations
                .activate(async { Ok(()) }, async { Ok(()) })
                .await
                .unwrap();
            let records = ProfileRecords {
                executor: DatabaseExecutor::new(db.clone()),
                profiles: operations.clone(),
                session: operations.session().unwrap(),
            };
            let calls = Arc::new(CallManager::new(
                SyntheticMedia::new(),
                RecordedEvents::default(),
            ));
            let node = Node::bind(&iroh::address_lookup::memory::MemoryLookup::new()).await;
            let network = node.network();
            operations
                .spawn_job(
                    ProfileJob::TutoringPresence,
                    run(
                        InboundDatabase::pin_on_first_use(
                            records.executor.clone(),
                            operations.clone(),
                        ),
                        calls.clone(),
                        network.endpoint,
                        network.gossip,
                        attending,
                    ),
                )
                .await;
            Self {
                db,
                operations,
                records,
                calls,
                node,
            }
        }

        fn with<T>(&self, work: impl FnOnce(&Connection) -> T) -> T {
            work(self.db.lock().unwrap().as_ref().unwrap().conn())
        }

        /// Every pass of the job names the room of each active session, so a
        /// session inserted behind its back shows whether a pass has run.
        fn seen(&self, id: &str) -> bool {
            self.with(|conn| {
                conn.query_row(
                    "SELECT room_id IS NOT NULL FROM tutoring_sessions WHERE id=?1",
                    [id],
                    |r| r.get(0),
                )
                .unwrap()
            })
        }

        async fn until(&self, what: &str, done: impl Fn(&Self) -> bool) {
            tokio::time::timeout(Duration::from_secs(10), async {
                while !done(self) {
                    tokio::time::sleep(Duration::from_millis(10)).await;
                }
            })
            .await
            .unwrap_or_else(|_| panic!("not within one heartbeat: {what}"));
        }
    }

    fn insert_session(conn: &Connection, id: &str) {
        let ticket = RoomTicket::generate().to_string();
        record_session(conn, id, id, &ticket, CallKind::Tutoring, None, false).unwrap();
    }

    /// Let heartbeats fall due on a paused clock. The database runs on its own
    /// thread, which needs real time to answer.
    async fn pass(heartbeats: u32) {
        tokio::time::pause();
        for _ in 0..heartbeats {
            tokio::time::sleep(Duration::from_secs(10)).await;
            std::thread::sleep(Duration::from_millis(5));
        }
        tokio::time::resume();
    }

    #[tokio::test]
    async fn a_profile_without_a_session_runs_no_presence_work() {
        let profile = Profile::open(&[]).await;
        profile.with(|conn| insert_session(conn, "unannounced"));
        pass(60).await;
        assert!(!profile.seen("unannounced"), "ten idle minutes, no pass");

        profile.calls.session_recorded().notify_one();
        profile
            .until("the wake runs a pass", |p| p.seen("unannounced"))
            .await;
    }

    #[tokio::test]
    async fn a_session_created_while_resting_is_announced_within_one_heartbeat() {
        let profile = Profile::open(&[]).await;
        profile
            .calls
            .create_room(
                request("Host", CallKind::Tutoring, None),
                profile.node.network(),
                &profile.records,
            )
            .await
            .unwrap();
        let host = profile.node.network().endpoint.id().to_string();
        profile
            .until("host is present", |p| {
                p.with(|conn| {
                    conn.query_row(
                        "SELECT EXISTS(SELECT 1 FROM tutoring_presence WHERE node_id=?1 AND present)",
                        [&host],
                        |r| r.get(0),
                    )
                    .unwrap()
                })
            })
            .await;
        profile.calls.shutdown().await.unwrap();
    }

    #[tokio::test]
    async fn a_restored_session_is_attended_until_it_ends() {
        let profile = Profile::open(&["restored"]).await;
        profile
            .until("the restored session", |p| p.seen("restored"))
            .await;
        profile.with(|conn| {
            conn.execute("UPDATE tutoring_sessions SET status='ended'", [])
                .unwrap()
        });
        pass(3).await;
        profile.with(|conn| insert_session(conn, "unannounced"));
        pass(60).await;
        assert!(!profile.seen("unannounced"), "resting again");
    }

    #[tokio::test]
    async fn a_profile_waiting_for_its_guardian_is_in_no_room_until_activated() {
        let profile = Profile::open(&["restored"]).await;
        let activation = |state: &'static str| {
            profile.with(|conn| {
                conn.execute("UPDATE local_identity SET activation_state=?1", [state])
                    .unwrap()
            })
        };
        profile.until("attending", |p| p.seen("restored")).await;
        activation("pending_guardian");
        pass(3).await;
        profile.with(|conn| insert_session(conn, "while-waiting"));
        pass(60).await;
        assert!(!profile.seen("while-waiting"));

        activation("active");
        pass(2).await;
        profile
            .until("the sessions it still has", |p| p.seen("while-waiting"))
            .await;
    }

    #[tokio::test]
    async fn locking_stops_the_job_resting_or_attending() {
        for sessions in [&[][..], &["active"][..]] {
            let profile = Profile::open(sessions).await;
            for id in sessions {
                profile.until("attending", |p| p.seen(id)).await;
            }
            let jobs = profile.operations.clone();
            tokio::time::timeout(
                Duration::from_secs(5),
                profile.operations.lock(async move {
                    jobs.stop_jobs().await;
                    Ok(())
                }),
            )
            .await
            .expect("locking does not wait for a wake")
            .unwrap();
            assert_eq!(Arc::strong_count(&profile.calls), 1, "the job is gone");
        }
    }
}
