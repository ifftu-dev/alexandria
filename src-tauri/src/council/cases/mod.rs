//! Copying reports: an author shows where another course matches theirs, that
//! author replies, and three council members with no link to either decide.
//!
//! - A case is a chain of signed statements ([`entry`]), each encrypted with a
//!   key of its own and carried as an ordinary council record. Everyone passes
//!   them on; only the two authors, and from the reporter's request the five
//!   members, can read them. Upholding a report publishes its key.
//! - Reviewers sign a hash of their review first. The reviews open once three
//!   are signed, so nobody writes theirs after reading another's.
//! - What a case has come to is worked out from its statements alone
//!   ([`state`]), the same on every device.

mod entry;
mod evidence;
pub(crate) use evidence::paragraphs;
mod state;
mod view;

pub use entry::{CaseKey, MAX_MATCHES};
pub use evidence::{lesson, text_lessons};
pub use state::{reply_secs, Case};
pub use view::view;

use std::collections::{BTreeMap, BTreeSet};

use alexandria_verify::vc::sign::HybridSigningKey;
use rusqlite::{params, Connection, OptionalExtension};
use serde::{Deserialize, Serialize};
use x_wing::DecapsulationKey;

use super::{local_did, CouncilError, Result};
use crate::domain::council::*;
use crate::domain::council_case::*;
use crate::domain::people::own_snapshot;
use crate::notifications::{NewNotification, NotificationKind};

/// Limits on what a device keeps for people it cannot check: anyone can start
/// a case, and only those it concerns can read it.
const MAX_CASE_RECORDS: i64 = 128;
const MAX_CASE_BYTES: i64 = 8 * 1024 * 1024;
const MAX_COUNCIL_BYTES: i64 = 64 * 1024 * 1024;
/// Statements one person can add to one case: the authors bring evidence.
const MAX_AUTHOR_ENTRIES: usize = 48;
const MAX_MEMBER_ENTRIES: usize = 16;
/// This many reports found not copied within `PAUSE_SECS` pause reporting.
const MAX_REJECTED: usize = 3;
const PAUSE_SECS: i64 = 90 * 24 * 3600;

/// A review this device has signed and not opened yet.
#[derive(Serialize, Deserialize)]
struct SealedReview {
    #[serde(flatten)]
    review: OwnReview,
    salt: String,
}

fn key_of(conn: &Connection, case_id: &str) -> Result<Option<CaseKey>> {
    let key: Option<Option<String>> = conn
        .query_row(
            "SELECT case_key FROM council_cases WHERE case_id = ?1",
            [case_id],
            |r| r.get(0),
        )
        .optional()?;
    Ok(key.flatten().as_deref().and_then(CaseKey::parse))
}

fn is_public(conn: &Connection, case_id: &str) -> Result<bool> {
    Ok(conn.query_row(
        "SELECT EXISTS(SELECT 1 FROM council_cases WHERE case_id = ?1 AND public = 1)",
        [case_id],
        |r| r.get(0),
    )?)
}

fn records(conn: &Connection, council_id: &str, case_id: &str) -> Result<Vec<CouncilRecord>> {
    let mut stmt = conn.prepare(
        "SELECT record_json FROM council_records
          WHERE council_id = ?1 AND actor = ?2 ORDER BY at, id",
    )?;
    let records = stmt
        .query_map([council_id, case_id], |r| r.get::<_, String>(0))?
        .map(|json| Ok(serde_json::from_str(&json?)?))
        .collect();
    records
}

