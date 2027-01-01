//! A case worked out from its statements. Always computed as a whole, so the
//! order they arrive in does not matter, and nobody has to announce a result:
//! two opened reviews that agree are the ruling.

use std::collections::{BTreeMap, BTreeSet};

use super::entry::{draw_hash, draw_place, review_hash};
use super::evidence;
use crate::domain::council::Charter;
use crate::domain::council_case::*;
use crate::domain::course_document::SignedCourseDocument;
use crate::domain::people::NameSnapshot;

/// Reviewers of one report.
pub const PANEL: usize = 3;
/// Reviews that make a ruling.
const MAJORITY: usize = 2;
/// Members who hear an appeal. Both must agree to overturn.
const APPEAL_PANEL: usize = 2;

const HOUR: i64 = 3600;
const DAY: i64 = 24 * HOUR;

/// How long the author has to reply to a report.
pub fn reply_secs(charter: &Charter) -> i64 {
    if charter.short {
        HOUR
    } else {
        14 * DAY
    }
}

/// How long after a ruling the author can appeal.
fn appeal_secs(charter: &Charter) -> i64 {
    if charter.short {
        DAY
    } else {
        14 * DAY
    }
}

pub struct Case {
    pub id: String,
    pub report: Report,
    pub reporter: String,
    pub at: i64,
    pub names: BTreeMap<String, NameSnapshot>,
    pub course: SignedCourseDocument,
    pub source: SignedCourseDocument,
    pub evidence: BTreeMap<String, Vec<u8>>,
    pub reply: Option<Response>,
    pub responses: Vec<Response>,
    pub fixes: Vec<Fix>,
    pub ask: Option<Ask>,
    pub ruling: Option<Ruling>,
    pub appeal: Option<Appeal>,
    short: bool,
    reply_until: i64,
    review_secs: i64,
    withdrawn: bool,
    moves: Vec<i64>,
    /// Members who stepped aside, and when.
    aside: BTreeMap<String, i64>,
    /// When the last statement was signed.
    latest: i64,
}

pub struct Response {
    pub id: String,
    pub text: String,
}

/// A new version the author published, and what a reviewer said of it.
pub struct Fix {
    pub id: String,
    cid: String,
    pub at: i64,
    pub document: SignedCourseDocument,
    pub accepted: Option<bool>,
}

/// The reporter's request, and the reviews that answer it.
pub struct Ask {
    pub id: String,
    /// Members with no link to either author, in the order drawn.
    pub order: Vec<String>,
    /// Signed reviews, earliest first. The first three are the panel.
    pub reviews: Vec<Review>,
    split: bool,
    /// When members past the first three may take a free place.
    opens_to_all: i64,
    ends: i64,
}

pub struct Review {
    pub id: String,
    pub who: String,
    pub at: i64,
    pub opened: Option<Opened>,
}

pub struct Opened {
    pub finding: Finding,
    pub reason: String,
    at: i64,
    commits: BTreeSet<String>,
}

pub struct Ruling {
    pub finding: Finding,
    pub at: i64,
    pub agreed: usize,
    pub reviewers: Vec<String>,
    pub appeal_until: i64,
}

pub struct Appeal {
    pub reason: String,
    pub at: i64,
    /// Members who did not review it.
    pub panel: Vec<String>,
    pub votes: BTreeMap<String, bool>,
    ends: i64,
}

type Entry = (String, CaseEntry);

