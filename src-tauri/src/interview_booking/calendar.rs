//! Calendar files, both ways, on this device only.
//!
//! - Reading: the busy times of a calendar file the learner picks, within the
//!   window of the offered interview times. Only start and end times are
//!   read; titles, attendees and notes are never looked at, and nothing read
//!   is stored or sent.
//! - Writing: one booked interview as a calendar file the learner saves.
//!
//! Recurring events are expanded with their exceptions. All-day events,
//! transparent ("free") events and cancelled ones do not count as busy. An
//! event the file states in a way that cannot be read (an unknown time zone,
//! a broken rule) is skipped and counted, never guessed.

use std::collections::HashSet;

use chrono::{DateTime, Duration, NaiveDateTime, TimeZone, Utc};
use icalendar::{
    Calendar, CalendarDateTime, Component, DatePerhapsTime, Event, EventLike, Property, Tz,
};

use crate::domain::interview_booking::{BusyImport, BusyWindow};

/// The largest calendar file read.
pub const MAX_FILE_BYTES: usize = 5 * 1024 * 1024;
/// The longest window of offered times checked at once.
const MAX_WINDOW_DAYS: i64 = 92;
const MAX_WINDOWS: usize = 2000;
const MAX_OCCURRENCES: u16 = 1000;

fn utc_of(value: &DatePerhapsTime) -> Option<DateTime<Utc>> {
    match value {
        DatePerhapsTime::Date(_) => None,
        DatePerhapsTime::DateTime(CalendarDateTime::Utc(t)) => Some(*t),
        DatePerhapsTime::DateTime(CalendarDateTime::Floating(naive)) => local(naive),
        DatePerhapsTime::DateTime(CalendarDateTime::WithTimezone { date_time, tzid }) => tzid
            .parse::<chrono_tz::Tz>()
            .ok()
            .and_then(|tz| tz.from_local_datetime(date_time).earliest())
            .map(|t| t.with_timezone(&Utc)),
    }
}

fn local(naive: &NaiveDateTime) -> Option<DateTime<Utc>> {
    chrono::Local
        .from_local_datetime(naive)
        .earliest()
        .map(|t| t.with_timezone(&Utc))
}

/// An RFC 5545 duration (`P1DT2H`, `PT45M`, `P1W`), in whole seconds.
fn parse_duration(raw: &str) -> Option<Duration> {
    let raw = raw.trim();
    let (negative, rest) = match raw.strip_prefix('-') {
        Some(rest) => (true, rest),
        None => (false, raw.strip_prefix('+').unwrap_or(raw)),
    };
    let rest = rest.strip_prefix('P')?;
    let mut seconds: i64 = 0;
    let mut number = String::new();
    let mut in_time = false;
    for c in rest.chars() {
        match c {
            'T' => in_time = true,
            '0'..='9' => number.push(c),
            unit => {
                let n: i64 = number.parse().ok()?;
                number.clear();
                seconds += n * match (unit, in_time) {
                    ('W', false) => 7 * 86_400,
                    ('D', false) => 86_400,
                    ('H', true) => 3_600,
                    ('M', true) => 60,
                    ('S', true) => 1,
                    _ => return None,
                };
            }
        }
    }
    if !number.is_empty() {
        return None;
    }
    Some(Duration::seconds(if negative { -seconds } else { seconds }))
}

fn is_free(event: &Event) -> bool {
    let value = |key: &str| event.property_value(key).map(str::to_ascii_uppercase);
    value("TRANSP").as_deref() == Some("TRANSPARENT")
        || value("STATUS").as_deref() == Some("CANCELLED")
}

/// How long one occurrence lasts, or `None` when it takes no time.
fn length(event: &Event, start: DateTime<Utc>) -> Option<Duration> {
    let length = match event.get_end() {
        Some(end) => utc_of(&end)? - start,
        None => parse_duration(event.property_value("DURATION")?)?,
    };
    (length > Duration::zero()).then_some(length)
}