/// Keep a case's key. What arrived before it could not be checked, so it is
/// now, and whatever does not hold up is dropped: from here on, every stored
/// statement of a case this profile can read has been checked once.
fn learn_key(conn: &Connection, council_id: &str, case_id: &str, key: &CaseKey) -> Result<()> {
    if key_of(conn, case_id)?.is_some() {
        return Ok(());
    }
    let mut held = Vec::new();
    for record in records(conn, council_id, case_id)? {
        match key.check(&record) {
            Ok((id, entry)) => held.push((record.id()?, id, entry)),
            Err(_) => drop_record(conn, &record.id()?)?,
        }
    }
    let charter = super::Council::load(conn, council_id)?.charter;
    for surplus in surplus(&charter, held) {
        drop_record(conn, &surplus)?;
    }
    conn.execute(
        "UPDATE council_cases SET case_key = ?2 WHERE case_id = ?1",
        params![case_id, key.to_hex()],
    )?;
    Ok(())
}

fn drop_record(conn: &Connection, id: &str) -> Result<()> {
    conn.execute("DELETE FROM council_records WHERE id = ?1", [id])?;
    Ok(())
}

/// Which of these records, given with the id of the statement inside, a case
/// does not keep: a statement it has twice, one from someone with no part in
/// it, and all but the earliest few of each person. The same on every device,
/// whatever order they came in.
fn surplus(charter: &Charter, mut held: Vec<(String, String, CaseEntry)>) -> Vec<String> {
    held.sort_by(|a, b| (a.2.at, &a.1, &a.0).cmp(&(b.2.at, &b.1, &b.0)));
    let authors = held.iter().find_map(|(_, _, e)| match &e.body {
        CaseBody::Report { report } => Some([e.actor.clone(), report.author.clone()]),
        _ => None,
    });
    let mut seen = BTreeSet::new();
    let mut said: BTreeMap<String, usize> = BTreeMap::new();
    let mut surplus = Vec::new();
    for (record, id, entry) in held {
        let most = if charter.members.iter().any(|m| m.did == entry.actor) {
            MAX_MEMBER_ENTRIES
        } else if authors.as_ref().is_none_or(|a| a.contains(&entry.actor)) {
            MAX_AUTHOR_ENTRIES
        } else {
            0
        };
        let count = said.entry(entry.actor).or_default();
        if *count < most && seen.insert(id) {
            *count += 1;
        } else {
            surplus.push(record);
        }
    }
    surplus
}

/// Everything readable in a case, earliest first, each statement once.
fn entries(
    conn: &Connection,
    council_id: &str,
    case_id: &str,
    key: &CaseKey,
) -> Result<Vec<(String, CaseEntry)>> {
    let mut found = BTreeMap::new();
    for record in records(conn, council_id, case_id)? {
        if let Ok((id, entry)) = key.open(&record) {
            found.insert((entry.at, id), entry);
        }
    }
    Ok(found.into_iter().map(|((_, id), e)| (id, e)).collect())
}

