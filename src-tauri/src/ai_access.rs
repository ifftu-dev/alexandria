//! AI access: who may use which model, when, and which lesson text a model
//! may see. Chat, the lesson tutor, Studio runs, provider sign-in, chat
//! actions and course notes all ask here.
//!
//! * [`may_use`]: may the profile's holder send to this connection now. The
//!   age band is computed from the local identity's birthdate at every call,
//!   so a corrected birthdate applies at the next send. Under 13: models on
//!   the device or the learner's own network only, because providers expect
//!   zero data retention or COPPA-grade handling for children's data, which
//!   Alexandria cannot verify on a user's key. 13 to 17: never a vendor whose
//!   terms require users to be 18 or older, and every other remote endpoint
//!   needs a linked guardian's approval for that connection at that endpoint.
//! * [`may_connect`]: the part of those rules no guardian approval can lift,
//!   for setting a connection up (provider sign-in, the connection form,
//!   listing models, asking for approval).
//! * [`may_use_remote_service`]: the under-13 rule for the one fixed remote
//!   service that is not a model connection (Optional AI checks).
//! * [`no_attempt_in_progress`]: every AI surface refuses while an
//!   assessment attempt or interview check runs; chat and the tutor record
//!   the refusal as an integrity flag (see [`Surface`]). The one model call
//!   made during a live session is the generated-probe run
//!   (`crate::assessment::llm_probe`), a separate one-shot run type for the
//!   attempt's own follow-ups that never goes through chat; it still asks
//!   [`may_use`].
//! * [`visible_lesson`]: which lesson a model may see (text lessons only).
//! * Guardian approvals: [`request_approval`] and [`approvals`] put model
//!   connections through the one guardian approval queue
//!   (`crate::guardian_approval`), which also carries its sync, answers,
//!   withdrawals and notifications. An answer is bound to the endpoint asked
//!   about. Guardians see a connection's name, endpoint and model, never
//!   chat content.
//!
//! Every refusal is a typed [`AccessDenied`]; chat shows its string code
//! (`ai_chat::vocab::refused`), the tutor and Studio runs map it to their
//! error once (`alexandria_studio::access::run_error`).

use alexandria_ai::endpoint::Location;
use alexandria_learning_contracts::model_tasks::{KeyOwner, ModelTask, Tier};
use alexandria_studio::model::{StudioConnection, StudioDocument};
use alexandria_studio::provider as studio_provider;
use rusqlite::{Connection, OptionalExtension};

pub use crate::domain::guardian_approval::GuardianApproval;
use crate::guardian_approval::{
    self, ApprovalPayload, GuardianRequestKind, GuardianRequestStatus, WardApproval,
};
use crate::settings::{
    registry::{Scope, SettingKey},
    SettingsStore,
};
pub use alexandria_studio::access::{visible_lesson, AccessDenied, Reader};

/// Standalone Track 09 AI & memory setting keys.
///
/// The shared settings track registers these in `settings::registry` so the
/// frontend `useSetting` composable and cross-device sync expose them. Until
/// then, `SettingsStore::get` / `try_get` / `set` read and persist them
/// directly in the active profile's `app_settings` table.
pub mod settings {
    use super::{Scope, SettingKey};

    /// Refuse remote model connections and remote AI services with no silent
    /// fallback to a remote provider.
    pub const AI_LOCAL_ONLY: SettingKey<bool> = SettingKey {
        key: "ai.local_only",
        scope: Scope::Sync,
        allowed_values: None,
        category: "AI",
        label: "Use local models only",
        description: "Keep AI requests on this device or your own network. Remote providers are refused with no silent fallback.",
        default: || false,
    };

    /// Whether approved learning memory items are included in AI chat prompts.
    /// Turning this off stops sending memory without deleting saved items.
    pub const AI_MEMORY_ENABLED: SettingKey<bool> = SettingKey {
        key: "ai.memory_enabled",
        scope: Scope::Sync,
        allowed_values: None,
        category: "AI",
        label: "Include saved learning memory in chat",
        description: "Send approved learning preferences and observations with chat requests. Turning this off keeps existing items on this device without sending them.",
        default: || true,
    };

    /// Whether AI replies may suggest new memory items for explicit learner
    /// review. Proposals are never saved automatically.
    pub const AI_MEMORY_PROPOSALS_ENABLED: SettingKey<bool> = SettingKey {
        key: "ai.memory_proposals_enabled",
        scope: Scope::Sync,
        allowed_values: None,
        category: "AI",
        label: "Allow memory suggestions for review",
        description: "Let AI replies propose new memory items for you to approve, edit, or dismiss. Nothing is saved without your approval.",
        default: || true,
    };
}

