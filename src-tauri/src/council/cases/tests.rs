use super::super::{effects, mailbox, refresh, set_following, settle, setup, view as council_view};
use super::*;
use crate::db::Database;
use crate::domain::course_document::*;
use crate::domain::people::{NameSnapshot, TeachingRole, TeachingRosterMember};
use crate::settings::{registry::keys::IDENTITY_LOCAL_DID, SettingsStore};

const NOW: i64 = 1_800_000_000;
const HOUR: i64 = 3600;
const DAY: i64 = 24 * HOUR;
/// Seats 0–4 are the council; Leo and Sana teach; Nia only learns.
const LEO: usize = 5;
const SANA: usize = 6;
const NIA: usize = 7;

struct Person {
    sign: HybridSigningKey,
    open: DecapsulationKey,
    db: Database,
}

/// Eight profiles unlocked in turn that share one device folder.
struct Device {
    dir: tempfile::TempDir,
    people: Vec<Person>,
    council: String,
}

/// A published course: its hash, and everything a report of it can cite.
#[derive(Clone)]
struct Course {
    cid: String,
    evidence: Vec<Vec<u8>>,
}

fn course(
    key: &HybridSigningKey,
    id: &str,
    lessons: &[(&str, &str)],
    helper: Option<&str>,
) -> Course {
    let did = key.short_did().as_str();
    let named = |did: &str, role, name| {
        TeachingRosterMember::new(did, role, NameSnapshot::sanitized(Some(name), None))
    };
    let mut roster = vec![named(did, TeachingRole::Owner, "Author")];
    roster.extend(helper.map(|did| named(did, TeachingRole::CoInstructor, "Helper")));
    let element = |(position, (id, html)): (usize, &(&str, &str))| DocumentElement {
        id: (*id).into(),
        position: position as i64,
        title: format!("Lesson {id}"),
        element_type: "text".into(),
        content_hash: Some(blake3::hash(html.as_bytes()).to_hex().to_string()),
        plugin: None,
        plugin_config_cid: None,
        duration_seconds: None,
        video_chapters: vec![],
        sources: vec![],
        made_with: vec![],
        practice: false,
        captions: vec![],
    };
    let payload = CourseDocumentPayload {
        version: COURSE_DOCUMENT_VERSION,
        course_id: id.into(),
        author_address: format!("stake_{id}"),
        author_did: Some(key.short_did().clone()),
        author_did_document: Some(key.long_did().as_str().into()),
        title: format!("Course {id}"),
        description: None,
        thumbnail_hash: None,
        tags: vec![],
        skill_ids: vec![],
        chapters: vec![DocumentChapter {
            id: "chapter".into(),
            position: 0,
            title: "Chapter".into(),
            description: None,
            elements: lessons.iter().enumerate().map(element).collect(),
        }],
        created_at: NOW,
        updated_at: NOW,
        kind: "course".into(),
        completion_policy: None,
        tutor_policy: Default::default(),
        licence: None,
        fingerprint_hash: None,
        teaching_roster: roster,
    };
    let signed =
        crate::content_store::course::sign_course_document(&payload, key.ed25519()).unwrap();
    let document = serde_json::to_vec(&signed).unwrap();
    let cid = blake3::hash(&document).to_hex().to_string();
    let mut evidence = vec![document];
    evidence.extend(lessons.iter().map(|(_, html)| html.as_bytes().to_vec()));
    Course { cid, evidence }
}

const COPY: &str = "<p>Take one card.</p><p>Slide it left until it fits.</p>";
const ORIGINAL: &str = "<p>Sort a hand.</p><p>Slide it left until it fits.</p>";

impl Device {
    fn new(short: bool) -> Self {
        let keys: Vec<_> = (1..=8)
            .map(crate::crypto::did::test_sealing_identity)
            .collect();
        let signers: Vec<_> = keys.iter().map(|(sign, _)| sign.clone()).collect();
        let charters = setup::test_councils(&signers, short, NOW);
        let dir = tempfile::tempdir().unwrap();
        mailbox::leave(dir.path(), &charters[..1]).unwrap();
        let people = keys
            .into_iter()
            .map(|(sign, open)| {
                let db = Database::open_in_memory().unwrap();
                db.run_migrations().unwrap();
                let did = sign.short_did().as_str().to_owned();
                SettingsStore::set(db.conn(), IDENTITY_LOCAL_DID, did).unwrap();
                Person { sign, open, db }
            })
            .collect();
        let device = Self {
            dir,
            people,
            council: charters[0].council_id.clone(),
        };
        for who in 0..8 {
            device.visit(who, NOW);
        }
        device
    }

    fn conn(&self, who: usize) -> &Connection {
        self.people[who].db.conn()
    }

    fn did(&self, who: usize) -> String {
        self.people[who].sign.short_did().as_str().to_owned()
    }

    /// Opening Community, as the commands do it.
    fn visit(&self, who: usize, now: i64) -> Vec<CaseView> {
        let (conn, person) = (self.conn(who), &self.people[who]);
        refresh(conn, self.dir.path(), now).unwrap();
        settle(conn, &person.sign, Some(&person.open), now).unwrap();
        refresh(conn, self.dir.path(), now).unwrap();
        council_view::councils(conn, now, true)
            .unwrap()
            .councils
            .remove(0)
            .reports
    }

    fn see(&self, who: usize, now: i64) -> CaseView {
        self.visit(who, now).remove(0)
    }

    fn act(&self, who: usize, case: &str, action: CaseAction, now: i64) -> Result<()> {
        self.act_with(who, case, action, &[], now)
    }