/// Take in a record signed by a case key, once its signature is checked.
/// Returns whether to store it.
pub(super) fn admit(conn: &Connection, charter: &Charter, record: &CouncilRecord) -> Result<bool> {
    let (council_id, case_id) = (&record.council_id, &record.actor);
    let usage = |sql: &str, id: &str| -> Result<(i64, i64)> {
        Ok(conn.query_row(sql, [council_id, id], |r| Ok((r.get(0)?, r.get(1)?)))?)
    };
    let (count, bytes) = usage(
        "SELECT COUNT(*), COALESCE(SUM(length(record_json)), 0) FROM council_records
          WHERE council_id = ?1 AND actor = ?2",
        case_id,
    )?;
    let (_, all) = usage(
        "SELECT COUNT(*), COALESCE(SUM(length(record_json)), 0) FROM council_records
          WHERE council_id = ?1 AND actor GLOB ?2",
        "case:*",
    )?;
    let offers = match &record.body {
        Body::Reveal { key } => {
            if is_public(conn, case_id)? {
                return Ok(false);
            }
            // A case already held here can always become public; its key is
            // small. An unknown one has to fit like anything else.
            if count == 0 && all >= MAX_COUNCIL_BYTES {
                return Err(CouncilError::Full);
            }
            let key = CaseKey::parse(key).ok_or(CouncilError::BadRecord)?;
            conn.execute(
                "INSERT INTO council_cases (case_id, council_id, public) VALUES (?1, ?2, 1)
                 ON CONFLICT(case_id) DO UPDATE SET public = 1",
                params![case_id, council_id],
            )?;
            learn_key(conn, council_id, case_id, &key)?;
            return Ok(true);
        }
        Body::Sealed { keys, .. } => !keys.is_empty(),
        _ => return Err(CouncilError::BadRecord),
    };
    if count >= MAX_CASE_RECORDS || bytes >= MAX_CASE_BYTES || all >= MAX_COUNCIL_BYTES {
        return Err(CouncilError::Full);
    }
    if let Some(key) = key_of(conn, case_id)? {
        // Not `BadRecord`: a profile without the key must keep passing it on,
        // so the shared copy stays.
        let (id, entry) = key.check(record).map_err(|_| CouncilError::Invalid)?;
        let mut held = vec![(record.id()?, id, entry)];
        for known in records(conn, council_id, case_id)? {
            if let Ok((id, entry)) = key.open(&known) {
                if id == held[0].1 {
                    return Ok(false);
                }
                held.push((known.id()?, id, entry));
            }
        }
        let new = held[0].0.clone();
        let surplus = surplus(charter, held);
        if surplus.contains(&new) {
            return Err(CouncilError::Full);
        }
        for known in surplus {
            drop_record(conn, &known)?;
        }
    }
    conn.execute(
        "INSERT INTO council_cases (case_id, council_id, offers) VALUES (?1, ?2, ?3)
         ON CONFLICT(case_id) DO UPDATE SET offers = offers + excluded.offers",
        params![case_id, council_id, offers],
    )?;
    Ok(true)
}

/// One case, if this profile can read it and everything it cites is here.
pub fn load(
    conn: &Connection,
    charter: &Charter,
    council_id: &str,
    case_id: &str,
) -> Result<Option<Case>> {
    let Some(key) = key_of(conn, case_id)? else {
        return Ok(None);
    };
    Ok(Case::fold(
        charter,
        &entries(conn, council_id, case_id, &key)?,
    ))
}

/// Every case of a council this profile can read, newest first.
pub fn all(conn: &Connection, charter: &Charter, council_id: &str) -> Result<Vec<Case>> {
    let mut stmt = conn.prepare(
        "SELECT case_id FROM council_cases WHERE council_id = ?1 AND case_key IS NOT NULL",
    )?;
    let ids = stmt
        .query_map([council_id], |r| r.get(0))?
        .collect::<rusqlite::Result<Vec<String>>>()?;
    let mut cases = Vec::new();
    for id in ids {
        cases.extend(load(conn, charter, council_id, &id)?);
    }
    cases.sort_by(|a, b| b.at.cmp(&a.at).then_with(|| a.id.cmp(&b.id)));
    Ok(cases)
}

/// The version of a course this profile last published or received.
fn published(conn: &Connection, course_id: &str) -> Result<Option<String>> {
    Ok(conn
        .query_row(
            "SELECT content_cid FROM courses WHERE id = ?1 AND status = 'published'",
            [course_id],
            |r| r.get(0),
        )
        .optional()?
        .flatten())
}

/// What `you` can do in a case now.
pub fn can(conn: &Connection, case: &Case, you: &str, now: i64) -> Result<Vec<CaseCan>> {
    let version = published(conn, &case.course.course_id)?;
    Ok(case.can(you, version.as_deref(), now))
}

/// The members' long-form DIDs, from the charter record they all signed.
fn member_documents(conn: &Connection, council_id: &str) -> Result<Vec<String>> {
    let json: String = conn
        .query_row(
            "SELECT record_json FROM council_records
              WHERE council_id = ?1 AND id GLOB 'c*' LIMIT 1",
            [council_id],
            |r| r.get(0),
        )
        .optional()?
        .ok_or(CouncilError::NotFound)?;
    match serde_json::from_str::<CouncilRecord>(&json)?.body {
        Body::Charter { documents, .. } => Ok(documents),
        _ => Err(CouncilError::NotFound),
    }
}