/// The busy times in `text` overlapping `from`..`to`.
pub fn busy_windows(
    text: &str,
    from: DateTime<Utc>,
    to: DateTime<Utc>,
) -> Result<BusyImport, String> {
    if text.len() > MAX_FILE_BYTES {
        return Err("too_large: the calendar file is larger than 5 MB".into());
    }
    if to <= from || to - from > Duration::days(MAX_WINDOW_DAYS) {
        return Err("the window of offered times is not usable".into());
    }
    if !text.trim_start().starts_with("BEGIN:VCALENDAR") {
        return Err("not_a_calendar: the file is not a calendar file".into());
    }
    let calendar: Calendar = text
        .parse()
        .map_err(|_| "not_a_calendar: the file is not a calendar file".to_string())?;
    let events: Vec<&Event> = calendar.events().collect();

    // An edited or cancelled instance of a recurring event replaces the
    // instance its RECURRENCE-ID names.
    let mut replaced: HashSet<(String, DateTime<Utc>)> = HashSet::new();
    for event in &events {
        if let (Some(uid), Some(id)) = (event.get_uid(), event.get_recurrence_id()) {
            if let Some(at) = utc_of(&id) {
                replaced.insert((uid.to_string(), at));
            }
        }
    }

    let mut windows = Vec::new();
    let mut skipped = 0u32;
    let overlaps = |start: DateTime<Utc>, end: DateTime<Utc>| start < to && end > from;
    for event in events {
        if is_free(event) {
            continue;
        }
        let Some(start) = event.get_start() else {
            skipped += 1;
            continue;
        };
        if matches!(start, DatePerhapsTime::Date(_)) {
            continue;
        }
        let Some(first) = utc_of(&start) else {
            skipped += 1;
            continue;
        };
        let Some(length) = length(event, first) else {
            continue;
        };
        if event.get_recurrence_id().is_some() || event.property_value("RRULE").is_none() {
            if overlaps(first, first + length) {
                windows.push((first, first + length));
            }
            continue;
        }
        let Ok(rules) = event.get_recurrence() else {
            skipped += 1;
            continue;
        };
        let uid = event.get_uid().unwrap_or_default().to_string();
        let occurrences = rules
            .after((from - length).with_timezone(&Tz::UTC))
            .before(to.with_timezone(&Tz::UTC))
            .all(MAX_OCCURRENCES);
        for occurrence in occurrences.dates {
            let at = occurrence.with_timezone(&Utc);
            if replaced.contains(&(uid.clone(), at)) {
                continue;
            }
            if overlaps(at, at + length) {
                windows.push((at, at + length));
            }
        }
    }
    windows.sort();
    windows.dedup();
    windows.truncate(MAX_WINDOWS);
    let stamp = |t: DateTime<Utc>| t.to_rfc3339_opts(chrono::SecondsFormat::Secs, true);
    Ok(BusyImport {
        windows: windows
            .into_iter()
            .map(|(start, end)| BusyWindow {
                starts_at: stamp(start),
                ends_at: stamp(end),
            })
            .collect(),
        skipped,
    })
}

/// What a saved interview says about itself. Nothing that identifies the
/// application or opens it: no token, no link.
pub struct SlotFile<'a> {
    pub uid: &'a str,
    pub summary: &'a str,
    pub description: &'a str,
    pub starts_at: DateTime<Utc>,
    pub ends_at: DateTime<Utc>,
    pub stamped_at: DateTime<Utc>,
}

/// One booked interview as a calendar file.
pub fn slot_ics(slot: &SlotFile<'_>) -> String {
    let event = Event::new()
        .uid(slot.uid)
        .summary(slot.summary)
        .description(slot.description)
        .starts(slot.starts_at)
        .ends(slot.ends_at)
        .timestamp(slot.stamped_at)
        .append_property(Property::new("TRANSP", "OPAQUE"))
        .done();
    let mut calendar = Calendar::new();
    calendar.push(event);
    calendar.done().to_string()
}