    fn act_with(
        &self,
        who: usize,
        case: &str,
        action: CaseAction,
        evidence: &[Vec<u8>],
        now: i64,
    ) -> Result<()> {
        self.visit(who, now);
        let sign = &self.people[who].sign;
        act(
            self.conn(who),
            sign,
            &self.council,
            case,
            action,
            evidence,
            now,
        )?;
        self.visit(who, now);
        Ok(())
    }

    fn review(&self, who: usize, case: &str, finding: Finding, now: i64) -> Result<()> {
        let reason = format!("{finding:?} it is.");
        self.act(who, case, CaseAction::Review { finding, reason }, now)
    }

    fn courses(&self) -> (Course, Course) {
        (
            course(&self.people[LEO].sign, "copy", &[("a", COPY)], None),
            course(
                &self.people[SANA].sign,
                "original",
                &[("b", ORIGINAL)],
                None,
            ),
        )
    }

    fn report_of(&self, copy: &Course, original: &Course, now: i64) -> Result<String> {
        self.visit(SANA, now);
        let new = NewReport {
            course_cid: copy.cid.clone(),
            source_cid: original.cid.clone(),
            matches: vec![Match {
                lesson_id: "a".into(),
                paragraph: 1,
                source_lesson_id: "b".into(),
                source_paragraph: 1,
            }],
            statement: "My sentence, word for word.".into(),
            evidence: [copy.evidence.clone(), original.evidence.clone()].concat(),
        };
        let id = report(
            self.conn(SANA),
            &self.people[SANA].sign,
            &self.council,
            new,
            now,
        )?;
        self.visit(SANA, now);
        Ok(id)
    }

    fn report(&self, now: i64) -> String {
        let (copy, original) = self.courses();
        self.report_of(&copy, &original, now).unwrap()
    }

    /// Up to the council: reported, answered and asked. Returns the case and
    /// the members in the order drawn.
    fn asked(&self, now: i64) -> (String, Vec<usize>) {
        let id = self.report(now);
        let text = "From old notes.".into();
        self.act(LEO, &id, CaseAction::Reply { text }, now + 1)
            .unwrap();
        self.act(SANA, &id, CaseAction::Ask, now + 2).unwrap();
        let drawn = self.case(SANA, &id).ask.unwrap().order;
        let drawn = drawn
            .iter()
            .map(|did| (0..5).find(|who| self.did(*who) == *did).unwrap())
            .collect();
        (id, drawn)
    }

    /// Everyone opens the app twice, so every device has everything.
    fn settle_all(&self, now: i64) {
        for who in (0..8).chain(0..8) {
            self.visit(who, now);
        }
    }

    fn ruled(&self, findings: [Finding; 3], now: i64) -> (String, Vec<usize>) {
        let (id, drawn) = self.asked(now);
        for (who, finding) in drawn.iter().zip(findings) {
            self.review(*who, &id, finding, now + 3).unwrap();
        }
        self.settle_all(now + 4);
        (id, drawn)
    }

    fn case(&self, who: usize, id: &str) -> Case {
        let conn = self.conn(who);
        let charter = super::super::Council::load(conn, &self.council)
            .unwrap()
            .charter;
        load(conn, &charter, &self.council, id).unwrap().unwrap()
    }

    /// Put a course in a profile, as if it had arrived from the network.
    fn install(&self, who: usize, id: &str, cid: &str) {
        self.conn(who)
            .execute(
                "INSERT INTO courses (id, title, author_address, content_cid, status)
                 VALUES (?1, ?1, 'someone', ?2, 'published')
                 ON CONFLICT(id) DO UPDATE SET content_cid = excluded.content_cid",
                [id, cid],
            )
            .unwrap();
    }

    fn stopped(&self, who: usize) -> bool {
        effects::stopped_courses(self.conn(who))
            .unwrap()
            .contains("copy")
    }

    fn write(&self, who: usize, id: &str, body: CaseBody, now: i64) -> Result<String> {
        let conn = self.conn(who);
        Writer {
            conn,
            sign: &self.people[who].sign,
            council_id: &self.council,
            key: key_of(conn, id).unwrap().unwrap(),
            now,
        }
        .add(body)
    }
}

#[test]
fn a_report_stays_between_the_authors_until_the_council_is_asked() {
    let device = Device::new(true);
    let id = device.report(NOW);
    for outsider in [0, 1, 2, 3, 4, NIA] {
        assert!(device.visit(outsider, NOW + 1).is_empty(), "{outsider}");
    }
    // What the others pass on names nobody and shows nothing.
    let json = serde_json::to_string(&records(device.conn(NIA), &device.council, &id).unwrap());
    let json = json.unwrap();
    assert!(json.contains("sealed"));
    for secret in ["Slide", "copy", "did:"] {
        assert!(!json.contains(secret), "{secret}");
    }

    let leo = device.see(LEO, NOW + 1);
    assert_eq!(leo.stage, CaseStage::Reply);
    assert_eq!(leo.can, [CaseCan::Reply]);
    assert_eq!(leo.matches[0].text, "Slide it left until it fits.");
    assert_eq!(
        (leo.matches[0].paragraph, leo.deadline),
        (2, Some(NOW + HOUR))
    );
    assert_eq!(leo.statement, "My sentence, word for word.");

    // Nobody waits an hour in a short council, but only by saying so.
    let sana = device.see(SANA, NOW + 2);
    assert_eq!(sana.can, [CaseCan::Withdraw, CaseCan::MoveOn]);
    let text = "From old notes.".into();
    device
        .act(LEO, &id, CaseAction::Reply { text }, NOW + 3)
        .unwrap();
    let sana = device.see(SANA, NOW + 4);
    assert_eq!(sana.can, [CaseCan::Ask, CaseCan::Withdraw]);
    device.act(SANA, &id, CaseAction::Ask, NOW + 5).unwrap();
    for member in 0..5 {
        assert_eq!(device.see(member, NOW + 6).stage, CaseStage::Review);
    }
    assert!(device.visit(NIA, NOW + 6).is_empty());
}

