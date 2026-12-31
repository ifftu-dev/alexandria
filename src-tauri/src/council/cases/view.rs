//! What the screens read about a case.

use rusqlite::Connection;

use super::super::Result;
use super::state::{Case, PANEL};
use super::text_lessons;
use super::{can, is_public, own_review};
use crate::domain::council_case::*;
use crate::domain::course_document::SignedCourseDocument;

/// Longest passage shown on the case page.
const MAX_PASSAGE_CHARS: usize = 1200;

fn course(document: &SignedCourseDocument, author: &str) -> CaseCourse {
    CaseCourse {
        id: document.course_id.clone(),
        title: document.title.clone(),
        author_id: author.to_owned(),
        published_at: document.updated_at,
    }
}

fn passage(lesson: &LessonText, paragraph: u32) -> String {
    let text = lesson
        .paragraphs
        .get(paragraph as usize)
        .map(String::as_str)
        .unwrap_or_default();
    match text.char_indices().nth(MAX_PASSAGE_CHARS) {
        Some((end, _)) => format!("{}…", &text[..end]),
        None => text.to_owned(),
    }
}

pub fn view(conn: &Connection, case: &Case, you: &str, now: i64) -> Result<CaseView> {
    let matches = case
        .report
        .matches
        .iter()
        .filter_map(|m| {
            let lesson = case.lesson(&case.course, &m.lesson_id)?;
            let source = case.lesson(&case.source, &m.source_lesson_id)?;
            Some(MatchView {
                text: passage(&lesson, m.paragraph),
                lesson: lesson.title,
                paragraph: m.paragraph + 1,
                source_text: passage(&source, m.source_paragraph),
                source_lesson: source.title,
                source_paragraph: m.source_paragraph + 1,
            })
        })
        .collect();
    let fix = case.fix();
    let (mut fixed_lessons, mut removed_lessons) = (Vec::new(), Vec::new());
    if let Some(fix) = fix {
        for old in text_lessons(&case.course).filter(|e| case.cited_lessons().contains(&e.id)) {
            match case.lesson(&fix.document, &old.id) {
                Some(lesson) => fixed_lessons.push(lesson),
                None => removed_lessons.push(old.title.clone()),
            }
        }
    }
    let appeal = case.appeal.as_ref().map(|appeal| AppealView {
        reason: appeal.reason.clone(),
        at: appeal.at,
        panel: appeal
            .panel
            .iter()
            .map(|did| AppealVote {
                person_id: did.clone(),
                signed: appeal.votes.contains_key(did),
            })
            .collect(),
        overturned: appeal.outcome(now),
    });
    let own_review = own_review(conn, &case.id)?;
    Ok(CaseView {
        id: case.id.clone(),
        stage: case.stage(now),
        deadline: case.deadline(now),
        created_at: case.at,
        public: is_public(conn, &case.id)?,
        course: course(&case.course, &case.report.author),
        source: course(&case.source, &case.reporter),
        matches,
        statement: case.report.statement.clone(),
        reply: case.reply.as_ref().map(|r| r.text.clone()),
        fix_id: fix.map(|f| f.id.clone()),
        fixed_at: fix.map(|f| f.at),
        reviews: reviews(case, now),
        own_review,
        ruling: case.ruling.as_ref().map(|r| RulingView {
            finding: r.finding,
            agreed: r.agreed as u32,
            at: r.at,
        }),
        split: case.split(),
        appeal,
        appeal_until: case.ruling.as_ref().map(|r| r.appeal_until),
        fix_accepted: fix.and_then(|f| f.accepted),
        fixed_lessons,
        removed_lessons,
        can: can(conn, case, you, now)?,
    })
}

/// The panel: those who signed, then those invited who have not. Reviews show
/// together, once the last of the three is signed.
fn reviews(case: &Case, now: i64) -> Vec<ReviewView> {
    let Some(ask) = &case.ask else {
        return Vec::new();
    };
    let panel = ask.panel();
    let all_in = panel.len() >= PANEL;
    let mut views: Vec<_> = panel
        .into_iter()
        .map(|r| {
            let opened = r.opened.as_ref().filter(|_| all_in);
            ReviewView {
                person_id: r.who.clone(),
                signed: true,
                finding: opened.map(|o| o.finding),
                reason: opened.map(|o| o.reason.clone()),
            }
        })
        .collect();
    if !all_in {
        views.extend(
            ask.order
                .iter()
                .filter(|did| case.invited(did, now))
                .map(|did| ReviewView {
                    person_id: did.clone(),
                    signed: false,
                    finding: None,
                    reason: None,
                }),
        );
    }
    views
}