impl Case {
    /// `entries` are verified and sorted by time, then id. `None` until the
    /// report and everything it cites are here and hold up.
    pub fn fold(charter: &Charter, entries: &[Entry]) -> Option<Self> {
        let (at, id, reporter, report) = entries.iter().find_map(|(_, e)| match &e.body {
            CaseBody::Report { report } => {
                Some((e.at, e.case_id.clone(), e.actor.clone(), report.clone()))
            }
            _ => None,
        })?;
        let from = |who: &str| -> Vec<&Entry> {
            let who = who.to_owned();
            entries.iter().filter(|(_, e)| e.actor == who).collect()
        };
        let evidence: BTreeMap<String, Vec<u8>> = entries
            .iter()
            .filter(|(_, e)| e.actor == reporter || e.actor == report.author)
            .filter_map(|(_, e)| match &e.body {
                CaseBody::Evidence { data } => evidence::unpack(data),
                _ => None,
            })
            .collect();
        let document = |cid: &str, author: &str| {
            evidence::document(evidence.get(cid)?).filter(|d| {
                d.author_did
                    .as_ref()
                    .is_some_and(|did| did.as_str() == author)
            })
        };
        let course = document(&report.course_cid, &report.author)?;
        let source = document(&report.source_cid, &reporter)?;

        let mut case = Self {
            names: names(entries, [&course, &source]),
            reply_until: at + reply_secs(charter),
            review_secs: charter.voting_secs,
            short: charter.short,
            moves: Vec::new(),
            aside: BTreeMap::new(),
            latest: entries.last().map_or(at, |(_, e)| e.at),
            withdrawn: from(&reporter)
                .iter()
                .any(|(_, e)| e.body == CaseBody::Withdraw),
            id,
            report,
            reporter,
            at,
            course,
            source,
            evidence,
            reply: None,
            responses: Vec::new(),
            fixes: Vec::new(),
            ask: None,
            ruling: None,
            appeal: None,
        };
        let cited = case.report.matches.iter().all(|m| {
            let has = |document, lesson: &str, paragraph: u32| {
                case.lesson(document, lesson)
                    .is_some_and(|l| l.paragraphs.len() > paragraph as usize)
            };
            has(&case.course, &m.lesson_id, m.paragraph)
                && has(&case.source, &m.source_lesson_id, m.source_paragraph)
        });
        if !cited {
            return None;
        }
        for (_, entry) in entries {
            let who = &entry.actor;
            let member = charter.members.iter().any(|m| m.did == *who) && !case.linked(who);
            match entry.body {
                CaseBody::MoveOn
                    if case.short
                        && (member || *who == case.reporter || *who == case.report.author) =>
                {
                    case.moves.push(entry.at);
                }
                CaseBody::StepAside if member => {
                    case.aside.entry(who.clone()).or_insert(entry.at);
                }
                _ => {}
            }
        }

        for (id, entry) in from(&case.report.author) {
            let response = |text: &str| Response {
                id: id.clone(),
                text: text.to_owned(),
            };
            match &entry.body {
                CaseBody::Reply { text } => {
                    case.responses.push(response(text));
                    case.reply.get_or_insert_with(|| response(text));
                }
                CaseBody::Fixed { course_cid } if *course_cid != case.report.course_cid => {
                    let document = case
                        .evidence
                        .get(course_cid)
                        .and_then(|bytes| evidence::document(bytes))
                        .filter(|d| {
                            d.course_id == case.course.course_id
                                && d.author_did == case.course.author_did
                        })
                        // Nobody can judge a version before its lessons arrive.
                        .filter(|d| {
                            case.cited_lessons().iter().all(|id| {
                                case.lesson(d, id).is_some()
                                    || evidence::text_lessons(d).all(|e| e.id != **id)
                            })
                        });
                    if let Some(document) = document {
                        case.responses.push(response(""));
                        case.fixes.push(Fix {
                            id: id.clone(),
                            cid: course_cid.clone(),
                            at: entry.at,
                            document,
                            accepted: None,
                        });
                    }
                }
                _ => {}
            }
        }
        let mut asks: Vec<_> = from(&case.reporter)
            .into_iter()
            .filter_map(|entry| case.asked(charter, entry, entries))
            .collect();
        // Only a reporter who signs two requests has a choice here. The one
        // already ruled on stands.
        let ruled = asks.iter().position(|ask| ask.ruling(charter).is_some());
        if !asks.is_empty() {
            case.ask = Some(asks.swap_remove(ruled.unwrap_or(0)));
        }
        case.ruling = case.ask.as_ref().and_then(|ask| ask.ruling(charter));
        case.appeal = case.appealed(entries);
        case.checked(entries);
        Some(case)
    }

    /// The first wait ending at or after `from`: by itself after `secs`, or
    /// because someone moved on.
    fn wait_from(&self, from: i64, secs: i64) -> i64 {
        let moved = self.moves.iter().copied().filter(|at| *at >= from).min();
        moved.map_or(from + secs, |at| at.min(from + secs))
    }