#[test]
fn an_author_who_does_not_reply_cannot_hold_the_report_up() {
    let device = Device::new(false);
    let id = device.report(NOW);
    let early = device.act(SANA, &id, CaseAction::Ask, NOW + 14 * DAY - 1);
    assert_eq!(early, Err(CouncilError::Closed));
    let early = device.act(SANA, &id, CaseAction::MoveOn, NOW + 1);
    assert_eq!(early, Err(CouncilError::Closed));
    device
        .act(SANA, &id, CaseAction::Ask, NOW + 14 * DAY)
        .unwrap();
    assert_eq!(device.see(0, NOW + 14 * DAY).stage, CaseStage::Review);
}

#[test]
fn a_report_can_be_taken_back_before_the_council_is_asked() {
    let device = Device::new(true);
    let id = device.report(NOW);
    let (copy, original) = device.courses();
    let again = device.report_of(&copy, &original, NOW + 1);
    assert_eq!(again, Err(CouncilError::AlreadyReported));
    device
        .act(SANA, &id, CaseAction::Withdraw, NOW + 2)
        .unwrap();
    let leo = device.see(LEO, NOW + 3);
    assert_eq!((leo.stage, leo.can.len()), (CaseStage::Withdrawn, 0));
    device.report_of(&copy, &original, NOW + 4).unwrap();
}

#[test]
fn reviews_open_together_and_two_that_agree_decide() {
    let device = Device::new(true);
    let (id, drawn) = device.asked(NOW);
    let spare = drawn[3];
    assert!(device
        .see(spare, NOW + 3)
        .can
        .iter()
        .all(|c| *c == CaseCan::MoveOn));
    let early = device.review(spare, &id, Finding::Copied, NOW + 3);
    assert_eq!(early, Err(CouncilError::Closed));

    device
        .review(drawn[0], &id, Finding::Copied, NOW + 3)
        .unwrap();
    device
        .review(drawn[1], &id, Finding::Credit, NOW + 4)
        .unwrap();
    let again = device.review(drawn[1], &id, Finding::Copied, NOW + 4);
    assert_eq!(again, Err(CouncilError::Closed));
    let other = device.see(drawn[2], NOW + 5);
    assert_eq!(other.reviews.iter().filter(|r| r.signed).count(), 2);
    assert!(other.reviews.iter().all(|r| r.finding.is_none()));
    assert!(other.own_review.is_none());
    let own = device.see(drawn[1], NOW + 5).own_review.unwrap();
    assert_eq!(own.finding, Finding::Credit);

    // The last to sign opens at once. Another has to come back to open theirs.
    device
        .review(drawn[2], &id, Finding::Copied, NOW + 6)
        .unwrap();
    let waiting = device.see(LEO, NOW + 7);
    assert_eq!((waiting.stage, waiting.public), (CaseStage::Opening, false));
    device.visit(drawn[0], NOW + 8);
    let leo = device.see(LEO, NOW + 9);
    let ruling = leo.ruling.unwrap();
    assert_eq!((ruling.finding, ruling.agreed), (Finding::Copied, 2));
    assert_eq!(
        (leo.stage, leo.can.contains(&CaseCan::Appeal)),
        (CaseStage::Ruled, true)
    );
    device.settle_all(NOW + 10);

    // Everyone can read an upheld report, and sees the same thing in it.
    let nia = device.see(NIA, NOW + 11);
    assert!(nia.public);
    assert_eq!(nia.reviews.iter().filter(|r| r.reason.is_some()).count(), 3);
    assert!(nia.can.is_empty());
}

#[test]
fn a_course_ruled_copied_closes_only_for_followers_who_are_new_to_it() {
    let device = Device::new(true);
    let (copy, _) = device.courses();
    device.install(NIA, "copy", &copy.cid);
    device.install(0, "copy", &copy.cid);
    device.ruled([Finding::Copied; 3], NOW);
    assert!(device.stopped(0));
    assert!(!device.stopped(NIA), "not following");
    set_following(device.conn(NIA), &device.council, true).unwrap();
    assert!(device.stopped(NIA));
    device
        .conn(NIA)
        .execute(
            "INSERT INTO enrollments (id, course_id, status, course_document_cid, course_document_version)
             VALUES ('e', 'copy', 'dropped', ?1, 2)",
            [&copy.cid],
        )
        .unwrap();
    assert!(!device.stopped(NIA), "joined before");
    set_following(device.conn(0), &device.council, false).unwrap();
    assert!(!device.stopped(0));
}

#[test]
fn a_report_not_upheld_stays_private_and_changes_nothing() {
    let device = Device::new(true);
    let (copy, _) = device.courses();
    device.install(0, "copy", &copy.cid);
    let (_, drawn) = device.ruled(
        [Finding::NotCopied, Finding::Copied, Finding::NotCopied],
        NOW,
    );
    let leo = device.see(LEO, NOW + 5);
    assert_eq!(leo.ruling.unwrap().finding, Finding::NotCopied);
    assert!(leo.can.is_empty() && !leo.public);
    assert!(device.visit(NIA, NOW + 5).is_empty());
    assert!(!device.see(drawn[0], NOW + 5).public);
    assert!(!device.stopped(0));
}

