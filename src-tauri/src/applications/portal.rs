//! The candidate routes of Cloud's portal, as one application calls them.
//!
//! Every call carries the organisation and the application's token in the
//! JSON body, never in the address, and asks Cloud not to cache the answer.
//! Errors carry no response body and no token: Cloud's refusals are uniform,
//! and the screens only need to know that a step did not go through.

use base64::Engine as _;
use rand::RngCore as _;
use reqwest::StatusCode;
use serde::Deserialize;
use serde_json::{json, Value};
use sha2::{Digest as _, Sha256};
use uuid::Uuid;

use crate::domain::application::{ApplicationEvent, ApplicationForm};
use crate::outbound::Permit;

/// Longest a share may last, as Cloud sets it.
pub const MAX_SHARE_DAYS: i64 = 30;

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum PortalError {
    /// Cloud could not be reached, or refused in a way that may pass.
    #[error("application unavailable")]
    Unavailable,
    /// The application changed since this device last read it.
    #[error("application changed")]
    RevisionConflict { current: Option<i64> },
    /// Cloud refused the change in the application's current state.
    #[error("application can no longer do that")]
    Refused,
    /// Cloud already holds what the change would make (a 409 other than a
    /// revision conflict).
    #[error("application already has that")]
    Conflict,
    /// Cloud does not know the application (or no longer lets it be read).
    #[error("application not found")]
    Gone,
}

/// What a learner changes about an application. Sending it needs its own
/// permit (see [`super::guardian`]).
pub enum Change<'a> {
    Save(&'a ApplicationForm),
    Submit {
        form: &'a ApplicationForm,
        staged: &'a [Uuid],
        permit: &'a crate::outbound::SubmitPermit,
    },
    Withdraw,
}

impl Change<'_> {
    fn action(&self) -> &'static str {
        match self {
            Self::Save(_) => "save",
            Self::Submit { permit: _, .. } => "submit",
            Self::Withdraw => "withdraw",
        }
    }
}

/// A fresh token: 32 random bytes, base64url without padding, as Cloud
/// accepts it.
pub fn new_token() -> String {
    let mut bytes = [0u8; 32];
    rand::thread_rng().fill_bytes(&mut bytes);
    base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(bytes)
}

/// Lowercase hex SHA-256 of the token: all `start` is ever sent.
pub fn token_hash(token: &str) -> String {
    hex::encode(Sha256::digest(token.as_bytes()))
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ReadReply {
    pub revision: i64,
    #[serde(default)]
    pub listing: Value,
    /// Absent or null before the first save.
    #[serde(default)]
    pub data: Option<ApplicationFormWire>,
    pub status: String,
    pub receipt_id: Option<String>,
    pub submitted_at: Option<String>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Stage {
    pub key: String,
    pub label: String,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TimelineReply {
    pub status: String,
    pub receipt_id: Option<String>,
    pub submitted_at: Option<String>,
    pub current_stage: Stage,
    #[serde(default)]
    pub events: Vec<TimelineEvent>,
}

/// One timeline entry: a `milestone` (the learner's own step or a public
/// stage, by Cloud's fixed label) or a `notice` the employer published.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TimelineEvent {
    #[serde(default)]
    pub kind: String,
    pub label: String,
    #[serde(default)]
    pub detail: Option<String>,
    #[serde(default)]
    pub category: Option<String>,
    pub at: String,
}

impl From<&TimelineEvent> for ApplicationEvent {
    fn from(e: &TimelineEvent) -> Self {
        Self {
            label: e.label.clone(),
            detail: e.detail.clone(),
            at: e.at.clone(),
        }
    }
}

/// Events in the shape the application keeps.
pub fn kept_events(events: &[TimelineEvent]) -> Vec<ApplicationEvent> {
    events.iter().map(ApplicationEvent::from).collect()
}

/// One criterion of sent feedback, as Cloud sends it.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FeedbackCriterionWire {
    pub skill_id: String,
    #[serde(default)]
    pub shown_level: Option<u8>,
    #[serde(default)]
    pub asked_level: Option<u8>,
    #[serde(default)]
    pub result: Option<String>,
    pub evidence: String,
}

/// The organisation's signed interview record and its proof.
#[derive(Debug, Clone, Deserialize)]
pub struct SignedFeedbackWire {
    pub record: Value,
    pub proof: Value,
}

/// `POST /api/portal/interview-feedback`: the duty and, once sent, the
/// feedback.
#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FeedbackReply {
    pub sent: bool,
    #[serde(default)]
    pub sent_at: Option<String>,
    #[serde(default = "default_working_days")]
    pub working_days: u32,
    #[serde(default)]
    pub due_at: Option<String>,
    #[serde(default)]
    pub country: Option<String>,
    #[serde(default)]
    pub criteria: Vec<FeedbackCriterionWire>,
    #[serde(default)]
    pub signature: Option<SignedFeedbackWire>,
}

