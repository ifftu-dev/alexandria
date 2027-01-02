// SPDX-License-Identifier: AGPL-3.0-or-later
//! Notification availability, quiet hours, and communication preferences.
//!
//! Standalone `SettingKey` definitions live in [`settings`] so the shared
//! settings track can wire them into `settings::registry`. Enforcement reads
//! directly from the active profile's `app_settings` table via
//! [`SettingsStore`].

use std::collections::HashSet;
use std::sync::{Mutex, OnceLock};

use chrono::Timelike;
use rusqlite::Connection;

use crate::domain::notification::NotificationKind;
use crate::settings::{
    registry::{Scope, SettingKey},
    SettingsStore,
};

/// Standalone Track 10 notification setting keys for registry integration.
pub mod settings {
    use super::{Scope, SettingKey};

    pub const NOTIFICATIONS_AVAILABILITY: SettingKey<String> = SettingKey {
        key: "notifications.availability",
        scope: Scope::Sync,
        allowed_values: Some(&["available", "focus", "dnd"]),
        category: "Notifications",
        label: "Availability status",
        description: "Available delivers banners normally; Focus and Do Not Disturb silence non-urgent interruptions while keeping your inbox updated.",
        default: || "available".to_string(),
    };

    pub const NOTIFICATIONS_QUIET_HOURS_ENABLED: SettingKey<bool> = SettingKey {
        key: "notifications.quiet_hours_enabled",
        scope: Scope::Sync,
        allowed_values: None,
        category: "Notifications",
        label: "Quiet hours",
        description: "Silence non-urgent notification banners during a scheduled daily window.",
        default: || false,
    };

    pub const NOTIFICATIONS_QUIET_HOURS_START: SettingKey<String> = SettingKey {
        key: "notifications.quiet_hours_start",
        scope: Scope::Sync,
        allowed_values: None,
        category: "Notifications",
        label: "Quiet hours start",
        description: "Local 24-hour time (HH:MM) when quiet hours begin.",
        default: || "22:00".to_string(),
    };

    pub const NOTIFICATIONS_QUIET_HOURS_END: SettingKey<String> = SettingKey {
        key: "notifications.quiet_hours_end",
        scope: Scope::Sync,
        allowed_values: None,
        category: "Notifications",
        label: "Quiet hours end",
        description: "Local 24-hour time (HH:MM) when quiet hours end.",
        default: || "07:00".to_string(),
    };

    pub const NOTIFICATIONS_ALLOW_URGENT_OVERRIDE: SettingKey<bool> = SettingKey {
        key: "notifications.allow_urgent_override",
        scope: Scope::Sync,
        allowed_values: None,
        category: "Notifications",
        label: "Allow urgent safety alerts during quiet hours",
        description:
            "Let urgent safety alerts interrupt even during quiet hours, Focus, or Do Not Disturb.",
        default: || true,
    };

    pub const NOTIFICATIONS_COMM_CLASSROOM: SettingKey<bool> = SettingKey {
        key: "notifications.comm_classroom",
        scope: Scope::Sync,
        allowed_values: None,
        category: "Notifications",
        label: "Classroom activity notifications",
        description: "Notify about classroom calls and join requests.",
        default: || true,
    };

    pub const NOTIFICATIONS_COMM_CREDENTIALS: SettingKey<bool> = SettingKey {
        key: "notifications.comm_credentials",
        scope: Scope::Sync,
        allowed_values: None,
        category: "Notifications",
        label: "Credential notifications",
        description: "Notify when new credentials are issued to your profile.",
        default: || true,
    };

    pub const NOTIFICATIONS_COMM_INTERVIEWS: SettingKey<bool> = SettingKey {
        key: "notifications.comm_interviews",
        scope: Scope::Sync,
        allowed_values: None,
        category: "Notifications",
        label: "Interviews, offers, and requests",
        description: "Notify about interview invitations, open rooms, offers, access requests, and assessment requests.",
        default: || true,
    };
}

/// Parse a 24-hour `HH:MM` string into minutes since midnight (`0..1440`).
pub fn parse_hhmm(value: &str) -> Option<u16> {
    let trimmed = value.trim();
    let (h_str, m_str) = trimmed.split_once(':')?;
    if h_str.len() != 2 || m_str.len() != 2 {
        return None;
    }
    let hours: u16 = h_str.parse().ok()?;
    let minutes: u16 = m_str.parse().ok()?;
    if hours >= 24 || minutes >= 60 {
        return None;
    }
    Some(hours * 60 + minutes)
}

/// Whether `now_minutes` falls inside `[start_minutes, end_minutes)`.
/// Supports overnight windows where `start_minutes > end_minutes` (e.g. 22:00–07:00).
/// An equal start and end is an empty window.
pub fn is_within_quiet_hours(now_minutes: u16, start_minutes: u16, end_minutes: u16) -> bool {
    if start_minutes == end_minutes {
        return false;
    }
    if start_minutes < end_minutes {
        now_minutes >= start_minutes && now_minutes < end_minutes
    } else {
        now_minutes >= start_minutes || now_minutes < end_minutes
    }
}

