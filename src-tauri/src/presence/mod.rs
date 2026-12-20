//! Online status ("presence dots"): whether someone has Alexandria on screen
//! now, and how their last seen shows once they leave.
//!
//! Each person's own device decides what leaves it. [`effective_policy`]
//! turns their choices (or, for a supervised account, the rules its
//! guardians set) into a [`Policy`]: who the status goes to ([`Reach`]) and
//! how precise the last seen may be. [`status_now`] builds the one message
//! that policy allows, with the time already rounded to the chosen format,
//! so a viewer never receives more than the sender picked.
//!
//! - **Channels.** "People I share with" travels only on channels that are
//!   already scoped to those people: each classroom's meta topic under its
//!   group key, and each guardian link under its link key. "Everyone" also
//!   goes out on the network's presence topic. See [`service`].
//! - **Receiving.** [`store`] keeps the newest status per DID, refuses stale,
//!   replayed and too-frequent messages, and re-rounds what it keeps.
//! - **Viewing.** [`view`] turns a stored row into what the viewer may see
//!   now. Hiding one's own last seen hides everyone else's too.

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

    /// The step a time is rounded down to before it leaves the device.
    fn step(self) -> i64 {
        match self {
            Self::Recently => 6 * HOUR,
            Self::Roughly => 5 * MINUTE,
            Self::Exact => MINUTE,
        }
    }

    /// How long after it the last seen still shows.
    pub fn window(self) -> i64 {
        match self {
            Self::Recently => DAY,
            Self::Roughly => 7 * DAY,
            Self::Exact => 30 * DAY,
        }
    }

    /// `at` rounded down to this format's step.
    pub fn round(self, at: i64) -> i64 {
        at - at.rem_euclid(self.step())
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
    /// The recommended choices, which hold until a guardian picks.
    fn default() -> Self {
        Self {
            audience: ChildAudience::Shared,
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

/// A last seen as it travels: the format and the time rounded to it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Seen {
    pub kind: LastSeen,
    /// Unix seconds, already rounded down to `kind`'s step.
    pub at: i64,
}

/// What a status says.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum State {
    /// Alexandria is on screen. `lapse` is how the last seen shows if the
    /// heartbeats stop without a goodbye; `None` shows no last seen.
    Open { lapse: Option<LastSeen> },
    /// Left. `seen` is `None` when the last seen is hidden.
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

pub const STATUS_VERSION: u8 = 1;

/// The status this device sends now under `policy`: open while on screen,
/// otherwise away with the last seen rounded to the allowed format. `None`
/// when the policy reaches nobody.
pub fn status_now(
    policy: Policy,
    did: &str,
    now: i64,
    on_screen: bool,
    left_at: i64,
) -> Option<Status> {
    if policy.reach == Reach::Nobody {
        return None;
    }
    let state = if on_screen {
        State::Open {
            lapse: policy.last_seen,
        }
    } else {
        State::Away {
            seen: policy.last_seen.map(|kind| Seen {
                kind,
                at: kind.round(left_at.min(now)),
            }),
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

/// What the viewer may see of one person now.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct PresenceView {
    pub did: String,
    /// `open` or `away`.
    pub state: &'static str,
    pub seen_kind: Option<LastSeen>,
    pub seen_at: Option<i64>,
}

/// A stored status, as [`store`] keeps it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Stored {
    pub did: String,
    pub open: bool,
    pub lapse: Option<LastSeen>,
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
            seen_kind: None,
            seen_at: None,
        });
    }
    if viewer_hides_last_seen {
        return None;
    }
    let seen = if row.open {
        // The heartbeats stopped without a goodbye: the last one is when
        // they were last seen, in the format they allow.
        let kind = row.lapse?;
        Seen {
            kind,
            at: kind.round(row.sent_at),
        }
    } else {
        row.seen?
    };
    if now - seen.at >= seen.kind.window() {
        return None;
    }
    Some(PresenceView {
        did: row.did.clone(),
        state: "away",
        seen_kind: Some(seen.kind),
        seen_at: Some(seen.at),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    const NOW: i64 = 1_800_000_000;

    fn own(audience: Audience, last_seen: LastSeen, hide: bool) -> OwnChoices {
        OwnChoices {
            audience,
            last_seen,
            hide_last_seen: hide,
        }
    }

    fn away(policy: Policy, left_ago: i64) -> Option<Seen> {
        match status_now(policy, "did:me", NOW, false, NOW - left_ago)?.state {
            State::Away { seen } => seen,
            other => panic!("expected away, got {other:?}"),
        }
    }

    #[test]
    fn each_format_rounds_the_time_before_it_leaves() {
        let policy = |f| effective_policy(own(Audience::Shared, f, false), false, &[]);
        let left = 17 * MINUTE + 42;
        let roughly = away(policy(LastSeen::Roughly), left).unwrap();
        assert_eq!(roughly.at % (5 * MINUTE), 0);
        assert!(NOW - left - roughly.at < 5 * MINUTE);
        let exact = away(policy(LastSeen::Exact), left).unwrap();
        assert_eq!(exact.at % MINUTE, 0);
        assert!(NOW - left - exact.at < MINUTE);
        let recently = away(policy(LastSeen::Recently), left).unwrap();
        assert_eq!(recently.at % (6 * HOUR), 0);
        assert_eq!(recently.kind, LastSeen::Recently);
    }

    #[test]
    fn nobody_sends_nothing_and_hiding_sends_no_time() {
        let nobody = effective_policy(own(Audience::Nobody, LastSeen::Exact, false), false, &[]);
        assert!(status_now(nobody, "did:me", NOW, true, NOW).is_none());
        assert!(status_now(nobody, "did:me", NOW, false, NOW).is_none());

        let hidden = effective_policy(own(Audience::Everyone, LastSeen::Exact, true), false, &[]);
        assert_eq!(hidden.reach, Reach::Everyone);
        assert_eq!(away(hidden, 60), None);
        let open = status_now(hidden, "did:me", NOW, true, NOW).unwrap();
        assert_eq!(open.state, State::Open { lapse: None });
    }

    #[test]
    fn a_supervised_learner_follows_the_narrowest_guardian_and_cannot_widen_it() {
        let wide = own(Audience::Everyone, LastSeen::Exact, false);
        // No rule yet: the recommended rule, not the learner's own choice.
        let policy = effective_policy(wide, true, &[]);
        assert_eq!(policy.reach, Reach::Shared);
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

        let none = ChildRules {
            audience: ChildAudience::Nobody,
            last_seen: ChildLastSeen::Exact,
        };
        let policy = effective_policy(wide, true, &[a, none]);
        assert_eq!(policy.reach, Reach::Nobody);
        assert!(status_now(policy, "did:child", NOW, true, NOW).is_none());
    }

    fn stored(open: bool, seen: Option<Seen>, lapse: Option<LastSeen>, sent_ago: i64) -> Stored {
        Stored {
            did: "did:peer".into(),
            open,
            lapse,
            seen,
            open_until: open.then_some(NOW - sent_ago + OPEN_TTL_SECS),
            sent_at: NOW - sent_ago,
        }
    }

    #[test]
    fn open_lapses_into_the_allowed_last_seen() {
        let fresh = stored(true, None, Some(LastSeen::Roughly), 30);
        assert_eq!(view(&fresh, NOW, false).unwrap().state, "open");
        let lapsed = stored(true, None, Some(LastSeen::Roughly), 10 * MINUTE);
        let v = view(&lapsed, NOW, false).unwrap();
        assert_eq!(v.state, "away");
        assert_eq!(v.seen_kind, Some(LastSeen::Roughly));
        assert_eq!(v.seen_at.unwrap() % (5 * MINUTE), 0);
        // Hidden last seen: no dot once the heartbeats stop.
        assert!(view(&stored(true, None, None, 10 * MINUTE), NOW, false).is_none());
    }

    #[test]
    fn each_format_stops_showing_after_its_window() {
        let seen = |kind, ago| {
            Some(Seen {
                kind,
                at: kind.round(NOW - ago),
            })
        };
        let row = |kind, ago| stored(false, seen(kind, ago), None, 0);
        assert!(view(&row(LastSeen::Recently, 20 * HOUR), NOW, false).is_some());
        assert!(view(&row(LastSeen::Recently, 31 * HOUR), NOW, false).is_none());
        assert!(view(&row(LastSeen::Roughly, 6 * DAY), NOW, false).is_some());
        assert!(view(&row(LastSeen::Roughly, 8 * DAY), NOW, false).is_none());
        assert!(view(&row(LastSeen::Exact, 29 * DAY), NOW, false).is_some());
        assert!(view(&row(LastSeen::Exact, 31 * DAY), NOW, false).is_none());
    }

    #[test]
    fn hiding_my_last_seen_hides_everyone_elses_but_keeps_open_now() {
        let open = stored(true, None, Some(LastSeen::Exact), 10);
        assert_eq!(view(&open, NOW, true).unwrap().state, "open");
        let left = stored(
            false,
            Some(Seen {
                kind: LastSeen::Exact,
                at: NOW - 3 * MINUTE,
            }),
            None,
            0,
        );
        assert!(view(&left, NOW, false).is_some());
        assert!(view(&left, NOW, true).is_none());
    }

    #[test]
    fn the_wire_names_states_plainly_and_refuses_extra_fields() {
        let status = Status {
            v: 1,
            did: "did:x".into(),
            sent_at: 5,
            state: State::Away {
                seen: Some(Seen {
                    kind: LastSeen::Roughly,
                    at: 0,
                }),
            },
        };
        let json = serde_json::to_string(&status).unwrap();
        assert_eq!(
            json,
            r#"{"v":1,"did":"did:x","sent_at":5,"state":{"kind":"away","seen":{"kind":"roughly","at":0}}}"#
        );
        assert_eq!(serde_json::from_str::<Status>(&json).unwrap(), status);
        let extra =
            r#"{"v":1,"did":"did:x","sent_at":5,"state":{"kind":"withdrawn"},"precise_at":7}"#;
        assert!(serde_json::from_str::<Status>(extra).is_err());
    }
}