fn default_working_days() -> u32 {
    5
}

/// One round of the portal schedule, reduced to what the application page
/// uses.
#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RoundWire {
    pub id: Uuid,
    #[serde(default)]
    pub title: String,
    pub status: String,
    #[serde(default)]
    pub duration_minutes: i64,
    #[serde(default)]
    pub slots: Vec<SlotWire>,
    #[serde(default)]
    pub booked_slot_id: Option<Uuid>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SlotWire {
    pub id: Uuid,
    pub starts_at: String,
}

impl RoundWire {
    /// The booked slot's start, when the round is booked to one this read
    /// lists.
    pub fn booked_start(&self) -> Option<&str> {
        let booked = self.booked_slot_id?;
        self.slots
            .iter()
            .find(|s| s.id == booked)
            .map(|s| s.starts_at.as_str())
    }
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PreviewReply {
    pub decision: String,
    pub acceptable: bool,
    #[serde(default)]
    pub summary: Value,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Disclosure {
    pub id: Uuid,
    pub credential: String,
    pub decision: String,
    pub expires_at: String,
}

/// Cloud's form, camelCase on the wire.
#[derive(Debug, Clone, Default, Deserialize, serde::Serialize)]
#[serde(rename_all = "camelCase", default)]
pub struct ApplicationFormWire {
    pub display_name: String,
    pub email: String,
    pub summary: String,
    pub answers: std::collections::BTreeMap<String, String>,
    pub referral_confirmed: bool,
}

impl From<ApplicationFormWire> for ApplicationForm {
    fn from(w: ApplicationFormWire) -> Self {
        Self {
            display_name: w.display_name,
            email: w.email,
            summary: w.summary,
            answers: w.answers,
            referral_confirmed: w.referral_confirmed,
        }
    }
}

impl From<&ApplicationForm> for ApplicationFormWire {
    fn from(f: &ApplicationForm) -> Self {
        Self {
            display_name: f.display_name.clone(),
            email: f.email.clone(),
            summary: f.summary.clone(),
            answers: f.answers.clone(),
            referral_confirmed: f.referral_confirmed,
        }
    }
}

/// One application's way into Cloud: its origin, organisation and token.
pub struct Portal<'a> {
    pub origin: &'a str,
    pub org_id: &'a str,
    pub token: &'a str,
    pub permit: &'a Permit,
}

impl Portal<'_> {
    async fn post(&self, path: &str, mut body: Value) -> Result<Value, PortalError> {
        body["orgId"] = json!(self.org_id);
        body["token"] = json!(self.token);
        post(self.permit, self.origin, path, &body).await
    }

    pub async fn read(&self) -> Result<ReadReply, PortalError> {
        let value = self.post("read", json!({})).await?;
        serde_json::from_value(value).map_err(|_| PortalError::Unavailable)
    }

    pub async fn timeline(&self) -> Result<TimelineReply, PortalError> {
        let value = self.post("timeline", json!({})).await?;
        serde_json::from_value(value).map_err(|_| PortalError::Unavailable)
    }

    /// One change to the application; answers the new revision.
    pub async fn change(
        &self,
        change: &Change<'_>,
        request_key: Uuid,
        expected_revision: i64,
    ) -> Result<i64, PortalError> {
        let mut body = json!({
            "action": change.action(),
            "requestKey": request_key,
            "expectedRevision": expected_revision,
        });
        if let Change::Save(form) | Change::Submit { form, .. } = change {
            body["data"] = json!(ApplicationFormWire::from(*form));
        }
        if let Change::Submit { staged, .. } = change {
            if !staged.is_empty() {
                body["stagedIds"] = json!(staged);
            }
        }
        let value = self.post("change", body).await?;
        value["revision"].as_i64().ok_or(PortalError::Unavailable)
    }

    pub async fn preview(&self, credential: &str) -> Result<PreviewReply, PortalError> {
        let value = self
            .post(
                "pre-disclosures",
                json!({"action": "preview", "credential": credential}),
            )
            .await?;
        serde_json::from_value(value).map_err(|_| PortalError::Unavailable)
    }

    pub async fn stage(
        &self,
        request_key: Uuid,
        credential: &str,
        share_days: i64,
    ) -> Result<Uuid, PortalError> {
        let value = self
            .post(
                "pre-disclosures",
                json!({
                    "action": "stage",
                    "requestKey": request_key,
                    "credential": credential,
                    "confirmed": true,
                    "shareDays": share_days,
                }),
            )
            .await?;
        id_of(&value)
    }

    pub async fn unstage(&self, request_key: Uuid, id: Uuid) -> Result<Uuid, PortalError> {
        let value = self
            .post(
                "pre-disclosures",
                json!({"action": "remove", "requestKey": request_key, "id": id}),
            )
            .await?;
        id_of(&value)
    }

