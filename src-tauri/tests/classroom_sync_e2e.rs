//! Classroom membership and traffic across devices.
//!
//! Each person has their own device (database + wallet). Gossip is
//! simulated: an event published by one device is signed with that
//! device's wallet and delivered, as the bytes the network would carry, to
//! every other device that is online, through the same inbound path the
//! network uses. Devices that are offline miss it, exactly as on the real
//! network. Every envelope sent is also kept, as an eavesdropper on the
//! classroom's topics would see it.

use app_lib::classroom::keys;
use app_lib::classroom::manager::{
    apply_incoming_message, apply_incoming_meta, decode_incoming_message, decode_incoming_meta,
};
use app_lib::classroom::sync::{self, Invite, LocalKeys, Pacing};
use app_lib::classroom::types::{
    classroom_message_topic, classroom_meta_topic, ClassroomMessagePayload, ClassroomMetaEvent,
    MetaWire, SealedPayload,
};
use app_lib::commands::classroom::{
    create_classroom, persist_member_approval, persist_member_denial, persist_member_kick,
    persist_member_role_change, update_classroom,
};
use app_lib::crypto::wallet::{self, Wallet};
use app_lib::db::Database;
use app_lib::p2p::signing::sign_gossip_message;
use app_lib::p2p::types::SignedGossipMessage;
use app_lib::settings::registry::keys::IDENTITY_LOCAL_DID;
use app_lib::settings::SettingsStore;

struct Device {
    wallet: Wallet,
    db: Database,
    keys: LocalKeys,
    pacing: Pacing,
    online: bool,
}

impl Device {
    fn new(display_name: &str) -> Self {
        let wallet = wallet::generate_wallet().unwrap();
        let db = Database::open_in_memory().unwrap();
        db.run_migrations().unwrap();
        db.conn()
            .execute(
                "INSERT INTO local_identity (id, stake_address, payment_address, display_name) \
                 VALUES (1, ?1, 'addr', ?2)",
                [&wallet.stake_address, display_name],
            )
            .unwrap();
        SettingsStore::set(db.conn(), IDENTITY_LOCAL_DID, wallet.did.0.clone()).unwrap();
        let keys = LocalKeys::from_wallet(&wallet);
        Self {
            wallet,
            db,
            keys,
            pacing: Pacing::default(),
            online: true,
        }
    }

    fn did(&self) -> &str {
        self.wallet.did.as_str()
    }

    fn classroom_name(&self, id: &str) -> Option<String> {
        self.db
            .conn()
            .query_row("SELECT name FROM classrooms WHERE id = ?1", [id], |r| {
                r.get(0)
            })
            .ok()
    }

    /// `(did, role, display_name)` of every member this device holds.
    fn members(&self, id: &str) -> Vec<(String, String, Option<String>)> {
        let mut stmt = self
            .db
            .conn()
            .prepare(
                "SELECT did, role, display_name FROM classroom_members \
                 WHERE classroom_id = ?1 ORDER BY did",
            )
            .unwrap();
        stmt.query_map([id], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))
            .unwrap()
            .collect::<Result<_, _>>()
            .unwrap()
    }

    fn role_of(&self, id: &str, who: &str) -> Option<String> {
        self.members(id)
            .into_iter()
            .find(|(did, _, _)| did == who)
            .map(|(_, role, _)| role)
    }

    fn channels(&self, id: &str) -> Vec<String> {
        let mut stmt = self
            .db
            .conn()
            .prepare("SELECT name FROM classroom_channels WHERE classroom_id = ?1 ORDER BY name")
            .unwrap();
        stmt.query_map([id], |r| r.get(0))
            .unwrap()
            .collect::<Result<_, _>>()
            .unwrap()
    }

    fn messages(&self, id: &str) -> Vec<String> {
        let mut stmt = self
            .db
            .conn()
            .prepare(
                "SELECT content FROM classroom_messages WHERE classroom_id = ?1 ORDER BY sent_at",
            )
            .unwrap();
        stmt.query_map([id], |r| r.get(0))
            .unwrap()
            .collect::<Result<_, _>>()
            .unwrap()
    }

    fn key_version(&self, id: &str) -> Option<u32> {
        keys::current(self.db.conn(), id)
            .unwrap()
            .map(|(version, _)| version)
    }

    fn count(&self, sql: &str, param: &str) -> i64 {
        self.db
            .conn()
            .query_row(sql, [param], |r| r.get(0))
            .unwrap()
    }

    fn join_requests(&self, id: &str) -> i64 {
        self.count(
            "SELECT COUNT(*) FROM classroom_join_requests WHERE classroom_id = ?1",
            id,
        )
    }

    /// The meta-topic bytes this device would publish for `event`.
    fn wire(&self, event: &ClassroomMetaEvent) -> Vec<u8> {
        keys::meta_wire(self.db.conn(), event).expect("this device can send the event")
    }
}