/// Whether the learner's communication category preferences allow recording
/// notifications of `kind`. Urgent safety alerts are always allowed.
pub fn allows_kind(conn: &Connection, kind: NotificationKind) -> bool {
    use NotificationKind as K;
    match kind {
        K::ClassroomCallStarted | K::ClassroomJoinRequested => {
            SettingsStore::get(conn, settings::NOTIFICATIONS_COMM_CLASSROOM)
        }
        K::CredentialIssued => SettingsStore::get(conn, settings::NOTIFICATIONS_COMM_CREDENTIALS),
        K::InterviewInvited
        | K::InterviewRoomOpened
        | K::OfferSent
        | K::AccessRequested
        | K::AssessmentRequested
        | K::ApplicationStageChanged
        | K::ApplicationNotice
        | K::ApplicationClosed
        | K::ApplicationInterviewOffered
        | K::InterviewFeedbackSent
        | K::InterviewFeedbackOverdue => {
            SettingsStore::get(conn, settings::NOTIFICATIONS_COMM_INTERVIEWS)
        }
        K::GuardianSafetyAlert
        | K::GuardianLearningUpdate
        | K::GuardianRequest
        | K::GuardianApprovalRequested
        | K::GuardianApprovalAllowed
        | K::GuardianApprovalDeclined
        | K::GuardianApprovalWithdrawn
        | K::CouncilReport
        | K::CourseMatch
        | K::Generic => true,
    }
}

/// Whether a recorded notification of `kind` may interrupt with an OS banner
/// at `local_minutes` since midnight, given availability and quiet hours.
pub fn should_interrupt_at(conn: &Connection, kind: NotificationKind, local_minutes: u16) -> bool {
    if kind == NotificationKind::GuardianSafetyAlert
        && SettingsStore::get(conn, settings::NOTIFICATIONS_ALLOW_URGENT_OVERRIDE)
    {
        return true;
    }
    let availability = SettingsStore::get(conn, settings::NOTIFICATIONS_AVAILABILITY);
    if matches!(availability.as_str(), "focus" | "dnd") {
        return false;
    }
    if SettingsStore::get(conn, settings::NOTIFICATIONS_QUIET_HOURS_ENABLED) {
        let start = SettingsStore::get(conn, settings::NOTIFICATIONS_QUIET_HOURS_START);
        let end = SettingsStore::get(conn, settings::NOTIFICATIONS_QUIET_HOURS_END);
        if let (Some(s), Some(e)) = (parse_hhmm(&start), parse_hhmm(&end)) {
            if is_within_quiet_hours(local_minutes, s, e) {
                return false;
            }
        }
    }
    true
}

/// Same as [`should_interrupt_at`], evaluated at the device's current local time.
pub fn should_interrupt_now(conn: &Connection, kind: NotificationKind) -> bool {
    let now = chrono::Local::now();
    let minutes = (now.hour() as u16) * 60 + (now.minute() as u16);
    should_interrupt_at(conn, kind, minutes)
}

fn suppressed_banner_ids() -> &'static Mutex<HashSet<String>> {
    static IDS: OnceLock<Mutex<HashSet<String>>> = OnceLock::new();
    IDS.get_or_init(|| Mutex::new(HashSet::new()))
}

/// Mark a recorded notification row as silenced for OS banner interruption
/// (quiet hours / Focus / DND).
pub(crate) fn mark_banner_suppressed(notification_id: &str) {
    if let Ok(mut set) = suppressed_banner_ids().lock() {
        if set.len() >= 1024 {
            set.clear();
        }
        set.insert(notification_id.to_string());
    }
}