    pub async fn disclosures(&self) -> Result<Vec<Disclosure>, PortalError> {
        let value = self.post("disclosures", json!({"action": "read"})).await?;
        serde_json::from_value(value["items"].clone()).map_err(|_| PortalError::Unavailable)
    }

    pub async fn feedback(&self) -> Result<FeedbackReply, PortalError> {
        let value = self.post("interview-feedback", json!({})).await?;
        serde_json::from_value(value).map_err(|_| PortalError::Unavailable)
    }

    /// The interview rounds of a submitted application.
    pub async fn rounds(&self) -> Result<Vec<RoundWire>, PortalError> {
        let value = self.post("schedule", json!({"action": "read"})).await?;
        Ok(value["rounds"]
            .as_array()
            .map(|rounds| {
                rounds
                    .iter()
                    .take(50)
                    .filter_map(|r| serde_json::from_value(r.clone()).ok())
                    .collect()
            })
            .unwrap_or_default())
    }

    /// Report that the employer did not join a booked round. Answers when
    /// Cloud recorded it.
    pub async fn report_no_show(&self, round_id: Uuid) -> Result<String, PortalError> {
        let value = self
            .post("interview-no-show", json!({"roundId": round_id}))
            .await?;
        value["recordedAt"]
            .as_str()
            .map(str::to_string)
            .ok_or(PortalError::Unavailable)
    }

    pub async fn revoke(&self, request_key: Uuid, id: Uuid) -> Result<Uuid, PortalError> {
        let value = self
            .post(
                "disclosures",
                json!({"action": "revoke", "requestKey": request_key, "id": id}),
            )
            .await?;
        id_of(&value)
    }
}

/// `POST /api/portal/start`: only the token's hash goes.
#[allow(clippy::too_many_arguments)]
pub async fn start(
    permit: &Permit,
    origin: &str,
    org_id: &str,
    listing_id: &str,
    listing_revision: i64,
    invite_token: Option<&str>,
    token: &str,
    request_key: Uuid,
) -> Result<(), PortalError> {
    let mut body = json!({
        "orgId": org_id,
        "listingId": listing_id,
        "listingRevision": listing_revision,
        "tokenHash": token_hash(token),
        "requestKey": request_key,
    });
    if let Some(invite) = invite_token {
        body["inviteToken"] = json!(invite);
    }
    post(permit, origin, "start", &body).await.map(|_| ())
}

fn id_of(value: &Value) -> Result<Uuid, PortalError> {
    serde_json::from_value(value["id"].clone()).map_err(|_| PortalError::Unavailable)
}

/// The requests that withdraw an application or stop a share, and those that
/// find out whether there is one to withdraw.
fn takes_back(path: &str, body: &Value) -> bool {
    matches!(
        (path, body["action"].as_str().unwrap_or_default()),
        ("read" | "timeline", _) | ("change", "withdraw") | ("disclosures", "read" | "revoke")
    )
}

async fn post(
    permit: &Permit,
    origin: &str,
    path: &str,
    body: &Value,
) -> Result<Value, PortalError> {
    if !crate::cloud::is_allowed_origin(origin) {
        return Err(PortalError::Unavailable);
    }
    if permit.takes_back_only() && !takes_back(path, body) {
        return Err(PortalError::Refused);
    }
    let client = crate::cloud::client(permit).map_err(|_| PortalError::Unavailable)?;
    let response = client
        .post(format!(
            "{}/api/portal/{path}",
            origin.trim_end_matches('/')
        ))
        .header("Cache-Control", "no-store")
        .json(body)
        .send()
        .await
        .map_err(|_| PortalError::Unavailable)?;
    let status = response.status();
    let bytes = response
        .bytes()
        .await
        .map_err(|_| PortalError::Unavailable)?;
    if bytes.len() > 1024 * 1024 {
        return Err(PortalError::Unavailable);
    }
    let value: Value = serde_json::from_slice(&bytes).unwrap_or(Value::Null);
    match status {
        s if s.is_success() => Ok(value),
        StatusCode::NOT_FOUND | StatusCode::GONE => Err(PortalError::Gone),
        StatusCode::CONFLICT if value["code"] == "revision_conflict" => {
            Err(PortalError::RevisionConflict {
                current: value["currentRevision"].as_i64(),
            })
        }
        StatusCode::CONFLICT => Err(PortalError::Conflict),
        StatusCode::BAD_REQUEST | StatusCode::UNPROCESSABLE_ENTITY => Err(PortalError::Refused),
        _ => Err(PortalError::Unavailable),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tokens_have_the_shape_cloud_accepts_and_only_their_hash_is_sent() {
        let token = new_token();
        assert_eq!(token.len(), 43);
        assert!(token
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_')));
        assert_ne!(token, new_token());
        let hash = token_hash(&token);
        assert_eq!(hash.len(), 64);
        assert!(!hash.contains(&token));
    }
}