struct Net {
    devices: Vec<Device>,
    clock: u64,
    /// Every envelope published, as anyone on the topics would see it.
    heard: Vec<SignedGossipMessage>,
}

impl Net {
    /// Encrypt (when it does not travel open), sign and deliver `event` as
    /// device `from`.
    fn publish(&mut self, from: usize, event: &ClassroomMetaEvent) {
        let wire = self.devices[from].wire(event);
        self.publish_wire(from, event.classroom_id(), wire);
    }

    /// Sign and deliver meta-topic bytes as device `from`.
    fn publish_wire(&mut self, from: usize, classroom_id: &str, wire: Vec<u8>) {
        let message = sign_gossip_message(
            &classroom_meta_topic(classroom_id),
            wire,
            &self.devices[from].wallet.signing_key,
            "",
        );
        self.deliver(from, &message);
    }

    /// Deliver an already-signed meta envelope (possibly forged) to everyone else.
    fn deliver(&mut self, from: usize, message: &SignedGossipMessage) {
        self.heard.push(message.clone());
        for (index, device) in self.devices.iter().enumerate() {
            if index != from && device.online {
                if let Some(wire) = decode_incoming_meta(message) {
                    let _ = apply_incoming_meta(&device.db, message, wire);
                }
            }
        }
    }

    /// Send a text message in the classroom's `general` channel as `from`.
    fn say(&mut self, from: usize, classroom_id: &str, content: &str) -> SignedGossipMessage {
        self.clock += 1;
        let payload = ClassroomMessagePayload {
            id: format!("message-{}", self.clock),
            classroom_id: classroom_id.to_owned(),
            channel_id: app_lib::crypto::hash::entity_id(&[classroom_id, "general"]),
            content: content.to_owned(),
            sent_at: self.clock * 1000,
            is_delete: false,
        };
        let wire = keys::message_wire(self.devices[from].db.conn(), &payload).unwrap();
        let message = sign_gossip_message(
            &classroom_message_topic(classroom_id),
            wire,
            &self.devices[from].wallet.signing_key,
            "",
        );
        self.deliver_message(from, &message);
        message
    }

    fn deliver_message(&mut self, from: usize, message: &SignedGossipMessage) {
        self.heard.push(message.clone());
        for (index, device) in self.devices.iter().enumerate() {
            if index != from && device.online {
                if let Some(sealed) = decode_incoming_message(message) {
                    let _ = apply_incoming_message(&device.db, message, sealed);
                }
            }
        }
    }

    /// One pass of every online device's sync task.
    fn tick(&mut self) {
        self.clock += 10_000;
        for index in 0..self.devices.len() {
            if !self.devices[index].online {
                continue;
            }
            let events = {
                let device = &mut self.devices[index];
                sync::process_inbox(device.db.conn(), &device.keys).unwrap();
                sync::plan(
                    device.db.conn(),
                    &device.keys,
                    &mut device.pacing,
                    self.clock,
                )
                .unwrap()
            };
            for event in events {
                self.publish(index, &event);
            }
        }
    }

    fn settle(&mut self) {
        for _ in 0..8 {
            self.tick();
        }
    }
}

const OWNER: usize = 0;
const LEARNER: usize = 1;
const HELPER: usize = 2;
const OUTSIDER: usize = 3;

/// Owner with a classroom; learner and helper have asked to join with its
/// invite; the outsider has nothing.
fn classroom() -> (Net, String, String) {
    let mut net = Net {
        devices: vec![
            Device::new("Asha Rao"),
            Device::new("Lina Park"),
            Device::new("Tom Lee"),
            Device::new("Eve Stone"),
        ],
        clock: sync::now_secs(),
        heard: Vec::new(),
    };
    let owner = &net.devices[OWNER];
    let created = create_classroom(
        &owner.db,
        owner.did(),
        &owner.keys.signing_key,
        "Algebra",
        Some("Linear equations"),
        Some("📐"),
    )
    .unwrap();
    let invite = created.invite.clone().expect("a shareable invite");
    for joiner in [LEARNER, HELPER] {
        let device = &net.devices[joiner];
        let event = sync::start_join(
            device.db.conn(),
            &device.keys,
            &Invite::decode(&invite).unwrap(),
            Some("Hello".into()),
        )
        .unwrap();
        net.publish(joiner, &event);
    }
    assert_eq!(net.devices[OWNER].join_requests(&created.id), 2);
    (net, created.id, invite)
}