    fn asked(&self, charter: &Charter, (id, entry): &Entry, entries: &[Entry]) -> Option<Ask> {
        let CaseBody::Ask { response_id, draw } = &entry.body else {
            return None;
        };
        let answered = match response_id {
            Some(id) => self.responses.iter().any(|r| r.id == *id),
            None => self.short || entry.at >= self.reply_until,
        };
        if !answered || draw_hash(draw) != self.report.draw_hash {
            return None;
        }
        let mut order: Vec<_> = charter
            .members
            .iter()
            .map(|m| m.did.clone())
            .filter(|did| !self.linked(did))
            .collect();
        order.sort_by_cached_key(|did| draw_place(&self.id, draw, response_id.as_deref(), did));

        let opens_to_all = self.wait_from(entry.at, self.review_secs);
        let closes = self.wait_from(opens_to_all + 1, self.review_secs);
        let mut reviews: Vec<Review> = Vec::new();
        for (commit_id, commit) in entries {
            let CaseBody::Commit { ask_id, hash } = &commit.body else {
                continue;
            };
            let invited = order
                .iter()
                .position(|did| *did == commit.actor)
                .is_some_and(|place| {
                    place < self.places(&order, place, commit.at) || commit.at >= opens_to_all
                });
            let aside = self.aside.get(&commit.actor);
            if ask_id != id
                || !invited
                || aside.is_some_and(|at| *at <= commit.at)
                || !(entry.at..closes).contains(&commit.at)
                || reviews.iter().any(|r| r.who == commit.actor)
            {
                continue;
            }
            reviews.push(Review {
                id: commit_id.clone(),
                who: commit.actor.clone(),
                at: commit.at,
                opened: entries.iter().find_map(|(_, open)| match &open.body {
                    CaseBody::Open {
                        commits,
                        finding,
                        reason,
                        salt,
                    } if open.actor == commit.actor
                        && review_hash(&self.id, id, &open.actor, *finding, reason, salt)
                            .is_ok_and(|h| h == *hash) =>
                    {
                        Some(Opened {
                            finding: *finding,
                            reason: reason.clone(),
                            at: open.at,
                            commits: commits.iter().cloned().collect(),
                        })
                    }
                    _ => None,
                }),
            });
        }
        // Once three are signed only the reviewers' own apps are awaited, which
        // nobody can move on from. A case that ran out stays closed.
        let ends = reviews
            .get(PANEL - 1)
            .map_or(closes, |last| last.at + self.review_secs);
        // An opening has to name three signed reviews, its own among them.
        let signed: BTreeMap<_, _> = reviews.iter().map(|r| (r.id.clone(), r.at)).collect();
        for review in &mut reviews {
            review.opened = review.opened.take().filter(|o| {
                o.at < ends
                    && o.commits.len() == PANEL
                    && o.commits.contains(&review.id)
                    && o.commits
                        .iter()
                        .all(|id| signed.get(id).is_some_and(|at| *at <= o.at))
            });
        }
        let mut ask = Ask {
            id: id.clone(),
            order,
            reviews,
            split: false,
            opens_to_all,
            ends,
        };
        let answers = ask.answers();
        ask.split = answers.len() == PANEL && majority(&answers).is_none();
        Some(ask)
    }

    /// How many of the drawn members may review from the start, seen from
    /// `place`: three, and one more for each person ahead who had stepped aside.
    fn places(&self, order: &[String], place: usize, now: i64) -> usize {
        let left = |did: &&String| self.aside.get(*did).is_some_and(|at| *at <= now);
        PANEL + order[..place].iter().filter(left).count()
    }

    /// Whether someone wrote or helped teach one of the two courses.
    fn linked(&self, did: &str) -> bool {
        did == self.reporter
            || did == self.report.author
            || [&self.course, &self.source]
                .iter()
                .any(|d| d.teaching_roster.iter().any(|member| member.did == did))
    }