#[test]
fn three_different_answers_are_no_ruling() {
    let device = Device::new(true);
    let findings = [Finding::Copied, Finding::Credit, Finding::NotCopied];
    device.ruled(findings, NOW);
    let leo = device.see(LEO, NOW + 5);
    assert_eq!((leo.stage, leo.split), (CaseStage::NoRuling, true));
    assert!(leo.ruling.is_none() && leo.can.is_empty() && !leo.public);
}

#[test]
fn a_member_who_steps_aside_or_never_signs_is_replaced() {
    let device = Device::new(true);
    let (id, drawn) = device.asked(NOW);
    device
        .act(drawn[0], &id, CaseAction::StepAside, NOW + 3)
        .unwrap();
    // The fourth takes the free place at once; the fifth has none yet.
    device
        .review(drawn[3], &id, Finding::Copied, NOW + 4)
        .unwrap();
    let fifth = device.review(drawn[4], &id, Finding::Copied, NOW + 4);
    assert_eq!(fifth, Err(CouncilError::Closed));
    device
        .review(drawn[1], &id, Finding::Copied, NOW + 5)
        .unwrap();

    // The third never comes. After a day the fifth can sign instead.
    let late = NOW + 2 + DAY;
    assert!(device.see(drawn[4], late).can.contains(&CaseCan::Review));
    device
        .review(drawn[4], &id, Finding::NotCopied, late)
        .unwrap();
    device.settle_all(late + 1);
    let leo = device.see(LEO, late + 2);
    assert_eq!(leo.ruling.unwrap().finding, Finding::Copied);
    let expected: std::collections::BTreeSet<_> = [drawn[1], drawn[3], drawn[4]]
        .map(|who| device.did(who))
        .into();
    let reviewers: std::collections::BTreeSet<_> =
        leo.reviews.into_iter().map(|r| r.person_id).collect();
    assert_eq!(reviewers, expected);
}

#[test]
fn too_few_reviewers_end_without_a_ruling() {
    let device = Device::new(true);
    let (id, drawn) = device.asked(NOW);
    for who in &drawn[..2] {
        device
            .act(*who, &id, CaseAction::StepAside, NOW + 3)
            .unwrap();
    }
    assert_eq!(device.see(LEO, NOW + 4).stage, CaseStage::Review);
    device
        .act(drawn[2], &id, CaseAction::StepAside, NOW + 5)
        .unwrap();
    let leo = device.see(LEO, NOW + 6);
    assert_eq!((leo.stage, leo.split), (CaseStage::NoRuling, false));

    // Or nobody signs, and each wait is cut short.
    let device = Device::new(true);
    let (id, _) = device.asked(NOW);
    device.act(SANA, &id, CaseAction::MoveOn, NOW + 10).unwrap();
    assert_eq!(device.see(LEO, NOW + 11).stage, CaseStage::Review);
    device.act(SANA, &id, CaseAction::MoveOn, NOW + 20).unwrap();
    assert_eq!(device.see(LEO, NOW + 21).stage, CaseStage::NoRuling);
}

#[test]
fn a_member_who_helped_teach_either_course_is_never_drawn() {
    let device = Device::new(true);
    let (_, original) = device.courses();
    let helper = device.did(2);
    let copy = course(
        &device.people[LEO].sign,
        "copy",
        &[("a", COPY)],
        Some(&helper),
    );
    let id = device.report_of(&copy, &original, NOW).unwrap();
    device.act(SANA, &id, CaseAction::MoveOn, NOW + 1).unwrap();
    let order = device.case(SANA, &id).ask.unwrap().order;
    assert_eq!(order.len(), 4);
    assert!(!order.contains(&helper));
}

#[test]
fn an_appeal_needs_both_other_members_to_overturn() {
    for (votes, overturned) in [([true, true], true), ([true, false], false)] {
        let device = Device::new(true);
        let (copy, _) = device.courses();
        device.install(0, "copy", &copy.cid);
        let (id, drawn) = device.ruled([Finding::Copied; 3], NOW);
        let reason = "My 2019 notes have it.".into();
        device
            .act(LEO, &id, CaseAction::Appeal { reason }, NOW + 10)
            .unwrap();
        let reviewer = device.see(drawn[0], NOW + 11);
        assert_eq!(reviewer.stage, CaseStage::Appeal);
        assert!(!reviewer.can.contains(&CaseCan::Decide));
        assert!(device.stopped(0), "the ruling stands meanwhile");
        for (who, overturn) in drawn[3..].iter().zip(votes) {
            let action = CaseAction::Decide { overturn };
            device.act(*who, &id, action, NOW + 12).unwrap();
        }
        device.settle_all(NOW + 13);
        let leo = device.see(LEO, NOW + 14);
        assert_eq!(leo.appeal.unwrap().overturned, Some(overturned));
        assert!(!leo.can.contains(&CaseCan::Appeal), "one appeal only");
        assert_eq!(device.stopped(0), !overturned);
    }
}

#[test]
fn an_appeal_nobody_can_hear_leaves_the_ruling() {
    let device = Device::new(true);
    let (id, drawn) = device.ruled([Finding::Credit; 3], NOW);
    let late = NOW + 4 + DAY;
    assert!(!device.see(LEO, late).can.contains(&CaseCan::Appeal));
    let reason = "Please look again.".into();
    device
        .act(LEO, &id, CaseAction::Appeal { reason }, NOW + 10)
        .unwrap();
    device
        .act(drawn[4], &id, CaseAction::StepAside, NOW + 11)
        .unwrap();
    let leo = device.see(LEO, NOW + 12);
    assert_eq!(leo.stage, CaseStage::Ruled);
    let appeal = leo.appeal.unwrap();
    assert_eq!((appeal.overturned, appeal.panel.len()), (Some(false), 1));
}