fn approve(net: &Net, id: &str, who: usize) {
    let owner = &net.devices[OWNER];
    persist_member_approval(&owner.db, id, net.devices[who].did(), owner.did()).unwrap();
}

/// The owner removes `who`, telling the classroom under the key `who` held.
fn kick(net: &mut Net, id: &str, who: usize) {
    let kicked = net.devices[who].did().to_string();
    let event = ClassroomMetaEvent::MemberKicked {
        classroom_id: id.to_owned(),
        did: kicked.clone(),
    };
    let wire = net.devices[OWNER].wire(&event);
    let owner = &net.devices[OWNER];
    persist_member_kick(&owner.db, id, &kicked, owner.did()).unwrap();
    net.publish_wire(OWNER, id, wire);
}

#[test]
fn approved_member_who_was_offline_gets_the_classroom_when_they_come_online() {
    let (mut net, id, _) = classroom();
    net.devices[LEARNER].online = false;
    approve(&net, &id, LEARNER);
    net.settle();
    assert_eq!(net.devices[LEARNER].classroom_name(&id), None);

    net.devices[LEARNER].online = true;
    net.settle();

    let learner = &net.devices[LEARNER];
    assert_eq!(learner.classroom_name(&id).as_deref(), Some("Algebra"));
    let owner_did = net.devices[OWNER].did().to_string();
    let members = learner.members(&id);
    assert_eq!(members.len(), 2, "owner and learner: {members:?}");
    assert!(members.contains(&(owner_did, "owner".into(), Some("Asha Rao".into()))));
    assert!(members.contains(&(
        learner.did().to_string(),
        "member".into(),
        Some("Lina Park".into())
    )));
    assert_eq!(learner.channels(&id), vec!["general".to_string()]);
    // The copy carried the classroom's group key.
    assert_eq!(learner.key_version(&id), Some(1));
    // The pending request is settled on the learner's device.
    assert_eq!(
        learner.count(
            "SELECT COUNT(*) FROM classroom_joins WHERE classroom_id = ?1",
            &id
        ),
        0
    );
}

#[test]
fn rename_and_new_moderator_reach_members_including_ones_offline_at_the_time() {
    let (mut net, id, _) = classroom();
    approve(&net, &id, LEARNER);
    approve(&net, &id, HELPER);
    net.settle();
    assert_eq!(
        net.devices[LEARNER].classroom_name(&id).as_deref(),
        Some("Algebra")
    );

    net.devices[LEARNER].online = false;
    let owner = &net.devices[OWNER];
    update_classroom(
        &owner.db,
        &id,
        owner.did(),
        "Algebra II",
        Some("Quadratics"),
        None,
    )
    .unwrap();
    let helper = net.devices[HELPER].did().to_string();
    persist_member_role_change(&owner.db, &id, &helper, "moderator", owner.did()).unwrap();
    net.settle();
    assert_eq!(
        net.devices[HELPER].classroom_name(&id).as_deref(),
        Some("Algebra II")
    );
    assert_eq!(
        net.devices[HELPER].role_of(&id, &helper).as_deref(),
        Some("moderator")
    );

    net.devices[LEARNER].online = true;
    net.settle();
    let learner = &net.devices[LEARNER];
    assert_eq!(learner.classroom_name(&id).as_deref(), Some("Algebra II"));
    assert_eq!(learner.role_of(&id, &helper).as_deref(), Some("moderator"));
    assert_eq!(learner.members(&id).len(), 3);
}