    fn appealed(&self, entries: &[Entry]) -> Option<Appeal> {
        let (ask, ruling) = (self.ask.as_ref()?, self.ruling.as_ref()?);
        if ruling.finding == Finding::NotCopied {
            return None;
        }
        let (reason, at) = entries.iter().find_map(|(_, e)| match &e.body {
            CaseBody::Appeal { reason }
                if e.actor == self.report.author
                    && (ruling.at..ruling.appeal_until).contains(&e.at) =>
            {
                Some((reason.clone(), e.at))
            }
            _ => None,
        })?;
        let ends = self.wait_from(at, self.review_secs);
        let mut votes = BTreeMap::new();
        for (_, entry) in entries {
            if let CaseBody::Decide { overturn } = entry.body {
                let who = &entry.actor;
                if ask.order.contains(who)
                    && !ruling.reviewers.contains(who)
                    && self.aside.get(who).is_none_or(|aside| *aside > entry.at)
                    && (at..=ends).contains(&entry.at)
                {
                    votes.entry(who.clone()).or_insert(overturn);
                }
            }
        }
        // Whoever stepped aside is out, unless they had decided by then.
        let panel: Vec<_> = ask
            .order
            .iter()
            .filter(|did| {
                !ruling.reviewers.contains(did)
                    && (!self.aside.contains_key(*did) || votes.contains_key(*did))
            })
            .cloned()
            .collect();
        Some(Appeal {
            reason,
            at,
            panel,
            votes,
            ends,
        })
    }

    fn checked(&mut self, entries: &[Entry]) {
        let Some(ruling) = &self.ruling else { return };
        for fix in &mut self.fixes {
            fix.accepted = entries.iter().find_map(|(_, e)| match &e.body {
                CaseBody::Check { fix_id, ok }
                    if *fix_id == fix.id
                        && e.at >= ruling.at
                        && ruling.reviewers.contains(&e.actor) =>
                {
                    Some(*ok)
                }
                _ => None,
            });
        }
    }

    /// The reported lessons, each once.
    pub fn cited_lessons(&self) -> BTreeSet<&String> {
        self.report.matches.iter().map(|m| &m.lesson_id).collect()
    }

    /// The text of a cited lesson, if this case holds it.
    pub fn lesson(&self, document: &SignedCourseDocument, id: &str) -> Option<LessonText> {
        let element = evidence::text_lessons(document).find(|e| e.id == id)?;
        let bytes = self.evidence.get(element.content_hash.as_ref()?)?;
        Some(evidence::lesson(element, bytes))
    }

    /// The council's answer as it stands, if there is one.
    pub fn standing(&self) -> Option<Finding> {
        let overturned = self.appeal.as_ref().is_some_and(Appeal::overturned);
        self.ruling
            .as_ref()
            .filter(|_| !overturned)
            .map(|r| r.finding)
    }

    /// Whether a reviewer accepted a later version.
    pub fn cleared(&self) -> bool {
        self.fixes.iter().any(|f| f.accepted == Some(true))
    }

    /// The new version that matters: the accepted one, or else the last.
    pub fn fix(&self) -> Option<&Fix> {
        let accepted = self.fixes.iter().find(|f| f.accepted == Some(true));
        accepted.or(self.fixes.last())
    }

    /// The versions of the course a ruling keeps out of search. `None` stands
    /// for all of them. Once one is accepted, the earlier ones stay out.
    pub fn stopped(&self) -> Vec<Option<&str>> {
        if self.standing() != Some(Finding::Copied) {
            return Vec::new();
        }
        if !self.cleared() {
            return vec![None];
        }
        let refused = self.fixes.iter().filter(|f| f.accepted != Some(true));
        std::iter::once(self.report.course_cid.as_str())
            .chain(refused.map(|f| f.cid.as_str()))
            .map(Some)
            .collect()
    }

    /// `now`, unless this device's clock is behind the last statement. What it
    /// signs next must not be dated before what it answers.
    pub fn after_all(&self, now: i64) -> i64 {
        now.max(self.latest)
    }