/// Signs this person's statements into one case.
struct Writer<'a> {
    conn: &'a Connection,
    sign: &'a HybridSigningKey,
    council_id: &'a str,
    key: CaseKey,
    now: i64,
}

impl Writer<'_> {
    fn add(&self, body: CaseBody) -> Result<String> {
        self.add_for(body, &[])
    }

    /// Add a statement and let these people read the case from here on.
    fn add_for(&self, body: CaseBody, documents: &[String]) -> Result<String> {
        let name = own_snapshot(self.conn);
        let entry = CaseEntry::sign(self.sign, &self.key, name, self.now, body)?;
        self.store(&entry, documents)?;
        entry.id()
    }

    fn store(&self, entry: &CaseEntry, documents: &[String]) -> Result<()> {
        let record = self.key.seal(self.council_id, entry, documents)?;
        super::ingest(self.conn, &record, self.now).map(|_| ())
    }

    fn cite(&self, evidence: &[Vec<u8>]) -> Result<()> {
        for bytes in evidence {
            self.add(CaseBody::Evidence {
                data: evidence::pack(bytes)?,
            })?;
        }
        Ok(())
    }
}

/// A new report as the form sends it, with the bytes of what it cites.
pub struct NewReport {
    pub course_cid: String,
    pub source_cid: String,
    pub matches: Vec<Match>,
    pub statement: String,
    /// Both course documents, and every lesson with a cited paragraph.
    pub evidence: Vec<Vec<u8>>,
}

/// Until when this person may not report, if three reports were turned down.
pub fn paused_until(cases: &[Case], you: &str, now: i64) -> Option<i64> {
    let mut rejected: Vec<_> = cases
        .iter()
        .filter(|c| c.reporter == you)
        .filter_map(|c| c.ruling.as_ref())
        .filter(|r| r.finding == Finding::NotCopied)
        .map(|r| r.at + PAUSE_SECS)
        .filter(|until| *until > now)
        .collect();
    rejected.sort_unstable();
    let nth = rejected.len().checked_sub(MAX_REJECTED)?;
    rejected.get(nth).copied()
}

/// Whether a case still needs something from someone.
pub fn is_open(case: &Case, now: i64) -> bool {
    match case.stage(now) {
        CaseStage::Withdrawn | CaseStage::NoRuling => false,
        CaseStage::Ruled => case.standing() == Some(Finding::Copied) && !case.cleared(),
        _ => true,
    }
}

/// Sign a report and send it to the other author, in private.
pub fn report(
    conn: &Connection,
    sign: &HybridSigningKey,
    council_id: &str,
    new: NewReport,
    now: i64,
) -> Result<String> {
    let charter = super::Council::load(conn, council_id)?.charter;
    let you = sign.short_did().as_str();
    let author = new
        .evidence
        .iter()
        .find(|bytes| blake3::hash(bytes).to_hex().as_str() == new.course_cid)
        .and_then(|bytes| evidence::document(bytes))
        .ok_or(CouncilError::Invalid)?;
    let (Some(author_did), Some(author_document)) = (author.author_did, author.author_did_document)
    else {
        return Err(CouncilError::Invalid);
    };
    let cases = all(conn, &charter, council_id)?;
    if paused_until(&cases, you, now).is_some() {
        return Err(CouncilError::Paused);
    }
    if cases
        .iter()
        .any(|c| c.reporter == you && c.course.course_id == author.course_id && is_open(c, now))
    {
        return Err(CouncilError::AlreadyReported);
    }
    let nonce = entry::nonce();
    let report = Report {
        council_id: council_id.to_owned(),
        author: author_did.as_str().to_owned(),
        course_cid: new.course_cid,
        source_cid: new.source_cid,
        matches: new.matches,
        statement: new.statement.trim().to_owned(),
        draw_hash: entry::draw_hash(&entry::draw(sign, &nonce)?),
        nonce,
    };
    let (key, first) = entry::start(sign, own_snapshot(conn), now, report)?;
    let id = key.case_id();
    conn.execute(
        "INSERT INTO council_cases (case_id, council_id, case_key) VALUES (?1, ?2, ?3)",
        params![id, council_id, key.to_hex()],
    )?;
    let writer = Writer {
        conn,
        sign,
        council_id,
        key,
        now,
    };
    writer.store(&first, &[author_document])?;
    writer.cite(&new.evidence)?;
    // The case only exists if every device will read it the same way.
    load(conn, &charter, council_id, &id)?.ok_or(CouncilError::Invalid)?;
    Ok(id)
}