#[test]
fn a_reviewer_lets_a_fixed_version_back() {
    let device = Device::new(true);
    let (copy, _) = device.courses();
    let fixed = course(
        &device.people[LEO].sign,
        "copy",
        &[("a", "<p>With thanks to Sana.</p>")],
        None,
    );
    let (id, drawn) = device.ruled([Finding::Copied; 3], NOW);
    device.install(0, "copy", &copy.cid);
    device.install(LEO, "copy", &copy.cid);
    assert!(!device.see(LEO, NOW + 5).can.contains(&CaseCan::Fix));
    device.install(LEO, "copy", &fixed.cid);
    device
        .act_with(LEO, &id, CaseAction::Fix, &fixed.evidence, NOW + 6)
        .unwrap();
    assert!(!device.see(LEO, NOW + 7).can.contains(&CaseCan::Fix));

    assert!(!device.see(drawn[3], NOW + 7).can.contains(&CaseCan::Check));
    let reviewer = device.see(drawn[0], NOW + 7);
    assert!(reviewer.can.contains(&CaseCan::Check));
    assert_eq!(
        reviewer.fixed_lessons[0].paragraphs,
        ["With thanks to Sana."]
    );
    // Even the new version stays out until someone has looked.
    device.install(0, "copy", &fixed.cid);
    device.visit(0, NOW + 8);
    assert!(device.stopped(0));
    let first = reviewer.fix_id.unwrap();
    let check = |fix_id: &str, ok| CaseAction::Check {
        fix_id: fix_id.to_owned(),
        ok,
    };
    device
        .act(drawn[0], &id, check(&first, false), NOW + 9)
        .unwrap();
    // The author tries again, this time without the lesson.
    let second = course(
        &device.people[LEO].sign,
        "copy",
        &[("c", "<p>My own words.</p>")],
        None,
    );
    device.install(LEO, "copy", &second.cid);
    device
        .act_with(LEO, &id, CaseAction::Fix, &second.evidence, NOW + 10)
        .unwrap();
    // A reviewer cannot settle it by judging the one from before.
    let stale = device.act(drawn[1], &id, check(&first, true), NOW + 11);
    assert_eq!(stale, Err(CouncilError::Closed));
    let reviewer = device.see(drawn[1], NOW + 11);
    assert!(reviewer.fixed_lessons.is_empty());
    assert_eq!(reviewer.removed_lessons, ["Lesson a"]);
    device.install(0, "copy", &second.cid);
    device
        .act(
            drawn[1],
            &id,
            check(&reviewer.fix_id.unwrap(), true),
            NOW + 12,
        )
        .unwrap();
    device.settle_all(NOW + 13);
    assert!(!device.stopped(0));
    assert_eq!(device.see(LEO, NOW + 14).fix_accepted, Some(true));
    // Neither the version ruled on nor the refused one comes back.
    for cid in [&copy.cid, &fixed.cid] {
        device.install(0, "copy", cid);
        assert!(device.stopped(0));
    }
}

#[test]
fn three_reports_turned_down_pause_reporting() {
    let device = Device::new(true);
    let (_, original) = device.courses();
    let mut now = NOW;
    let another = |n: usize| {
        let lessons = [("a", COPY)];
        course(
            &device.people[LEO].sign,
            &format!("copy-{n}"),
            &lessons,
            None,
        )
    };
    for n in 0..3 {
        let id = device.report_of(&another(n), &original, now).unwrap();
        device.act(SANA, &id, CaseAction::MoveOn, now + 1).unwrap();
        for did in device.case(SANA, &id).ask.unwrap().order.iter().take(3) {
            let who = (0..5).find(|who| device.did(*who) == *did).unwrap();
            device
                .review(who, &id, Finding::NotCopied, now + 2)
                .unwrap();
        }
        device.settle_all(now + 3);
        now += 100;
    }
    let paused = device.report_of(&another(3), &original, now);
    assert_eq!(paused, Err(CouncilError::Paused));
    device
        .report_of(&another(3), &original, NOW + 91 * DAY)
        .unwrap();
}

#[test]
fn a_report_must_cite_what_is_really_there() {
    let device = Device::new(true);
    let (copy, original) = device.courses();
    // Someone else's course cannot stand in for the reporter's own.
    assert!(device.report_of(&copy, &copy, NOW).is_err());
    // A paragraph past the end of the lesson.
    let short = course(
        &device.people[LEO].sign,
        "copy",
        &[("a", "<p>One.</p>")],
        None,
    );
    assert_eq!(
        device.report_of(&short, &original, NOW),
        Err(CouncilError::Invalid)
    );
    // Lessons that did not come with it.
    let mut empty = copy.clone();
    empty.evidence.truncate(1);
    assert_eq!(
        device.report_of(&empty, &original, NOW),
        Err(CouncilError::Invalid)
    );
}