/// Whether this profile refuses remote AI connections and remote AI services.
/// Fail-closed: an unreadable setting row refuses remote access rather than
/// falling back silently.
pub fn local_only(conn: &Connection) -> Result<bool, AccessDenied> {
    SettingsStore::try_get(conn, &settings::AI_LOCAL_ONLY)
        .map_err(|_| AccessDenied::Storage("settings"))
}

/// Whether approved learning memory may be included in AI chat requests.
/// Fail-closed: an unreadable setting row withholds memory.
pub fn memory_enabled(conn: &Connection) -> Result<bool, AccessDenied> {
    SettingsStore::try_get(conn, &settings::AI_MEMORY_ENABLED)
        .map_err(|_| AccessDenied::Storage("settings"))
}

/// Whether AI replies may propose new memory items for explicit review.
/// Fail-closed: an unreadable setting row suppresses proposals.
pub fn memory_proposals_enabled(conn: &Connection) -> Result<bool, AccessDenied> {
    SettingsStore::try_get(conn, &settings::AI_MEMORY_PROPOSALS_ENABLED)
        .map_err(|_| AccessDenied::Storage("settings"))
}

fn refuse_remote_if_local_only(conn: &Connection) -> Result<(), AccessDenied> {
    if local_only(conn)? {
        return Err(AccessDenied::Invalid(
            "remote AI is turned off by your local-only preference; no remote fallback is allowed"
                .into(),
        ));
    }
    Ok(())
}

/// How vendor terms and guardian rules see the profile's holder.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum AgeBand {
    Adult,
    /// 13 to 17.
    Teen,
    /// Under 13.
    Child,
}

fn age_band(conn: &Connection) -> Result<AgeBand, AccessDenied> {
    let birthdate: Option<String> = conn
        .query_row(
            "SELECT birthdate FROM local_identity WHERE id = 1",
            [],
            |r| r.get(0),
        )
        .optional()
        .map_err(|_| AccessDenied::Storage("profile"))?
        .flatten();
    let today = chrono::Utc::now().date_naive();
    Ok(match birthdate.as_deref() {
        Some(b) if crate::domain::identity::is_younger_than(b, 13, today) => AgeBand::Child,
        Some(b) if crate::domain::identity::is_minor(b, today) => AgeBand::Teen,
        _ => AgeBand::Adult,
    })
}

fn remote(connection: &StudioConnection) -> Result<bool, AccessDenied> {
    // The only failure is an unknown location, which is invalid input.
    let location = studio_provider::location(connection).map_err(|error| match error {
        alexandria_studio::Error::Invalid(message) => AccessDenied::Invalid(message),
        other => AccessDenied::Invalid(other.to_string()),
    })?;
    Ok(location == Location::Remote)
}

/// May the profile's holder send to `connection` now: it is enabled and
/// answers text, and the age rules allow it (see the module docs).
pub fn may_use(conn: &Connection, connection: &StudioConnection) -> Result<(), AccessDenied> {
    if !connection.enabled {
        return Err(AccessDenied::ConnectionDisabled);
    }
    if connection.capability != "text" {
        return Err(AccessDenied::WrongCapability);
    }
    if !remote(connection)? {
        return Ok(());
    }
    refuse_remote_if_local_only(conn)?;
    let band = age_band(conn)?;
    if band == AgeBand::Adult {
        return Ok(());
    }
    refuse_for_minors(&connection.endpoint, band)?;
    match latest_decision(conn, &connection.id, &connection.endpoint)? {
        Some(GuardianRequestStatus::Approved) => Ok(()),
        Some(GuardianRequestStatus::Pending) => Err(AccessDenied::GuardianPending),
        Some(_) => Err(AccessDenied::GuardianDeclined),
        None => Err(AccessDenied::GuardianRequired),
    }
}

/// The two destinations an app model task can actually use.
pub(crate) enum Destination<'a> {
    Connection(&'a StudioConnection),
    DecisionService,
}

