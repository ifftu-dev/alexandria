// SPDX-License-Identifier: AGPL-3.0-or-later
//! Native per-profile automation scheduler, evaluator, and transactional
//! SQLite deduplication store.
//!
//! All state mutations (`automation.reminders`, `automation.review_queue`,
//! `automation.consumed_keys`) commit atomically inside a single `BEGIN IMMEDIATE`
//! SQLite transaction on the active profile's database so concurrent windows
//! and retries can never duplicate outputs or partially consume slots.
//!
//! Safety invariants enforced on every execution path:
//! - Safe mode (`plugins.safe_mode`) fails closed: `true` or unreadable blocks
//!   all scheduled and event-driven execution with zero side effects.
//! - Role and trigger bounds are enforced against `local_identity.account_roles`.
//! - Quiet hours are resolved from `notifications.quiet_hours_*`; absent or
//!   malformed settings are never assumed to mean "outside quiet hours".
//! - Prohibited actions (`grant_plugin_permission`, `publish_grade`,
//!   `issue_credential`, `approve_child_request`) are refused at parse and
//!   execution boundaries.
//! - External message drafts are always queued as `pending_review` and never
//!   sent automatically.
//! - `automation.consumed_keys` stores only bounded `{ key, consumedAt }`
//!   entries — never raw event bodies, topics, reminder text, subjects, or
//!   draft bodies.

use std::collections::HashSet;

use chrono::{DateTime, Datelike, Days, FixedOffset, Local, NaiveDate, Timelike, Weekday};
use rusqlite::{params, Connection, OptionalExtension, Transaction, TransactionBehavior};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use thiserror::Error;
use uuid::Uuid;

use crate::domain::identity::roles_from_json;
use crate::learner_notebook;
use crate::notifications::preferences::{
    parse_hhmm,
    settings::{
        NOTIFICATIONS_QUIET_HOURS_ENABLED, NOTIFICATIONS_QUIET_HOURS_END,
        NOTIFICATIONS_QUIET_HOURS_START,
    },
};
use crate::plugins::irl_review;
use crate::settings::plugin_automation_keys::{
    AUTOMATION_CONSUMED_KEYS, AUTOMATION_REMINDERS, AUTOMATION_REVIEW_QUEUE, AUTOMATION_RULES,
    PLUGINS_SAFE_MODE,
};
use crate::settings::registry::JsonSetting;
use crate::settings::{store::SettingsError, SettingsStore};

pub const MAX_CONSUMED_AUTOMATION_KEYS: usize = 200;
pub const MAX_REMINDERS: usize = 50;
pub const MAX_REVIEW_QUEUE: usize = 50;
const MAX_DEDUPE_KEY_LEN: usize = 240;

pub const PROHIBITED_AUTOMATION_ACTIONS: &[&str] = &[
    "grant_plugin_permission",
    "publish_grade",
    "issue_credential",
    "approve_child_request",
];