#[test]
fn a_member_who_leaves_loses_their_copy_and_drops_off_everyone_elses() {
    let (mut net, id, _) = classroom();
    approve(&net, &id, LEARNER);
    approve(&net, &id, HELPER);
    net.settle();
    let learner = net.devices[LEARNER].did().to_string();
    assert!(net.devices[HELPER].role_of(&id, &learner).is_some());

    // The notice goes out under the key the learner still holds.
    let wire = net.devices[LEARNER].wire(&ClassroomMetaEvent::MemberLeft {
        classroom_id: id.clone(),
        did: learner.clone(),
    });
    sync::drop_local_copy(net.devices[LEARNER].db.conn(), &id).unwrap();
    net.publish_wire(LEARNER, &id, wire);
    net.settle();

    assert_eq!(net.devices[LEARNER].classroom_name(&id), None);
    assert_eq!(net.devices[OWNER].role_of(&id, &learner), None);
    assert_eq!(net.devices[HELPER].role_of(&id, &learner), None);
    // The remaining members moved to a new key the learner never had.
    assert_eq!(net.devices[OWNER].key_version(&id), Some(2));
    assert_eq!(net.devices[HELPER].key_version(&id), Some(2));
    assert_eq!(net.devices[LEARNER].key_version(&id), None);
}

#[test]
fn a_removed_member_who_was_offline_loses_the_classroom_when_they_come_online() {
    let (mut net, id, _) = classroom();
    approve(&net, &id, LEARNER);
    approve(&net, &id, HELPER);
    net.settle();
    assert!(net.devices[LEARNER].classroom_name(&id).is_some());

    net.devices[LEARNER].online = false;
    let learner = net.devices[LEARNER].did().to_string();
    kick(&mut net, &id, LEARNER);
    net.settle();
    assert_eq!(net.devices[HELPER].role_of(&id, &learner), None);

    net.devices[LEARNER].online = true;
    net.settle();
    assert_eq!(net.devices[LEARNER].classroom_name(&id), None);
    assert!(net.devices[LEARNER].members(&id).is_empty());
}

#[test]
fn someone_outside_the_classroom_cannot_obtain_it() {
    let (mut net, id, _) = classroom();
    approve(&net, &id, LEARNER);
    net.settle();

    // Without the invite code the outsider's request is not even recorded.
    let outsider = &net.devices[OUTSIDER];
    let guessed = sync::join_request(
        outsider.db.conn(),
        &outsider.keys,
        id.clone(),
        "guess".into(),
        "WRONG-CODE".into(),
        None,
    );
    let requests = net.devices[OWNER].join_requests(&id);
    net.publish(OUTSIDER, &guessed);
    assert_eq!(net.devices[OWNER].join_requests(&id), requests);

    // Without the group key the outsider cannot ask the owner for the
    // classroom: a request sent in the clear is dropped, under its own
    // document or the learner's.
    for did_document in [
        net.devices[OUTSIDER].keys.did_document.clone(),
        net.devices[LEARNER].keys.did_document.clone(),
    ] {
        let request = ClassroomMetaEvent::SyncRequest {
            classroom_id: id.clone(),
            did_document,
        };
        net.publish_wire(OUTSIDER, &id, serde_json::to_vec(&request).unwrap());
    }
    net.settle();

    let outsider = &net.devices[OUTSIDER];
    assert_eq!(outsider.classroom_name(&id), None);
    assert!(outsider.members(&id).is_empty());
    assert_eq!(
        outsider.count(
            "SELECT COUNT(*) FROM classroom_inbox WHERE classroom_id = ?1",
            &id
        ),
        0
    );
    assert_eq!(
        net.devices[OWNER].count(
            "SELECT COUNT(*) FROM classroom_outbox WHERE recipient = ?1",
            net.devices[OUTSIDER].did()
        ),
        0
    );
}