/// Authorize the row at the selected destination, before resolving it or
/// reading its credential. A deployment-held key is never available here.
pub(crate) fn may_send(
    db: &Connection,
    task: ModelTask,
    destination: Destination<'_>,
) -> Result<(), AccessDenied> {
    let row = task.row();
    if matches!(row.key_owner, KeyOwner::Person | KeyOwner::Author) {
        match (row.tier, destination) {
            (Tier::Decision, Destination::DecisionService) => return may_use_remote_service(db),
            (Tier::Cheap | Tier::Strong, Destination::Connection(c)) => return may_use(db, c),
            (Tier::Local, Destination::Connection(c)) if !remote(c)? => return may_use(db, c),
            _ => {}
        }
    }
    Err(AccessDenied::Invalid(
        "This task cannot use this destination".into(),
    ))
}

/// May the profile's holder set `connection` up at all: the refusals no
/// guardian approval can lift. A teen may connect a remote model that is not
/// adults-only and then needs a guardian's approval to use it.
pub fn may_connect(conn: &Connection, connection: &StudioConnection) -> Result<(), AccessDenied> {
    if !remote(connection)? {
        return Ok(());
    }
    refuse_remote_if_local_only(conn)?;
    match age_band(conn)? {
        AgeBand::Adult => Ok(()),
        band => refuse_for_minors(&connection.endpoint, band),
    }
}

/// May the profile's holder send learning data to a fixed remote service
/// that is not a model connection: the Optional AI checks service, which
/// runs under its own terms. Under 13, no: the same reason as remote models.
/// Vendor age floors and guardian approvals belong to model connections and
/// endpoints, so they do not apply here.
pub fn may_use_remote_service(conn: &Connection) -> Result<(), AccessDenied> {
    refuse_remote_if_local_only(conn)?;
    match age_band(conn)? {
        AgeBand::Child => Err(AccessDenied::TooYoungForRemote),
        AgeBand::Teen | AgeBand::Adult => Ok(()),
    }
}

fn refuse_for_minors(endpoint: &str, band: AgeBand) -> Result<(), AccessDenied> {
    if band == AgeBand::Child {
        return Err(AccessDenied::TooYoungForRemote);
    }
    let url = alexandria_ai::endpoint::parse(endpoint, Location::Remote)
        .map_err(|e| AccessDenied::Invalid(e.to_string()))?;
    match alexandria_ai::terms::adults_only(&url) {
        Some(vendor) => Err(AccessDenied::AdultsOnly(vendor)),
        None => Ok(()),
    }
}

// ─── the attempt gate ────────────────────────────────────────────────────

/// Which AI surface asks whether an attempt is in progress. They are all
/// refused; they differ in whether the refusal is an integrity flag.
///
/// The webview learns that an attempt began only when it next refreshes the
/// chat status, so a click already in flight can arrive after the attempt
/// started. Only requests that reach a model, or show model or practice
/// content on request, are flagged; everything else that touches AI state
/// is refused quietly.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Surface {
    /// Chat that reaches a model or shows its content on request: preparing
    /// and starting a turn, practice attempts, hints and reveals, and
    /// allowing a proposal. Flagged.
    ChatModel,
    /// The automatic title asked after a chat's first exchange: refused,
    /// not flagged, since the learner did not ask for it.
    ChatTitle,
    /// Every other chat command that reads or changes chat state: threads,
    /// attachments, models, memory, notes, approvals. Refused with
    /// [`AccessDenied::AttemptInProgress`], not flagged.
    ChatState,
    /// Asking the lesson tutor, or having its answer checked. Flagged.
    Tutor,
    /// Saving a chat or tutor answer that was already generating when the
    /// attempt started: discarded, not flagged, since it was asked before.
    LateAnswer,
    /// A Studio run step: refused, not flagged, since a run may have started
    /// before the attempt.
    StudioRun,
    /// Course notes, which a course page may still list as an attempt
    /// starts: refused, not flagged.
    CourseNotes,
}

impl Surface {
    fn flag(self) -> Option<&'static str> {
        match self {
            Surface::ChatModel | Surface::Tutor => Some("in_app_assistant_during_attempt"),
            Surface::ChatState
            | Surface::ChatTitle
            | Surface::LateAnswer
            | Surface::StudioRun
            | Surface::CourseNotes => None,
        }
    }
}