#[test]
fn statements_from_the_wrong_person_or_out_of_turn_change_nothing() {
    let device = Device::new(true);
    let (id, drawn) = device.asked(NOW);
    device.settle_all(NOW + 3);
    let ask_id = device.case(SANA, &id).ask.unwrap().id;
    let seal = |who: usize, finding| {
        let did = device.did(who);
        entry::review_hash(&id, &ask_id, &did, finding, "Because.", "salt").unwrap()
    };
    let commit = |who, finding| CaseBody::Commit {
        ask_id: ask_id.clone(),
        hash: seal(who, finding),
    };
    // The authors do not review, and a spare member has no place yet.
    for who in [LEO, SANA, drawn[3]] {
        device
            .write(who, &id, commit(who, Finding::Copied), NOW + 4)
            .unwrap();
    }
    assert!(device.case(SANA, &id).ask.unwrap().reviews.is_empty());

    // A review that says something else than what was signed is not opened.
    let mut commits = Vec::new();
    for who in &drawn[..3] {
        commits.push(
            device
                .write(*who, &id, commit(*who, Finding::NotCopied), NOW + 5)
                .unwrap(),
        );
        device.visit(*who, NOW + 5);
    }
    device.settle_all(NOW + 6);
    let open = |finding| CaseBody::Open {
        commits: commits.clone(),
        finding,
        reason: "Because.".into(),
        salt: "salt".into(),
    };
    for who in &drawn[..2] {
        device
            .write(*who, &id, open(Finding::Copied), NOW + 7)
            .unwrap();
    }
    device.settle_all(NOW + 8);
    assert!(device.case(LEO, &id).ruling.is_none());
    for who in &drawn[..2] {
        device
            .write(*who, &id, open(Finding::NotCopied), NOW + 9)
            .unwrap();
        device.visit(*who, NOW + 9);
    }
    device.settle_all(NOW + 10);
    assert_eq!(
        device.case(LEO, &id).ruling.unwrap().finding,
        Finding::NotCopied
    );
}

#[test]
fn a_review_signed_after_reading_the_others_does_not_count() {
    let device = Device::new(true);
    let (id, drawn) = device.ruled([Finding::Copied, Finding::Copied, Finding::NotCopied], NOW);
    let before = device.case(LEO, &id).ruling.unwrap().reviewers;
    // The spare member stepped in with a review dated before the others.
    let ask_id = device.case(LEO, &id).ask.unwrap().id;
    let who = drawn[3];
    let hash = entry::review_hash(
        &id,
        &ask_id,
        &device.did(who),
        Finding::NotCopied,
        "No.",
        "s",
    );
    let hash = hash.unwrap();
    device
        .act(SANA, &id, CaseAction::MoveOn, NOW + 5)
        .unwrap_err();
    device.write(LEO, &id, CaseBody::MoveOn, NOW + 2).unwrap();
    device.visit(LEO, NOW + 6);
    device.visit(who, NOW + 6);
    let commit = device
        .write(who, &id, CaseBody::Commit { ask_id, hash }, NOW + 2)
        .unwrap();
    let reviews = device.case(who, &id).ask.unwrap().reviews;
    let mut commits: Vec<_> = reviews
        .iter()
        .filter(|r| {
            r.who != device.did(who) && r.opened.as_ref().unwrap().finding == Finding::NotCopied
        })
        .map(|r| r.id.clone())
        .collect();
    commits.push(commit);
    commits.push(
        reviews
            .iter()
            .find(|r| !commits.contains(&r.id))
            .unwrap()
            .id
            .clone(),
    );
    let open = CaseBody::Open {
        commits,
        finding: Finding::NotCopied,
        reason: "No.".into(),
        salt: "s".into(),
    };
    device.write(who, &id, open, NOW + 7).unwrap();
    device.settle_all(NOW + 8);
    let ruling = device.case(LEO, &id).ruling.unwrap();
    assert_eq!(
        (ruling.finding, ruling.reviewers),
        (Finding::Copied, before)
    );
}

#[test]
fn only_the_case_key_can_add_to_a_case_or_publish_it() {
    let device = Device::new(true);
    let id = device.report(NOW);
    let record = &records(device.conn(SANA), &device.council, &id).unwrap()[0];
    let network = super::super::network().unwrap();
    let conn = device.conn(NIA);
    let charter = super::super::Council::load(conn, &device.council)
        .unwrap()
        .charter;
    let check = |record: &CouncilRecord| record.verify(Some(&charter), network, NOW);
    assert!(check(record).is_ok());
    let mut moved = record.clone();
    moved.council_id = "other".into();
    assert!(check(&moved).is_err());
    let mut named = record.clone();
    named.actor_name = NameSnapshot::sanitized(Some("Sana"), None);
    assert!(check(&named).is_err());

    let stranger = CaseKey::parse(&"7".repeat(64)).unwrap();
    let body = Body::Reveal {
        key: stranger.to_hex(),
    };
    let own = CouncilRecord::sign_for_case(&stranger.signing(), &device.council, NOW, body);
    let own = own.unwrap();
    assert!(check(&own).is_ok());
    // When a council has no room left, no new case fits, published or not,
    // but one already here can still become public.
    let _ = super::super::ingest(conn, record, NOW);
    let fill = "INSERT INTO council_records (id, council_id, actor, at, record_json)
         SELECT 'full', ?1, 'case:full', 0, '\"' || hex(zeroblob(?2)) || '\"'";
    conn.execute(fill, params![device.council, MAX_COUNCIL_BYTES / 2])
        .unwrap();
    assert_eq!(
        super::super::ingest(conn, &own, NOW),
        Err(CouncilError::Full)
    );
    let key = key_of(device.conn(SANA), &id).unwrap().unwrap();
    let body = Body::Reveal { key: key.to_hex() };
    let known = CouncilRecord::sign_for_case(&key.signing(), &device.council, NOW, body);
    assert_eq!(super::super::ingest(conn, &known.unwrap(), NOW), Ok(true));
    let mut forged = own.clone();
    forged.actor = id.clone();
    assert!(check(&forged).is_err());
    // A person cannot speak as a case, nor a case as a person.
    let sealed = CouncilRecord::sign(
        &device.people[NIA].sign,
        &device.council,
        NameSnapshot::default(),
        NOW,
        record.body.clone(),
    );
    assert!(check(&sealed.unwrap()).is_err());
    let comment = Body::Comment {
        nonce: "n".into(),
        proposal_id: "p".into(),
        parent_id: None,
        body: "Hello".into(),
    };
    let comment = CouncilRecord::sign_for_case(&stranger.signing(), &device.council, NOW, comment);
    assert!(check(&comment.unwrap()).is_err());
}

