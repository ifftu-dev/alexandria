//! Online status ("presence dots"): whether someone has Alexandria on screen
//! now, and how their last seen shows once they leave.
//!
//! Each person's own device decides what leaves it. [`effective_policy`]
//! turns their choices (or, for a supervised account, the rules its
//! guardians set) into a [`Policy`]: who the status goes to ([`Reach`]) and
//! how precise the last seen may be. [`status_now`] builds the one message
//! that policy allows. A last seen travels as the bucket the format shows at
//! that moment ([`Seen`]): minutes ago, today, this week, recently, or the
//! exact minute. Nothing in it is more precise than what the viewer's app
//! shows, and the sender works it out again on every send as it ages.
//!
//! - **Channels.** "People I share with" travels only on channels that are
//!   already scoped to those people: each classroom's meta topic under its
//!   group key, and each guardian link under its link key. "Everyone" also
//!   goes out on the network's presence topic. See [`service`].
//! - **Receiving.** [`store`] keeps the newest status per DID, refuses stale,
//!   replayed and too-frequent messages, and drops a last seen that could
//!   not have come from a real sender.
//! - **Viewing.** [`view`] turns a stored row into what the viewer may see
//!   now. A bucket that ages without a newer status only coarsens: minutes
//!   become today, then this week, then nothing. Hiding one's own last seen
//!   hides everyone else's too.

pub mod service;
pub mod store;

use serde::{Deserialize, Serialize};

/// Seconds an "Open now" heartbeat counts for after it was sent. A device
/// that stops sending (closed, crashed, offline) drops to its last seen
/// within this long; one that leaves normally says so at once.
pub const OPEN_TTL_SECS: i64 = 120;
/// How often an open device repeats that it is open.
pub const HEARTBEAT_SECS: i64 = 45;
/// How often a running device that is not on screen repeats its last seen,
/// so people who come online later learn it.
pub const AWAY_REPEAT_SECS: i64 = 600;
/// How far a status's send time may be from the receiver's clock.
pub const MAX_SKEW_SECS: i64 = 300;
/// The fewest seconds between two statuses kept from one person, unless the
/// state changed.
pub const MIN_GAP_SECS: i64 = 5;
/// Largest status payload accepted, including an attached DID document.
pub const MAX_STATUS_BYTES: usize = 16 * 1024;

const MINUTE: i64 = 60;
const HOUR: i64 = 60 * MINUTE;
const DAY: i64 = 24 * HOUR;

/// Who sees my dot.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Audience {
    Everyone,
    Shared,
    Nobody,
}

impl Audience {
    pub fn parse(value: &str) -> Self {
        match value {
            "everyone" => Self::Everyone,
            "nobody" => Self::Nobody,
            _ => Self::Shared,
        }
    }
}

/// How a last seen shows: the precision the person allows.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LastSeen {
    /// One "Seen recently" for under a day.
    Recently,
    /// 5-minute steps under an hour, then today or this week.
    Roughly,
    /// The time, then the date, for up to 30 days.
    Exact,
}

impl LastSeen {
    pub fn parse(value: &str) -> Option<Self> {
        match value {
            "recently" => Some(Self::Recently),
            "roughly" => Some(Self::Roughly),
            "exact" => Some(Self::Exact),
            _ => None,
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Recently => "recently",
            Self::Roughly => "roughly",
            Self::Exact => "exact",
        }
    }
}

/// Who sees a supervised learner's dot, as their guardian set it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ChildAudience {
    Nobody,
    Guardian,
    Shared,
}

impl ChildAudience {
    pub fn parse(value: &str) -> Option<Self> {
        match value {
            "nobody" => Some(Self::Nobody),
            "guardian" => Some(Self::Guardian),
            "shared" => Some(Self::Shared),
            _ => None,
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Nobody => "nobody",
            Self::Guardian => "guardian",
            Self::Shared => "shared",
        }
    }
}

/// How a supervised learner's last seen shows, as their guardian set it.
/// Ordered from least to most precise.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ChildLastSeen {
    Hidden,
    Recently,
    Roughly,
    Exact,
}