/// Refuses while an assessment attempt or interview check is in progress
/// (see `alexandria_studio::gate`), and records the surface's integrity flag
/// into the attempt's committed snapshot chain when it has one.
pub fn no_attempt_in_progress(conn: &Connection, surface: Surface) -> Result<(), AccessDenied> {
    match alexandria_studio::gate::require_no_assessment(conn) {
        Ok(()) => Ok(()),
        Err(alexandria_studio::Error::AssessmentActive) => {
            if let Some(flag) = surface.flag() {
                if let Err(error) = crate::sentinel::snapshots::record_backend_flag(conn, flag) {
                    log::warn!("{surface:?}: could not record an integrity flag: {error}");
                }
            }
            Err(AccessDenied::AttemptInProgress)
        }
        Err(alexandria_studio::Error::Storage(error)) => Err(AccessDenied::Database(error)),
        // The gate reads one row; it fails with nothing else.
        Err(other) => Err(AccessDenied::Invalid(other.to_string())),
    }
}

// ─── guardian approvals ──────────────────────────────────────────────────

fn approvals_storage<E>(_: E) -> AccessDenied {
    AccessDenied::Storage("approvals")
}

/// The latest guardian request for a connection at this endpoint.
fn latest_request(
    conn: &Connection,
    connection_id: &str,
    endpoint: &str,
) -> Result<Option<WardApproval>, AccessDenied> {
    guardian_approval::latest(
        conn,
        GuardianRequestKind::AiConnection,
        connection_id,
        Some(endpoint),
    )
    .map_err(approvals_storage)
}

/// The latest guardian status for a connection at this endpoint. A request
/// that was cancelled or expired asks nothing any more.
fn latest_decision(
    conn: &Connection,
    connection_id: &str,
    endpoint: &str,
) -> Result<Option<GuardianRequestStatus>, AccessDenied> {
    Ok(latest_request(conn, connection_id, endpoint)?
        .map(|request| request.status)
        .filter(|status| {
            !matches!(
                status,
                GuardianRequestStatus::Cancelled | GuardianRequestStatus::Expired
            )
        }))
}

fn chat_view(request: WardApproval) -> Option<GuardianApproval> {
    let ApprovalPayload::AiConnection {
        connection_name,
        endpoint,
        model,
    } = request.payload
    else {
        return None;
    };
    Some(GuardianApproval {
        id: request.id,
        connection_id: request.subject,
        connection_name,
        endpoint,
        model,
        status: request.status,
        requested_at: request.requested_at,
        decided_at: request.decided_at,
    })
}

/// Every model connection request, newest first.
pub fn approvals(conn: &Connection) -> Result<Vec<GuardianApproval>, AccessDenied> {
    Ok(guardian_approval::requests(conn)
        .map_err(approvals_storage)?
        .into_iter()
        .filter_map(chat_view)
        .collect())
}

/// Asks the learner's guardians to allow a remote connection at its
/// current endpoint, through the guardian approval queue. Asking again
/// while a request is pending or allowed returns that request. The caller
/// reads the connection, so a missing one is its error, not a denial.
pub fn request_approval(
    conn: &Connection,
    doc: &StudioDocument<StudioConnection>,
) -> Result<GuardianApproval, AccessDenied> {
    if !remote(&doc.value)? {
        return Err(AccessDenied::NotRemote);
    }
    // A refusal no guardian can lift is the answer, before asking for a link.
    may_connect(conn, &doc.value)?;
    if !guardian_approval::has_guardian(conn)
        .map_err(|_| AccessDenied::Storage("guardian links"))?
    {
        return Err(AccessDenied::NoGuardian);
    }
    let open = latest_request(conn, &doc.id, &doc.value.endpoint)?.filter(|request| {
        matches!(
            request.status,
            GuardianRequestStatus::Pending | GuardianRequestStatus::Approved
        )
    });
    let request = match open {
        Some(request) => request,
        None => guardian_approval::ask(
            conn,
            &doc.id,
            ApprovalPayload::AiConnection {
                connection_name: doc.value.name.clone(),
                endpoint: doc.value.endpoint.clone(),
                model: doc.value.model.clone(),
            },
            None,
            chrono::Utc::now(),
        )
        .map_err(|error| match error {
            guardian_approval::ApprovalError::NoGuardian => AccessDenied::NoGuardian,
            guardian_approval::ApprovalError::Invalid(message) => AccessDenied::Invalid(message),
            _ => AccessDenied::Storage("approvals"),
        })?,
    };
    chat_view(request).ok_or(AccessDenied::Storage("the approval"))
}

