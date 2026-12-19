//! Classroom membership across devices.
//!
//! Each person has their own device (database + wallet). Gossip is
//! simulated: an event published by one device is signed with that
//! device's wallet and delivered to every other device that is online,
//! through the same inbound path the network uses. Devices that are
//! offline miss it, exactly as on the real network.

use app_lib::classroom::manager::apply_incoming_meta;
use app_lib::classroom::sync::{self, Invite, LocalKeys, Pacing};
use app_lib::classroom::types::{classroom_meta_topic, ClassroomMetaEvent};
use app_lib::commands::classroom::{
    create_classroom, persist_member_approval, persist_member_denial, persist_member_kick,
    persist_member_role_change, update_classroom,
};
use app_lib::crypto::wallet::{self, Wallet};
use app_lib::db::Database;
use app_lib::p2p::signing::sign_gossip_message;
use app_lib::p2p::types::SignedGossipMessage;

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
        let keys = LocalKeys::from_wallet(&wallet);
        Self {
            wallet,
            db,
            keys,
            pacing: Pacing::default(),
            online: true,
        }
    }

    fn address(&self) -> &str {
        &self.wallet.stake_address
    }

    fn classroom_name(&self, id: &str) -> Option<String> {
        self.db
            .conn()
            .query_row("SELECT name FROM classrooms WHERE id = ?1", [id], |r| {
                r.get(0)
            })
            .ok()
    }

    /// `(stake_address, role, display_name)` of every member this device holds.
    fn members(&self, id: &str) -> Vec<(String, String, Option<String>)> {
        let mut stmt = self
            .db
            .conn()
            .prepare(
                "SELECT stake_address, role, display_name FROM classroom_members \
                 WHERE classroom_id = ?1 ORDER BY stake_address",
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
            .find(|(address, _, _)| address == who)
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
}

struct Net {
    devices: Vec<Device>,
    clock: u64,
}

impl Net {
    /// Sign `event` as device `from` and deliver it to every other online device.
    fn publish(&mut self, from: usize, event: &ClassroomMetaEvent) {
        let sender = &self.devices[from];
        let message = sign_gossip_message(
            &classroom_meta_topic(event.classroom_id()),
            serde_json::to_vec(event).unwrap(),
            &sender.wallet.signing_key,
            &sender.wallet.stake_address,
        );
        self.deliver(from, &message, event);
    }

    /// Deliver an already-signed envelope (possibly forged) to everyone else.
    fn deliver(&mut self, from: usize, message: &SignedGossipMessage, event: &ClassroomMetaEvent) {
        for (index, device) in self.devices.iter().enumerate() {
            if index != from && device.online {
                let _ = apply_incoming_meta(&device.db, message, event.clone());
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
    };
    let owner = &net.devices[OWNER];
    let created = create_classroom(
        &owner.db,
        owner.address(),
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
    persist_member_approval(&owner.db, id, net.devices[who].address(), owner.address()).unwrap();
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
    let owner_address = net.devices[OWNER].address().to_string();
    let members = learner.members(&id);
    assert_eq!(members.len(), 2, "owner and learner: {members:?}");
    assert!(members.contains(&(owner_address, "owner".into(), Some("Asha Rao".into()))));
    assert!(members.contains(&(
        learner.address().to_string(),
        "member".into(),
        Some("Lina Park".into())
    )));
    assert_eq!(learner.channels(&id), vec!["general".to_string()]);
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
        owner.address(),
        "Algebra II",
        Some("Quadratics"),
        None,
    )
    .unwrap();
    let helper = net.devices[HELPER].address().to_string();
    persist_member_role_change(&owner.db, &id, &helper, "moderator", owner.address()).unwrap();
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
    let learner = net.devices[LEARNER].address().to_string();
    assert!(net.devices[HELPER].role_of(&id, &learner).is_some());

    sync::drop_local_copy(net.devices[LEARNER].db.conn(), &id).unwrap();
    net.publish(
        LEARNER,
        &ClassroomMetaEvent::MemberLeft {
            classroom_id: id.clone(),
            stake_address: learner.clone(),
        },
    );
    net.settle();

    assert_eq!(net.devices[LEARNER].classroom_name(&id), None);
    assert_eq!(net.devices[OWNER].role_of(&id, &learner), None);
    assert_eq!(net.devices[HELPER].role_of(&id, &learner), None);
}

#[test]
fn a_removed_member_who_was_offline_loses_the_classroom_when_they_come_online() {
    let (mut net, id, _) = classroom();
    approve(&net, &id, LEARNER);
    approve(&net, &id, HELPER);
    net.settle();
    assert!(net.devices[LEARNER].classroom_name(&id).is_some());

    net.devices[LEARNER].online = false;
    let learner = net.devices[LEARNER].address().to_string();
    let owner = &net.devices[OWNER];
    persist_member_kick(&owner.db, &id, &learner, owner.address()).unwrap();
    net.publish(
        OWNER,
        &ClassroomMetaEvent::MemberKicked {
            classroom_id: id.clone(),
            stake_address: learner.clone(),
        },
    );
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

    // Asking the owner for the classroom gets nothing back.
    let did_document = net.devices[OUTSIDER].keys.did_document.clone();
    net.publish(
        OUTSIDER,
        &ClassroomMetaEvent::SyncRequest {
            classroom_id: id.clone(),
            did_document,
        },
    );
    // Nor does claiming to be the learner under the outsider's own key.
    let forged = ClassroomMetaEvent::SyncRequest {
        classroom_id: id.clone(),
        did_document: net.devices[LEARNER].keys.did_document.clone(),
    };
    let message = sign_gossip_message(
        &classroom_meta_topic(&id),
        serde_json::to_vec(&forged).unwrap(),
        &net.devices[OUTSIDER].wallet.signing_key,
        net.devices[LEARNER].address(),
    );
    net.deliver(OUTSIDER, &message, &forged);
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
            net.devices[OUTSIDER].address()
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
    let learner = net.devices[LEARNER].address().to_string();
    let helper = net.devices[HELPER].address().to_string();
    let owner_address = net.devices[OWNER].address().to_string();

    // Under their own name.
    net.publish(
        LEARNER,
        &ClassroomMetaEvent::RoleChanged {
            classroom_id: id.clone(),
            stake_address: learner.clone(),
            new_role: "moderator".into(),
        },
    );
    net.publish(
        LEARNER,
        &ClassroomMetaEvent::MemberKicked {
            classroom_id: id.clone(),
            stake_address: helper.clone(),
        },
    );

    // Under the owner's name, signed with the learner's key.
    let as_owner = |event: &ClassroomMetaEvent, net: &Net| {
        sign_gossip_message(
            &classroom_meta_topic(&id),
            serde_json::to_vec(event).unwrap(),
            &net.devices[LEARNER].wallet.signing_key,
            &owner_address,
        )
    };
    for event in [
        ClassroomMetaEvent::RoleChanged {
            classroom_id: id.clone(),
            stake_address: learner.clone(),
            new_role: "moderator".into(),
        },
        ClassroomMetaEvent::MemberKicked {
            classroom_id: id.clone(),
            stake_address: helper.clone(),
        },
        ClassroomMetaEvent::ChannelDeleted {
            classroom_id: id.clone(),
            channel_id: app_lib::crypto::hash::entity_id(&[&id, "general"]),
        },
    ] {
        let message = as_owner(&event, &net);
        net.deliver(LEARNER, &message, &event);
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
    let message = as_owner(&forged_copy, &net);
    net.deliver(LEARNER, &message, &forged_copy);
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
    let helper = net.devices[HELPER].address().to_string();
    let owner = &net.devices[OWNER];
    persist_member_role_change(&owner.db, &id, &helper, "moderator", owner.address()).unwrap();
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
        net.devices[OUTSIDER].address(),
        moderator.address(),
    )
    .unwrap();
    let approved = ClassroomMetaEvent::MemberApproved {
        classroom_id: id.clone(),
        stake_address: net.devices[OUTSIDER].address().to_string(),
        name: admitted.name,
        signing_key: admitted.signing_key.expect("the requester's key"),
    };
    net.publish(HELPER, &approved);
    net.settle();

    let newcomer = &net.devices[OUTSIDER];
    assert_eq!(newcomer.classroom_name(&id).as_deref(), Some("Algebra"));
    assert_eq!(
        newcomer.role_of(&id, newcomer.address()).as_deref(),
        Some("member")
    );
    assert_eq!(
        newcomer
            .members(&id)
            .into_iter()
            .find(|(address, _, _)| *address == helper)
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
    persist_member_denial(
        &owner.db,
        &id,
        net.devices[LEARNER].address(),
        owner.address(),
    )
    .unwrap();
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