impl ChildLastSeen {
    pub fn parse(value: &str) -> Option<Self> {
        match value {
            "hidden" => Some(Self::Hidden),
            "recently" => Some(Self::Recently),
            "roughly" => Some(Self::Roughly),
            "exact" => Some(Self::Exact),
            _ => None,
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Hidden => "hidden",
            Self::Recently => "recently",
            Self::Roughly => "roughly",
            Self::Exact => "exact",
        }
    }

    fn format(self) -> Option<LastSeen> {
        match self {
            Self::Hidden => None,
            Self::Recently => Some(LastSeen::Recently),
            Self::Roughly => Some(LastSeen::Roughly),
            Self::Exact => Some(LastSeen::Exact),
        }
    }
}

/// What a guardian chose for one supervised learner.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct ChildRules {
    pub audience: ChildAudience,
    pub last_seen: ChildLastSeen,
}

impl Default for ChildRules {
    /// The recommended choices, which hold until a guardian picks: only the
    /// guardians see the learner's dot, and no last seen.
    fn default() -> Self {
        Self {
            audience: ChildAudience::Guardian,
            last_seen: ChildLastSeen::Hidden,
        }
    }
}

/// With more than one guardian, the narrowest of their choices holds.
pub fn narrowest(rules: &[ChildRules]) -> ChildRules {
    rules
        .iter()
        .copied()
        .reduce(|a, b| ChildRules {
            audience: a.audience.min(b.audience),
            last_seen: a.last_seen.min(b.last_seen),
        })
        .unwrap_or_default()
}

/// A person's own choices.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct OwnChoices {
    pub audience: Audience,
    pub last_seen: LastSeen,
    pub hide_last_seen: bool,
}

impl Default for OwnChoices {
    fn default() -> Self {
        Self {
            audience: Audience::Shared,
            last_seen: LastSeen::Roughly,
            hide_last_seen: false,
        }
    }
}

/// Who a device sends its status to.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Reach {
    /// The presence topic, plus guardian links.
    Everyone,
    /// Classrooms (under their group keys) and guardian links.
    Shared,
    /// Only the learner's own guardians.
    Guardians,
    /// Nobody: nothing is sent.
    Nobody,
}

/// What this device may send, and how precisely.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub struct Policy {
    pub reach: Reach,
    /// `None` hides the last seen: only "Open now" is sent.
    pub last_seen: Option<LastSeen>,
}

/// The policy this device sends under. A supervised learner's own choices
/// count for nothing: their guardians' narrowest rules decide, and the
/// recommended rules hold until a guardian picks.
pub fn effective_policy(own: OwnChoices, supervised: bool, rules: &[ChildRules]) -> Policy {
    if supervised {
        let rules = narrowest(rules);
        let reach = match rules.audience {
            ChildAudience::Shared => Reach::Shared,
            ChildAudience::Guardian => Reach::Guardians,
            ChildAudience::Nobody => Reach::Nobody,
        };
        return Policy {
            reach,
            last_seen: rules.last_seen.format(),
        };
    }
    Policy {
        reach: match own.audience {
            Audience::Everyone => Reach::Everyone,
            Audience::Shared => Reach::Shared,
            Audience::Nobody => Reach::Nobody,
        },
        last_seen: (!own.hide_last_seen).then_some(own.last_seen),
    }
}

/// The end of the calendar day holding `at`, in the sender's zone
/// (`utc_offset` seconds east of UTC), rounded down to a whole UTC hour.
fn day_ends(at: i64, utc_offset: i64) -> i64 {
    let local = at + utc_offset;
    floor(local - local.rem_euclid(DAY) + DAY - utc_offset, HOUR)
}

/// The end of the calendar week (Monday to Sunday) holding `at`, in the
/// sender's zone, rounded down to a whole UTC hour.
fn week_ends(at: i64, utc_offset: i64) -> i64 {
    let day = (at + utc_offset).div_euclid(DAY);
    // 1970-01-01 was a Thursday: three days after a Monday.
    let monday = day - (day + 3).rem_euclid(7);
    floor((monday + 7) * DAY - utc_offset, HOUR)
}

fn floor(at: i64, step: i64) -> i64 {
    at - at.rem_euclid(step)
}