#[cfg(test)]
pub(crate) fn test_connection(
    conn: &Connection,
    id: &str,
    location: &str,
    endpoint: &str,
    window: Option<u32>,
) {
    let revision = alexandria_studio::store::connection(conn, id)
        .map(|d| d.revision)
        .unwrap_or(0);
    alexandria_studio::store::save_connection(
        conn,
        &StudioDocument {
            id: id.into(),
            revision,
            value: StudioConnection {
                id: id.into(),
                name: "Ollama".into(),
                endpoint: endpoint.into(),
                model: "llama3.1:8b".into(),
                location: location.into(),
                capability: "text".into(),
                supports_images: false,
                enabled: true,
                has_key: false,
                context_tokens: window,
                protocol: Default::default(),
                auth: Default::default(),
            },
        },
        Some("sk-secret"),
    )
    .unwrap();
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ai_chat::turn::fixtures::*;
    use crate::ai_chat::vocab::refused;
    use crate::guardian_approval::GuardianAnswer;
    use alexandria_studio::store as studio_store;

    /// The connection as it is stored now.
    fn current(conn: &Connection, id: &str) -> StudioConnection {
        studio_store::connection(conn, id).unwrap().value
    }

    #[test]
    fn an_unreadable_attempt_gate_is_a_database_denial() {
        let conn = Connection::open_in_memory().unwrap();
        let denied = no_attempt_in_progress(&conn, Surface::ChatState).unwrap_err();
        assert!(matches!(denied, AccessDenied::Database(_)), "{denied:?}");
        assert_eq!(
            refused(denied),
            "storage_error: studio data could not be accessed"
        );
    }

    /// Asks for approval of the connection as it is stored now.
    fn ask(conn: &Connection, id: &str) -> Result<GuardianApproval, AccessDenied> {
        request_approval(conn, &studio_store::connection(conn, id).unwrap())
    }

    /// A guardian's answer on the fixture's link, bound to `endpoint`.
    /// Returns whether it applied.
    fn decide(conn: &Connection, id: &str, endpoint: &str, answer: GuardianAnswer) -> bool {
        let before = guardian_approval::request_by_id(conn, id)
            .unwrap()
            .unwrap()
            .status;
        let applied = guardian_approval::apply_answer(
            conn,
            "link",
            &guardian_approval::ApprovalAnswer {
                request_id: id.into(),
                binding: endpoint.into(),
                answer,
            },
            chrono::Utc::now(),
        );
        applied.is_ok()
            && guardian_approval::request_by_id(conn, id)
                .unwrap()
                .unwrap()
                .status
                != before
    }

    /// An allowed request for `c1` at `endpoint`, stored as if a guardian
    /// had answered, whatever the rules for asking say.
    fn allowed(conn: &Connection, endpoint: &str) {
        conn.execute(
            "INSERT INTO guardian_approval_requests (id, kind, subject, payload_json, binding, status, requested_at)
             VALUES ('a', 'ai_connection', 'c1', json_object('kind', 'ai_connection', 'connection_name', 'Ollama', 'endpoint', ?1, 'model', 'm'), ?1, 'approved', '2026-10-24T00:00:00Z')",
            [endpoint],
        )
        .unwrap();
    }

    #[test]
    fn under_13_learners_use_local_models_only_whatever_a_guardian_approves() {
        let conn = db();
        born_years_ago(&conn, 11);
        link_guardian(&conn);
        assert!(may_use(&conn, &current(&conn, "c1")).is_ok());
        connection(&conn, "c1", "cloud", "https://api.openai.com/v1", None);
        assert!(matches!(
            ask(&conn, "c1"),
            Err(AccessDenied::TooYoungForRemote)
        ));
        allowed(&conn, "https://api.openai.com/v1");
        let refused = refused(may_use(&conn, &current(&conn, "c1")).unwrap_err());
        assert!(refused.starts_with("under_13"), "{refused}");
        connection(
            &conn,
            "c1",
            "private_network",
            "http://192.168.1.40:1234/v1",
            None,
        );
        assert!(may_use(&conn, &current(&conn, "c1")).is_ok());
    }

    #[test]
    fn vendors_with_an_18_plus_floor_are_refused_for_minors_and_allowed_for_adults() {
        let conn = db();
        let gemini = "https://generativelanguage.googleapis.com/v1beta/openai";
        connection(&conn, "c1", "cloud", gemini, None);
        assert!(may_use(&conn, &current(&conn, "c1")).is_ok());
        born_years_ago(&conn, 16);
        link_guardian(&conn);
        assert!(matches!(ask(&conn, "c1"), Err(AccessDenied::AdultsOnly(_))));
        allowed(&conn, gemini);
        let err = refused(may_use(&conn, &current(&conn, "c1")).unwrap_err());
        assert!(
            err.starts_with("adults_only") && err.contains("Gemini"),
            "{err}"
        );
    }

    #[test]
    fn consumer_sign_ins_are_never_stored_or_used() {
        let conn = db();
        let doc = |endpoint: &str| StudioDocument {
            id: "c2".into(),
            revision: 0,
            value: StudioConnection {
                id: "c2".into(),
                name: "Mine".into(),
                endpoint: endpoint.into(),
                model: "m".into(),
                location: "cloud".into(),
                capability: "text".into(),
                supports_images: false,
                enabled: true,
                has_key: false,
                context_tokens: None,
                protocol: Default::default(),
                auth: Default::default(),
            },
        };
        let err = studio_store::save_connection(
            &conn,
            &doc("https://api.anthropic.com/v1"),
            Some("sk-ant-oat01-x"),
        )
        .unwrap_err()
        .to_string();
        assert!(err.contains("subscription sign-in token"), "{err}");
        assert!(
            studio_store::connection(&conn, "c2").is_err(),
            "nothing saved"
        );
        let err = studio_store::save_connection(
            &conn,
            &doc("https://chatgpt.com/backend-api/codex"),
            Some("k"),
        )
        .unwrap_err()
        .to_string();
        assert!(err.contains("consumer app"), "{err}");
        studio_store::save_connection(
            &conn,
            &doc("https://api.anthropic.com/v1"),
            Some("sk-ant-api03-x"),
        )
        .unwrap();
    }

    #[test]
    fn minors_need_a_guardians_approval_for_remote_models_at_that_endpoint() {
        let conn = db();
        born_years_ago(&conn, 15);
        assert!(may_use(&conn, &current(&conn, "c1")).is_ok());
        connection(&conn, "c1", "cloud", "https://api.openai.com/v1", None);
        assert!(matches!(
            may_use(&conn, &current(&conn, "c1")),
            Err(AccessDenied::GuardianRequired)
        ));
        // Asking needs a linked guardian.
        assert!(matches!(ask(&conn, "c1"), Err(AccessDenied::NoGuardian)));
        link_guardian(&conn);
        let asked = ask(&conn, "c1").unwrap();
        assert_eq!(asked.status, GuardianRequestStatus::Pending);
        assert_eq!(
            ask(&conn, "c1").unwrap().id,
            asked.id,
            "no duplicate request"
        );
        assert!(matches!(
            may_use(&conn, &current(&conn, "c1")),
            Err(AccessDenied::GuardianPending)
        ));
        // The guardian sync sends what the guardian sees, and the answer
        // comes back bound to the endpoint asked about.
        let outgoing = guardian_approval::outgoing(&conn, "link").unwrap();
        let [guardian_approval::Outgoing::Request(request)] = outgoing.as_slice() else {
            panic!("one request to send: {outgoing:?}");
        };
        assert_eq!(request.request_id, asked.id);
        assert_eq!(
            request.payload,
            ApprovalPayload::AiConnection {
                connection_name: "Ollama".into(),
                endpoint: "https://api.openai.com/v1".into(),
                model: "llama3.1:8b".into(),
            }
        );
        assert!(!decide(
            &conn,
            &asked.id,
            "https://evil.example/v1",
            GuardianAnswer::Allow
        ));
        assert!(decide(
            &conn,
            &asked.id,
            "https://api.openai.com/v1",
            GuardianAnswer::Allow
        ));
        assert!(may_use(&conn, &current(&conn, "c1")).is_ok());
        // A different endpoint is a different approval.
        connection(&conn, "c1", "cloud", "https://api.anthropic.com/v1", None);
        assert!(matches!(
            may_use(&conn, &current(&conn, "c1")),
            Err(AccessDenied::GuardianRequired)
        ));
        // Models on the learner's own network never need approval.
        connection(
            &conn,
            "c1",
            "private_network",
            "http://192.168.1.40:1234/v1",
            None,
        );
        assert!(may_use(&conn, &current(&conn, "c1")).is_ok());
        // A withdrawn approval says so, and so does a declined request.
        connection(&conn, "c1", "cloud", "https://api.openai.com/v1", None);
        assert!(decide(
            &conn,
            &asked.id,
            "https://api.openai.com/v1",
            GuardianAnswer::Withdraw
        ));
        assert!(matches!(
            may_use(&conn, &current(&conn, "c1")),
            Err(AccessDenied::GuardianDeclined)
        ));
        let again = ask(&conn, "c1").unwrap();
        assert_ne!(again.id, asked.id, "using it again is a new request");
        assert!(decide(
            &conn,
            &again.id,
            "https://api.openai.com/v1",
            GuardianAnswer::Decline
        ));
        assert!(matches!(
            may_use(&conn, &current(&conn, "c1")),
            Err(AccessDenied::GuardianDeclined)
        ));
        // A request the learner cancelled asks nothing any more.
        let third = ask(&conn, "c1").unwrap();
        guardian_approval::cancel(&conn, &third.id, chrono::Utc::now()).unwrap();
        assert!(matches!(
            may_use(&conn, &current(&conn, "c1")),
            Err(AccessDenied::GuardianRequired)
        ));
    }

    #[test]
    fn an_attempt_refuses_every_surface_and_flags_only_what_the_open_app_never_sends() {
        let conn = db();
        let surfaces = [
            (Surface::ChatModel, true),
            (Surface::Tutor, true),
            (Surface::ChatState, false),
            (Surface::ChatTitle, false),
            (Surface::LateAnswer, false),
            (Surface::StudioRun, false),
            (Surface::CourseNotes, false),
        ];
        for (surface, _) in surfaces {
            assert!(no_attempt_in_progress(&conn, surface).is_ok());
        }
        for (surface, flags) in surfaces {
            let id = format!("{surface:?}");
            attempt(&conn, &id);
            let denied = no_attempt_in_progress(&conn, surface).unwrap_err();
            assert!(matches!(denied, AccessDenied::AttemptInProgress));
            assert!(matches!(
                alexandria_studio::access::run_error(denied),
                alexandria_studio::Error::AssessmentActive
            ));
            assert_eq!(flagged(&conn, &id), flags, "{id}");
        }
    }

    #[test]
    fn a_send_is_refused_when_the_rules_changed_after_it_was_prepared() {
        let conn = db();
        thread(&conn);
        born_years_ago(&conn, 15);
        link_guardian(&conn);
        let openai = "https://api.openai.com/v1";
        connection(&conn, "c1", "cloud", openai, None);
        let asked = ask(&conn, "c1").unwrap();
        assert!(decide(&conn, &asked.id, openai, GuardianAnswer::Allow));
        // The guardian withdraws the approval after the learner reviewed.
        let prepared = prepare(&conn, "Hello").unwrap();
        assert!(decide(&conn, &asked.id, openai, GuardianAnswer::Withdraw));
        let refused = start(&conn, &prepared, "q1").unwrap_err();
        assert!(refused.starts_with("guardian_declined"), "{refused}");
        // A corrected birthdate applies at send time too.
        let again = ask(&conn, "c1").unwrap();
        assert!(decide(&conn, &again.id, openai, GuardianAnswer::Allow));
        let prepared = prepare(&conn, "Hello").unwrap();
        born_years_ago(&conn, 12);
        let refused = start(&conn, &prepared, "q2").unwrap_err();
        assert!(refused.starts_with("under_13"), "{refused}");
        born_years_ago(&conn, 15);
        start(&conn, &prepared, "q3").unwrap();
    }

    #[test]
    fn a_chat_turn_follows_the_age_rules_and_the_attempt_gate_before_anything_is_sent() {
        let conn = db();
        thread(&conn);
        let openai = "https://api.openai.com/v1";
        connection(&conn, "c1", "cloud", openai, None);
        // Under 13 a hosted model is refused before a request is prepared.
        born_years_ago(&conn, 11);
        let refused = prepare(&conn, "Hello").unwrap_err();
        assert!(refused.starts_with("under_13"), "{refused}");
        // 13 to 17: the guardian's approval for this endpoint decides.
        born_years_ago(&conn, 15);
        let refused = prepare(&conn, "Hello").unwrap_err();
        assert!(refused.starts_with("guardian_required"), "{refused}");
        link_guardian(&conn);
        let asked = ask(&conn, "c1").unwrap();
        assert!(decide(&conn, &asked.id, openai, GuardianAnswer::Allow));
        let prepared = prepare(&conn, "Hello").unwrap();
        // An attempt that starts after the review refuses the send, flagged.
        attempt(&conn, "attempt");
        let refused = start(&conn, &prepared, "q1").unwrap_err();
        assert!(refused.starts_with("assessment_active"), "{refused}");
        assert!(flagged(&conn, "attempt"));
    }

    #[test]
    fn a_learner_hears_the_final_reason_before_being_asked_to_link_a_guardian() {
        let conn = db();
        connection(&conn, "c1", "cloud", "https://api.openai.com/v1", None);
        born_years_ago(&conn, 11);
        assert!(matches!(
            ask(&conn, "c1"),
            Err(AccessDenied::TooYoungForRemote)
        ));
        born_years_ago(&conn, 16);
        assert!(matches!(ask(&conn, "c1"), Err(AccessDenied::NoGuardian)));
        let gemini = "https://generativelanguage.googleapis.com/v1beta/openai";
        connection(&conn, "c1", "cloud", gemini, None);
        assert!(matches!(ask(&conn, "c1"), Err(AccessDenied::AdultsOnly(_))));
    }

    #[test]
    fn provider_sign_in_follows_the_same_age_rules() {
        use crate::ai_auth::sign_in_target;
        use crate::ai_auth::{chatgpt, openrouter};
        let conn = db();
        let chatgpt = sign_in_target(chatgpt::API_BASE);
        let openrouter = sign_in_target(openrouter::API_BASE);
        assert!(may_connect(&conn, &chatgpt).is_ok());
        assert!(may_connect(&conn, &openrouter).is_ok());
        // 13 to 17: a remote sign-in is allowed and then needs a guardian's
        // approval to use; an adults-only vendor never.
        born_years_ago(&conn, 15);
        assert!(may_connect(&conn, &chatgpt).is_ok());
        assert!(matches!(
            may_use(&conn, &chatgpt),
            Err(AccessDenied::GuardianRequired)
        ));
        assert!(matches!(
            may_connect(&conn, &openrouter),
            Err(AccessDenied::AdultsOnly("OpenRouter"))
        ));
        // Under 13: no remote sign-in at all.
        born_years_ago(&conn, 12);
        for target in [&chatgpt, &openrouter] {
            assert!(matches!(
                may_connect(&conn, target),
                Err(AccessDenied::TooYoungForRemote)
            ));
        }
    }

    #[test]
    fn local_only_refuses_remote_with_no_silent_fallback_and_allows_local() {
        let conn = db();
        thread(&conn);
        let remote_conn = StudioConnection {
            id: "remote-1".into(),
            name: "Cloud".into(),
            protocol: Default::default(),
            auth: Default::default(),
            location: "cloud".into(),
            endpoint: "https://api.openai.com/v1".into(),
            model: "gpt-4o-mini".into(),
            capability: "text".into(),
            supports_images: false,
            has_key: false,
            context_tokens: Some(8192),
            enabled: true,
        };
        let local_conn = StudioConnection {
            id: "local-1".into(),
            name: "Local".into(),
            protocol: Default::default(),
            auth: Default::default(),
            location: "local".into(),
            endpoint: "http://127.0.0.1:11434/v1".into(),
            model: "llama3".into(),
            capability: "text".into(),
            supports_images: false,
            has_key: false,
            context_tokens: Some(8192),
            enabled: true,
        };

        assert!(may_use(&conn, &remote_conn).is_ok());
        assert!(may_connect(&conn, &remote_conn).is_ok());
        assert!(may_use_remote_service(&conn).is_ok());

        SettingsStore::set(&conn, settings::AI_LOCAL_ONLY, true).unwrap();

        assert!(matches!(
            may_use(&conn, &remote_conn),
            Err(AccessDenied::Invalid(_))
        ));
        assert!(matches!(
            may_connect(&conn, &remote_conn),
            Err(AccessDenied::Invalid(_))
        ));
        assert!(matches!(
            may_use_remote_service(&conn),
            Err(AccessDenied::Invalid(_))
        ));
        assert!(may_use(&conn, &local_conn).is_ok());
        assert!(may_connect(&conn, &local_conn).is_ok());

        // Corrupt setting row fails closed rather than silently falling back to remote.
        conn.execute(
            "UPDATE app_settings SET value = 'not-a-bool' WHERE key = ?1",
            [settings::AI_LOCAL_ONLY.key],
        )
        .unwrap();
        assert!(matches!(
            may_use(&conn, &remote_conn),
            Err(AccessDenied::Storage("settings"))
        ));
    }
}