    pub fn stage(&self, now: i64) -> CaseStage {
        if self.ruling.is_some() {
            return match &self.appeal {
                Some(appeal) if appeal.outcome(now).is_none() => CaseStage::Appeal,
                _ => CaseStage::Ruled,
            };
        }
        let Some(ask) = &self.ask else {
            return if self.withdrawn {
                CaseStage::Withdrawn
            } else {
                CaseStage::Reply
            };
        };
        let willing = |did: &&String| {
            !self.aside.contains_key(*did) || ask.reviews.iter().any(|r| r.who == **did)
        };
        if ask.split || now >= ask.ends || ask.order.iter().filter(willing).count() < PANEL {
            CaseStage::NoRuling
        } else if ask.reviews.len() >= PANEL {
            CaseStage::Opening
        } else {
            CaseStage::Review
        }
    }

    pub fn split(&self) -> bool {
        self.ask.as_ref().is_some_and(|ask| ask.split)
    }

    pub fn deadline(&self, now: i64) -> Option<i64> {
        let ask = self.ask.as_ref();
        match self.stage(now) {
            CaseStage::Reply => Some(self.reply_until),
            CaseStage::Review => ask.map(|a| {
                if now < a.opens_to_all {
                    a.opens_to_all
                } else {
                    a.ends
                }
            }),
            CaseStage::Opening => ask.map(|a| a.ends),
            CaseStage::Appeal => self.appeal.as_ref().map(|a| a.ends),
            CaseStage::Ruled | CaseStage::NoRuling | CaseStage::Withdrawn => None,
        }
    }

    /// Whether this member has a place on the panel now.
    pub fn invited(&self, did: &str, now: i64) -> bool {
        self.ask.as_ref().is_some_and(|ask| {
            ask.order
                .iter()
                .position(|d| d == did)
                .is_some_and(|place| {
                    place < self.places(&ask.order, place, now) || now >= ask.opens_to_all
                })
                && !self.aside.contains_key(did)
                && ask.reviews.iter().all(|r| r.who != did)
        })
    }

    /// What `you` can do now. `published` is the version of the reported
    /// course on this device, which matters to its author.
    pub fn can(&self, you: &str, published: Option<&str>, now: i64) -> Vec<CaseCan> {
        let stage = self.stage(now);
        let author = you == self.report.author;
        let reporter = you == self.reporter;
        let member = self
            .ask
            .as_ref()
            .is_some_and(|ask| ask.order.iter().any(|did| did == you));
        let upheld = stage == CaseStage::Ruled && self.standing() == Some(Finding::Copied);
        let mut can = Vec::new();
        let mut allow = |yes: bool, what: CaseCan| {
            if yes {
                can.push(what);
            }
        };
        let replying = stage == CaseStage::Reply;
        let ready = !self.responses.is_empty() || now >= self.reply_until;
        allow(replying && author && self.reply.is_none(), CaseCan::Reply);
        let newer = published.is_some_and(|cid| {
            cid != self.report.course_cid && self.fixes.iter().all(|f| f.cid != cid)
        });
        allow(
            author && newer && (replying || (upheld && !self.cleared())),
            CaseCan::Fix,
        );
        allow(replying && reporter && ready, CaseCan::Ask);
        allow(replying && reporter, CaseCan::Withdraw);
        let review = stage == CaseStage::Review && self.invited(you, now);
        allow(review, CaseCan::Review);
        let hearing = stage == CaseStage::Appeal
            && self
                .appeal
                .as_ref()
                .is_some_and(|a| a.panel.iter().any(|d| d == you) && !a.votes.contains_key(you));
        allow(hearing, CaseCan::Decide);
        allow(review || hearing, CaseCan::StepAside);
        let appealable = self.ruling.as_ref().is_some_and(|r| {
            r.finding != Finding::NotCopied && (r.at..r.appeal_until).contains(&now)
        });
        allow(
            author && appealable && self.appeal.is_none(),
            CaseCan::Appeal,
        );
        let checks = self
            .ruling
            .as_ref()
            .is_some_and(|r| r.reviewers.iter().any(|did| did == you));
        let waiting = self.fix().is_some_and(|f| f.accepted.is_none());
        allow(upheld && checks && waiting, CaseCan::Check);
        let waits = match stage {
            CaseStage::Reply => reporter && !ready,
            CaseStage::Review | CaseStage::Appeal => author || reporter || member,
            _ => false,
        };
        allow(self.short && waits, CaseCan::MoveOn);
        can
    }
}