/// A last seen as it travels: only the bucket the format shows when it is
/// sent. Ends are whole UTC hours, so they tell when the bucket stops
/// showing and nothing about when the person left inside it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "bucket", rename_all = "snake_case", deny_unknown_fields)]
pub enum Seen {
    /// Roughly, within the hour: `ago` minutes before `sent_at`, a step of 5
    /// from 5 to 55. The ends let a receiver carry it on to today and this
    /// week when no newer status comes.
    Minutes {
        ago: i64,
        day_ends: i64,
        week_ends: i64,
    },
    /// Roughly: earlier on the sender's current day.
    Today { day_ends: i64, week_ends: i64 },
    /// Roughly: earlier in the sender's current week.
    ThisWeek { week_ends: i64 },
    /// Recently: within the last day.
    Recently,
    /// Exact: the minute, for up to 30 days.
    Exact { at: i64 },
}

impl Seen {
    /// What `format` shows of someone who left at `left`, sent at `now` from
    /// a device `utc_offset` seconds east of UTC. `None` once the format
    /// shows nothing.
    pub fn at_send(format: LastSeen, left: i64, now: i64, utc_offset: i64) -> Option<Self> {
        let left = left.min(now);
        match format {
            LastSeen::Recently => (now - left < DAY).then_some(Self::Recently),
            LastSeen::Exact => {
                let at = floor(left, MINUTE);
                (now - at < EXACT_WINDOW).then_some(Self::Exact { at })
            }
            LastSeen::Roughly => {
                // Everything below depends only on the 5-minute step the
                // person left in, never on when inside it.
                let step = floor(left, ROUGH_STEP);
                let day_ends = day_ends(step, utc_offset);
                let week_ends = week_ends(step, utc_offset);
                let age = now - step;
                if age < HOUR {
                    Some(Self::Minutes {
                        ago: minutes(age),
                        day_ends,
                        week_ends,
                    })
                } else if now < day_ends {
                    Some(Self::Today {
                        day_ends,
                        week_ends,
                    })
                } else if now < week_ends {
                    Some(Self::ThisWeek { week_ends })
                } else {
                    None
                }
            }
        }
    }

    /// Whether a received bucket could have come from [`Seen::at_send`] at
    /// `sent_at`. Anything else is dropped.
    pub fn plausible(self, sent_at: i64) -> bool {
        let week = |week: i64| week % HOUR == 0 && week <= sent_at + 7 * DAY;
        let ends = |day: i64, ends_week: i64| {
            day % HOUR == 0 && day <= ends_week && day <= sent_at + DAY && week(ends_week)
        };
        match self {
            Self::Minutes {
                ago,
                day_ends,
                week_ends,
            } => (5..=55).contains(&ago) && ago % 5 == 0 && ends(day_ends, week_ends),
            Self::Today {
                day_ends,
                week_ends,
            } => sent_at < day_ends && ends(day_ends, week_ends),
            Self::ThisWeek { week_ends } => sent_at < week_ends && week(week_ends),
            Self::Recently => true,
            Self::Exact { at } => at % MINUTE == 0 && at <= sent_at && sent_at - at < EXACT_WINDOW,
        }
    }

    /// What a bucket received at `sent_at` shows at `now`, with no newer
    /// status since. Buckets only ever coarsen or drop as they age: minutes
    /// count up from the lowest age the bucket allows, then become today,
    /// this week, and nothing at the ends the sender gave.
    pub fn shown(self, sent_at: i64, now: i64) -> Option<Shown> {
        let since = (now - sent_at).max(0);
        match self {
            Self::Minutes {
                ago,
                day_ends,
                week_ends,
            } => {
                // "5" also stands for the first five minutes.
                let least = if ago == 5 { 0 } else { ago * MINUTE } + since;
                if least < HOUR {
                    Some(Shown::Minutes {
                        minutes: minutes(least),
                    })
                } else {
                    Self::Today {
                        day_ends,
                        week_ends,
                    }
                    .shown(sent_at, now)
                }
            }
            Self::Today {
                day_ends,
                week_ends,
            } => {
                if now < day_ends {
                    Some(Shown::Today)
                } else {
                    Self::ThisWeek { week_ends }.shown(sent_at, now)
                }
            }
            Self::ThisWeek { week_ends } => (now < week_ends).then_some(Shown::ThisWeek),
            Self::Recently => (since < DAY).then_some(Shown::Recently),
            Self::Exact { at } => (now - at < EXACT_WINDOW).then_some(Shown::Exact { at }),
        }
    }
}

