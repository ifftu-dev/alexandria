use super::*;
use crate::db::Database;
use crate::domain::people::NameSnapshot;
use ed25519_dalek::SigningKey;

const NOW: i64 = 1_800_000_000;

fn key(n: u8) -> HybridSigningKey {
    crate::crypto::did::test_hybrid(&SigningKey::from_bytes(&[n; 32]))
}

/// Seats 1–5 hold keys 1–5; keys 6 and 7 are people off the council.
fn keys() -> Vec<HybridSigningKey> {
    (1..=7).map(key).collect()
}

fn profile(key: &HybridSigningKey) -> Database {
    let db = Database::open_in_memory().unwrap();
    db.run_migrations().unwrap();
    crate::db::bundled::install_bundled_data(db.conn()).unwrap();
    SettingsStore::set(
        db.conn(),
        IDENTITY_LOCAL_DID,
        key.short_did().as_str().to_owned(),
    )
    .unwrap();
    db
}

/// Seven unlocked-in-turn profiles that share one device folder.
struct Device {
    dir: tempfile::TempDir,
    keys: Vec<HybridSigningKey>,
    profiles: Vec<Database>,
    councils: Vec<String>,
}

const AMARA: usize = 0;
const LEO: usize = 5;

impl Device {
    fn new(short: bool) -> Self {
        let keys = keys();
        let charters = setup::test_councils(&keys, short, NOW);
        let dir = tempfile::tempdir().unwrap();
        mailbox::leave(dir.path(), &charters).unwrap();
        let device = Self {
            profiles: keys.iter().map(profile).collect(),
            councils: charters.iter().map(|c| c.council_id.clone()).collect(),
            keys,
            dir,
        };
        for who in 0..device.profiles.len() {
            device.visit(who, NOW);
        }
        device
    }

    /// Where the Computer Science council's records are passed on.
    fn folder(&self) -> std::path::PathBuf {
        self.dir
            .path()
            .join("council-mailbox")
            .join(network().unwrap())
            .join(&self.councils[0])
    }

    fn conn(&self, who: usize) -> &Connection {
        self.profiles[who].conn()
    }

    /// Opening Community: swap, sign what is due, apply.
    fn visit(&self, who: usize, now: i64) -> CouncilView {
        refresh(self.conn(who), self.dir.path(), now).unwrap();
        close_finished(self.conn(who), &self.keys[who], now).unwrap();
        refresh(self.conn(who), self.dir.path(), now).unwrap();
        self.see(who, now)
    }

    /// The Computer Science council, as `who` sees it.
    fn see(&self, who: usize, now: i64) -> CouncilView {
        view::councils(self.conn(who), now, true)
            .unwrap()
            .councils
            .into_iter()
            .find(|c| c.id == self.councils[0])
            .unwrap()
    }

    fn act(&self, who: usize, action: Action, now: i64) -> Result<String> {
        self.visit(who, now);
        let id = act(
            self.conn(who),
            &self.keys[who],
            &self.councils[0],
            action,
            now,
        )?;
        self.visit(who, now);
        Ok(id)
    }

    fn vote(&self, who: usize, proposal: &str, ballot: Ballot, now: i64) -> Result<String> {
        self.act(
            who,
            Action::Vote {
                proposal_id: proposal.into(),
                ballot,
            },
            now,
        )
    }

    fn propose(&self, who: usize, draft: ProposalDraft, now: i64) -> Result<String> {
        self.act(
            who,
            Action::Propose {
                draft,
                summary: "It gets taught on its own.".into(),
            },
            now,
        )
    }

    /// Propose, open voting, and take three "for" votes.
    fn pass(&self, draft: ProposalDraft, now: i64) -> String {
        let id = self.propose(1, draft, now).unwrap();
        let open = Action::Open {
            proposal_id: id.clone(),
        };
        self.act(1, open, now + 1).unwrap();
        for who in 0..3 {
            self.vote(who, &id, Ballot::For, now + 2).unwrap();
        }
        self.visit(AMARA, now + 3);
        id
    }
}

fn skill(name: &str) -> ProposalDraft {
    ProposalDraft::Skill {
        name: name.into(),
        subject_id: rust_subject(),
        prerequisite_id: Some("skill_rust".into()),
    }
}

fn rust_subject() -> String {
    let db = profile(&key(9));
    db.conn()
        .query_row(
            "SELECT subject_id FROM skills WHERE id='skill_rust'",
            [],
            |r| r.get(0),
        )
        .unwrap()
}