#[test]
fn people_hear_about_what_a_report_needs_from_them_once() {
    let device = Device::new(true);
    let heard = |who: usize| -> i64 {
        device
            .conn(who)
            .query_row(
                "SELECT COUNT(*) FROM notifications WHERE kind = 'council_report'",
                [],
                |r| r.get(0),
            )
            .unwrap()
    };
    let (id, drawn) = device.asked(NOW);
    device.settle_all(NOW + 3);
    device.settle_all(NOW + 4);
    assert_eq!((heard(LEO), heard(NIA)), (1, 0));
    assert_eq!((heard(drawn[0]), heard(drawn[3])), (1, 0));
    assert_eq!(heard(SANA), 1);
    for who in &drawn[..3] {
        device.review(*who, &id, Finding::Copied, NOW + 5).unwrap();
    }
    device.settle_all(NOW + 6);
    device.settle_all(NOW + 7);
    assert_eq!(heard(LEO), 2);
}

#[test]
fn leaving_a_council_forgets_its_reports() {
    let device = Device::new(true);
    let (copy, _) = device.courses();
    device.install(0, "copy", &copy.cid);
    device.ruled([Finding::Copied; 3], NOW);
    assert!(device.stopped(0));
    super::super::forget(device.conn(0), &device.council).unwrap();
    assert!(!device.stopped(0));
    let left: i64 = device
        .conn(0)
        .query_row("SELECT COUNT(*) FROM council_cases", [], |r| r.get(0))
        .unwrap();
    assert_eq!(left, 0);
}

#[test]
fn a_spare_reviewer_cannot_turn_three_answers_into_a_ruling() {
    let device = Device::new(true);
    let findings = [Finding::Copied, Finding::Credit, Finding::NotCopied];
    let (id, drawn) = device.ruled(findings, NOW);
    let who = drawn[3];
    // Late enough for any member to step in.
    let late = NOW + DAY + 10;
    let ask = device.case(who, &id).ask.unwrap();
    let hash =
        entry::review_hash(&id, &ask.id, &device.did(who), Finding::Copied, "Yes.", "s").unwrap();
    let ask_id = ask.id.clone();
    let commit = device
        .write(who, &id, CaseBody::Commit { ask_id, hash }, late)
        .unwrap();
    let mut commits: Vec<_> = ask.reviews[..2].iter().map(|r| r.id.clone()).collect();
    commits.push(commit);
    let open = CaseBody::Open {
        commits,
        finding: Finding::Copied,
        reason: "Yes.".into(),
        salt: "s".into(),
    };
    device.write(who, &id, open, late + 1).unwrap();
    device.settle_all(late + 2);
    let leo = device.see(LEO, late + 3);
    assert_eq!((leo.stage, leo.split), (CaseStage::NoRuling, true));
    assert!(leo.ruling.is_none() && !leo.public);
}

#[test]
fn a_case_that_ran_out_stays_closed() {
    let device = Device::new(true);
    let (id, drawn) = device.asked(NOW);
    for who in &drawn[..3] {
        device.review(*who, &id, Finding::Copied, NOW + 3).unwrap();
        // Signed and closed the app before the others were done.
    }
    let mut open = device.see(drawn[2], NOW + 4);
    assert_eq!(open.stage, CaseStage::Opening);
    assert!(!open.can.contains(&CaseCan::MoveOn));
    // The other two come back after the day they had to open theirs.
    device.settle_all(NOW + DAY + 4);
    open = device.see(LEO, NOW + DAY + 5);
    assert_eq!((open.stage, open.split), (CaseStage::NoRuling, false));
    assert!(open.ruling.is_none());
}

/// Sign and open a review without the checks of the screens.
fn commit(device: &Device, id: &str, who: usize, finding: Finding, at: i64) -> String {
    let ask_id = device.case(who, id).ask.unwrap().id;
    let hash = entry::review_hash(id, &ask_id, &device.did(who), finding, "So.", "s").unwrap();
    device
        .write(who, id, CaseBody::Commit { ask_id, hash }, at)
        .unwrap()
}

fn open(finding: Finding, commits: &[&String]) -> CaseBody {
    CaseBody::Open {
        commits: commits.iter().map(|c| c.to_string()).collect(),
        finding,
        reason: "So.".into(),
        salt: "s".into(),
    }
}