/// Roughly's steps: 5 minutes.
const ROUGH_STEP: i64 = 5 * MINUTE;
/// How long an exact last seen shows.
const EXACT_WINDOW: i64 = 30 * DAY;

/// `age` seconds as Roughly's minutes: 5-minute steps, never under 5.
fn minutes(age: i64) -> i64 {
    (age / ROUGH_STEP * 5).max(5)
}

/// How the last seen shows if "Open now" stops without a goodbye: the last
/// heartbeat counts as the time the person left.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "format", rename_all = "snake_case", deny_unknown_fields)]
pub enum Lapse {
    Recently,
    /// The ends of the sender's day and week at the heartbeat.
    Roughly {
        day_ends: i64,
        week_ends: i64,
    },
    Exact,
}

impl Lapse {
    fn at_send(format: LastSeen, now: i64, utc_offset: i64) -> Self {
        match format {
            LastSeen::Recently => Self::Recently,
            LastSeen::Exact => Self::Exact,
            LastSeen::Roughly => {
                let left = floor(now, ROUGH_STEP);
                Self::Roughly {
                    day_ends: day_ends(left, utc_offset),
                    week_ends: week_ends(left, utc_offset),
                }
            }
        }
    }

    /// The last seen this lapse stands for, with the heartbeat sent at
    /// `sent_at` as the time the person left.
    pub fn seen(self, sent_at: i64) -> Seen {
        match self {
            Self::Recently => Seen::Recently,
            Self::Exact => Seen::Exact {
                at: floor(sent_at, MINUTE),
            },
            Self::Roughly {
                day_ends,
                week_ends,
            } => Seen::Minutes {
                ago: 5,
                day_ends,
                week_ends,
            },
        }
    }

    pub fn plausible(self, sent_at: i64) -> bool {
        self.seen(sent_at).plausible(sent_at)
    }
}

/// What a status says.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum State {
    /// Alexandria is on screen. `lapse` is how the last seen shows if the
    /// heartbeats stop without a goodbye; `None` shows no last seen.
    Open { lapse: Option<Lapse> },
    /// Left. `seen` is `None` when the last seen is hidden or the format
    /// shows nothing any longer.
    Away { seen: Option<Seen> },
    /// Forget my status: I chose Nobody, or left the channel's people.
    Withdrawn,
}

/// One status message. The channel it arrives on says who sent it; `did`
/// must match that sender.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Status {
    pub v: u8,
    pub did: String,
    /// Unix seconds when it was sent. Newer replaces older; never the reverse.
    pub sent_at: i64,
    pub state: State,
}

pub const STATUS_VERSION: u8 = 2;

/// The status this device sends now under `policy`: open while on screen,
/// otherwise away with what the format shows now of `left_at`. `utc_offset`
/// is this device's zone, in seconds east of UTC, for today and this week.
/// `None` when the policy reaches nobody.
pub fn status_now(
    policy: Policy,
    did: &str,
    now: i64,
    utc_offset: i64,
    on_screen: bool,
    left_at: i64,
) -> Option<Status> {
    if policy.reach == Reach::Nobody {
        return None;
    }
    let state = if on_screen {
        State::Open {
            lapse: policy
                .last_seen
                .map(|format| Lapse::at_send(format, now, utc_offset)),
        }
    } else {
        State::Away {
            seen: policy
                .last_seen
                .and_then(|format| Seen::at_send(format, left_at, now, utc_offset)),
        }
    };
    Some(Status {
        v: STATUS_VERSION,
        did: did.to_string(),
        sent_at: now,
        state,
    })
}