/// Do one thing in a case. `evidence` is the new version's document and
/// lessons, for [`CaseAction::Fix`].
pub fn act(
    conn: &Connection,
    sign: &HybridSigningKey,
    council_id: &str,
    case_id: &str,
    action: CaseAction,
    evidence: &[Vec<u8>],
    now: i64,
) -> Result<()> {
    let charter = super::Council::load(conn, council_id)?.charter;
    let key = key_of(conn, case_id)?.ok_or(CouncilError::NotFound)?;
    let case = load(conn, &charter, council_id, case_id)?.ok_or(CouncilError::NotFound)?;
    let now = case.after_all(now);
    let you = sign.short_did().as_str();
    let can = can(conn, &case, you, now)?;
    let need = |what: CaseCan| {
        if can.contains(&what) {
            Ok(())
        } else {
            Err(CouncilError::Closed)
        }
    };
    let writer = Writer {
        conn,
        sign,
        council_id,
        key,
        now,
    };
    let said = |text: String| text.trim().to_owned();
    match action {
        CaseAction::Reply { text } => {
            need(CaseCan::Reply)?;
            writer.add(CaseBody::Reply { text: said(text) })?;
        }
        CaseAction::Fix => {
            need(CaseCan::Fix)?;
            let course_cid =
                published(conn, &case.course.course_id)?.ok_or(CouncilError::Invalid)?;
            let new: Vec<_> = evidence
                .iter()
                .filter(|b| {
                    !case
                        .evidence
                        .contains_key(blake3::hash(b).to_hex().as_str())
                })
                .cloned()
                .collect();
            writer.cite(&new)?;
            let id = writer.add(CaseBody::Fixed { course_cid })?;
            let case = load(conn, &charter, council_id, case_id)?.ok_or(CouncilError::Invalid)?;
            if case.fixes.iter().all(|f| f.id != id) {
                return Err(CouncilError::Invalid);
            }
        }
        CaseAction::Withdraw => {
            need(CaseCan::Withdraw)?;
            writer.add(CaseBody::Withdraw)?;
        }
        CaseAction::Ask => {
            need(CaseCan::Ask)?;
            ask(&writer, &case)?;
        }
        CaseAction::MoveOn => {
            need(CaseCan::MoveOn)?;
            if case.ask.is_none() {
                ask(&writer, &case)?;
            } else {
                writer.add(CaseBody::MoveOn)?;
            }
        }
        CaseAction::StepAside => {
            need(CaseCan::StepAside)?;
            writer.add(CaseBody::StepAside)?;
        }
        CaseAction::Review { finding, reason } => {
            need(CaseCan::Review)?;
            let ask_id = case.ask.as_ref().ok_or(CouncilError::Closed)?.id.clone();
            let sealed = SealedReview {
                review: OwnReview {
                    finding,
                    reason: said(reason),
                },
                salt: entry::nonce(),
            };
            let OwnReview { reason, .. } = &sealed.review;
            if !super::record::text(reason, entry::MAX_STATEMENT_CHARS) {
                return Err(CouncilError::Invalid);
            }
            let hash = entry::review_hash(case_id, &ask_id, you, finding, reason, &sealed.salt)?;
            conn.execute(
                "UPDATE council_cases SET review_json = ?2 WHERE case_id = ?1",
                params![case_id, serde_json::to_string(&sealed)?],
            )?;
            writer.add(CaseBody::Commit { ask_id, hash })?;
        }
        CaseAction::Appeal { reason } => {
            need(CaseCan::Appeal)?;
            writer.add(CaseBody::Appeal {
                reason: said(reason),
            })?;
        }
        CaseAction::Decide { overturn } => {
            need(CaseCan::Decide)?;
            writer.add(CaseBody::Decide { overturn })?;
        }
        CaseAction::Check { fix_id, ok } => {
            need(CaseCan::Check)?;
            // The author may have sent another version meanwhile.
            if case.fix().is_none_or(|fix| fix.id != fix_id) {
                return Err(CouncilError::Closed);
            }
            writer.add(CaseBody::Check { fix_id, ok })?;
        }
    }
    Ok(())
}