#[derive(Error, Debug)]
pub enum AutomationError {
    #[error("invalid automation timestamp `{0}`")]
    InvalidTimestamp(String),
    #[error("settings error: {0}")]
    Settings(#[from] SettingsError),
    #[error("database error: {0}")]
    Db(#[from] rusqlite::Error),
    #[error("serialization error: {0}")]
    Serialization(#[from] serde_json::Error),
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AutomationSchedule {
    pub days: Vec<String>,
    pub time: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum AutomationCondition {
    DueRevisionCardsGte {
        #[serde(rename = "minCount")]
        min_count: u32,
    },
    PendingCountGte {
        #[serde(rename = "minCount")]
        min_count: u32,
    },
    UpcomingFamilyEventsGte {
        #[serde(rename = "minCount")]
        min_count: u32,
    },
    OutsideQuietHours {
        enabled: bool,
    },
    TopicContains {
        query: String,
    },
}

impl AutomationCondition {
    fn kind_str(&self) -> &'static str {
        match self {
            Self::DueRevisionCardsGte { .. } => "due_revision_cards_gte",
            Self::PendingCountGte { .. } => "pending_count_gte",
            Self::UpcomingFamilyEventsGte { .. } => "upcoming_family_events_gte",
            Self::OutsideQuietHours { .. } => "outside_quiet_hours",
            Self::TopicContains { .. } => "topic_contains",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum AutomationAction {
    LocalPrivateReminder {
        title: String,
        note: String,
    },
    DraftExternalMessage {
        #[serde(rename = "recipientGroup")]
        recipient_group: String,
        subject: String,
        body: String,
    },
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AutomationRule {
    pub id: String,
    pub name: String,
    pub role: String,
    pub enabled: bool,
    pub trigger: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub schedule: Option<AutomationSchedule>,
    pub conditions: Vec<AutomationCondition>,
    pub action: AutomationAction,
    pub updated_at: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AutomationEvent {
    pub trigger: String,
    #[serde(default)]
    pub due_revision_cards: Option<u32>,
    #[serde(default)]
    pub pending_count: Option<u32>,
    #[serde(default)]
    pub upcoming_family_events: Option<u32>,
    #[serde(default)]
    pub quiet_hours_active: Option<bool>,
    #[serde(default)]
    pub topic: Option<String>,
    #[serde(default)]
    pub dedupe_key: Option<String>,
    pub occurred_at: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LocalPrivateReminder {
    pub id: String,
    pub rule_id: String,
    pub rule_name: String,
    pub role: String,
    pub title: String,
    pub note: String,
    pub created_at: String,
    pub completed: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub dedupe_key: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ExternalMessageReviewItem {
    pub id: String,
    pub rule_id: String,
    pub rule_name: String,
    pub role: String,
    pub recipient_group: String,
    pub subject: String,
    pub body: String,
    pub created_at: String,
    pub status: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub dedupe_key: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ConsumedAutomationKey {
    pub key: String,
    pub consumed_at: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "outcome", rename_all = "snake_case")]
pub enum AutomationEvaluationResult {
    BlockedProhibitedAction {
        action: String,
    },
    BlockedSafeMode,
    BlockedRoleMismatch {
        role: String,
    },
    SkippedDisabled,
    SkippedTriggerMismatch,
    SkippedScheduleNotDue,
    SkippedDuplicate {
        #[serde(rename = "dedupeKey")]
        dedupe_key: String,
    },
    ConditionsNotMet {
        #[serde(rename = "failedConditions")]
        failed_conditions: Vec<String>,
    },
    ExecutedLocalReminder {
        reminder: LocalPrivateReminder,
    },
    QueuedExternalReview {
        #[serde(rename = "reviewItem")]
        review_item: ExternalMessageReviewItem,
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ReminderMutation {
    Complete,
    Dismiss,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ReviewItemMutation {
    ApproveManual,
    Dismiss,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AutomationRunOutput {
    pub results: Vec<AutomationEvaluationResult>,
    pub state_changed: bool,
}

struct ScheduledDomainCounts {
    due_revision_cards: Option<u32>,
    pending_count: Option<u32>,
    upcoming_family_events: Option<u32>,
}

fn resolve_now(now_rfc3339: Option<&str>) -> Result<DateTime<FixedOffset>, AutomationError> {
    match now_rfc3339 {
        Some(raw) => DateTime::parse_from_rfc3339(raw.trim())
            .map_err(|_| AutomationError::InvalidTimestamp(raw.to_string())),
        None => Ok(Local::now().fixed_offset()),
    }
}

fn is_prohibited_action(kind: &str) -> bool {
    PROHIBITED_AUTOMATION_ACTIONS.contains(&kind)
}

fn is_account_role(role: &str) -> bool {
    matches!(role, "learner" | "instructor" | "parent")
}

fn is_weekday(day: &str) -> bool {
    matches!(day, "mon" | "tue" | "wed" | "thu" | "fri" | "sat" | "sun")
}

fn is_trigger_allowed_for_role(trigger: &str, role: &str) -> bool {
    match trigger {
        "scheduled_local_time" => is_account_role(role),
        "learning_goal_added" | "review_feedback_received" => role == "learner",
        "submission_waiting_review" => role == "instructor",
        "family_plan_activity_scheduled" | "child_study_goal_summary" => role == "parent",
        _ => false,
    }
}

fn weekday_key(now: &DateTime<FixedOffset>) -> &'static str {
    match now.weekday() {
        Weekday::Mon => "mon",
        Weekday::Tue => "tue",
        Weekday::Wed => "wed",
        Weekday::Thu => "thu",
        Weekday::Fri => "fri",
        Weekday::Sat => "sat",
        Weekday::Sun => "sun",
    }
}

fn local_date_key(now: &DateTime<FixedOffset>) -> String {
    now.date_naive().format("%Y-%m-%d").to_string()
}

fn local_week_start(now: &DateTime<FixedOffset>) -> NaiveDate {
    let date = now.date_naive();
    let offset = u64::from(date.weekday().num_days_from_monday());
    date.checked_sub_days(Days::new(offset)).unwrap_or(date)
}

fn local_minutes(now: &DateTime<FixedOffset>) -> u16 {
    (now.hour() * 60 + now.minute()) as u16
}

fn is_schedule_due(schedule: &AutomationSchedule, now: &DateTime<FixedOffset>) -> bool {
    let Some(scheduled_minutes) = parse_hhmm(&schedule.time) else {
        return false;
    };
    if schedule.days.is_empty() {
        return false;
    }
    let today = weekday_key(now);
    if !schedule.days.iter().any(|d| d == today) {
        return false;
    }
    local_minutes(now) >= scheduled_minutes
}

fn schedule_slot_dedupe_key(schedule: &AutomationSchedule, now: &DateTime<FixedOffset>) -> String {
    format!("sched:{}:{}", local_date_key(now), schedule.time.trim())
}

fn sanitize_dedupe_key(raw: &str) -> Option<String> {
    let cleaned: String = raw
        .trim()
        .chars()
        .filter(|c| !c.is_control())
        .take(MAX_DEDUPE_KEY_LEN)
        .collect();
    if cleaned.is_empty() {
        None
    } else {
        Some(cleaned)
    }
}

fn full_dedupe_key(rule_id: &str, event_dedupe_key: Option<&str>) -> Option<String> {
    let raw = event_dedupe_key?.trim();
    if raw.is_empty() {
        return None;
    }
    sanitize_dedupe_key(&format!("{rule_id}:{raw}"))
}

fn is_within_quiet_hours(now_minutes: u16, start_minutes: u16, end_minutes: u16) -> bool {
    if start_minutes == end_minutes {
        return false;
    }
    if start_minutes < end_minutes {
        now_minutes >= start_minutes && now_minutes < end_minutes
    } else {
        now_minutes >= start_minutes || now_minutes < end_minutes
    }
}

/// Fail-closed safe-mode reader: `true` or unreadable/corrupt blocks automation.
fn is_safe_mode_active(conn: &Connection) -> bool {
    SettingsStore::try_get(conn, &PLUGINS_SAFE_MODE).unwrap_or(true)
}

/// Resolve quiet hours from `notifications.quiet_hours_*`. Returns `None` if
/// any setting is unreadable or malformed so callers never assume `false`.
fn resolve_quiet_hours_active(conn: &Connection, now: &DateTime<FixedOffset>) -> Option<bool> {
    let enabled = SettingsStore::try_get(conn, &NOTIFICATIONS_QUIET_HOURS_ENABLED).ok()?;
    if !enabled {
        return Some(false);
    }
    let start_str = SettingsStore::try_get(conn, &NOTIFICATIONS_QUIET_HOURS_START).ok()?;
    let end_str = SettingsStore::try_get(conn, &NOTIFICATIONS_QUIET_HOURS_END).ok()?;
    let start = parse_hhmm(&start_str)?;
    let end = parse_hhmm(&end_str)?;
    Some(is_within_quiet_hours(local_minutes(now), start, end))
}

fn active_profile_roles(
    conn: &Connection,
) -> Result<Option<(Vec<String>, String)>, AutomationError> {
    let row: Option<(String, String)> = conn
        .query_row(
            "SELECT account_roles, activation_state FROM local_identity WHERE id = 1",
            [],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .optional()?;
    Ok(row.map(|(roles_json, activation_state)| (roles_from_json(&roles_json), activation_state)))
}

fn local_did(conn: &Connection) -> Option<String> {
    conn.query_row(
        "SELECT value FROM app_settings WHERE key = 'identity.local_did'",
        [],
        |r| r.get::<_, String>(0),
    )
    .optional()
    .ok()
    .flatten()
    .filter(|did| !did.is_empty())
}

fn parse_schedule(raw: &Value) -> Option<AutomationSchedule> {
    let obj = raw.as_object()?;
    let days_arr = obj.get("days")?.as_array()?;
    let time = obj.get("time")?.as_str()?.trim();
    parse_hhmm(time)?;
    let mut seen = HashSet::new();
    let mut days = Vec::new();
    for item in days_arr {
        if let Some(day) = item.as_str() {
            if is_weekday(day) && seen.insert(day) {
                days.push(day.to_string());
            }
        }
    }
    if days.is_empty() {
        return None;
    }
    Some(AutomationSchedule {
        days,
        time: time.to_string(),
    })
}

fn parse_condition(raw: &Value) -> Option<AutomationCondition> {
    let obj = raw.as_object()?;
    let kind = obj.get("kind")?.as_str()?;
    match kind {
        "due_revision_cards_gte" => {
            let n = obj.get("minCount")?.as_f64()?;
            if !n.is_finite() {
                return None;
            }
            Some(AutomationCondition::DueRevisionCardsGte {
                min_count: n.round().clamp(1.0, 500.0) as u32,
            })
        }
        "pending_count_gte" => {
            let n = obj.get("minCount")?.as_f64()?;
            if !n.is_finite() {
                return None;
            }
            Some(AutomationCondition::PendingCountGte {
                min_count: n.round().clamp(1.0, 500.0) as u32,
            })
        }
        "upcoming_family_events_gte" => {
            let n = obj.get("minCount")?.as_f64()?;
            if !n.is_finite() {
                return None;
            }
            Some(AutomationCondition::UpcomingFamilyEventsGte {
                min_count: n.round().clamp(1.0, 500.0) as u32,
            })
        }
        "outside_quiet_hours" => Some(AutomationCondition::OutsideQuietHours {
            enabled: obj.get("enabled").and_then(Value::as_bool).unwrap_or(false),
        }),
        "topic_contains" => {
            let query = obj.get("query")?.as_str()?;
            Some(AutomationCondition::TopicContains {
                query: query.chars().take(120).collect(),
            })
        }
        _ => None,
    }
}

fn parse_action(raw: &Value) -> Option<AutomationAction> {
    let obj = raw.as_object()?;
    let kind = obj.get("kind")?.as_str()?;
    if is_prohibited_action(kind) {
        return None;
    }
    match kind {
        "local_private_reminder" => {
            let title = obj.get("title")?.as_str()?.to_string();
            let note = obj
                .get("note")
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_string();
            Some(AutomationAction::LocalPrivateReminder { title, note })
        }
        "draft_external_message" => {
            let recipient = obj.get("recipientGroup")?.as_str()?;
            if !matches!(recipient, "instructor" | "learner" | "family_member") {
                return None;
            }
            let subject = obj.get("subject")?.as_str()?.to_string();
            let body = obj.get("body")?.as_str()?.to_string();
            Some(AutomationAction::DraftExternalMessage {
                recipient_group: recipient.to_string(),
                subject,
                body,
            })
        }
        _ => None,
    }
}

fn parse_rules_value(raw: &Value) -> Vec<AutomationRule> {
    let Some(items) = raw.as_array() else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for item in items {
        let Some(obj) = item.as_object() else {
            continue;
        };
        let Some(id) = obj.get("id").and_then(Value::as_str) else {
            continue;
        };
        let Some(name) = obj.get("name").and_then(Value::as_str) else {
            continue;
        };
        let Some(role) = obj.get("role").and_then(Value::as_str) else {
            continue;
        };
        if !is_account_role(role) {
            continue;
        }
        let Some(trigger) = obj.get("trigger").and_then(Value::as_str) else {
            continue;
        };
        if !is_trigger_allowed_for_role(trigger, role) {
            continue;
        }
        let schedule = if trigger == "scheduled_local_time" {
            match obj.get("schedule").and_then(parse_schedule) {
                Some(s) => Some(s),
                None => continue,
            }
        } else {
            None
        };
        let Some(action) = obj.get("action").and_then(parse_action) else {
            continue;
        };
        let conditions = obj
            .get("conditions")
            .and_then(Value::as_array)
            .map(|arr| arr.iter().filter_map(parse_condition).collect())
            .unwrap_or_default();
        let enabled = obj.get("enabled").and_then(Value::as_bool).unwrap_or(true);
        let updated_at = obj
            .get("updatedAt")
            .and_then(Value::as_str)
            .map(ToString::to_string)
            .unwrap_or_else(|| Local::now().to_rfc3339());
        out.push(AutomationRule {
            id: id.to_string(),
            name: name.to_string(),
            role: role.to_string(),
            enabled,
            trigger: trigger.to_string(),
            schedule,
            conditions,
            action,
            updated_at,
        });
    }
    out
}

fn raw_prohibited_action_for_rule(raw: &Value, rule_id: &str) -> Option<String> {
    let items = raw.as_array()?;
    for item in items {
        let obj = item.as_object()?;
        if obj.get("id").and_then(Value::as_str) != Some(rule_id) {
            continue;
        }
        let action_kind = obj
            .get("action")
            .and_then(Value::as_object)
            .and_then(|a| a.get("kind"))
            .and_then(Value::as_str)?;
        if is_prohibited_action(action_kind) {
            return Some(action_kind.to_string());
        }
    }
    None
}

fn parse_reminders_value(raw: &Value) -> Vec<LocalPrivateReminder> {
    let Some(items) = raw.as_array() else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for item in items {
        let Some(obj) = item.as_object() else {
            continue;
        };
        let (Some(id), Some(rule_id), Some(rule_name), Some(role), Some(title)) = (
            obj.get("id").and_then(Value::as_str),
            obj.get("ruleId").and_then(Value::as_str),
            obj.get("ruleName").and_then(Value::as_str),
            obj.get("role").and_then(Value::as_str),
            obj.get("title").and_then(Value::as_str),
        ) else {
            continue;
        };
        if !is_account_role(role) {
            continue;
        }
        out.push(LocalPrivateReminder {
            id: id.to_string(),
            rule_id: rule_id.to_string(),
            rule_name: rule_name.to_string(),
            role: role.to_string(),
            title: title.to_string(),
            note: obj
                .get("note")
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_string(),
            created_at: obj
                .get("createdAt")
                .and_then(Value::as_str)
                .map(ToString::to_string)
                .unwrap_or_else(|| Local::now().to_rfc3339()),
            completed: obj
                .get("completed")
                .and_then(Value::as_bool)
                .unwrap_or(false),
            dedupe_key: obj
                .get("dedupeKey")
                .and_then(Value::as_str)
                .and_then(sanitize_dedupe_key),
        });
    }
    out
}

fn parse_review_queue_value(raw: &Value) -> Vec<ExternalMessageReviewItem> {
    let Some(items) = raw.as_array() else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for item in items {
        let Some(obj) = item.as_object() else {
            continue;
        };
        let (Some(id), Some(rule_id), Some(rule_name), Some(role), Some(subject), Some(body)) = (
            obj.get("id").and_then(Value::as_str),
            obj.get("ruleId").and_then(Value::as_str),
            obj.get("ruleName").and_then(Value::as_str),
            obj.get("role").and_then(Value::as_str),
            obj.get("subject").and_then(Value::as_str),
            obj.get("body").and_then(Value::as_str),
        ) else {
            continue;
        };
        if !is_account_role(role) {
            continue;
        }
        let Some(recipient) = obj.get("recipientGroup").and_then(Value::as_str) else {
            continue;
        };
        if !matches!(recipient, "instructor" | "learner" | "family_member") {
            continue;
        }
        let status = match obj.get("status").and_then(Value::as_str) {
            Some("approved_manual") => "approved_manual",
            _ => "pending_review",
        };
        out.push(ExternalMessageReviewItem {
            id: id.to_string(),
            rule_id: rule_id.to_string(),
            rule_name: rule_name.to_string(),
            role: role.to_string(),
            recipient_group: recipient.to_string(),
            subject: subject.to_string(),
            body: body.to_string(),
            created_at: obj
                .get("createdAt")
                .and_then(Value::as_str)
                .map(ToString::to_string)
                .unwrap_or_else(|| Local::now().to_rfc3339()),
            status: status.to_string(),
            dedupe_key: obj
                .get("dedupeKey")
                .and_then(Value::as_str)
                .and_then(sanitize_dedupe_key),
        });
    }
    out
}

fn parse_consumed_keys_value(raw: &Value) -> Vec<ConsumedAutomationKey> {
    let Some(items) = raw.as_array() else {
        return Vec::new();
    };
    let mut seen = HashSet::new();
    let mut out = Vec::new();
    for item in items {
        let Some(obj) = item.as_object() else {
            continue;
        };
        let Some(key) = obj
            .get("key")
            .and_then(Value::as_str)
            .and_then(sanitize_dedupe_key)
        else {
            continue;
        };
        if !seen.insert(key.clone()) {
            continue;
        }
        let consumed_at = obj
            .get("consumedAt")
            .and_then(Value::as_str)
            .map(ToString::to_string)
            .unwrap_or_else(|| Local::now().to_rfc3339());
        out.push(ConsumedAutomationKey { key, consumed_at });
        if out.len() >= MAX_CONSUMED_AUTOMATION_KEYS {
            break;
        }
    }
    out
}

fn record_consumed_keys(
    existing: &[ConsumedAutomationKey],
    keys_to_add: &[String],
    consumed_at: &str,
) -> Vec<ConsumedAutomationKey> {
    let mut next = Vec::with_capacity(MAX_CONSUMED_AUTOMATION_KEYS);
    let mut seen = HashSet::new();
    for raw_key in keys_to_add {
        let Some(key) = sanitize_dedupe_key(raw_key) else {
            continue;
        };
        if seen.insert(key.clone()) {
            next.push(ConsumedAutomationKey {
                key,
                consumed_at: consumed_at.to_string(),
            });
            if next.len() >= MAX_CONSUMED_AUTOMATION_KEYS {
                return next;
            }
        }
    }
    for entry in existing {
        if seen.insert(entry.key.clone()) {
            next.push(entry.clone());
            if next.len() >= MAX_CONSUMED_AUTOMATION_KEYS {
                break;
            }
        }
    }
    next
}

fn is_key_already_consumed(
    key: Option<&str>,
    reminders: &[LocalPrivateReminder],
    queue: &[ExternalMessageReviewItem],
    consumed: &[ConsumedAutomationKey],
    batch_keys: &[String],
) -> bool {
    let Some(key) = key else {
        return false;
    };
    consumed.iter().any(|entry| entry.key == key)
        || reminders
            .iter()
            .any(|r| r.dedupe_key.as_deref() == Some(key))
        || queue
            .iter()
            .any(|item| item.dedupe_key.as_deref() == Some(key))
        || batch_keys.iter().any(|k| k == key)
}

fn evaluate_condition(condition: &AutomationCondition, event: &AutomationEvent) -> bool {
    match condition {
        AutomationCondition::DueRevisionCardsGte { min_count } => {
            event.due_revision_cards.is_some_and(|c| c >= *min_count)
        }
        AutomationCondition::PendingCountGte { min_count } => {
            event.pending_count.is_some_and(|c| c >= *min_count)
        }
        AutomationCondition::UpcomingFamilyEventsGte { min_count } => event
            .upcoming_family_events
            .is_some_and(|c| c >= *min_count),
        AutomationCondition::OutsideQuietHours { enabled } => {
            // Never assume absent quiet_hours_active == false; require explicit false.
            !*enabled || event.quiet_hours_active == Some(false)
        }
        AutomationCondition::TopicContains { query } => {
            let q = query.trim().to_lowercase();
            if q.is_empty() {
                return true;
            }
            event
                .topic
                .as_deref()
                .unwrap_or("")
                .to_lowercase()
                .contains(&q)
        }
    }
}

fn evaluate_rule(
    rule: &AutomationRule,
    event: &AutomationEvent,
    active_roles: &[String],
    safe_mode: bool,
    now: &DateTime<FixedOffset>,
) -> AutomationEvaluationResult {
    if safe_mode {
        return AutomationEvaluationResult::BlockedSafeMode;
    }
    if !active_roles.iter().any(|r| r == &rule.role)
        || !is_trigger_allowed_for_role(&rule.trigger, &rule.role)
    {
        return AutomationEvaluationResult::BlockedRoleMismatch {
            role: rule.role.clone(),
        };
    }
    if !rule.enabled {
        return AutomationEvaluationResult::SkippedDisabled;
    }
    if rule.trigger != event.trigger {
        return AutomationEvaluationResult::SkippedTriggerMismatch;
    }
    if rule.trigger == "scheduled_local_time" {
        let Some(schedule) = rule.schedule.as_ref() else {
            return AutomationEvaluationResult::SkippedScheduleNotDue;
        };
        if !is_schedule_due(schedule, now) {
            return AutomationEvaluationResult::SkippedScheduleNotDue;
        }
    }

    let failed_conditions: Vec<String> = rule
        .conditions
        .iter()
        .filter(|cond| !evaluate_condition(cond, event))
        .map(|cond| cond.kind_str().to_string())
        .collect();
    if !failed_conditions.is_empty() {
        return AutomationEvaluationResult::ConditionsNotMet { failed_conditions };
    }

    let dedupe_key = full_dedupe_key(&rule.id, event.dedupe_key.as_deref());
    let id = format!("auto-{}", Uuid::new_v4());

    match &rule.action {
        AutomationAction::LocalPrivateReminder { title, note } => {
            AutomationEvaluationResult::ExecutedLocalReminder {
                reminder: LocalPrivateReminder {
                    id,
                    rule_id: rule.id.clone(),
                    rule_name: rule.name.clone(),
                    role: rule.role.clone(),
                    title: title.trim().to_string(),
                    note: note.trim().to_string(),
                    created_at: event.occurred_at.clone(),
                    completed: false,
                    dedupe_key,
                },
            }
        }
        AutomationAction::DraftExternalMessage {
            recipient_group,
            subject,
            body,
        } => AutomationEvaluationResult::QueuedExternalReview {
            review_item: ExternalMessageReviewItem {
                id,
                rule_id: rule.id.clone(),
                rule_name: rule.name.clone(),
                role: rule.role.clone(),
                recipient_group: recipient_group.clone(),
                subject: subject.trim().to_string(),
                body: body.trim().to_string(),
                created_at: event.occurred_at.clone(),
                status: "pending_review".to_string(),
                dedupe_key,
            },
        },
    }
}

fn count_open_family_activities(
    conn: &Connection,
    week_start: NaiveDate,
    roles: &[String],
    activation_state: &str,
) -> Option<u32> {
    if activation_state != "active" || !roles.iter().any(|r| r == "parent") {
        return None;
    }
    let end = week_start.checked_add_days(Days::new(7))?;
    let start_str = week_start.to_string();
    let end_str = end.to_string();
    let count: i64 = conn
        .query_row(
            "SELECT COUNT(DISTINCT id)
             FROM family_activities
             WHERE status != 'ended'
               AND scheduled_day < ?2
               AND (
                 scheduled_day >= ?1
                 OR (
                   status != 'planned'
                   AND EXISTS (
                     SELECT 1
                     FROM family_activity_participants p
                     WHERE p.activity_id = family_activities.id
                       AND p.completion_state != 'finished'
                   )
                 )
               )",
            params![start_str, end_str],
            |r| r.get(0),
        )
        .ok()?;
    u32::try_from(count).ok()
}

fn read_automation_state(
    conn: &Connection,
) -> Result<
    (
        Value,
        Vec<AutomationRule>,
        Vec<LocalPrivateReminder>,
        Vec<ExternalMessageReviewItem>,
        Vec<ConsumedAutomationKey>,
    ),
    AutomationError,
> {
    let raw_rules = SettingsStore::try_get(conn, &AUTOMATION_RULES)?.0;
    let raw_reminders = SettingsStore::try_get(conn, &AUTOMATION_REMINDERS)?.0;
    let raw_queue = SettingsStore::try_get(conn, &AUTOMATION_REVIEW_QUEUE)?.0;
    let raw_consumed = SettingsStore::try_get(conn, &AUTOMATION_CONSUMED_KEYS)?.0;

    let rules = parse_rules_value(&raw_rules);
    let reminders = parse_reminders_value(&raw_reminders);
    let queue = parse_review_queue_value(&raw_queue);
    let consumed = parse_consumed_keys_value(&raw_consumed);
    Ok((raw_rules, rules, reminders, queue, consumed))
}

fn commit_automation_updates(
    tx: &Transaction<'_>,
    reminders: &[LocalPrivateReminder],
    reminders_changed: bool,
    queue: &[ExternalMessageReviewItem],
    queue_changed: bool,
    consumed: &[ConsumedAutomationKey],
    consumed_changed: bool,
) -> Result<bool, AutomationError> {
    if reminders_changed {
        let bounded: Vec<&LocalPrivateReminder> = reminders.iter().take(MAX_REMINDERS).collect();
        SettingsStore::set(
            tx,
            AUTOMATION_REMINDERS,
            JsonSetting(serde_json::to_value(bounded)?),
        )?;
    }
    if queue_changed {
        let bounded: Vec<&ExternalMessageReviewItem> =
            queue.iter().take(MAX_REVIEW_QUEUE).collect();
        SettingsStore::set(
            tx,
            AUTOMATION_REVIEW_QUEUE,
            JsonSetting(serde_json::to_value(bounded)?),
        )?;
    }
    if consumed_changed {
        let bounded: Vec<&ConsumedAutomationKey> =
            consumed.iter().take(MAX_CONSUMED_AUTOMATION_KEYS).collect();
        SettingsStore::set(
            tx,
            AUTOMATION_CONSUMED_KEYS,
            JsonSetting(serde_json::to_value(bounded)?),
        )?;
    }
    Ok(reminders_changed || queue_changed || consumed_changed)
}

/// Evaluate due `scheduled_local_time` rules for the active profile.
///
/// Performs zero domain queries when safe mode is active or when no scheduled
/// rule is due for an unconsumed slot. Commits outputs and consumed slot keys
/// atomically inside a `BEGIN IMMEDIATE` SQLite transaction.
pub fn run_scheduled_check(
    conn: &Connection,
    now_rfc3339: Option<&str>,
) -> Result<AutomationRunOutput, AutomationError> {
    let now = resolve_now(now_rfc3339)?;
    if is_safe_mode_active(conn) {
        return Ok(AutomationRunOutput {
            results: Vec::new(),
            state_changed: false,
        });
    }
    let Some((pre_roles, pre_activation)) = active_profile_roles(conn)? else {
        return Ok(AutomationRunOutput {
            results: Vec::new(),
            state_changed: false,
        });
    };

    // Read-only pre-check to avoid querying domain tables when nothing is due.
    let (_, pre_rules, pre_reminders, pre_queue, pre_consumed) = read_automation_state(conn)?;
    let due_pre: Vec<&AutomationRule> = pre_rules
        .iter()
        .filter(|rule| {
            if !rule.enabled
                || rule.trigger != "scheduled_local_time"
                || !pre_roles.iter().any(|r| r == &rule.role)
            {
                return false;
            }
            let Some(schedule) = rule.schedule.as_ref() else {
                return false;
            };
            if !is_schedule_due(schedule, &now) {
                return false;
            }
            let slot_key = schedule_slot_dedupe_key(schedule, &now);
            let full_key = full_dedupe_key(&rule.id, Some(&slot_key));
            !is_key_already_consumed(
                full_key.as_deref(),
                &pre_reminders,
                &pre_queue,
                &pre_consumed,
                &[],
            )
        })
        .collect();

    if due_pre.is_empty() {
        return Ok(AutomationRunOutput {
            results: Vec::new(),
            state_changed: false,
        });
    }

    let needs_revision = due_pre.iter().any(|rule| {
        rule.conditions
            .iter()
            .any(|c| matches!(c, AutomationCondition::DueRevisionCardsGte { .. }))
    });
    let needs_pending = due_pre.iter().any(|rule| {
        rule.conditions
            .iter()
            .any(|c| matches!(c, AutomationCondition::PendingCountGte { .. }))
    });
    let needs_family = due_pre.iter().any(|rule| {
        rule.conditions
            .iter()
            .any(|c| matches!(c, AutomationCondition::UpcomingFamilyEventsGte { .. }))
    });

    // Query real domain counts before opening `BEGIN IMMEDIATE` because
    // `irl_review::pending_queue` opens its own read transaction.
    let counts = ScheduledDomainCounts {
        due_revision_cards: if needs_revision {
            learner_notebook::questions(conn)
                .ok()
                .and_then(|q| u32::try_from(q.len()).ok())
        } else {
            None
        },
        pending_count: if needs_pending {
            local_did(conn).and_then(|did| {
                irl_review::pending_queue(conn, &did, None)
                    .ok()
                    .and_then(|q| u32::try_from(q.len()).ok())
            })
        } else {
            None
        },
        upcoming_family_events: if needs_family {
            count_open_family_activities(conn, local_week_start(&now), &pre_roles, &pre_activation)
        } else {
            None
        },
    };

    // Authoritative atomic commit under `BEGIN IMMEDIATE`.
    let tx = Transaction::new_unchecked(conn, TransactionBehavior::Immediate)?;
    if is_safe_mode_active(&tx) {
        return Ok(AutomationRunOutput {
            results: Vec::new(),
            state_changed: false,
        });
    }
    let Some((roles, _)) = active_profile_roles(&tx)? else {
        return Ok(AutomationRunOutput {
            results: Vec::new(),
            state_changed: false,
        });
    };
    let (_, rules, mut reminders, mut queue, consumed) = read_automation_state(&tx)?;
    let quiet_hours_active = resolve_quiet_hours_active(&tx, &now);
    let occurred_at = now.to_rfc3339();

    let mut results = Vec::new();
    let mut new_consumed_keys = Vec::new();
    let mut reminders_changed = false;
    let mut queue_changed = false;

    for rule in &rules {
        if !rule.enabled || rule.trigger != "scheduled_local_time" {
            continue;
        }
        if !roles.iter().any(|r| r == &rule.role) {
            continue;
        }
        let Some(schedule) = rule.schedule.as_ref() else {
            continue;
        };
        if !is_schedule_due(schedule, &now) {
            continue;
        }
        let slot_key = schedule_slot_dedupe_key(schedule, &now);
        let event = AutomationEvent {
            trigger: "scheduled_local_time".to_string(),
            due_revision_cards: counts.due_revision_cards,
            pending_count: counts.pending_count,
            upcoming_family_events: counts.upcoming_family_events,
            quiet_hours_active,
            topic: None,
            dedupe_key: Some(slot_key),
            occurred_at: occurred_at.clone(),
        };
        let eval = evaluate_rule(rule, &event, &roles, false, &now);
        match eval {
            AutomationEvaluationResult::ExecutedLocalReminder { reminder } => {
                if is_key_already_consumed(
                    reminder.dedupe_key.as_deref(),
                    &reminders,
                    &queue,
                    &consumed,
                    &new_consumed_keys,
                ) {
                    results.push(AutomationEvaluationResult::SkippedDuplicate {
                        dedupe_key: reminder.dedupe_key.unwrap_or_default(),
                    });
                    continue;
                }
                if let Some(key) = &reminder.dedupe_key {
                    new_consumed_keys.push(key.clone());
                }
                reminders.insert(0, reminder.clone());
                reminders_changed = true;
                results.push(AutomationEvaluationResult::ExecutedLocalReminder { reminder });
            }
            AutomationEvaluationResult::QueuedExternalReview { review_item } => {
                if is_key_already_consumed(
                    review_item.dedupe_key.as_deref(),
                    &reminders,
                    &queue,
                    &consumed,
                    &new_consumed_keys,
                ) {
                    results.push(AutomationEvaluationResult::SkippedDuplicate {
                        dedupe_key: review_item.dedupe_key.unwrap_or_default(),
                    });
                    continue;
                }
                if let Some(key) = &review_item.dedupe_key {
                    new_consumed_keys.push(key.clone());
                }
                queue.insert(0, review_item.clone());
                queue_changed = true;
                results.push(AutomationEvaluationResult::QueuedExternalReview { review_item });
            }
            other => results.push(other),
        }
    }

    let consumed_changed = !new_consumed_keys.is_empty();
    let next_consumed = if consumed_changed {
        record_consumed_keys(&consumed, &new_consumed_keys, &occurred_at)
    } else {
        consumed
    };

    let state_changed = commit_automation_updates(
        &tx,
        &reminders,
        reminders_changed,
        &queue,
        queue_changed,
        &next_consumed,
        consumed_changed,
    )?;
    tx.commit()?;
    Ok(AutomationRunOutput {
        results,
        state_changed,
    })
}

/// Evaluate an event-driven trigger (or a single saved rule when `rule_id` is
/// provided) and commit outputs + consumed keys atomically in one SQLite
/// transaction.
pub fn execute_event(
    conn: &Connection,
    mut event: AutomationEvent,
    rule_id: Option<&str>,
    now_rfc3339: Option<&str>,
) -> Result<AutomationRunOutput, AutomationError> {
    let now = match now_rfc3339 {
        Some(raw) => resolve_now(Some(raw))?,
        None => {
            resolve_now(Some(&event.occurred_at)).unwrap_or_else(|_| Local::now().fixed_offset())
        }
    };

    let tx = Transaction::new_unchecked(conn, TransactionBehavior::Immediate)?;
    let safe_mode = is_safe_mode_active(&tx);
    let Some((roles, _)) = active_profile_roles(&tx)? else {
        return Ok(AutomationRunOutput {
            results: Vec::new(),
            state_changed: false,
        });
    };

    let (raw_rules, rules, mut reminders, mut queue, consumed) = read_automation_state(&tx)?;
    if event.quiet_hours_active.is_none() {
        event.quiet_hours_active = resolve_quiet_hours_active(&tx, &now);
    }

    let target_rules: Vec<AutomationRule> = match rule_id {
        Some(id) => {
            if let Some(prohibited) = raw_prohibited_action_for_rule(&raw_rules, id) {
                return Ok(AutomationRunOutput {
                    results: vec![AutomationEvaluationResult::BlockedProhibitedAction {
                        action: prohibited,
                    }],
                    state_changed: false,
                });
            }
            rules.into_iter().filter(|r| r.id == id).collect()
        }
        None => rules
            .into_iter()
            .filter(|r| roles.iter().any(|role| role == &r.role))
            .collect(),
    };

    if target_rules.is_empty() {
        if safe_mode && rule_id.is_some() {
            return Ok(AutomationRunOutput {
                results: vec![AutomationEvaluationResult::BlockedSafeMode],
                state_changed: false,
            });
        }
        return Ok(AutomationRunOutput {
            results: Vec::new(),
            state_changed: false,
        });
    }

    let mut results = Vec::new();
    let mut new_consumed_keys = Vec::new();
    let mut reminders_changed = false;
    let mut queue_changed = false;

    for rule in &target_rules {
        let eval = evaluate_rule(rule, &event, &roles, safe_mode, &now);
        match eval {
            AutomationEvaluationResult::ExecutedLocalReminder { reminder } => {
                if is_key_already_consumed(
                    reminder.dedupe_key.as_deref(),
                    &reminders,
                    &queue,
                    &consumed,
                    &new_consumed_keys,
                ) {
                    results.push(AutomationEvaluationResult::SkippedDuplicate {
                        dedupe_key: reminder.dedupe_key.unwrap_or_default(),
                    });
                    continue;
                }
                if let Some(key) = &reminder.dedupe_key {
                    new_consumed_keys.push(key.clone());
                }
                reminders.insert(0, reminder.clone());
                reminders_changed = true;
                results.push(AutomationEvaluationResult::ExecutedLocalReminder { reminder });
            }
            AutomationEvaluationResult::QueuedExternalReview { review_item } => {
                if is_key_already_consumed(
                    review_item.dedupe_key.as_deref(),
                    &reminders,
                    &queue,
                    &consumed,
                    &new_consumed_keys,
                ) {
                    results.push(AutomationEvaluationResult::SkippedDuplicate {
                        dedupe_key: review_item.dedupe_key.unwrap_or_default(),
                    });
                    continue;
                }
                if let Some(key) = &review_item.dedupe_key {
                    new_consumed_keys.push(key.clone());
                }
                queue.insert(0, review_item.clone());
                queue_changed = true;
                results.push(AutomationEvaluationResult::QueuedExternalReview { review_item });
            }
            other => results.push(other),
        }
    }

    let consumed_changed = !new_consumed_keys.is_empty();
    let next_consumed = if consumed_changed {
        record_consumed_keys(&consumed, &new_consumed_keys, &event.occurred_at)
    } else {
        consumed
    };

    let state_changed = commit_automation_updates(
        &tx,
        &reminders,
        reminders_changed,
        &queue,
        queue_changed,
        &next_consumed,
        consumed_changed,
    )?;
    tx.commit()?;
    Ok(AutomationRunOutput {
        results,
        state_changed,
    })
}

/// Complete or dismiss a local private reminder atomically. Dismissing records
/// the reminder's dedupe key in `automation.consumed_keys` in the same
/// transaction so dismissed items never reappear.
pub fn update_reminder(
    conn: &Connection,
    reminder_id: &str,
    action: ReminderMutation,
) -> Result<bool, AutomationError> {
    let tx = Transaction::new_unchecked(conn, TransactionBehavior::Immediate)?;
    let (_, _, mut reminders, queue, consumed) = read_automation_state(&tx)?;
    let mut reminders_changed = false;
    let mut keys_to_add = Vec::new();

    match action {
        ReminderMutation::Complete => {
            if let Some(target) = reminders.iter_mut().find(|r| r.id == reminder_id) {
                if !target.completed {
                    target.completed = true;
                    reminders_changed = true;
                }
            }
        }
        ReminderMutation::Dismiss => {
            if let Some(pos) = reminders.iter().position(|r| r.id == reminder_id) {
                let removed = reminders.remove(pos);
                reminders_changed = true;
                if let Some(key) = removed.dedupe_key {
                    keys_to_add.push(key);
                }
            }
        }
    }

    let consumed_changed = !keys_to_add.is_empty();
    let next_consumed = if consumed_changed {
        record_consumed_keys(&consumed, &keys_to_add, &Local::now().to_rfc3339())
    } else {
        consumed
    };

    let changed = commit_automation_updates(
        &tx,
        &reminders,
        reminders_changed,
        &queue,
        false,
        &next_consumed,
        consumed_changed,
    )?;
    tx.commit()?;
    Ok(changed)
}

/// Mark an external message draft as manually approved (never auto-sent) or
/// dismiss/discard it atomically while preserving its consumed dedupe key.
pub fn update_review_item(
    conn: &Connection,
    item_id: &str,
    action: ReviewItemMutation,
) -> Result<bool, AutomationError> {
    let tx = Transaction::new_unchecked(conn, TransactionBehavior::Immediate)?;
    let (_, _, reminders, mut queue, consumed) = read_automation_state(&tx)?;
    let mut queue_changed = false;
    let mut keys_to_add = Vec::new();

    match action {
        ReviewItemMutation::ApproveManual => {
            if let Some(target) = queue.iter_mut().find(|item| item.id == item_id) {
                if target.status != "approved_manual" {
                    target.status = "approved_manual".to_string();
                    queue_changed = true;
                }
            }
        }
        ReviewItemMutation::Dismiss => {
            if let Some(pos) = queue.iter().position(|item| item.id == item_id) {
                let removed = queue.remove(pos);
                queue_changed = true;
                if let Some(key) = removed.dedupe_key {
                    keys_to_add.push(key);
                }
            }
        }
    }

    let consumed_changed = !keys_to_add.is_empty();
    let next_consumed = if consumed_changed {
        record_consumed_keys(&consumed, &keys_to_add, &Local::now().to_rfc3339())
    } else {
        consumed
    };

    let changed = commit_automation_updates(
        &tx,
        &reminders,
        false,
        &queue,
        queue_changed,
        &next_consumed,
        consumed_changed,
    )?;
    tx.commit()?;
    Ok(changed)
}

#[cfg(test)]
mod tests {
    use std::sync::{Arc, Barrier, Mutex};
    use std::time::Duration;

    use serde_json::json;

    use super::*;
    use crate::db::executor::{DatabaseExecutor, DatabaseWorkload};
    use crate::db::Database;
    use crate::profile::scope::Admission;

    fn test_db() -> Database {
        let db = Database::open_in_memory().expect("in-memory db");
        db.run_migrations().expect("migrations");
        db
    }

    fn seed_identity(conn: &Connection, roles: &[&str]) {
        let roles_json = serde_json::to_string(roles).unwrap();
        conn.execute(
            "INSERT OR REPLACE INTO local_identity
             (id, stake_address, payment_address, account_roles, activation_state)
             VALUES (1, 'stake_test1', 'addr_test1', ?1, 'active')",
            params![roles_json],
        )
        .unwrap();
    }

    fn seed_rules(conn: &Connection, rules: Value) {
        SettingsStore::set(conn, AUTOMATION_RULES, JsonSetting(rules)).unwrap();
    }

    fn seed_recall_questions(conn: &Connection, count: usize) {
        for i in 0..count {
            conn.execute(
                "INSERT INTO learner_saved_questions (id, question_text, status)
                 VALUES (?1, ?2, 'active')",
                params![format!("q-{i}"), format!("Question {i}")],
            )
            .unwrap();
        }
    }

    fn scheduled_learner_rule() -> Value {
        json!({
            "id": "rule-sched",
            "name": "Weekday evening recall",
            "role": "learner",
            "enabled": true,
            "trigger": "scheduled_local_time",
            "schedule": { "days": ["mon", "tue", "wed", "thu", "fri"], "time": "19:00" },
            "conditions": [
                { "kind": "due_revision_cards_gte", "minCount": 2 },
                { "kind": "outside_quiet_hours", "enabled": true }
            ],
            "action": {
                "kind": "local_private_reminder",
                "title": "Private recall title",
                "note": "Private recall note"
            },
            "updatedAt": "2026-12-15T00:00:00Z"
        })
    }

    fn instructor_draft_rule() -> Value {
        json!({
            "id": "rule-draft",
            "name": "Inbox draft",
            "role": "instructor",
            "enabled": true,
            "trigger": "submission_waiting_review",
            "conditions": [{ "kind": "pending_count_gte", "minCount": 2 }],
            "action": {
                "kind": "draft_external_message",
                "recipientGroup": "learner",
                "subject": "Secret review subject",
                "body": "Secret review body"
            },
            "updatedAt": "2026-12-15T00:00:00Z"
        })
    }

    #[test]
    fn concurrent_windows_racing_on_same_slot_commit_once() {
        let dir = tempfile::tempdir().unwrap();
        let db_path = dir.path().join("profile.db");
        {
            let db = Database::open(&db_path).unwrap();
            db.run_migrations().unwrap();
            seed_identity(db.conn(), &["learner"]);
            seed_recall_questions(db.conn(), 3);
            seed_rules(db.conn(), json!([scheduled_learner_rule()]));
        }

        let threads = 6usize;
        let barrier = Arc::new(Barrier::new(threads));
        let mut handles = Vec::with_capacity(threads);

        for _ in 0..threads {
            let path = db_path.clone();
            let barrier = Arc::clone(&barrier);
            handles.push(std::thread::spawn(move || {
                let db = Database::open(&path).unwrap();
                db.conn().busy_timeout(Duration::from_secs(5)).unwrap();
                barrier.wait();
                run_scheduled_check(db.conn(), Some("2026-12-15T19:00:00+00:00")).unwrap()
            }));
        }

        let mut executed = 0usize;
        for handle in handles {
            let out = handle.join().unwrap();
            executed += out
                .results
                .iter()
                .filter(|r| matches!(r, AutomationEvaluationResult::ExecutedLocalReminder { .. }))
                .count();
        }
        assert_eq!(
            executed, 1,
            "exactly one concurrent window may commit the slot"
        );

        let db = Database::open(&db_path).unwrap();
        let (_, _, reminders, _, consumed) = read_automation_state(db.conn()).unwrap();
        assert_eq!(reminders.len(), 1);
        assert_eq!(consumed.len(), 1);
        assert_eq!(consumed[0].key, "rule-sched:sched:2026-12-15:19:00");
    }

    #[test]
    fn concurrent_event_driven_duplicates_commit_once_without_raw_bodies() {
        let dir = tempfile::tempdir().unwrap();
        let db_path = dir.path().join("events.db");
        {
            let db = Database::open(&db_path).unwrap();
            db.run_migrations().unwrap();
            seed_identity(db.conn(), &["learner", "instructor"]);
            seed_rules(db.conn(), json!([instructor_draft_rule()]));
        }

        let threads = 5usize;
        let barrier = Arc::new(Barrier::new(threads));
        let mut handles = Vec::with_capacity(threads);

        for _ in 0..threads {
            let path = db_path.clone();
            let barrier = Arc::clone(&barrier);
            handles.push(std::thread::spawn(move || {
                let db = Database::open(&path).unwrap();
                db.conn().busy_timeout(Duration::from_secs(5)).unwrap();
                barrier.wait();
                execute_event(
                    db.conn(),
                    AutomationEvent {
                        trigger: "submission_waiting_review".to_string(),
                        due_revision_cards: None,
                        pending_count: Some(3),
                        upcoming_family_events: None,
                        quiet_hours_active: Some(false),
                        topic: Some("Confidential student submission title".to_string()),
                        dedupe_key: Some("instructor-inbox:s1,s2,s3".to_string()),
                        occurred_at: "2026-12-15T20:00:00Z".to_string(),
                    },
                    None,
                    None,
                )
                .unwrap()
            }));
        }

        let mut queued = 0usize;
        let mut duplicates = 0usize;
        for handle in handles {
            let out = handle.join().unwrap();
            for result in out.results {
                match result {
                    AutomationEvaluationResult::QueuedExternalReview { review_item } => {
                        assert_eq!(review_item.status, "pending_review");
                        queued += 1;
                    }
                    AutomationEvaluationResult::SkippedDuplicate { .. } => {
                        duplicates += 1;
                    }
                    other => panic!("unexpected outcome: {other:?}"),
                }
            }
        }
        assert_eq!(queued, 1);
        assert_eq!(duplicates, threads - 1);

        let db = Database::open(&db_path).unwrap();
        let (_, _, _, queue, consumed) = read_automation_state(db.conn()).unwrap();
        assert_eq!(queue.len(), 1);
        assert_eq!(consumed.len(), 1);
        let raw_consumed = serde_json::to_string(&consumed).unwrap();
        assert!(raw_consumed.contains("rule-draft:instructor-inbox:s1,s2,s3"));
        assert!(!raw_consumed.contains("Confidential student submission title"));
        assert!(!raw_consumed.contains("Secret review subject"));
        assert!(!raw_consumed.contains("Secret review body"));
    }

    #[test]
    fn failed_transaction_rolls_back_atomically_and_retry_succeeds() {
        let db = test_db();
        seed_identity(db.conn(), &["learner"]);
        seed_recall_questions(db.conn(), 2);
        seed_rules(db.conn(), json!([scheduled_learner_rule()]));

        // Simulate a write failure after `automation.reminders` is written but
        // before `automation.consumed_keys` commits.
        db.conn()
            .execute_batch(
                "CREATE TRIGGER fail_consumed_write
                 BEFORE INSERT ON app_settings
                 WHEN NEW.key = 'automation.consumed_keys'
                 BEGIN
                   SELECT RAISE(ABORT, 'simulated disk error');
                 END;",
            )
            .unwrap();

        let err = run_scheduled_check(db.conn(), Some("2026-12-15T19:00:00+00:00"))
            .expect_err("expected simulated failure");
        assert!(err.to_string().contains("simulated disk error"));

        // Both reminder output and consumed key must be rolled back.
        let (_, _, reminders, _, consumed) = read_automation_state(db.conn()).unwrap();
        assert!(reminders.is_empty(), "reminder write must roll back");
        assert!(consumed.is_empty(), "consumed key must not be persisted");

        // Remove the fault and retry: commits both atomically.
        db.conn()
            .execute_batch("DROP TRIGGER fail_consumed_write;")
            .unwrap();
        let retry = run_scheduled_check(db.conn(), Some("2026-12-15T19:01:00+00:00")).unwrap();
        assert!(retry.state_changed);
        assert!(matches!(
            retry.results.as_slice(),
            [AutomationEvaluationResult::ExecutedLocalReminder { .. }]
        ));

        let (_, _, reminders, _, consumed) = read_automation_state(db.conn()).unwrap();
        assert_eq!(reminders.len(), 1);
        assert_eq!(consumed.len(), 1);
    }

    #[test]
    fn safe_mode_and_quiet_hours_block_execution_with_zero_side_effects() {
        let db = test_db();
        seed_identity(db.conn(), &["learner"]);
        seed_recall_questions(db.conn(), 3);
        seed_rules(db.conn(), json!([scheduled_learner_rule()]));

        // Safe mode enabled blocks both scheduled and event-driven execution.
        SettingsStore::set(db.conn(), PLUGINS_SAFE_MODE, true).unwrap();
        let sched = run_scheduled_check(db.conn(), Some("2026-12-15T19:00:00+00:00")).unwrap();
        assert!(!sched.state_changed);
        assert!(sched.results.is_empty());

        let evt = execute_event(
            db.conn(),
            AutomationEvent {
                trigger: "scheduled_local_time".to_string(),
                due_revision_cards: Some(3),
                pending_count: None,
                upcoming_family_events: None,
                quiet_hours_active: Some(false),
                topic: None,
                dedupe_key: Some("sched:2026-12-15:19:00".to_string()),
                occurred_at: "2026-12-15T19:00:00+00:00".to_string(),
            },
            Some("rule-sched"),
            Some("2026-12-15T19:00:00+00:00"),
        )
        .unwrap();
        assert!(!evt.state_changed);
        assert_eq!(
            evt.results,
            vec![AutomationEvaluationResult::BlockedSafeMode]
        );

        // Disable safe mode, enable overnight quiet hours 22:00-07:00.
        SettingsStore::set(db.conn(), PLUGINS_SAFE_MODE, false).unwrap();
        SettingsStore::set(db.conn(), NOTIFICATIONS_QUIET_HOURS_ENABLED, true).unwrap();
        SettingsStore::set(
            db.conn(),
            NOTIFICATIONS_QUIET_HOURS_START,
            "22:00".to_string(),
        )
        .unwrap();
        SettingsStore::set(
            db.conn(),
            NOTIFICATIONS_QUIET_HOURS_END,
            "07:00".to_string(),
        )
        .unwrap();

        let during_quiet =
            run_scheduled_check(db.conn(), Some("2026-12-15T22:30:00+00:00")).unwrap();
        assert!(!during_quiet.state_changed);
        assert_eq!(
            during_quiet.results,
            vec![AutomationEvaluationResult::ConditionsNotMet {
                failed_conditions: vec!["outside_quiet_hours".to_string()],
            }]
        );
    }

    #[test]
    fn dismissal_and_discard_prevent_replay_while_next_day_runs() {
        let db = test_db();
        seed_identity(db.conn(), &["learner", "instructor"]);
        seed_recall_questions(db.conn(), 2);
        seed_rules(
            db.conn(),
            json!([scheduled_learner_rule(), instructor_draft_rule()]),
        );

        let tue = run_scheduled_check(db.conn(), Some("2026-12-15T19:00:00+00:00")).unwrap();
        let reminder_id = match &tue.results[0] {
            AutomationEvaluationResult::ExecutedLocalReminder { reminder } => reminder.id.clone(),
            other => panic!("expected reminder, got {other:?}"),
        };

        assert!(update_reminder(db.conn(), &reminder_id, ReminderMutation::Dismiss).unwrap());
        let (_, _, reminders, _, _) = read_automation_state(db.conn()).unwrap();
        assert!(reminders.is_empty());

        // Same day replay is skipped.
        let replay = run_scheduled_check(db.conn(), Some("2026-12-15T19:05:00+00:00")).unwrap();
        assert!(!replay.state_changed);
        assert!(replay.results.is_empty());

        // Next scheduled day (Wednesday) still runs.
        let wed = run_scheduled_check(db.conn(), Some("2026-12-16T19:00:00+00:00")).unwrap();
        assert!(wed.state_changed);
        assert!(matches!(
            wed.results.as_slice(),
            [AutomationEvaluationResult::ExecutedLocalReminder { .. }]
        ));

        // Discard external draft: never reappears on inbox refresh.
        let draft_out = execute_event(
            db.conn(),
            AutomationEvent {
                trigger: "submission_waiting_review".to_string(),
                due_revision_cards: None,
                pending_count: Some(2),
                upcoming_family_events: None,
                quiet_hours_active: Some(false),
                topic: None,
                dedupe_key: Some("instructor-inbox:s1,s2".to_string()),
                occurred_at: "2026-12-15T20:00:00Z".to_string(),
            },
            None,
            None,
        )
        .unwrap();
        let draft_id = match &draft_out.results[0] {
            AutomationEvaluationResult::QueuedExternalReview { review_item } => {
                review_item.id.clone()
            }
            other => panic!("expected review draft, got {other:?}"),
        };
        assert!(update_review_item(db.conn(), &draft_id, ReviewItemMutation::Dismiss).unwrap());

        let refresh = execute_event(
            db.conn(),
            AutomationEvent {
                trigger: "submission_waiting_review".to_string(),
                due_revision_cards: None,
                pending_count: Some(2),
                upcoming_family_events: None,
                quiet_hours_active: Some(false),
                topic: None,
                dedupe_key: Some("instructor-inbox:s1,s2".to_string()),
                occurred_at: "2026-12-15T20:05:00Z".to_string(),
            },
            None,
            None,
        )
        .unwrap();
        assert!(!refresh.state_changed);
        assert!(matches!(
            refresh.results.as_slice(),
            [AutomationEvaluationResult::SkippedDuplicate { .. }]
        ));
    }

    #[test]
    fn prohibited_actions_are_refused_with_zero_side_effects() {
        let db = test_db();
        seed_identity(db.conn(), &["learner", "instructor", "parent"]);
        for action in PROHIBITED_AUTOMATION_ACTIONS {
            seed_rules(
                db.conn(),
                json!([{
                    "id": "rule-bad",
                    "name": "Bad rule",
                    "role": "learner",
                    "enabled": true,
                    "trigger": "learning_goal_added",
                    "conditions": [],
                    "action": { "kind": action },
                    "updatedAt": "2026-12-15T00:00:00Z"
                }]),
            );
            let out = execute_event(
                db.conn(),
                AutomationEvent {
                    trigger: "learning_goal_added".to_string(),
                    due_revision_cards: None,
                    pending_count: None,
                    upcoming_family_events: None,
                    quiet_hours_active: Some(false),
                    topic: Some("Math".to_string()),
                    dedupe_key: Some("goal:1".to_string()),
                    occurred_at: "2026-12-15T12:00:00Z".to_string(),
                },
                Some("rule-bad"),
                None,
            )
            .unwrap();
            assert!(!out.state_changed);
            assert_eq!(
                out.results,
                vec![AutomationEvaluationResult::BlockedProhibitedAction {
                    action: (*action).to_string()
                }]
            );
        }
    }

    #[tokio::test]
    async fn locked_profile_lease_rejects_scheduled_execution_before_touching_db() {
        let db = test_db();
        seed_identity(db.conn(), &["learner"]);
        seed_recall_questions(db.conn(), 2);
        seed_rules(db.conn(), json!([scheduled_learner_rule()]));

        let shared = Arc::new(Mutex::new(Some(db)));
        let executor = DatabaseExecutor::new(Arc::clone(&shared));
        let admission = Admission::default();
        let rev = admission.revision();
        let session = admission.begin_start(&rev).expect("start session");
        assert!(admission.open(&session));
        let lease = admission.admit(&session).expect("admit active session");

        // Lock the profile before the automation job executes.
        admission.close();

        let err = executor
            .execute(
                DatabaseWorkload::Learner,
                lease,
                "automation.run-scheduled",
                |db| {
                    run_scheduled_check(db.conn(), Some("2026-12-15T19:00:00+00:00"))
                        .map_err(|e| e.to_string())
                },
            )
            .await
            .expect_err("locked profile lease must reject automation execution");
        assert!(err.contains("locked") || err.contains("changed"));

        let guard = shared.lock().unwrap();
        let db = guard.as_ref().unwrap();
        let (_, _, reminders, _, consumed) = read_automation_state(db.conn()).unwrap();
        assert!(reminders.is_empty());
        assert!(consumed.is_empty());
    }
}