#[test]
fn reviews_opened_against_different_panels_do_not_add_up() {
    let device = Device::new(true);
    let (id, drawn) = device.asked(NOW);
    device.settle_all(NOW + 3);
    let late = NOW + DAY + 10;
    let signed: Vec<_> = drawn[..4]
        .iter()
        .map(|who| {
            let commit = commit(&device, &id, *who, Finding::Copied, late);
            device.settle_all(late);
            commit
        })
        .collect();
    let [a, b, c, d] = &signed[..] else { panic!() };
    device
        .write(drawn[0], &id, open(Finding::Copied, &[a, b, c]), late + 1)
        .unwrap();
    device
        .write(drawn[1], &id, open(Finding::Copied, &[a, b, d]), late + 1)
        .unwrap();
    device.settle_all(late + 2);
    assert!(device.case(LEO, &id).ruling.is_none());
    // Nor does one dated before the reviews it names.
    device
        .write(drawn[2], &id, open(Finding::Copied, &[a, b, c]), late - 1)
        .unwrap();
    device.settle_all(late + 3);
    assert!(device.case(LEO, &id).ruling.is_none());
    assert!(!device.see(LEO, late + 3).public);
}

#[test]
fn a_place_counts_from_when_it_was_free() {
    let device = Device::new(true);
    let (id, drawn) = device.asked(NOW);
    device.settle_all(NOW + 3);
    // Neither an outsider nor the early review of a spare member moves things
    // along, even once someone ahead steps aside.
    commit(&device, &id, drawn[3], Finding::Copied, NOW + 4);
    device
        .act(drawn[0], &id, CaseAction::StepAside, NOW + 5)
        .unwrap();
    commit(&device, &id, drawn[0], Finding::Copied, NOW + 6);
    device.settle_all(NOW + 7);
    assert!(device.case(LEO, &id).ask.unwrap().reviews.is_empty());
    assert!(device
        .case(LEO, &id)
        .invited(&device.did(drawn[3]), NOW + 7));
}

#[test]
fn a_new_version_waits_for_its_lessons() {
    let device = Device::new(true);
    let (id, drawn) = device.ruled([Finding::Copied; 3], NOW);
    let lessons = [("a", "<p>With thanks to Sana.</p>")];
    let fixed = course(&device.people[LEO].sign, "copy", &lessons, None);
    let cite = |bytes: &[u8]| CaseBody::Evidence {
        data: evidence::pack(bytes).unwrap(),
    };
    let sent = CaseBody::Fixed {
        course_cid: fixed.cid.clone(),
    };
    device
        .write(LEO, &id, cite(&fixed.evidence[0]), NOW + 5)
        .unwrap();
    device.write(LEO, &id, sent, NOW + 5).unwrap();
    device.settle_all(NOW + 6);
    let reviewer = device.see(drawn[0], NOW + 7);
    assert!(reviewer.fix_id.is_none() && !reviewer.can.contains(&CaseCan::Check));
    device
        .write(LEO, &id, cite(&fixed.evidence[1]), NOW + 8)
        .unwrap();
    device.settle_all(NOW + 9);
    let reviewer = device.see(drawn[0], NOW + 10);
    assert!(reviewer.can.contains(&CaseCan::Check));
}

#[test]
fn every_device_keeps_the_same_statements() {
    let device = Device::new(true);
    let (id, drawn) = device.ruled([Finding::Copied; 3], NOW);
    let conn = device.conn(drawn[0]);
    let charter = super::super::Council::load(conn, &device.council)
        .unwrap()
        .charter;
    let key = key_of(conn, &id).unwrap().unwrap();
    // One member says far too much, and someone with no part in it speaks.
    let say = |who: usize, at| {
        let sign = &device.people[who].sign;
        let name = NameSnapshot::default();
        let entry = CaseEntry::sign(sign, &key, name, at, CaseBody::MoveOn).unwrap();
        key.seal(&device.council, &entry, &[]).unwrap()
    };
    let mut said: Vec<_> = (0..30).map(|n| say(drawn[4], NOW + 10 + n)).collect();
    said.push(say(NIA, NOW + 10));
    let now = NOW + 60;
    let ids = |who: usize| -> Vec<String> {
        let conn = device.conn(who);
        let held = entries(conn, &device.council, &id, &key).unwrap();
        held.into_iter().map(|(id, _)| id).collect()
    };
    for record in &said {
        let _ = super::super::ingest(device.conn(LEO), record, now);
    }
    for record in said.iter().rev() {
        let _ = super::super::ingest(device.conn(SANA), record, now);
    }
    assert_eq!(ids(LEO), ids(SANA));
    let mine = |who| {
        let case = entries(device.conn(who), &device.council, &id, &key).unwrap();
        let from = |did: String| case.iter().filter(|(_, e)| e.actor == did).count();
        (from(device.did(drawn[4])), from(device.did(NIA)))
    };
    assert_eq!(mine(LEO), (MAX_MEMBER_ENTRIES, 0));

    // The same goes for a device that gets the key after the statements.
    let held = records(device.conn(LEO), &device.council, &id).unwrap();
    let all = held.iter().chain(&said).filter_map(|record| {
        let (statement, entry) = key.open(record).ok()?;
        Some((record.id().unwrap(), statement, entry))
    });
    let all: Vec<_> = all.collect();
    let total = all.len();
    let kept = total - surplus(&charter, all).len();
    assert_eq!(kept, ids(LEO).len());
}

#[test]
fn a_clock_that_is_behind_does_not_lose_a_review() {
    let device = Device::new(true);
    let (id, drawn) = device.asked(NOW);
    for who in &drawn[..3] {
        // Two minutes before the request they answer.
        device.settle_all(NOW + 3);
        device
            .act(
                *who,
                &id,
                CaseAction::Review {
                    finding: Finding::Credit,
                    reason: "So.".into(),
                },
                NOW - 120,
            )
            .unwrap();
    }
    device.settle_all(NOW + 4);
    let ruling = device.case(LEO, &id).ruling.unwrap();
    assert_eq!((ruling.finding, ruling.agreed), (Finding::Credit, 3));
}
