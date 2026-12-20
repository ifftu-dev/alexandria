//! An interview's agenda and booking, as the candidate's app reads them from
//! the organisation's Cloud through the application's portal link, and the
//! busy times read from a calendar on this device.
//!
//! Nothing here is stored: the agenda and schedule are read when shown, and
//! busy times live only in memory for the sheet that asked for them.
//! Mirrored in `src/types/index.ts`.

use serde::{Deserialize, Serialize};

/// What an agenda item is for.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AgendaItemKind {
    /// Probes one of the opening's skills.
    Criterion,
    Exercise,
    /// The candidate's own questions: at least a tenth of the interview.
    CandidateQuestions,
    Other,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AgendaItem {
    /// Empty for the candidate's questions, which the screen names itself.
    pub title: String,
    pub minutes: i32,
    pub kind: AgendaItemKind,
    /// The taxonomy id of the skill the item probes.
    pub skill_id: Option<String>,
    /// The Bloom rank (0 Remember … 5 Create) the panel probes, when the
    /// item names a skill the opening asks for.
    pub probe_bloom: Option<u8>,
}

/// A round's timed agenda. The questions the panel will ask are never part
/// of it; only the competencies are named.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct InterviewAgenda {
    pub round_id: String,
    pub total_minutes: i32,
    /// The candidate's question time; `None` while the employer has set no
    /// agenda, and then `items` is empty.
    pub candidate_minutes: Option<i32>,
    pub items: Vec<AgendaItem>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SlotState {
    Offered,
    Booked,
}

/// One offered time. Instants are RFC 3339 in UTC; `zone` is the round's
/// display zone, and the screen shows times in the device's own zone.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ScheduleSlot {
    pub round_id: String,
    pub slot_id: String,
    pub starts_at: String,
    pub ends_at: String,
    pub zone: String,
    pub state: SlotState,
}

/// One interview round of an application.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ScheduleRound {
    pub round_id: String,
    pub revision: i64,
    pub title: String,
    pub zone: String,
    pub duration_minutes: i32,
    /// Cloud's round status: `offered`, `booked`, `alternatives`,
    /// `cancelled`, `completed` (unknown values pass through).
    pub status: String,
    pub slots: Vec<ScheduleSlot>,
    pub booked_slot_id: Option<String>,
    /// The interview invitation that holds this round's call, once booked.
    pub interview_id: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct InterviewSchedule {
    pub application_id: String,
    /// Where the application lives, for joining the room.
    pub cloud_origin: String,
    pub organisation: String,
    pub rounds: Vec<ScheduleRound>,
}

/// A change the candidate asks for on one round.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "action", rename_all = "snake_case")]
pub enum ScheduleChange {
    /// Book or reschedule to an offered slot.
    Book {
        slot_id: String,
    },
    /// "None of these work", with a note for the employer.
    Alternatives {
        note: String,
    },
    Cancel,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ScheduleChangeOutcome {
    Done,
    /// The time was taken meanwhile; read the schedule again.
    SlotUnavailable,
    /// The round changed meanwhile; read the schedule again.
    Changed,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ScheduleChangeResult {
    pub outcome: ScheduleChangeOutcome,
    pub revision: Option<i64>,
}

/// The round that holds an interview's call, found through the learner's
/// applications to the same Cloud.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct InterviewRoundLink {
    pub application_id: String,
    pub round_id: String,
}

/// A time the learner's calendar marks as busy. Read on the device, kept in
/// memory for the sheet that asked, never stored or sent.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BusyWindow {
    pub starts_at: String,
    pub ends_at: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BusyImport {
    pub windows: Vec<BusyWindow>,
    /// Events the file holds that could not be read (an unknown time zone,
    /// a malformed rule). They are left out, never guessed.
    pub skipped: u32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CalendarSupport {
    /// The device has a calendar store the app can read with permission.
    Native,
    /// Only an imported calendar file.
    FileOnly,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CalendarPermission {
    Granted,
    Denied,
    NotAsked,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct CalendarAccess {
    pub platform_support: CalendarSupport,
    pub permission: CalendarPermission,
}