/// Hand the case to the five members and reveal the draw.
fn ask(writer: &Writer<'_>, case: &Case) -> Result<()> {
    let body = CaseBody::Ask {
        response_id: case.responses.first().map(|r| r.id.clone()),
        draw: entry::draw(writer.sign, &case.report.nonce)?,
    };
    let documents = member_documents(writer.conn, writer.council_id)?;
    writer.add_for(body, &documents).map(|_| ())
}

/// Whether [`attend`] has something to do that needs this person's keys.
pub fn needs_keys(conn: &Connection, now: i64) -> Result<bool> {
    let untried: bool = conn.query_row(
        "SELECT EXISTS(SELECT 1 FROM council_cases WHERE case_key IS NULL AND offers > tried)",
        [],
        |r| r.get(0),
    )?;
    if untried {
        return Ok(true);
    }
    for (council_id, case_id) in with_own_review(conn)? {
        if ready_to_open(conn, &council_id, &case_id, &local_did(conn), now)?.is_some() {
            return Ok(true);
        }
    }
    Ok(false)
}

fn with_own_review(conn: &Connection) -> Result<Vec<(String, String)>> {
    let mut stmt = conn.prepare(
        "SELECT council_id, case_id FROM council_cases
          WHERE review_json IS NOT NULL AND case_key IS NOT NULL",
    )?;
    let found = stmt
        .query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?
        .collect::<rusqlite::Result<_>>()?;
    Ok(found)
}

/// The three signed reviews, once they are all in and this person's is among
/// them and still sealed, with the time to open it at.
fn ready_to_open(
    conn: &Connection,
    council_id: &str,
    case_id: &str,
    you: &str,
    now: i64,
) -> Result<Option<(i64, Vec<String>)>> {
    let charter = super::Council::load(conn, council_id)?.charter;
    Ok(load(conn, &charter, council_id, case_id)?.and_then(|case| {
        let now = case.after_all(now);
        Some((now, case.ask.as_ref()?.to_open(you, now)?))
    }))
}

/// This device's part in its cases: read the ones it was given a key to, open
/// its own review once all three are signed, publish what was upheld, and say
/// when something needs an answer. Returns whether anything changed.
pub fn attend(
    conn: &Connection,
    sign: &HybridSigningKey,
    open: Option<&DecapsulationKey>,
    now: i64,
) -> Result<bool> {
    let mut changed = match open {
        Some(open) => take_keys(conn, open)?,
        None => false,
    };
    let you = sign.short_did().as_str();
    for (council_id, case_id) in with_own_review(conn)? {
        let Some((at, commits)) = ready_to_open(conn, &council_id, &case_id, you, now)? else {
            continue;
        };
        let json: String = conn.query_row(
            "SELECT review_json FROM council_cases WHERE case_id = ?1",
            [&case_id],
            |r| r.get(0),
        )?;
        let SealedReview { review, salt } = serde_json::from_str(&json)?;
        Writer {
            conn,
            sign,
            council_id: &council_id,
            key: key_of(conn, &case_id)?.ok_or(CouncilError::NotFound)?,
            now: at,
        }
        .add(CaseBody::Open {
            commits,
            finding: review.finding,
            reason: review.reason,
            salt,
        })?;
        changed = true;
    }
    for council_id in super::council_ids(conn)? {
        let charter = super::Council::load(conn, &council_id)?.charter;
        for case in all(conn, &charter, &council_id)? {
            changed |= publish_upheld(conn, &council_id, &case, now)?;
            tell(conn, &case, you, now)?;
        }
    }
    Ok(changed)
}