#[test]
fn a_member_cannot_forge_owner_or_moderator_updates() {
    let (mut net, id, _) = classroom();
    approve(&net, &id, LEARNER);
    approve(&net, &id, HELPER);
    net.settle();
    let learner = net.devices[LEARNER].did().to_string();
    let helper = net.devices[HELPER].did().to_string();

    // Under their own key, encrypted like any member's event.
    net.publish(
        LEARNER,
        &ClassroomMetaEvent::RoleChanged {
            classroom_id: id.clone(),
            did: learner.clone(),
            new_role: "moderator".into(),
        },
    );
    net.publish(
        LEARNER,
        &ClassroomMetaEvent::MemberKicked {
            classroom_id: id.clone(),
            did: helper.clone(),
        },
    );

    // Claiming the owner's stake address in the envelope changes nothing:
    // only the signing key counts.
    let owner_stake = net.devices[OWNER].wallet.stake_address.clone();
    for event in [
        ClassroomMetaEvent::RoleChanged {
            classroom_id: id.clone(),
            did: learner.clone(),
            new_role: "moderator".into(),
        },
        ClassroomMetaEvent::MemberKicked {
            classroom_id: id.clone(),
            did: helper.clone(),
        },
        ClassroomMetaEvent::ChannelDeleted {
            classroom_id: id.clone(),
            channel_id: app_lib::crypto::hash::entity_id(&[&id, "general"]),
        },
    ] {
        let message = sign_gossip_message(
            &classroom_meta_topic(&id),
            net.devices[LEARNER].wire(&event),
            &net.devices[LEARNER].wallet.signing_key,
            &owner_stake,
        );
        net.deliver(LEARNER, &message);
    }

    // A made-up copy of the classroom, sealed to the helper by the learner.
    let renamed = net.devices[LEARNER].db.conn().execute(
        "UPDATE classrooms SET name = 'Taken over', revision = revision + 1000000 WHERE id = ?1",
        [&id],
    );
    assert_eq!(renamed, Ok(1));
    let helper_document = net.devices[HELPER].keys.did_document.clone();
    let forged_copy = sync::seal_snapshot(
        net.devices[LEARNER].db.conn(),
        &id,
        &helper,
        &helper_document,
    )
    .expect("the learner can seal a copy");
    net.publish(LEARNER, &forged_copy);
    net.settle();

    for device in [OWNER, HELPER] {
        let device = &net.devices[device];
        assert_eq!(device.classroom_name(&id).as_deref(), Some("Algebra"));
        assert_eq!(device.role_of(&id, &learner).as_deref(), Some("member"));
        assert_eq!(device.role_of(&id, &helper).as_deref(), Some("member"));
        assert_eq!(device.channels(&id), vec!["general".to_string()]);
    }
}

#[test]
fn a_moderator_admission_reaches_the_new_member_through_the_owner() {
    let (mut net, id, invite) = classroom();
    approve(&net, &id, HELPER);
    let helper = net.devices[HELPER].did().to_string();
    let owner = &net.devices[OWNER];
    persist_member_role_change(&owner.db, &id, &helper, "moderator", owner.did()).unwrap();
    net.settle();

    // The outsider now asks to join; the moderator admits them.
    let outsider = &net.devices[OUTSIDER];
    let event = sync::start_join(
        outsider.db.conn(),
        &outsider.keys,
        &Invite::decode(&invite).unwrap(),
        None,
    )
    .unwrap();
    net.publish(OUTSIDER, &event);
    let moderator = &net.devices[HELPER];
    let admitted = persist_member_approval(
        &moderator.db,
        &id,
        net.devices[OUTSIDER].did(),
        moderator.did(),
    )
    .unwrap();
    let approved = ClassroomMetaEvent::MemberApproved {
        classroom_id: id.clone(),
        did: net.devices[OUTSIDER].did().to_string(),
        name: admitted.name,
        signing_key: admitted.signing_key.expect("the requester's key"),
    };
    net.publish(HELPER, &approved);
    net.settle();

    let newcomer = &net.devices[OUTSIDER];
    assert_eq!(newcomer.classroom_name(&id).as_deref(), Some("Algebra"));
    assert_eq!(
        newcomer.role_of(&id, newcomer.did()).as_deref(),
        Some("member")
    );
    assert_eq!(
        newcomer
            .members(&id)
            .into_iter()
            .find(|(did, _, _)| *did == helper)
            .and_then(|(_, _, name)| name)
            .as_deref(),
        Some("Tom Lee")
    );
}