impl Ask {
    /// The reviews that count, three once enough are signed. Every opened
    /// review names the three signed ones it was opened against, and the first
    /// set two reviewers opened is final: a review signed after reading those
    /// changes nothing. Until then, the first three signed.
    pub fn panel(&self) -> Vec<&Review> {
        let mut named: BTreeMap<&BTreeSet<String>, Vec<i64>> = BTreeMap::new();
        for opened in self.reviews.iter().filter_map(|r| r.opened.as_ref()) {
            named.entry(&opened.commits).or_default().push(opened.at);
        }
        let first = named
            .into_iter()
            .filter_map(|(commits, mut at)| {
                at.sort_unstable();
                let panel: Vec<_> = self
                    .reviews
                    .iter()
                    .filter(|r| commits.contains(&r.id))
                    .collect();
                Some((*at.get(MAJORITY - 1)?, panel))
            })
            .min_by_key(|(at, _)| *at);
        match first {
            Some((_, panel)) => panel,
            None => self.reviews.iter().take(PANEL).collect(),
        }
    }

    /// What the panel's reviews say: only those opened against each other.
    fn answers(&self) -> Vec<&Opened> {
        let panel = self.panel();
        let ids: BTreeSet<_> = panel.iter().map(|r| r.id.clone()).collect();
        let opened = panel.into_iter().filter_map(|r| r.opened.as_ref());
        opened.filter(|o| o.commits == ids).collect()
    }

    /// The reviews `you` open yours against, if it is time to.
    pub fn to_open(&self, you: &str, now: i64) -> Option<Vec<String>> {
        let panel = self.panel();
        let mine = panel.iter().any(|r| r.who == you && r.opened.is_none());
        // A clock that is behind must not sign an opening dated before the last
        // review it opens against.
        let signed = panel.len() == PANEL && panel.iter().all(|r| r.at <= now);
        (mine && signed && now < self.ends).then(|| panel.iter().map(|r| r.id.clone()).collect())
    }

    /// The ruling two agreeing reviewers opened.
    fn ruling(&self, charter: &Charter) -> Option<Ruling> {
        let answers = self.answers();
        let (finding, at) = majority(&answers)?;
        Some(Ruling {
            finding,
            at,
            agreed: answers.iter().filter(|o| o.finding == finding).count(),
            reviewers: self.panel().iter().map(|r| r.who.clone()).collect(),
            appeal_until: at + appeal_secs(charter),
        })
    }
}

/// What two of these reviews agree on, and when the second was opened.
fn majority(answers: &[&Opened]) -> Option<(Finding, i64)> {
    let mut opened = answers.to_vec();
    opened.sort_by_key(|o| (o.at, o.finding));
    let mut seen: BTreeMap<Finding, usize> = BTreeMap::new();
    opened.into_iter().find_map(|o| {
        let count = seen.entry(o.finding).or_default();
        *count += 1;
        (*count == MAJORITY).then_some((o.finding, o.at))
    })
}

impl Appeal {
    fn overturned(&self) -> bool {
        self.votes.len() == APPEAL_PANEL && self.votes.values().all(|overturn| *overturn)
    }

    /// Whether the ruling was overturned; `None` while they decide.
    pub fn outcome(&self, now: i64) -> Option<bool> {
        if self.overturned() {
            return Some(true);
        }
        let kept = self.votes.values().any(|overturn| !overturn);
        (kept || self.panel.len() < APPEAL_PANEL || now >= self.ends).then_some(false)
    }
}

/// Names from the two courses, then the ones people signed here themselves.
fn names(
    entries: &[Entry],
    documents: [&SignedCourseDocument; 2],
) -> BTreeMap<String, NameSnapshot> {
    let mut names: BTreeMap<_, _> = documents
        .iter()
        .filter_map(|document| {
            let did = document.author_did.as_ref()?.as_str();
            let member = document.teaching_roster.iter().find(|m| m.did == did)?;
            let name =
                NameSnapshot::sanitized(member.display_name.as_deref(), member.username.as_deref());
            Some((did.to_owned(), name))
        })
        .collect();
    for (_, entry) in entries {
        if !entry.actor_name.is_empty() {
            names.insert(entry.actor.clone(), entry.actor_name.clone());
        }
    }
    names
}