/// The goodbye sent once when someone stops reaching a set of people.
pub fn withdrawal(did: &str, now: i64) -> Status {
    Status {
        v: STATUS_VERSION,
        did: did.to_string(),
        sent_at: now,
        state: State::Withdrawn,
    }
}

/// A last seen as the viewer sees it; the app words it in their language.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Shown {
    Minutes { minutes: i64 },
    Today,
    ThisWeek,
    Recently,
    Exact { at: i64 },
}

/// What the viewer may see of one person now.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct PresenceView {
    pub did: String,
    /// `open` or `away`.
    pub state: &'static str,
    pub seen: Option<Shown>,
}

/// A stored status, as [`store`] keeps it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Stored {
    pub did: String,
    pub open: bool,
    pub lapse: Option<Lapse>,
    pub seen: Option<Seen>,
    pub open_until: Option<i64>,
    pub sent_at: i64,
}

/// What a viewer may see of `row` at `now`. `None` shows no dot. A viewer who
/// hides their own last seen sees only who is open now.
pub fn view(row: &Stored, now: i64, viewer_hides_last_seen: bool) -> Option<PresenceView> {
    if row.open && row.open_until.is_some_and(|until| until > now) {
        return Some(PresenceView {
            did: row.did.clone(),
            state: "open",
            seen: None,
        });
    }
    if viewer_hides_last_seen {
        return None;
    }
    let seen = if row.open {
        // The heartbeats stopped without a goodbye: the last one is when
        // they were last seen, in the format they allow.
        row.lapse?.seen(row.sent_at)
    } else {
        row.seen?
    };
    Some(PresenceView {
        did: row.did.clone(),
        state: "away",
        seen: Some(seen.shown(row.sent_at, now)?),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Midnight UTC at the end of Sunday 2027-01-17: the end of a day and a
    /// week.
    const TONIGHT: i64 = 1_800_230_400;
    /// Sunday 23:34 UTC: late enough in the day and the week for every
    /// bucket to show, and off the 5-minute grid.
    const NOW: i64 = TONIGHT - 26 * MINUTE;
    const UTC: i64 = 0;

    fn own(audience: Audience, last_seen: LastSeen, hide: bool) -> OwnChoices {
        OwnChoices {
            audience,
            last_seen,
            hide_last_seen: hide,
        }
    }

    fn policy(format: LastSeen) -> Policy {
        effective_policy(own(Audience::Shared, format, false), false, &[])
    }

    /// The status sent at `NOW` by someone who left `left_ago` seconds ago.
    fn sent(format: LastSeen, left_ago: i64) -> Status {
        status_now(policy(format), "did:me", NOW, UTC, false, NOW - left_ago).unwrap()
    }

    fn away(policy: Policy, left_ago: i64) -> Option<Seen> {
        match status_now(policy, "did:me", NOW, UTC, false, NOW - left_ago)?.state {
            State::Away { seen } => seen,
            other => panic!("expected away, got {other:?}"),
        }
    }

    fn json(status: &Status) -> String {
        serde_json::to_string(status).unwrap()
    }

    fn seen_json(format: LastSeen, left_ago: i64) -> serde_json::Value {
        serde_json::to_value(sent(format, left_ago)).unwrap()["state"]["seen"].clone()
    }

    const MIN: i64 = MINUTE;

    #[test]
    fn roughly_sends_only_the_bucket_it_shows() {
        let f = LastSeen::Roughly;
        assert_eq!(
            seen_json(f, 59 * MIN),
            serde_json::json!({"bucket": "minutes", "ago": 55, "day_ends": TONIGHT, "week_ends": TONIGHT})
        );
        assert_eq!(
            seen_json(f, 61 * MIN),
            serde_json::json!({"bucket": "today", "day_ends": TONIGHT, "week_ends": TONIGHT})
        );
        assert_eq!(seen_json(f, 23 * HOUR), seen_json(f, 61 * MIN));
        assert_eq!(
            seen_json(f, 25 * HOUR),
            serde_json::json!({"bucket": "this_week", "week_ends": TONIGHT})
        );
        assert_eq!(seen_json(f, 6 * DAY), seen_json(f, 25 * HOUR));
        for ago in [8 * DAY, 29 * DAY, 31 * DAY] {
            assert_eq!(seen_json(f, ago), serde_json::Value::Null, "{ago}");
        }
    }

    #[test]
    fn recently_sends_no_time_at_all() {
        let f = LastSeen::Recently;
        let recently = serde_json::json!({"bucket": "recently"});
        for ago in [MIN, 59 * MIN, 61 * MIN, 23 * HOUR] {
            assert_eq!(seen_json(f, ago), recently, "{ago}");
        }
        for ago in [25 * HOUR, 6 * DAY, 8 * DAY, 29 * DAY, 31 * DAY] {
            assert_eq!(seen_json(f, ago), serde_json::Value::Null, "{ago}");
        }
    }

    #[test]
    fn exact_sends_the_minute_for_thirty_days_then_nothing() {
        let f = LastSeen::Exact;
        for ago in [
            59 * MIN,
            61 * MIN,
            23 * HOUR,
            25 * HOUR,
            6 * DAY,
            8 * DAY,
            29 * DAY,
        ] {
            let at = NOW - ago;
            assert_eq!(
                seen_json(f, ago),
                serde_json::json!({"bucket": "exact", "at": at - at % MINUTE}),
                "{ago}"
            );
        }
        assert_eq!(seen_json(f, 31 * DAY), serde_json::Value::Null);
    }

    /// Two people who left at different times inside one shown bucket send
    /// byte-for-byte the same status: nothing in it tells them apart.
    #[test]
    fn a_status_is_the_same_for_any_leave_time_inside_its_bucket() {
        let same = |format, a: i64, b: i64| {
            assert_eq!(json(&sent(format, a)), json(&sent(format, b)), "{a} vs {b}")
        };
        same(LastSeen::Roughly, 15 * MIN, 19 * MIN);
        same(LastSeen::Roughly, 0, 9 * MIN);
        same(LastSeen::Roughly, 61 * MIN, 23 * HOUR + 29 * MIN);
        same(LastSeen::Roughly, 24 * HOUR, 6 * DAY + 23 * HOUR);
        same(LastSeen::Roughly, 8 * DAY, 31 * DAY);
        same(LastSeen::Recently, 0, 23 * HOUR + 59 * MIN);
        same(LastSeen::Recently, 25 * HOUR, 31 * DAY);
        same(LastSeen::Exact, 3 * MIN, 3 * MIN - 29);
    }

    #[test]
    fn the_ends_are_whole_hours_in_the_senders_zone() {
        // India, +5:30: the day ends at 18:30 UTC, sent as 18:00.
        let india = 5 * HOUR + 30 * MIN;
        let morning = TONIGHT - 20 * HOUR - 30 * MIN; // Sunday 09:00 in India
        let seen = Seen::at_send(LastSeen::Roughly, morning, morning + 2 * HOUR, india).unwrap();
        let Seen::Today {
            day_ends,
            week_ends,
        } = seen
        else {
            panic!("expected today, got {seen:?}");
        };
        assert_eq!(day_ends % HOUR, 0);
        assert_eq!(day_ends, week_ends);
        assert_eq!(day_ends, TONIGHT - 6 * HOUR);
        // A week starts on Monday: Monday 00:30 local is a new week.
        let monday = TONIGHT;
        let next = super::week_ends(monday + 30 * MIN, UTC);
        assert_eq!(next, monday + 7 * DAY);
        assert_eq!(super::week_ends(monday - MIN, UTC), monday);
    }

    #[test]
    fn the_sender_works_the_bucket_out_again_as_it_ages() {
        let left = NOW - 50 * MIN - 1;
        let bucket = |now| Seen::at_send(LastSeen::Roughly, left, now, UTC);
        assert!(matches!(bucket(NOW), Some(Seen::Minutes { ago: 50, .. })));
        assert!(matches!(bucket(NOW + 15 * MIN), Some(Seen::Today { .. })));
        // Past midnight on Sunday: a new day and a new week.
        assert_eq!(bucket(NOW + 31 * MIN), None);
    }

    #[test]
    fn nobody_sends_nothing_and_hiding_sends_no_time() {
        let nobody = effective_policy(own(Audience::Nobody, LastSeen::Exact, false), false, &[]);
        assert!(status_now(nobody, "did:me", NOW, UTC, true, NOW).is_none());
        assert!(status_now(nobody, "did:me", NOW, UTC, false, NOW).is_none());

        let hidden = effective_policy(own(Audience::Everyone, LastSeen::Exact, true), false, &[]);
        assert_eq!(hidden.reach, Reach::Everyone);
        assert_eq!(away(hidden, 60), None);
        let open = status_now(hidden, "did:me", NOW, UTC, true, NOW).unwrap();
        assert_eq!(open.state, State::Open { lapse: None });
    }

    #[test]
    fn a_supervised_learner_follows_the_narrowest_guardian_and_cannot_widen_it() {
        let wide = own(Audience::Everyone, LastSeen::Exact, false);
        // No rule yet: the recommended rule, not the learner's own choice.
        let policy = effective_policy(wide, true, &[]);
        assert_eq!(policy.reach, Reach::Guardians);
        assert_eq!(policy.last_seen, None);

        let a = ChildRules {
            audience: ChildAudience::Shared,
            last_seen: ChildLastSeen::Exact,
        };
        let b = ChildRules {
            audience: ChildAudience::Guardian,
            last_seen: ChildLastSeen::Roughly,
        };
        let policy = effective_policy(wide, true, &[a, b]);
        assert_eq!(policy.reach, Reach::Guardians);
        assert_eq!(policy.last_seen, Some(LastSeen::Roughly));
        // The guardian's format follows the same buckets.
        assert!(matches!(
            away(policy, 25 * HOUR),
            Some(Seen::ThisWeek { .. })
        ));
        let recently = ChildRules {
            audience: ChildAudience::Guardian,
            last_seen: ChildLastSeen::Recently,
        };
        let policy = effective_policy(wide, true, &[a, recently]);
        assert_eq!(away(policy, 23 * HOUR), Some(Seen::Recently));
        assert_eq!(away(policy, 25 * HOUR), None);

        let none = ChildRules {
            audience: ChildAudience::Nobody,
            last_seen: ChildLastSeen::Exact,
        };
        let policy = effective_policy(wide, true, &[a, none]);
        assert_eq!(policy.reach, Reach::Nobody);
        assert!(status_now(policy, "did:child", NOW, UTC, true, NOW).is_none());
    }

    fn stored(open: bool, seen: Option<Seen>, lapse: Option<Lapse>, sent_ago: i64) -> Stored {
        Stored {
            did: "did:peer".into(),
            open,
            lapse,
            seen,
            open_until: open.then_some(NOW - sent_ago + OPEN_TTL_SECS),
            sent_at: NOW - sent_ago,
        }
    }

    fn shown_after(seen: Seen, later: i64) -> Option<Shown> {
        view(&stored(false, Some(seen), None, 0), NOW + later, false)?.seen
    }

    #[test]
    fn open_lapses_into_the_allowed_last_seen() {
        let lapse = Lapse::at_send(LastSeen::Roughly, NOW - 10 * MIN, UTC);
        let fresh = stored(true, None, Some(lapse), 30);
        assert_eq!(view(&fresh, NOW, false).unwrap().state, "open");
        let lapsed = stored(true, None, Some(lapse), 10 * MIN);
        let v = view(&lapsed, NOW, false).unwrap();
        assert_eq!(v.state, "away");
        assert_eq!(v.seen, Some(Shown::Minutes { minutes: 10 }));
        let exact = stored(true, None, Some(Lapse::Exact), 10 * MIN + 7);
        assert_eq!(
            view(&exact, NOW, false).unwrap().seen,
            Some(Shown::Exact { at: NOW - 11 * MIN })
        );
        // Hidden last seen: no dot once the heartbeats stop.
        assert!(view(&stored(true, None, None, 10 * MIN), NOW, false).is_none());
    }

    #[test]
    fn a_received_bucket_only_coarsens_as_it_ages() {
        let noon = TONIGHT - 4 * DAY - 12 * HOUR - 30 * MIN; // Wednesday 11:30
        let minutes = Seen::at_send(LastSeen::Roughly, noon - 12 * MIN, noon, UTC).unwrap();
        let at = |seen: Seen, later| seen.shown(noon, noon + later);
        assert_eq!(at(minutes, 0), Some(Shown::Minutes { minutes: 15 }));
        assert_eq!(at(minutes, 7 * MIN), Some(Shown::Minutes { minutes: 20 }));
        // An hour on with nothing newer: today, never a finer time.
        assert_eq!(at(minutes, 50 * MIN), Some(Shown::Today));
        assert_eq!(at(minutes, 13 * HOUR), Some(Shown::ThisWeek));
        assert_eq!(at(minutes, 5 * DAY), None);

        let today = Seen::at_send(LastSeen::Roughly, noon - 2 * HOUR, noon, UTC).unwrap();
        assert!(matches!(today, Seen::Today { .. }));
        assert_eq!(at(today, HOUR), Some(Shown::Today));
        assert_eq!(at(today, DAY), Some(Shown::ThisWeek));
        assert_eq!(at(today, 5 * DAY), None);

        assert_eq!(
            shown_after(Seen::Recently, 23 * HOUR),
            Some(Shown::Recently)
        );
        assert_eq!(shown_after(Seen::Recently, 25 * HOUR), None);
        let exact = Seen::Exact { at: NOW - 29 * DAY };
        assert!(shown_after(exact, 0).is_some());
        assert_eq!(shown_after(exact, 2 * DAY), None);
    }

    #[test]
    fn a_bucket_no_sender_could_send_is_refused() {
        let ok = Seen::at_send(LastSeen::Roughly, NOW - 12 * MIN, NOW, UTC).unwrap();
        assert!(ok.plausible(NOW));
        let bad = [
            Seen::Minutes {
                ago: 12,
                day_ends: TONIGHT,
                week_ends: TONIGHT,
            },
            Seen::Minutes {
                ago: 60,
                day_ends: TONIGHT,
                week_ends: TONIGHT,
            },
            Seen::Today {
                day_ends: TONIGHT + 1,
                week_ends: TONIGHT + HOUR,
            },
            Seen::Today {
                day_ends: NOW - 30 * MIN,
                week_ends: TONIGHT,
            },
            Seen::ThisWeek {
                week_ends: TONIGHT + 30 * DAY,
            },
            Seen::Exact { at: NOW - 30 },
            Seen::Exact { at: NOW + MINUTE },
            Seen::Exact {
                at: NOW - 31 * DAY - 30 * MIN,
            },
        ];
        for seen in bad {
            assert!(!seen.plausible(NOW), "{seen:?}");
        }
    }

    #[test]
    fn hiding_my_last_seen_hides_everyone_elses_but_keeps_open_now() {
        let open = stored(true, None, Some(Lapse::Exact), 10);
        assert_eq!(view(&open, NOW, true).unwrap().state, "open");
        let left = stored(false, Some(Seen::Exact { at: NOW - 3 * MIN }), None, 0);
        assert!(view(&left, NOW, false).is_some());
        assert!(view(&left, NOW, true).is_none());
    }

    #[test]
    fn the_wire_names_states_plainly_and_refuses_extra_fields() {
        let status = Status {
            v: STATUS_VERSION,
            did: "did:x".into(),
            sent_at: 5,
            state: State::Away {
                seen: Some(Seen::ThisWeek { week_ends: 3600 }),
            },
        };
        let json = serde_json::to_string(&status).unwrap();
        assert_eq!(
            json,
            r#"{"v":2,"did":"did:x","sent_at":5,"state":{"kind":"away","seen":{"bucket":"this_week","week_ends":3600}}}"#
        );
        assert_eq!(serde_json::from_str::<Status>(&json).unwrap(), status);
        for extra in [
            r#"{"v":2,"did":"did:x","sent_at":5,"state":{"kind":"withdrawn"},"precise_at":7}"#,
            r#"{"v":2,"did":"did:x","sent_at":5,"state":{"kind":"away","seen":{"bucket":"today","day_ends":3600,"week_ends":3600,"at":3}}}"#,
        ] {
            assert!(serde_json::from_str::<Status>(extra).is_err(), "{extra}");
        }
    }
}