fn listed(conn: &Connection, name: &str) -> bool {
    conn.query_row(
        "SELECT EXISTS(SELECT 1 FROM skills WHERE name = ?1
            AND id NOT IN (SELECT item_id FROM council_taxonomy WHERE hidden = 1))",
        [name],
        |r| r.get(0),
    )
    .unwrap()
}

fn status(view: &CouncilView, id: &str) -> ProposalStatus {
    view.proposals.iter().find(|p| p.id == id).unwrap().status
}

fn mark(conn: &Connection) -> f64 {
    effects::pass_threshold(conn, "qb_bigo", 0.7).unwrap()
}

#[test]
fn members_follow_their_council_and_everyone_else_chooses() {
    let device = Device::new(true);
    let amara = device.see(AMARA, NOW);
    assert!(amara.member && amara.following);
    assert_eq!(amara.people.len(), 5);
    let leo = device.see(LEO, NOW);
    assert!(!leo.member && !leo.following);
    assert_eq!(
        device.propose(LEO, skill("Borrowing"), NOW),
        Err(CouncilError::NotMember)
    );
}

#[test]
fn a_passed_skill_joins_the_skill_map_of_followers_only() {
    let device = Device::new(true);
    let id = device.pass(skill("Ownership and Borrowing"), NOW);
    assert_eq!(
        status(&device.see(AMARA, NOW + 4), &id),
        ProposalStatus::Passed
    );

    let leo = device.visit(LEO, NOW + 5);
    assert_eq!(status(&leo, &id), ProposalStatus::Passed);
    assert!(!listed(device.conn(LEO), "Ownership and Borrowing"));

    let conn = device.conn(LEO);
    set_following(conn, &device.councils[0], true).unwrap();
    assert!(listed(conn, "Ownership and Borrowing"));
    let needs: String = conn
        .query_row(
            "SELECT p.prerequisite_id FROM skill_prerequisites p JOIN skills s ON s.id=p.skill_id
              WHERE s.name='Ownership and Borrowing'",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(needs, "skill_rust");
    let found = || {
        crate::keyword_search::search(conn, "borrowing")
            .unwrap()
            .len()
    };
    assert_eq!(found(), 1);

    set_following(conn, &device.councils[0], false).unwrap();
    assert!(!listed(conn, "Ownership and Borrowing"));
    assert_eq!(found(), 0);
    set_following(conn, &device.councils[0], true).unwrap();
    assert!(listed(conn, "Ownership and Borrowing"));
    assert_eq!(found(), 1);

    // The same skill has the same id on every device.
    let item = |who| -> String {
        device
            .conn(who)
            .query_row("SELECT item_id FROM council_taxonomy", [], |r| r.get(0))
            .unwrap()
    };
    assert_eq!(item(AMARA), item(LEO));
    assert_eq!(
        device.propose(1, skill("ownership and borrowing"), NOW + 9),
        Err(CouncilError::NameTaken)
    );
}

#[test]
fn a_skill_can_be_added_to_a_subject_the_council_added() {
    let device = Device::new(true);
    let subject = ProposalDraft::Subject {
        name: "Compilers".into(),
    };
    device.pass(subject, NOW);
    let conn = device.conn(1);
    device.visit(1, NOW + 5);
    let subject_id: String = conn
        .query_row("SELECT id FROM subjects WHERE name='Compilers'", [], |r| {
            r.get(0)
        })
        .unwrap();
    let draft = ProposalDraft::Skill {
        name: "Parsing".into(),
        subject_id,
        prerequisite_id: None,
    };
    device.pass(draft, NOW + 10);
    let leo = device.conn(LEO);
    device.visit(LEO, NOW + 20);
    assert!(!listed(leo, "Parsing"));
    set_following(leo, &device.councils[0], true).unwrap();
    assert!(listed(leo, "Parsing"));
}

#[test]
fn a_passed_pass_mark_applies_until_the_council_is_unfollowed() {
    let device = Device::new(true);
    let draft = |to_percent| ProposalDraft::PassMark {
        bank_id: "qb_bigo".into(),
        to_percent,
    };
    device.pass(draft(80), NOW);
    device.visit(3, NOW + 5);
    assert_eq!(mark(device.conn(3)), 0.8);
    assert_eq!(mark(device.conn(LEO)), 0.7);
    // The later decision wins, and starts from the mark in force.
    let id = device.pass(draft(60), NOW + 10);
    let view = device.visit(3, NOW + 20);
    assert_eq!(mark(device.conn(3)), 0.6);
    let change = &view.proposals.iter().find(|p| p.id == id).unwrap().change;
    assert!(matches!(
        change,
        Change::PassMark {
            from_percent: 80,
            ..
        }
    ));

    set_following(device.conn(3), &device.councils[0], false).unwrap();
    assert_eq!(mark(device.conn(3)), 0.7);
    let own: f64 = device
        .conn(3)
        .query_row(
            "SELECT pass_threshold FROM question_banks WHERE id='qb_bigo'",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(own, 0.7);
}

#[test]
fn a_council_decides_only_for_its_own_subject_field() {
    let device = Device::new(true);
    let web = ProposalDraft::PassMark {
        bank_id: "qb_js".into(),
        to_percent: 80,
    };
    assert_eq!(device.propose(0, web, NOW), Err(CouncilError::Invalid));
    // A member who bypasses the form gets a signed, passed, powerless record.
    let change = Change::PassMark {
        bank_id: "qb_js".into(),
        assessment: "JavaScript".into(),
        from_percent: 70,
        to_percent: 30,
    };
    let id = publish(
        device.conn(1),
        &device.keys[1],
        &device.councils[0],
        Body::Proposal {
            nonce: "n".into(),
            change,
            summary: "s".into(),
        },
        NOW,
    )
    .unwrap();
    let later = NOW + 5 * 60;
    device.visit(1, later);
    for who in 0..3 {
        device.vote(who, &id, Ballot::For, later).unwrap();
    }
    assert_eq!(
        status(&device.visit(AMARA, later + 1), &id),
        ProposalStatus::Passed
    );
    assert_eq!(
        effects::pass_threshold(device.conn(AMARA), "qb_js", 0.7).unwrap(),
        0.7
    );
}

#[test]
fn voting_follows_the_clock_and_each_member_votes_once() {
    let device = Device::new(true);
    let id = device.propose(1, skill("Lifetimes"), NOW).unwrap();
    assert_eq!(
        device.vote(1, &id, Ballot::For, NOW + 10),
        Err(CouncilError::NotVoting)
    );
    let voting = NOW + 5 * 60;
    assert_eq!(
        status(&device.visit(2, voting), &id),
        ProposalStatus::Voting
    );
    device.vote(1, &id, Ballot::Against, voting).unwrap();
    assert_eq!(
        device.vote(1, &id, Ballot::For, voting + 1),
        Err(CouncilError::AlreadyVoted)
    );
    assert_eq!(
        device.vote(LEO, &id, Ballot::For, voting + 1),
        Err(CouncilError::NotMember)
    );
    // Three against leaves too few votes to pass, so it ends there.
    device.vote(2, &id, Ballot::Against, voting + 2).unwrap();
    device.vote(3, &id, Ballot::Against, voting + 3).unwrap();
    assert_eq!(
        status(&device.see(3, voting + 3), &id),
        ProposalStatus::Counting
    );
    // Only seat 1 can sign the result.
    assert_eq!(
        status(&device.visit(4, voting + 4), &id),
        ProposalStatus::Counting
    );
    assert_eq!(
        status(&device.visit(AMARA, voting + 5), &id),
        ProposalStatus::Rejected
    );
    assert_eq!(
        status(&device.visit(4, voting + 6), &id),
        ProposalStatus::Rejected
    );
}

#[test]
fn missing_votes_count_as_abstentions_at_the_deadline() {
    let device = Device::new(false);
    let id = device.propose(1, skill("Lifetimes"), NOW).unwrap();
    let open = Action::Open {
        proposal_id: id.clone(),
    };
    assert_eq!(device.act(1, open, NOW + 1), Err(CouncilError::Closed));
    let opens = NOW + 2 * 86_400;
    device.vote(1, &id, Ballot::For, opens).unwrap();
    device.vote(2, &id, Ballot::For, opens + 60).unwrap();
    let closes = opens + 3 * 86_400;
    assert_eq!(
        status(&device.visit(AMARA, closes - 1), &id),
        ProposalStatus::Voting
    );
    let view = device.visit(AMARA, closes);
    assert_eq!(status(&view, &id), ProposalStatus::Rejected);
}

#[test]
fn anyone_can_comment_until_the_result() {
    let device = Device::new(true);
    let id = device.propose(1, skill("Lifetimes"), NOW).unwrap();
    let say = |parent_id, body: &str| Action::Comment {
        proposal_id: id.clone(),
        parent_id,
        body: body.into(),
    };
    let first = device
        .act(LEO, say(None, "Would this replace a lesson?"), NOW + 1)
        .unwrap();
    device
        .act(2, say(Some(first.clone()), "No."), NOW + 2)
        .unwrap();
    assert_eq!(
        device.act(2, say(None, "  "), NOW + 2),
        Err(CouncilError::Invalid)
    );
    let view = device.visit(AMARA, NOW + 3);
    let comments = &view.proposals[0].comments;
    assert_eq!(comments.len(), 2);
    assert_eq!(comments[1].parent_id.as_ref(), Some(&first));
    // Leo appears by name but holds no seat.
    assert!(view.people.iter().any(|p| p.seat.is_none()));

    let open = Action::Open {
        proposal_id: id.clone(),
    };
    device.act(0, open, NOW + 4).unwrap();
    for who in 0..3 {
        device.vote(who, &id, Ballot::For, NOW + 5).unwrap();
    }
    device.visit(AMARA, NOW + 6);
    assert_eq!(
        device.act(LEO, say(None, "Too late"), NOW + 7),
        Err(CouncilError::Closed)
    );
}

fn all_records(conn: &Connection) -> Vec<CouncilRecord> {
    records_by_id(conn, &record_ids(conn, &[]).unwrap()).unwrap()
}

#[test]
fn records_mean_the_same_in_any_order() {
    let device = Device::new(true);
    device.pass(skill("Ownership and Borrowing"), NOW);
    device.pass(skill("Lifetimes"), NOW + 10);
    let expected = serde_json::to_value(device.see(AMARA, NOW + 30).proposals).unwrap();
    let mut records = all_records(device.conn(AMARA));
    records.sort_by_key(|r| r.signature.clone());
    let mut reversed: Vec<_> = records.iter().rev().cloned().collect();
    // Both ways records travel send charters first; the rest is as it comes.
    let charters_first = |r: &CouncilRecord| !matches!(r.body, Body::Charter { .. });
    records.sort_by_key(charters_first);
    reversed.sort_by_key(charters_first);
    for order in [records, reversed] {
        let db = profile(&key(8));
        assert_eq!(
            ingest_all(db.conn(), &order, NOW + 30).unwrap(),
            order.len()
        );
        assert_eq!(ingest_all(db.conn(), &order, NOW + 30).unwrap(), 0);
        let view = view::councils(db.conn(), NOW + 30, true).unwrap();
        let council = view
            .councils
            .into_iter()
            .find(|c| c.id == device.councils[0])
            .unwrap();
        assert_eq!(serde_json::to_value(council.proposals).unwrap(), expected);
    }
}

#[test]
fn a_result_waits_for_the_ballots_it_lists() {
    let device = Device::new(true);
    let id = device.pass(skill("Lifetimes"), NOW);
    let mut records = all_records(device.conn(AMARA));
    let vote = records
        .iter()
        .position(|r| matches!(r.body, Body::Vote { .. }))
        .unwrap();
    let missing = records.remove(vote);
    let db = profile(&key(8));
    ingest_all(db.conn(), &records, NOW + 9).unwrap();
    let load = || Council::load(db.conn(), &device.councils[0]).unwrap();
    assert!(load().proposal(&id).unwrap().result.is_none());
    ingest(db.conn(), &missing, NOW + 9).unwrap();
    assert!(load().proposal(&id).unwrap().result.is_some());
}

#[test]
fn seat_one_cannot_sign_a_result_the_ballots_do_not_give() {
    let device = Device::new(true);
    let id = device.propose(1, skill("Lifetimes"), NOW).unwrap();
    let open = Action::Open {
        proposal_id: id.clone(),
    };
    device.act(1, open, NOW + 1).unwrap();
    let ballot = device.vote(1, &id, Ballot::For, NOW + 2).unwrap();
    device.visit(AMARA, NOW + 3);
    let conn = device.conn(AMARA);
    let forge = |opened_at, ballots: Vec<String>, outcome| {
        publish(
            conn,
            &device.keys[AMARA],
            &device.councils[0],
            Body::Close {
                proposal_id: id.clone(),
                opened_at,
                ballots,
                outcome,
            },
            NOW + 3,
        )
        .unwrap();
        status(&device.see(AMARA, NOW + 3), &id)
    };
    let one = vec![ballot.clone()];
    // Passed on one vote; ended early while it could still pass; counted one
    // ballot three times; claimed voting opened at another time.
    for (opened_at, ballots, outcome) in [
        (NOW + 1, one.clone(), Outcome::Passed),
        (NOW + 1, one.clone(), Outcome::Rejected),
        (NOW + 1, vec![ballot; 3], Outcome::Passed),
        (NOW - 86_400, one, Outcome::Rejected),
    ] {
        assert_eq!(forge(opened_at, ballots, outcome), ProposalStatus::Voting);
    }
}

#[test]
fn records_that_nobody_may_sign_are_refused() {
    let device = Device::new(true);
    let id = device.propose(1, skill("Lifetimes"), NOW).unwrap();
    let conn = device.conn(1);
    let sign = |who: usize, body| {
        CouncilRecord::sign(
            &device.keys[who],
            &device.councils[0],
            NameSnapshot::default(),
            NOW,
            body,
        )
        .unwrap()
    };
    let vote = Body::Vote {
        proposal_id: id.clone(),
        ballot: Ballot::For,
    };
    let close = Body::Close {
        proposal_id: id.clone(),
        opened_at: NOW,
        ballots: vec![],
        outcome: Outcome::Rejected,
    };
    let mut tampered = sign(1, vote.clone());
    tampered.body = Body::Vote {
        proposal_id: id,
        ballot: Ballot::Against,
    };
    let mut borrowed = sign(LEO, vote.clone());
    borrowed.actor = device.keys[1].short_did().as_str().to_owned();
    let mut future = sign(1, vote.clone());
    future.at = NOW + 3600;
    for record in [sign(LEO, vote), sign(1, close), tampered, borrowed, future] {
        assert_eq!(ingest(conn, &record, NOW), Err(CouncilError::BadRecord));
    }
}

#[test]
fn a_charter_needs_all_five_members() {
    let mut charter = setup::test_councils(&keys(), true, NOW).remove(0);
    let Body::Charter { signatures, .. } = &mut charter.body else {
        panic!("charter")
    };
    signatures[4] = signatures[3].clone();
    let Body::Charter { charter: inner, .. } = charter.body.clone() else {
        panic!("charter")
    };
    let resigned = CouncilRecord::sign(
        &key(1),
        &record::council_id(&inner).unwrap(),
        NameSnapshot::default(),
        NOW,
        charter.body,
    )
    .unwrap();
    let db = profile(&key(8));
    assert_eq!(
        ingest(db.conn(), &resigned, NOW),
        Err(CouncilError::BadRecord)
    );
}

#[test]
fn junk_in_the_shared_folder_is_ignored() {
    let device = Device::new(true);
    let folder = device.folder();
    std::fs::write(folder.parent().unwrap().join("stray.json"), "{").unwrap();
    std::fs::write(folder.join("nonsense.json"), "{").unwrap();
    std::fs::write(folder.join("half.partial"), "").unwrap();
    std::fs::create_dir(folder.join("folder.json")).unwrap();
    // A folder where one record goes, and links to other folders and nowhere.
    let charter = std::fs::read_dir(&folder)
        .unwrap()
        .map(|f| f.unwrap().path())
        .find(|path| path.file_name().unwrap().to_str().unwrap().starts_with('c'))
        .unwrap();
    std::fs::remove_file(&charter).unwrap();
    std::fs::create_dir(charter).unwrap();
    let elsewhere = tempfile::tempdir().unwrap();
    let kept = elsewhere.path().join("notes.json");
    std::fs::write(&kept, "{}").unwrap();
    #[cfg(unix)]
    for (name, target) in [("linked", elsewhere.path()), ("loop", "loop".as_ref())] {
        let link = folder.parent().unwrap().join(name);
        std::os::unix::fs::symlink(target, link).unwrap();
    }
    device.pass(skill("Lifetimes"), NOW);
    device.visit(LEO, NOW + 5);
    assert!(kept.exists());
}

#[test]
fn a_spoiled_file_is_replaced_by_a_profile_that_holds_the_record() {
    let device = Device::new(true);
    let id = device.propose(1, skill("Lifetimes"), NOW).unwrap();
    let file = device.folder().join(format!("{id}.json"));
    let mut resigned: CouncilRecord =
        serde_json::from_slice(&std::fs::read(&file).unwrap()).unwrap();
    // The signature is not part of the id, so the name still fits.
    resigned.signature = "00".repeat(64);
    let resigned = serde_json::to_vec(&resigned).unwrap();
    let other = std::fs::read_dir(file.parent().unwrap())
        .unwrap()
        .map(|f| f.unwrap().path())
        .find(|path| *path != file)
        .unwrap();
    for spoiled in [b"{".to_vec(), std::fs::read(other).unwrap(), resigned] {
        std::fs::write(&file, spoiled).unwrap();
        assert!(device.visit(2, NOW + 1).proposals.is_empty());
        device.visit(1, NOW + 2);
        assert!(file.exists());
    }
    assert_eq!(device.visit(2, NOW + 3).proposals.len(), 1);
}

#[test]
fn guests_cannot_use_up_the_room_for_votes_and_results() {
    let device = Device::new(true);
    let conn = device.conn(AMARA);
    let council = &device.councils[0];
    // Fill every guest place, as strangers with many identities could.
    for n in 0..MAX_ALL_GUEST_RECORDS {
        conn.execute(
            "INSERT INTO council_records (id, council_id, actor, at, record_json)
             SELECT 'z' || ?1, council_id, 'did:stranger', at, record_json
               FROM council_records WHERE council_id = ?2 LIMIT 1",
            params![n, council],
        )
        .unwrap();
    }
    let sign = |who: usize, body| {
        CouncilRecord::sign(
            &device.keys[who],
            council,
            NameSnapshot::default(),
            NOW,
            body,
        )
        .unwrap()
    };
    let comment = |who| {
        sign(
            who,
            Body::Comment {
                nonce: "n".into(),
                proposal_id: "p".into(),
                parent_id: None,
                body: "hello".into(),
            },
        )
    };
    assert_eq!(ingest(conn, &comment(LEO), NOW), Err(CouncilError::Full));
    assert_eq!(ingest(conn, &comment(1), NOW), Ok(true));
    let vote = sign(
        1,
        Body::Vote {
            proposal_id: "p".into(),
            ballot: Ballot::For,
        },
    );
    assert_eq!(ingest(conn, &vote, NOW), Ok(true));
}

#[test]
fn a_member_out_of_proposals_can_still_vote() {
    let device = Device::new(true);
    let conn = device.conn(1);
    let council = &device.councils[0];
    let id = device.propose(1, skill("Lifetimes"), NOW).unwrap();
    device
        .act(
            1,
            Action::Open {
                proposal_id: id.clone(),
            },
            NOW,
        )
        .unwrap();
    for n in 1..MAX_MEMBER_RECORDS {
        conn.execute(
            "INSERT INTO council_records (id, council_id, actor, at, record_json)
             SELECT 'z' || ?1, council_id, actor, at, record_json
               FROM council_records WHERE id = ?2",
            params![n, id],
        )
        .unwrap();
    }
    let draft = Action::Propose {
        draft: skill("Traits"),
        summary: "It gets taught on its own.".into(),
    };
    assert_eq!(
        act(conn, &device.keys[1], council, draft, NOW),
        Err(CouncilError::Full)
    );
    let vote = Action::Vote {
        proposal_id: id,
        ballot: Ballot::For,
    };
    assert!(act(conn, &device.keys[1], council, vote, NOW).is_ok());
}

#[test]
fn two_councils_adding_the_same_name_agree_on_every_device() {
    let keys = keys();
    let charters = [NOW, NOW + 1].map(|at| setup::test_councils(&keys, true, at).remove(0));
    let decided = |charter: &CouncilRecord, at: i64| {
        let sign = |who: usize, body, at| {
            let name = NameSnapshot::default();
            CouncilRecord::sign(&keys[who], &charter.council_id, name, at, body).unwrap()
        };
        let change = Change::Subject {
            name: "Compilers".into(),
        };
        let proposal = Body::Proposal {
            nonce: "n".into(),
            change,
            summary: "s".into(),
        };
        let proposal = sign(1, proposal, at);
        let proposal_id = proposal.id().unwrap();
        let open = Body::Open {
            proposal_id: proposal_id.clone(),
        };
        let mut records = vec![charter.clone(), proposal, sign(1, open, at)];
        let votes: Vec<_> = (0..3)
            .map(|who| {
                let vote = Body::Vote {
                    proposal_id: proposal_id.clone(),
                    ballot: Ballot::For,
                };
                sign(who, vote, at + 1)
            })
            .collect();
        let close = Body::Close {
            proposal_id,
            opened_at: at,
            ballots: votes.iter().map(|v| v.id().unwrap()).collect(),
            outcome: Outcome::Passed,
        };
        records.extend(votes);
        records.push(sign(0, close, at + 2));
        records
    };
    let first = decided(&charters[0], NOW + 10);
    let second = decided(&charters[1], NOW + 20);
    let shown = |order: [&Vec<CouncilRecord>; 2]| -> Vec<String> {
        let db = profile(&keys[2]);
        for records in order {
            ingest_all(db.conn(), records, NOW + 30).unwrap();
            effects::rebuild(db.conn()).unwrap();
        }
        let mut stmt = db
            .conn()
            .prepare("SELECT item_id FROM council_taxonomy WHERE hidden = 0")
            .unwrap();
        let ids = stmt.query_map([], |r| r.get(0)).unwrap();
        ids.collect::<rusqlite::Result<_>>().unwrap()
    };
    let shown_in_order = shown([&first, &second]);
    assert_eq!(shown_in_order.len(), 1);
    assert_eq!(shown_in_order, shown([&second, &first]));
}

#[test]
fn a_prerequisite_must_be_in_the_councils_own_skill_map() {
    let device = Device::new(true);
    let draft = |name: &str, prerequisite: String| ProposalDraft::Skill {
        name: name.into(),
        subject_id: rust_subject(),
        prerequisite_id: Some(prerequisite),
    };
    let other_field: String = device
        .conn(1)
        .query_row(
            "SELECT sk.id FROM skills sk JOIN subjects s ON s.id = sk.subject_id
              WHERE s.subject_field_id != 'sf_cs' LIMIT 1",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(
        device.propose(1, draft("Lifetimes", other_field), NOW),
        Err(CouncilError::Invalid)
    );
}

#[test]
fn a_failed_setup_leaves_nothing_behind() {
    use crate::profile::ProfileManager;
    let dir = tempfile::tempdir().unwrap();
    let manager = ProfileManager::open(dir.path()).unwrap();
    // A file where the shared folder should be: the last step fails.
    std::fs::write(dir.path().join("council-mailbox"), "").unwrap();
    let now = chrono::Utc::now().timestamp();
    assert!(setup::create(&manager, "one password for all", true, now).is_err());
    assert!(manager.list().is_empty());
    let left = std::fs::read_dir(dir.path().join("profiles")).unwrap();
    assert_eq!(left.count(), 0);
}

#[test]
fn a_forgotten_council_stays_gone() {
    let device = Device::new(true);
    device.pass(skill("Lifetimes"), NOW);
    let conn = device.conn(AMARA);
    for id in &device.councils {
        forget(conn, id).unwrap();
    }
    refresh(conn, device.dir.path(), NOW + 9).unwrap();
    let view = view::councils(conn, NOW + 9, true).unwrap();
    assert!(view.councils.is_empty() && view.can_set_up);
    assert!(!listed(conn, "Lifetimes"));
    // The other profiles keep theirs.
    device.visit(1, NOW + 9);
}

#[test]
fn setup_creates_seven_profiles_that_open_with_one_password() {
    use crate::crypto::keystore::Keystore;
    use crate::profile::ProfileManager;
    let dir = tempfile::tempdir().unwrap();
    let manager = ProfileManager::open(dir.path()).unwrap();
    let now = chrono::Utc::now().timestamp();
    setup::create(&manager, "one password for all", true, now).unwrap();
    let people = manager.list();
    assert_eq!(people.len(), 7);
    let mut dids = BTreeSet::new();
    for person in &people {
        let paths = crate::profile::ProfilePaths::for_id(dir.path(), &person.id);
        let vault = Keystore::open(&paths.vault_dir, "one password for all").unwrap();
        let db = Database::open_encrypted(&paths.db_path, &vault.derive_db_key()).unwrap();
        db.run_migrations().unwrap();
        refresh(db.conn(), dir.path(), now).unwrap();
        let view = view::councils(db.conn(), now, true).unwrap();
        assert_eq!(view.councils.len(), 3);
        assert!(!view.can_set_up);
        let author = ["Leo Fischer", "Sana Malik"].contains(&person.display_name.as_str());
        assert!(view.councils.iter().all(|c| c.member != author));
        let drafts: i64 = db
            .conn()
            .query_row(
                "SELECT COUNT(DISTINCT c.id) FROM courses c
                   JOIN course_chapters h ON h.course_id = c.id
                   JOIN course_elements e ON e.chapter_id = h.id
                  WHERE c.status = 'draft' AND e.content_inline LIKE '%hand of cards%'",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(drafts, i64::from(author));
        dids.insert(local_did(db.conn()));
    }
    assert_eq!(dids.len(), 7);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn two_devices_swap_records_when_they_connect() {
    use crate::p2p::network::{derive_libp2p_keypair, start_review_loopback_node, P2pNode};
    use std::sync::{Arc, Mutex};
    use std::time::Duration;

    type Shared = Arc<Mutex<Option<Database>>>;
    async fn node(db: Database, seed: u8) -> (P2pNode, Shared) {
        db.conn()
            .execute(
                "INSERT INTO local_identity (id, stake_address, payment_address, activation_state)
                 VALUES (1, 'stake', 'pay', 'active')",
                [],
            )
            .unwrap();
        let hybrid = key(seed);
        crate::crypto::key_registry::store_did_document(db.conn(), hybrid.long_did().as_str())
            .unwrap();
        let db = Arc::new(Mutex::new(Some(db)));
        let keypair = derive_libp2p_keypair(&[seed; 32], &[3; 32]).unwrap();
        let (tx, mut rx) = tokio::sync::mpsc::channel(64);
        tokio::spawn(async move { while rx.recv().await.is_some() {} });
        let node = start_review_loopback_node(keypair, tx, db.clone(), hybrid)
            .await
            .unwrap();
        (node, db)
    }

    // Seat 1 holds an open vote with three ballots; the other device has
    // never heard of the council.
    let now = chrono::Utc::now().timestamp() - 60;
    let keys = keys();
    let amara = profile(&keys[0]);
    let council = setup::test_councils(&keys, true, now).remove(0);
    ingest(amara.conn(), &council, now).unwrap();
    let on = |who: usize, body, at| {
        let record = CouncilRecord::sign(
            &keys[who],
            &council.council_id,
            NameSnapshot::default(),
            at,
            body,
        )
        .unwrap();
        ingest(amara.conn(), &record, at).unwrap();
        record.id().unwrap()
    };
    let proposal_id = on(
        1,
        Body::Proposal {
            nonce: "n".into(),
            change: Change::Subject {
                name: "Compilers".into(),
            },
            summary: "s".into(),
        },
        now,
    );
    let open = Body::Open {
        proposal_id: proposal_id.clone(),
    };
    on(1, open, now + 1);
    for who in 1..4 {
        let vote = Body::Vote {
            proposal_id: proposal_id.clone(),
            ballot: Ballot::For,
        };
        on(who, vote, now + 2);
    }

    // Leo removed another council, whose many records must not hold these up.
    let removed = setup::test_councils(&keys, true, now).remove(2);
    ingest(amara.conn(), &removed, now).unwrap();
    for n in 0..150 {
        let body = Body::Comment {
            nonce: n.to_string(),
            proposal_id: "p".into(),
            parent_id: None,
            body: "hello".into(),
        };
        let name = NameSnapshot::default();
        let record =
            CouncilRecord::sign(&keys[n % 5], &removed.council_id, name, now, body).unwrap();
        ingest(amara.conn(), &record, now).unwrap();
    }
    let leo = profile(&key(6));
    ingest(leo.conn(), &removed, now).unwrap();
    forget(leo.conn(), &removed.council_id).unwrap();

    let (first, amara) = node(amara, 1).await;
    let (second, leo) = node(leo, 6).await;
    let address = loop {
        let status = second.status().await.unwrap();
        if let Some(address) = status.listening_addresses.into_iter().next() {
            break address;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    };
    first
        .connect_peer(*second.peer_id(), vec![address.parse().unwrap()])
        .await
        .unwrap();
    let result = || {
        let guard = leo.lock().unwrap();
        let conn = guard.as_ref().unwrap().conn();
        Council::load(conn, &council.council_id)
            .ok()
            .and_then(|c| c.proposals.into_iter().next())
            .and_then(|p| p.result)
            .map(|r| r.outcome)
    };
    for _ in 0..100 {
        if result().is_some() {
            break;
        }
        tokio::time::sleep(Duration::from_millis(200)).await;
    }
    // Seat 1's device signed the result by itself and passed it on.
    assert_eq!(result(), Some(Outcome::Passed));
    let subjects = "SELECT COUNT(*) FROM subjects WHERE name='Compilers'";
    let count = |conn: &Connection| -> i64 { conn.query_row(subjects, [], |r| r.get(0)).unwrap() };
    // Signing in the background applied it to seat 1's own skill map too.
    assert_eq!(count(amara.lock().unwrap().as_ref().unwrap().conn()), 1);
    let guard = leo.lock().unwrap();
    let conn = guard.as_ref().unwrap().conn();
    assert_eq!(count(conn), 0, "not followed yet");
    set_following(conn, &council.council_id, true).unwrap();
    assert_eq!(count(conn), 1);
}