/// Returns `true` if `notification_id` was marked silenced by quiet hours or
/// availability when recorded, consuming the marker.
pub(crate) fn take_banner_suppressed(notification_id: &str) -> bool {
    suppressed_banner_ids()
        .lock()
        .map(|mut set| set.remove(notification_id))
        .unwrap_or(false)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db::Database;

    fn db() -> Database {
        let db = Database::open_in_memory().expect("open in-memory");
        db.run_migrations().expect("migrate");
        db
    }

    #[test]
    fn parse_hhmm_validates_strict_24h_format() {
        assert_eq!(parse_hhmm("00:00"), Some(0));
        assert_eq!(parse_hhmm("07:30"), Some(450));
        assert_eq!(parse_hhmm("22:00"), Some(1320));
        assert_eq!(parse_hhmm("23:59"), Some(1439));
        assert_eq!(parse_hhmm("24:00"), None);
        assert_eq!(parse_hhmm("12:60"), None);
        assert_eq!(parse_hhmm("7:00"), None);
        assert_eq!(parse_hhmm("bad"), None);
    }

    #[test]
    fn quiet_hours_handles_overnight_and_same_day_windows() {
        // Overnight 22:00..07:00
        let start = parse_hhmm("22:00").unwrap();
        let end = parse_hhmm("07:00").unwrap();
        assert!(is_within_quiet_hours(
            parse_hhmm("22:00").unwrap(),
            start,
            end
        ));
        assert!(is_within_quiet_hours(
            parse_hhmm("23:30").unwrap(),
            start,
            end
        ));
        assert!(is_within_quiet_hours(
            parse_hhmm("02:15").unwrap(),
            start,
            end
        ));
        assert!(is_within_quiet_hours(
            parse_hhmm("06:59").unwrap(),
            start,
            end
        ));
        assert!(!is_within_quiet_hours(
            parse_hhmm("07:00").unwrap(),
            start,
            end
        ));
        assert!(!is_within_quiet_hours(
            parse_hhmm("14:00").unwrap(),
            start,
            end
        ));
        assert!(!is_within_quiet_hours(
            parse_hhmm("21:59").unwrap(),
            start,
            end
        ));

        // Same-day 13:00..15:00
        let d_start = parse_hhmm("13:00").unwrap();
        let d_end = parse_hhmm("15:00").unwrap();
        assert!(is_within_quiet_hours(
            parse_hhmm("13:00").unwrap(),
            d_start,
            d_end
        ));
        assert!(is_within_quiet_hours(
            parse_hhmm("14:30").unwrap(),
            d_start,
            d_end
        ));
        assert!(!is_within_quiet_hours(
            parse_hhmm("15:00").unwrap(),
            d_start,
            d_end
        ));
        assert!(!is_within_quiet_hours(
            parse_hhmm("12:59").unwrap(),
            d_start,
            d_end
        ));

        // Equal start and end is never quiet.
        assert!(!is_within_quiet_hours(600, 600, 600));
    }

    #[test]
    fn availability_and_quiet_hours_control_interruptions_with_safety_override() {
        let db = db();
        let conn = db.conn();

        // Default available + quiet hours off -> interrupts.
        assert!(should_interrupt_at(
            conn,
            NotificationKind::ClassroomCallStarted,
            1380
        ));

        // Quiet hours on (22:00..07:00) silences at 23:00, allows at 09:00.
        SettingsStore::set(conn, settings::NOTIFICATIONS_QUIET_HOURS_ENABLED, true).unwrap();
        assert!(!should_interrupt_at(
            conn,
            NotificationKind::ClassroomCallStarted,
            23 * 60
        ));
        assert!(should_interrupt_at(
            conn,
            NotificationKind::ClassroomCallStarted,
            9 * 60
        ));
        // Urgent safety alert breaks through by default.
        assert!(should_interrupt_at(
            conn,
            NotificationKind::GuardianSafetyAlert,
            23 * 60
        ));

        // Focus / DND silences even outside quiet hours.
        SettingsStore::set(conn, settings::NOTIFICATIONS_AVAILABILITY, "focus".into()).unwrap();
        assert!(!should_interrupt_at(
            conn,
            NotificationKind::InterviewInvited,
            9 * 60
        ));
        assert!(should_interrupt_at(
            conn,
            NotificationKind::GuardianSafetyAlert,
            9 * 60
        ));

        // Turning urgent override off respects quiet/DND even for safety alerts.
        SettingsStore::set(conn, settings::NOTIFICATIONS_ALLOW_URGENT_OVERRIDE, false).unwrap();
        assert!(!should_interrupt_at(
            conn,
            NotificationKind::GuardianSafetyAlert,
            9 * 60
        ));
    }

    #[test]
    fn communication_category_toggles_filter_kinds() {
        let db = db();
        let conn = db.conn();

        SettingsStore::set(conn, settings::NOTIFICATIONS_COMM_CLASSROOM, false).unwrap();
        assert!(!allows_kind(conn, NotificationKind::ClassroomCallStarted));
        assert!(!allows_kind(conn, NotificationKind::ClassroomJoinRequested));
        assert!(allows_kind(conn, NotificationKind::CredentialIssued));
        assert!(allows_kind(conn, NotificationKind::InterviewInvited));

        SettingsStore::set(conn, settings::NOTIFICATIONS_COMM_CREDENTIALS, false).unwrap();
        assert!(!allows_kind(conn, NotificationKind::CredentialIssued));

        SettingsStore::set(conn, settings::NOTIFICATIONS_COMM_INTERVIEWS, false).unwrap();
        assert!(!allows_kind(conn, NotificationKind::InterviewInvited));
        assert!(!allows_kind(conn, NotificationKind::OfferSent));
        assert!(allows_kind(conn, NotificationKind::GuardianSafetyAlert));
    }
}