#[test]
fn a_denied_request_is_settled_on_the_requesters_device() {
    let (mut net, id, _) = classroom();
    net.devices[LEARNER].online = false;
    let owner = &net.devices[OWNER];
    persist_member_denial(&owner.db, &id, net.devices[LEARNER].did(), owner.did()).unwrap();
    net.devices[LEARNER].online = true;
    net.settle();
    let status: String = net.devices[LEARNER]
        .db
        .conn()
        .query_row(
            "SELECT status FROM classroom_joins WHERE classroom_id = ?1",
            [&id],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(status, "denied");
    assert_eq!(net.devices[LEARNER].classroom_name(&id), None);
}

// ── What travels on the classroom's topics ─────────────────────────

#[test]
fn a_listener_who_knows_the_classroom_id_hears_only_ciphertext() {
    let (mut net, id, _) = classroom();
    // The outsider listens on the classroom's topics from the start, as
    // anyone holding the classroom id can.
    approve(&net, &id, LEARNER);
    approve(&net, &id, HELPER);
    net.settle();
    let owner = &net.devices[OWNER];
    let helper = net.devices[HELPER].did().to_string();
    persist_member_role_change(&owner.db, &id, &helper, "moderator", owner.did()).unwrap();
    net.publish(
        OWNER,
        &ClassroomMetaEvent::RoleChanged {
            classroom_id: id.clone(),
            did: helper.clone(),
            new_role: "moderator".into(),
        },
    );
    net.publish(
        HELPER,
        &ClassroomMetaEvent::ChannelCreated {
            classroom_id: id.clone(),
            channel_id: app_lib::crypto::hash::entity_id(&[&id, "homework"]),
            name: "homework".into(),
            description: Some("Weekly problem sets".into()),
            channel_type: "text".into(),
            position: 1,
        },
    );
    net.say(LEARNER, &id, "the answer is forty-two");
    net.say(HELPER, &id, "well done, Lina");
    net.settle();

    // Members read everything.
    for member in [OWNER, LEARNER] {
        let messages = net.devices[member].messages(&id);
        assert!(
            messages.contains(&"well done, Lina".to_string()),
            "{messages:?}"
        );
    }
    assert_eq!(
        net.devices[LEARNER].channels(&id),
        vec!["general".to_string(), "homework".to_string()]
    );

    // The listener's device took nothing in.
    let outsider = &net.devices[OUTSIDER];
    assert_eq!(outsider.classroom_name(&id), None);
    assert!(outsider.members(&id).is_empty());
    assert!(outsider.channels(&id).is_empty());
    assert!(outsider.messages(&id).is_empty());

    // And what it heard says nothing about the classroom: every payload is
    // ciphertext, a join request the requester chose to send, or a copy
    // sealed to one member.
    let secrets = [
        "Algebra",
        "Linear equations",
        "general",
        "homework",
        "Weekly problem sets",
        "Asha Rao",
        "Tom Lee",
        "forty-two",
        "well done",
        "moderator",
        net.devices[OWNER].did(),
        &helper,
    ];
    let mut sealed = 0;
    for message in &net.heard {
        if message.topic == classroom_message_topic(&id) {
            assert!(serde_json::from_slice::<SealedPayload>(&message.payload).is_ok());
            sealed += 1;
            continue;
        }
        let Some(wire) = decode_incoming_meta(message) else {
            continue;
        };
        if let MetaWire::Open(ClassroomMetaEvent::JoinRequest { .. }) = wire {
            continue;
        }
        if let MetaWire::Sealed(_) = wire {
            sealed += 1;
        }
        let text = String::from_utf8_lossy(&message.payload);
        for secret in secrets {
            assert!(!text.contains(secret), "{secret:?} heard in {text}");
        }
        assert!(message.stake_address.is_empty());
    }
    assert!(sealed >= 5, "only {sealed} encrypted payloads heard");
}

#[test]
fn a_removed_member_cannot_read_what_is_said_after_removal() {
    let (mut net, id, _) = classroom();
    approve(&net, &id, LEARNER);
    approve(&net, &id, HELPER);
    net.settle();
    net.say(HELPER, &id, "before");
    assert_eq!(
        net.devices[LEARNER].messages(&id),
        vec!["before".to_string()]
    );

    // The learner's device misses its removal and keeps its copy and key.
    net.devices[LEARNER].online = false;
    let learner = net.devices[LEARNER].did().to_string();
    kick(&mut net, &id, LEARNER);
    net.settle();
    assert_eq!(net.devices[OWNER].key_version(&id), Some(2));
    assert_eq!(net.devices[HELPER].key_version(&id), Some(2));
    assert_eq!(net.devices[LEARNER].key_version(&id), Some(1));

    let after = net.say(HELPER, &id, "after removal");
    assert_eq!(
        net.devices[OWNER].messages(&id),
        vec!["before".to_string(), "after removal".to_string()]
    );

    // Handed the message, the learner's device cannot open it.
    let learner_device = &net.devices[LEARNER];
    let sealed = decode_incoming_message(&after).unwrap();
    assert_eq!(sealed.key_version, 2);
    assert_eq!(
        keys::open(learner_device.db.conn(), &sealed, keys::Topic::Message).unwrap(),
        keys::Opened::Newer
    );
    assert!(apply_incoming_message(&learner_device.db, &after, sealed).is_none());
    assert_eq!(learner_device.messages(&id), vec!["before".to_string()]);

    // Nor does anything it sends under the old key count any more.
    net.devices[LEARNER].online = true;
    net.say(LEARNER, &id, "still here?");
    assert!(!net.devices[OWNER]
        .messages(&id)
        .contains(&"still here?".to_string()));

    // Once it next hears the owner, it learns of its removal.
    net.settle();
    assert_eq!(net.devices[LEARNER].classroom_name(&id), None);
    assert_eq!(net.devices[LEARNER].key_version(&id), None);
    assert_eq!(net.devices[HELPER].role_of(&id, &learner), None);
}

#[test]
fn a_plain_payload_on_a_members_only_topic_is_dropped() {
    let (mut net, id, _) = classroom();
    approve(&net, &id, LEARNER);
    approve(&net, &id, HELPER);
    net.settle();
    let helper = net.devices[HELPER].did().to_string();

    // The owner's own key, but no group key: members ignore it.
    for event in [
        ClassroomMetaEvent::RoleChanged {
            classroom_id: id.clone(),
            did: helper.clone(),
            new_role: "moderator".into(),
        },
        ClassroomMetaEvent::ChannelCreated {
            classroom_id: id.clone(),
            channel_id: app_lib::crypto::hash::entity_id(&[&id, "plain"]),
            name: "plain".into(),
            description: None,
            channel_type: "text".into(),
            position: 1,
        },
    ] {
        net.publish_wire(OWNER, &id, serde_json::to_vec(&event).unwrap());
    }
    let plain_message = ClassroomMessagePayload {
        id: "plain-message".into(),
        classroom_id: id.clone(),
        channel_id: app_lib::crypto::hash::entity_id(&[&id, "general"]),
        content: "in the clear".into(),
        sent_at: net.clock * 1000,
        is_delete: false,
    };
    let message = sign_gossip_message(
        &classroom_message_topic(&id),
        serde_json::to_vec(&plain_message).unwrap(),
        &net.devices[OWNER].wallet.signing_key,
        "",
    );
    net.deliver_message(OWNER, &message);

    for device in [LEARNER, HELPER] {
        let device = &net.devices[device];
        assert_eq!(device.role_of(&id, &helper).as_deref(), Some("member"));
        assert_eq!(device.channels(&id), vec!["general".to_string()]);
        assert!(device.messages(&id).is_empty());
    }
}

// ── Who joins ──────────────────────────────────────────────────────

#[test]
fn a_join_request_claiming_someone_elses_stake_address_joins_as_its_signer() {
    let (mut net, id, invite) = classroom();
    let outsider = &net.devices[OUTSIDER];
    let event = sync::start_join(
        outsider.db.conn(),
        &outsider.keys,
        &Invite::decode(&invite).unwrap(),
        None,
    )
    .unwrap();
    // Signed by the outsider, with the learner's stake address in the envelope.
    let message = sign_gossip_message(
        &classroom_meta_topic(&id),
        net.devices[OUTSIDER].wire(&event),
        &net.devices[OUTSIDER].wallet.signing_key,
        &net.devices[LEARNER].wallet.stake_address,
    );
    net.deliver(OUTSIDER, &message);

    let owner = &net.devices[OWNER];
    let outsider_did = net.devices[OUTSIDER].did().to_string();
    assert_eq!(
        owner.count(
            "SELECT COUNT(*) FROM classroom_join_requests WHERE did = ?1",
            &outsider_did
        ),
        1
    );
    // The learner's address names nobody, and the learner's DID only the
    // learner's own request, under the learner's key.
    assert_eq!(
        owner.count(
            "SELECT COUNT(*) FROM classroom_join_requests WHERE did = ?1",
            &net.devices[LEARNER].wallet.stake_address
        ),
        0
    );
    assert_eq!(
        owner.count(
            "SELECT COUNT(*) FROM classroom_join_requests WHERE did = ?1 AND signing_key <> ?1",
            net.devices[LEARNER].did()
        ),
        1
    );
    assert_eq!(
        owner.count(
            "SELECT COUNT(*) FROM classroom_join_requests WHERE signing_key = ?1",
            &net.devices[OUTSIDER].keys.signing_key
        ),
        1
    );

    // Admitted, the member row is the signer's DID and key.
    persist_member_approval(&owner.db, &id, &outsider_did, owner.did()).unwrap();
    let (did, key): (String, String) = owner
        .db
        .conn()
        .query_row(
            "SELECT did, signing_key FROM classroom_members WHERE classroom_id = ?1 AND did = ?2",
            [&id, &outsider_did],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .unwrap();
    assert_eq!(did, outsider_did);
    assert_eq!(key, net.devices[OUTSIDER].keys.signing_key);
    assert!(persist_member_approval(
        &owner.db,
        &id,
        &net.devices[LEARNER].wallet.stake_address,
        owner.did()
    )
    .is_err());
    net.settle();
    assert_eq!(
        net.devices[OUTSIDER].classroom_name(&id).as_deref(),
        Some("Algebra")
    );
}

#[test]
fn a_join_request_whose_document_is_not_the_signers_is_refused() {
    let (mut net, id, invite) = classroom();
    let requests = net.devices[OWNER].join_requests(&id);
    // The outsider sends the learner's identity document under its own key.
    let learner_document = net.devices[LEARNER].keys.did_document.clone();
    let event = ClassroomMetaEvent::JoinRequest {
        classroom_id: id.clone(),
        request_id: "borrowed".into(),
        name: Default::default(),
        message: None,
        invite_code: Invite::decode(&invite).unwrap().code,
        did_document: learner_document,
    };
    net.publish(OUTSIDER, &event);

    let owner = &net.devices[OWNER];
    assert_eq!(owner.join_requests(&id), requests);
    assert_eq!(
        owner.count(
            "SELECT COUNT(*) FROM classroom_join_requests WHERE id = ?1",
            "borrowed"
        ),
        0
    );
    // The learner's own pending request still names the learner's key.
    let key: String = owner
        .db
        .conn()
        .query_row(
            "SELECT signing_key FROM classroom_join_requests WHERE classroom_id = ?1 AND did = ?2",
            [&id, &net.devices[LEARNER].did().to_string()],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(key, net.devices[LEARNER].keys.signing_key);
}

// ── Keys in copies ─────────────────────────────────────────────────

#[test]
fn a_copy_cannot_replay_or_downgrade_the_group_key() {
    let (mut net, id, _) = classroom();
    approve(&net, &id, LEARNER);
    approve(&net, &id, HELPER);
    net.settle();
    kick(&mut net, &id, LEARNER);
    net.settle();
    let helper = &net.devices[HELPER];
    let (version, held) = keys::current(helper.db.conn(), &id).unwrap().unwrap();
    assert_eq!(version, 2);

    let owner = &net.devices[OWNER];
    let (owner_key, nonce): (String, String) = owner
        .db
        .conn()
        .query_row(
            "SELECT owner_key, id_nonce FROM classrooms WHERE id = ?1",
            [&id],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .unwrap();
    let current = sync::build_snapshot(owner.db.conn(), &id, helper.did()).unwrap();

    // A newer copy that carries the older key version is refused.
    let mut downgraded = current.clone();
    downgraded.revision += 10;
    downgraded.group_key = sync::SnapshotKey {
        version: 1,
        key: current.group_key.key.clone(),
    };
    assert!(sync::apply_snapshot(
        helper.db.conn(),
        &downgraded,
        &owner_key,
        &nonce,
        helper.did()
    )
    .is_err());

    // So is one that swaps the key of a version already held.
    let mut swapped = current.clone();
    swapped.revision += 20;
    swapped.group_key = sync::SnapshotKey {
        version: 2,
        key: {
            use base64::Engine as _;
            base64::engine::general_purpose::STANDARD.encode([7u8; 32])
        },
    };
    assert!(
        sync::apply_snapshot(helper.db.conn(), &swapped, &owner_key, &nonce, helper.did()).is_err()
    );

    // A replay of an older copy changes nothing.
    let mut replayed = current.clone();
    replayed.revision = 1;
    assert_eq!(
        sync::apply_snapshot(
            helper.db.conn(),
            &replayed,
            &owner_key,
            &nonce,
            helper.did()
        ),
        Ok(sync::Applied::Unchanged)
    );

    assert_eq!(
        keys::current(helper.db.conn(), &id).unwrap(),
        Some((2, held))
    );
    assert_eq!(helper.classroom_name(&id).as_deref(), Some("Algebra"));
    assert_eq!(helper.members(&id).len(), 2);
}