fn take_keys(conn: &Connection, open: &DecapsulationKey) -> Result<bool> {
    let mut stmt = conn.prepare(
        "SELECT council_id, case_id FROM council_cases WHERE case_key IS NULL AND offers > tried",
    )?;
    let waiting = stmt
        .query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?
        .collect::<rusqlite::Result<Vec<(String, String)>>>()?;
    let mut found = false;
    for (council_id, case_id) in waiting {
        let key = records(conn, &council_id, &case_id)?
            .iter()
            .filter_map(|record| match &record.body {
                Body::Sealed { keys, .. } => Some(keys),
                _ => None,
            })
            .flatten()
            .find_map(|wrapped| CaseKey::unwrap(wrapped, open, &case_id));
        if let Some(key) = &key {
            learn_key(conn, &council_id, &case_id, key)?;
            found = true;
        }
        conn.execute(
            "UPDATE council_cases SET tried = offers WHERE case_id = ?1",
            [&case_id],
        )?;
    }
    Ok(found)
}

/// A report the council upheld is public. Whoever sees that first gives out
/// the key; it is the same key from anyone.
fn publish_upheld(conn: &Connection, council_id: &str, case: &Case, now: i64) -> Result<bool> {
    let upheld = case
        .ruling
        .as_ref()
        .is_some_and(|r| r.finding != Finding::NotCopied);
    if !upheld || is_public(conn, &case.id)? {
        return Ok(false);
    }
    let key = key_of(conn, &case.id)?.ok_or(CouncilError::NotFound)?;
    let body = Body::Reveal { key: key.to_hex() };
    let record = CouncilRecord::sign_for_case(&key.signing(), council_id, now, body)?;
    super::ingest(conn, &record, now)
}

/// Notify this person of what a case newly needs from them.
fn tell(conn: &Connection, case: &Case, you: &str, now: i64) -> Result<()> {
    let asks = can(conn, case, you, now)?.into_iter().find(|can| {
        matches!(
            can,
            CaseCan::Reply | CaseCan::Ask | CaseCan::Review | CaseCan::Decide | CaseCan::Check
        )
    });
    // The author hears of a ruling too, which may ask nothing of them.
    let ruled = case.ruling.is_some() && you == case.report.author;
    let what = match asks {
        Some(can) => serde_json::to_string(&can)?,
        None if ruled => "ruled".to_owned(),
        None => return Ok(()),
    };
    let round = case.fixes.len();
    crate::notifications::queue(
        conn,
        &NewNotification::new(NotificationKind::CouncilReport, "", "")
            .route(format!("/community/reports/{}", case.id))
            .dedupe(format!("council_report:{}:{what}:{round}", case.id)),
    )
    .map_err(|e| CouncilError::Storage(e.to_string()))
}

/// This reader's own review while it is sealed.
fn own_review(conn: &Connection, case_id: &str) -> Result<Option<OwnReview>> {
    let json: Option<Option<String>> = conn
        .query_row(
            "SELECT review_json FROM council_cases WHERE case_id = ?1",
            [case_id],
            |r| r.get(0),
        )
        .optional()?;
    Ok(json
        .flatten()
        .map(|json| serde_json::from_str::<SealedReview>(&json))
        .transpose()?
        .map(|sealed| sealed.review))
}

#[cfg(test)]
mod tests;
