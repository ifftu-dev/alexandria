//! Opportunities: reading an organisation's public openings and keeping the
//! ones the learner opened.
//!
//! Every read is anonymous. A listing read carries the organisation and
//! listing ids (and, for a private listing, the invitation token from the
//! link); the facts read carries the organisation id; the directory read
//! carries the organisation id and a page window. Nothing identifies the
//! learner, and nothing is sent until the learner opens a link or a
//! directory entry. The copy kept here never syncs.
//!
//! Wire contract: Alexandria Cloud's `POST /api/portal/listing`,
//! `POST /api/portal/directory` and `POST /api/portal/employer-facts`. Every
//! refusal on those routes is the same 404, which a refresh reads as "closed
//! or gone".

use std::collections::HashMap;

use rusqlite::{params, Connection, OptionalExtension};
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::clock::now_rfc3339;
use crate::db::executor::DatabaseWorkload;
use crate::domain::opportunity::{
    ChangeNotice, DirectoryOpening, DirectoryPage, EmployerFacts, GapCredential, GapRow, GapState,
    GroupProgress, KnownOrganisation, Opportunity, OpportunityDetail, OpportunityGap,
    OpportunityLinkCheck, OpportunityPay, OpportunitySource, OpportunityStage, RequirementGroup,
    SkillRequirement, VerificationLevel,
};
use crate::outbound::{Permit, Purpose};
use crate::profile::scope::ProfileState as State;
use crate::settings::registry::keys;
use crate::settings::SettingsStore;
use crate::AppState;

const MAX_TITLE_CHARS: usize = 200;
const MAX_LINE_CHARS: usize = 500;
const MAX_TEXT_CHARS: usize = 4000;
const MAX_STAGES: usize = 12;
const MAX_GROUPS: usize = 32;
const MAX_REQUIREMENTS: usize = 64;
const MAX_NOTICES: usize = 50;
const DIRECTORY_PAGE: i64 = 20;

// ── Links ────────────────────────────────────────────────────────────

/// What an `opportunity` link names, checked but not contacted.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ListingRef {
    pub cloud_origin: String,
    pub org_id: String,
    pub listing_id: String,
    pub invite: Option<String>,
}

/// The origin of a Cloud the app may read from: `https`, or `http` on
/// loopback, with a host, no userinfo and nothing after the origin.
pub fn normalise_cloud(raw: &str) -> Result<String, String> {
    let raw = raw.trim();
    if !crate::cloud::is_allowed_origin(raw) {
        return Err("the link names a Cloud the app cannot read from".into());
    }
    let url = url::Url::parse(raw).map_err(|e| e.to_string())?;
    if url.path() != "/" && !url.path().is_empty()
        || url.query().is_some()
        || url.fragment().is_some()
    {
        return Err("the link's Cloud must be an origin only".into());
    }
    Ok(url.origin().ascii_serialization())
}

fn check_uuid(raw: &str, what: &str) -> Result<String, String> {
    let id =
        uuid::Uuid::parse_str(raw.trim()).map_err(|_| format!("the link's {what} is not valid"))?;
    if id.is_nil() {
        return Err(format!("the link's {what} is not valid"));
    }
    Ok(id.hyphenated().to_string())
}

/// An invitation token is base64url without padding over 32 bytes. Anything
/// else is dropped rather than sent.
fn check_invite(raw: Option<&str>) -> Option<String> {
    let token = raw?.trim();
    (token.len() == 43
        && token
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_'))
    .then(|| token.to_string())
}

pub fn listing_ref(
    cloud: &str,
    org: &str,
    listing: &str,
    invite: Option<&str>,
) -> Result<ListingRef, String> {
    Ok(ListingRef {
        cloud_origin: normalise_cloud(cloud)?,
        org_id: check_uuid(org, "organisation")?,
        listing_id: check_uuid(listing, "listing")?,
        invite: check_invite(invite),
    })
}

fn host_of(origin: &str) -> String {
    url::Url::parse(origin)
        .ok()
        .and_then(|u| {
            u.host_str().map(|h| match u.port() {
                Some(port) => format!("{h}:{port}"),
                None => h.to_string(),
            })
        })
        .unwrap_or_else(|| origin.to_string())
}

pub fn check_link(conn: &Connection, link: &ListingRef) -> Result<OpportunityLinkCheck, String> {
    let network = crate::cloud::origin(conn).and_then(|o| normalise_cloud(&o).ok());
    let opportunity_id = conn
        .query_row(
            "SELECT id FROM opportunities WHERE cloud_origin = ?1 AND listing_id = ?2",
            params![link.cloud_origin, link.listing_id],
            |r| r.get(0),
        )
        .optional()
        .map_err(|e| e.to_string())?;
    Ok(OpportunityLinkCheck {
        host: host_of(&link.cloud_origin),
        network_cloud: network.as_deref() == Some(link.cloud_origin.as_str()),
        cloud_origin: link.cloud_origin.clone(),
        opportunity_id,
    })
}

// ── Wire ─────────────────────────────────────────────────────────────

/// Why a read failed. Cloud answers every refusal with the same 404, so
/// `Gone` covers closed, withdrawn, private and unknown alike.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FetchError {
    Gone,
    Failed(String),
}

impl std::fmt::Display for FetchError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Gone => f.write_str("not_available: the opening is closed or no longer listed"),
            Self::Failed(why) => write!(f, "unreachable: {why}"),
        }
    }
}

async fn post_json(
    permit: &Permit,
    origin: &str,
    path: &str,
    body: Value,
) -> Result<Value, FetchError> {
    let client = crate::cloud::client(permit).map_err(FetchError::Failed)?;
    let response = client
        .post(format!("{origin}{path}"))
        .json(&body)
        .send()
        .await
        .map_err(|e| FetchError::Failed(e.to_string()))?;
    if response.status() == reqwest::StatusCode::NOT_FOUND {
        return Err(FetchError::Gone);
    }
    crate::cloud::response_json(response)
        .await
        .map_err(FetchError::Failed)
}

/// A single line of text from the wire, trimmed and bounded. Control
/// characters and oversized values read as empty.
fn line(value: Option<&Value>, max: usize) -> String {
    let Some(text) = value.and_then(Value::as_str) else {
        return String::new();
    };
    let text = text.trim();
    if text.chars().count() > max || text.chars().any(char::is_control) {
        return String::new();
    }
    text.to_string()
}

/// Multi-line text from the wire: newlines and tabs allowed.
fn text(value: Option<&Value>, max: usize) -> String {
    let Some(text) = value.and_then(Value::as_str) else {
        return String::new();
    };
    let text = text.trim();
    if text.chars().count() > max
        || text
            .chars()
            .any(|c| c.is_control() && !matches!(c, '\n' | '\r' | '\t'))
    {
        return String::new();
    }
    text.to_string()
}

fn non_empty(value: String) -> Option<String> {
    (!value.is_empty()).then_some(value)
}

fn snake(value: &str) -> String {
    let mut out = String::new();
    for c in value.chars() {
        if c.is_ascii_uppercase() {
            out.push('_');
            out.push(c.to_ascii_lowercase());
        } else {
            out.push(c);
        }
    }
    out
}

/// The listing as read: everything but the device's own fields.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Listing {
    pub version_id: String,
    pub revision: i64,
    pub organisation: String,
    pub title: String,
    pub details: Details,
    pub stages: Vec<OpportunityStage>,
    pub groups: Vec<RequirementGroup>,
    pub notices: Vec<ChangeNotice>,
    pub domain: Option<String>,
    pub verification_level: Option<VerificationLevel>,
    /// The verified domain and signing DID the Cloud names for the
    /// organisation (`organisationIdentity`); `None` until it has both.
    #[serde(default)]
    pub identity: Option<OrgIdentity>,
}

/// How the organisation behind a listing can be checked against its own
/// domain: the domain, and the key its Alexandria record should list. A
/// claim by the Cloud until this device finds the key in that record.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct OrgIdentity {
    pub domain: String,
    pub did: String,
}

/// `organisationIdentity`, when it names a domain and the short-form
/// `did:peer:4` an organisation's record lists (ADR 0010).
fn identity_from_wire(value: Option<&Value>) -> Option<OrgIdentity> {
    let value = value?;
    let domain = alexandria_verify::org::normalise_domain(value.get("domain")?.as_str()?).ok()?;
    let did = value.get("did")?.as_str()?;
    alexandria_verify::did::is_short_peer_did_4(did).then(|| OrgIdentity {
        domain,
        did: did.to_string(),
    })
}

/// The listing's scalar facts, stored together.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Details {
    pub pay_range: String,
    pub pay_basis: Option<String>,
    #[serde(default)]
    pub pay: Option<OpportunityPay>,
    pub location: String,
    pub schedule: String,
    pub eligibility: String,
    pub responsibilities: String,
    pub start_date: Option<String>,
    pub closes_at: Option<String>,
    pub effort_minutes: Option<i64>,
    pub native_requirements: Option<String>,
    pub process: Option<String>,
}

/// Read Cloud's `PublicListing`. The verification level and the domain are
/// read when the listing carries them and are otherwise "not stated".
pub fn listing_from_wire(value: &Value, link: &ListingRef) -> Result<Listing, String> {
    let id = value.get("id").and_then(Value::as_str).unwrap_or_default();
    let org = value
        .get("orgId")
        .and_then(Value::as_str)
        .unwrap_or_default();
    if check_uuid(id, "listing").ok().as_deref() != Some(link.listing_id.as_str())
        || check_uuid(org, "organisation").ok().as_deref() != Some(link.org_id.as_str())
    {
        return Err("the Cloud answered with a different listing".into());
    }
    let title = line(value.get("title"), MAX_TITLE_CHARS);
    let organisation = line(value.get("organisation"), MAX_TITLE_CHARS);
    if title.is_empty() || organisation.is_empty() {
        return Err("the listing has no title or organisation".into());
    }
    let workplace = value.get("workplace").cloned().unwrap_or(Value::Null);
    let config = value.get("config").cloned().unwrap_or(Value::Null);
    let pay = pay_from_wire(workplace.get("pay"));
    let pay_basis = pay
        .as_ref()
        .map(|p| p.basis.clone())
        .filter(|b| b != "paid");
    // Cloud composes the text for a paid opening; an unpaid one shows its
    // basis and the employer's own words for what it offers.
    let pay_range = match (pay_basis.as_deref(), &pay) {
        (Some("equity_only"), Some(p)) => p.equity.clone(),
        (Some("cofounder"), Some(p)) => [p.offer.as_str(), p.equity.as_str()]
            .into_iter()
            .filter(|t| !t.is_empty())
            .collect::<Vec<_>>()
            .join(" · "),
        _ => line(workplace.get("payText"), MAX_LINE_CHARS),
    };
    let details = Details {
        pay_range,
        pay_basis,
        pay,
        location: line(workplace.get("location"), MAX_LINE_CHARS),
        schedule: line(workplace.get("schedule"), MAX_LINE_CHARS),
        eligibility: text(workplace.get("eligibility"), MAX_TEXT_CHARS),
        responsibilities: text(workplace.get("responsibilities"), MAX_TEXT_CHARS),
        start_date: non_empty(line(workplace.get("startDate"), MAX_LINE_CHARS)),
        closes_at: non_empty(line(config.get("closesAt"), 64)),
        effort_minutes: config
            .get("effortMinutes")
            .and_then(Value::as_i64)
            .filter(|m| (1..=600).contains(m)),
        native_requirements: non_empty(text(config.get("nativeRequirements"), MAX_TEXT_CHARS)),
        process: non_empty(text(config.get("process"), MAX_TEXT_CHARS)),
    };
    let stages = config
        .get("stages")
        .and_then(Value::as_array)
        .map(|stages| {
            stages
                .iter()
                .take(MAX_STAGES)
                .filter_map(|stage| {
                    let label = line(stage.get("label"), MAX_LINE_CHARS);
                    (!label.is_empty()).then(|| OpportunityStage {
                        key: line(stage.get("key"), 40),
                        label,
                        timing: line(stage.get("timing"), MAX_LINE_CHARS),
                        expected_minutes: stage
                            .get("expectedMinutes")
                            .and_then(Value::as_i64)
                            .filter(|m| (1..=600).contains(m)),
                    })
                })
                .collect()
        })
        .unwrap_or_default();
    let groups = value
        .get("groups")
        .and_then(Value::as_array)
        .map(|groups| {
            groups
                .iter()
                .take(MAX_GROUPS)
                .filter_map(group_from_wire)
                .collect()
        })
        .unwrap_or_default();
    let notices = value
        .get("changeNotices")
        .and_then(Value::as_array)
        .map(|notices| {
            notices
                .iter()
                .take(MAX_NOTICES)
                .filter_map(|n| {
                    let summary = line(n.get("summary"), MAX_LINE_CHARS);
                    (!summary.is_empty()).then(|| ChangeNotice {
                        id: line(n.get("id"), 64),
                        category: line(n.get("category"), 40),
                        summary,
                        details: text(n.get("details"), MAX_TEXT_CHARS),
                        effective_at: non_empty(line(n.get("effectiveAt"), 64)),
                        created_at: line(n.get("createdAt"), 64),
                    })
                })
                .collect()
        })
        .unwrap_or_default();
    let verification_level = value
        .get("verification")
        .and_then(Value::as_str)
        .and_then(VerificationLevel::parse);
    let domain = non_empty(line(value.get("domain"), 253))
        .and_then(|d| alexandria_verify::org::normalise_domain(&d).ok());
    Ok(Listing {
        version_id: line(value.get("versionId"), 64),
        revision: value.get("revision").and_then(Value::as_i64).unwrap_or(0),
        organisation,
        title,
        details,
        stages,
        groups,
        notices,
        domain,
        verification_level,
        identity: identity_from_wire(value.get("organisationIdentity")),
    })
}

/// Cloud's `workplace.pay`, read from an allowlist. `None` when absent or
/// of an unknown basis.
fn pay_from_wire(pay: Option<&Value>) -> Option<OpportunityPay> {
    let pay = pay?.as_object()?;
    let field = |key: &str, max: usize| line(pay.get(key), max);
    let basis = snake(&field("basis", 20));
    let basis = if basis.is_empty() {
        "paid".to_string()
    } else {
        basis
    };
    if !matches!(basis.as_str(), "paid" | "equity_only" | "cofounder") {
        return None;
    }
    let per = field("per", 10);
    let currency = field("currency", 3);
    Some(OpportunityPay {
        basis,
        from: field("from", 24),
        to: field("to", 24),
        currency: if currency.bytes().all(|b| b.is_ascii_uppercase()) {
            currency
        } else {
            String::new()
        },
        per: matches!(per.as_str(), "year" | "month" | "week" | "day" | "hour").then_some(per),
        equity: field("equity", 80),
        offer: field("offer", 200),
    })
}

fn group_from_wire(group: &Value) -> Option<RequirementGroup> {
    let requirements: Vec<SkillRequirement> = group
        .get("requirements")?
        .as_array()?
        .iter()
        .take(MAX_REQUIREMENTS)
        .filter_map(|r| {
            let skill_id = line(r.get("skillId"), 200);
            let min_bloom = r.get("minBloom").and_then(Value::as_u64)?;
            (!skill_id.is_empty() && min_bloom <= 5).then_some(SkillRequirement {
                skill_id,
                min_bloom: min_bloom as u8,
            })
        })
        .collect();
    if requirements.is_empty() {
        return None;
    }
    let mode = snake(&line(group.get("mode"), 20));
    let total = requirements.len() as u32;
    let minimum = match mode.as_str() {
        "all" => total,
        "any" => 1,
        _ => group
            .get("minimum")
            .and_then(Value::as_u64)
            .map(|m| (m as u32).clamp(1, total))
            .unwrap_or(total),
    };
    Some(RequirementGroup {
        mode: if matches!(mode.as_str(), "all" | "any" | "at_least") {
            mode
        } else {
            "all".into()
        },
        minimum,
        priority: non_empty(snake(&line(group.get("priority"), 20)))
            .unwrap_or_else(|| "essential".into()),
        requirements,
    })
}

/// Read Cloud's `EmployerFacts`.
pub fn facts_from_wire(value: &Value, org_id: &str, now: &str) -> EmployerFacts {
    let count = |section: &str, key: &str| {
        value
            .get(section)
            .and_then(|s| s.get(key))
            .and_then(Value::as_i64)
            .unwrap_or(0)
            .max(0)
    };
    EmployerFacts {
        org_id: org_id.to_string(),
        window_days: value
            .get("windowDays")
            .and_then(Value::as_i64)
            .unwrap_or(365),
        minimum_sample: value
            .get("minimumSample")
            .and_then(Value::as_i64)
            .unwrap_or(5),
        response_hours_median: value
            .get("responseTime")
            .and_then(|s| s.get("medianHours"))
            .and_then(Value::as_f64)
            .filter(|h| h.is_finite() && *h >= 0.0),
        responded: count("responseTime", "responded"),
        feedback_due: count("feedback", "owed"),
        feedback_on_time: count("feedback", "onTime"),
        feedback_late: count("feedback", "late"),
        feedback_overdue: count("feedback", "overdue"),
        interviews_held: count("interviews", "booked"),
        employer_no_shows: count("interviews", "employerNoShows"),
        fetched_at: now.to_string(),
    }
}

/// Read one page of Cloud's directory.
pub fn directory_from_wire(value: &Value) -> (Vec<DirectoryOpening>, Option<i64>) {
    let items = value
        .get("items")
        .and_then(Value::as_array)
        .map(|items| {
            items
                .iter()
                .take(50)
                .filter_map(|item| {
                    let listing_id = check_uuid(
                        item.get("id").and_then(Value::as_str).unwrap_or_default(),
                        "listing",
                    )
                    .ok()?;
                    let title = line(item.get("title"), MAX_TITLE_CHARS);
                    (!title.is_empty()).then(|| DirectoryOpening {
                        listing_id,
                        organisation: line(item.get("organisation"), MAX_TITLE_CHARS),
                        title,
                        effort_minutes: item
                            .get("effortMinutes")
                            .and_then(Value::as_i64)
                            .unwrap_or(0),
                        closes_at: line(item.get("closesAt"), 64),
                        location: non_empty(line(item.get("location"), MAX_LINE_CHARS)),
                        opportunity_id: None,
                    })
                })
                .collect()
        })
        .unwrap_or_default();
    let next = value.get("nextOffset").and_then(Value::as_i64);
    (items, next)
}

pub async fn fetch_listing(permit: &Permit, link: &ListingRef) -> Result<Listing, FetchError> {
    let mut body = serde_json::json!({ "orgId": link.org_id, "listingId": link.listing_id });
    if let Some(token) = &link.invite {
        body["inviteToken"] = Value::String(token.clone());
    }
    let value = post_json(permit, &link.cloud_origin, "/api/portal/listing", body).await?;
    listing_from_wire(&value, link).map_err(FetchError::Failed)
}

/// The employer's measured facts and, when it has one, the domain Cloud
/// verified for it.
pub async fn fetch_facts(
    permit: &Permit,
    origin: &str,
    org_id: &str,
) -> Result<(EmployerFacts, Option<String>), FetchError> {
    let value = post_json(
        permit,
        origin,
        "/api/portal/employer-facts",
        serde_json::json!({ "orgId": org_id }),
    )
    .await?;
    Ok((
        facts_from_wire(&value, org_id, &now_rfc3339()),
        verified_domain(&value),
    ))
}

/// `verifiedDomain` from the facts read, normalised; `None` when absent or
/// not a domain.
pub fn verified_domain(facts: &Value) -> Option<String> {
    non_empty(line(facts.get("verifiedDomain"), 253))
        .and_then(|d| alexandria_verify::org::normalise_domain(&d).ok())
}

pub async fn fetch_directory(
    permit: &Permit,
    origin: &str,
    org_id: &str,
    offset: i64,
) -> Result<(Vec<DirectoryOpening>, Option<i64>), FetchError> {
    let value = post_json(
        permit,
        origin,
        "/api/portal/directory",
        serde_json::json!({ "orgId": org_id, "limit": DIRECTORY_PAGE, "offset": offset }),
    )
    .await?;
    Ok(directory_from_wire(&value))
}

// ── Store ────────────────────────────────────────────────────────────

const COLUMNS: &str = "id, cloud_origin, org_id, listing_id, version_id, revision, organisation, \
     title, details_json, stages_json, groups_json, notices_json, domain, verification_level, \
     domain_checked_at, source, opened_at, refreshed_at, closed_at, domain_bound_at";

fn to_json<T: Serialize>(value: &T) -> Result<String, String> {
    serde_json::to_string(value).map_err(|e| e.to_string())
}

fn json<T: for<'de> Deserialize<'de> + Default>(raw: &str) -> T {
    serde_json::from_str(raw).unwrap_or_default()
}

fn row_to_opportunity(r: &rusqlite::Row) -> rusqlite::Result<Opportunity> {
    let details: Details = json(&r.get::<_, String>(8)?);
    let level: Option<String> = r.get(13)?;
    let source: String = r.get(15)?;
    Ok(Opportunity {
        id: r.get(0)?,
        cloud_origin: r.get(1)?,
        org_id: r.get(2)?,
        listing_id: r.get(3)?,
        version_id: r.get(4)?,
        revision: r.get(5)?,
        organisation: r.get(6)?,
        title: r.get(7)?,
        pay_range: details.pay_range,
        pay_basis: details.pay_basis,
        pay: details.pay,
        location: details.location,
        schedule: details.schedule,
        eligibility: details.eligibility,
        responsibilities: details.responsibilities,
        start_date: details.start_date,
        closes_at: details.closes_at,
        effort_minutes: details.effort_minutes,
        native_requirements: details.native_requirements,
        process: details.process,
        stages: json(&r.get::<_, String>(9)?),
        groups: json(&r.get::<_, String>(10)?),
        notices: json(&r.get::<_, String>(11)?),
        domain: r.get(12)?,
        verification_level: level.as_deref().and_then(VerificationLevel::parse),
        domain_checked_at: r.get(14)?,
        source: OpportunitySource::parse(&source),
        opened_at: r.get(16)?,
        refreshed_at: r.get(17)?,
        closed_at: r.get(18)?,
        domain_bound_at: r.get(19)?,
    })
}

pub fn get(conn: &Connection, id: &str) -> Result<Option<Opportunity>, String> {
    conn.query_row(
        &format!("SELECT {COLUMNS} FROM opportunities WHERE id = ?1"),
        params![id],
        row_to_opportunity,
    )
    .optional()
    .map_err(|e| e.to_string())
}

fn require(conn: &Connection, id: &str) -> Result<Opportunity, String> {
    get(conn, id)?.ok_or_else(|| "not_found: no such opportunity on this device".to_string())
}

/// Newest first.
pub fn list(conn: &Connection) -> Result<Vec<Opportunity>, String> {
    let mut stmt = conn
        .prepare(&format!(
            "SELECT {COLUMNS} FROM opportunities ORDER BY opened_at DESC, id"
        ))
        .map_err(|e| e.to_string())?;
    let rows = stmt
        .query_map([], row_to_opportunity)
        .map_err(|e| e.to_string())?
        .collect::<Result<Vec<_>, _>>()
        .map_err(|e| e.to_string());
    rows
}

/// The listing is past its closing time.
fn past_closing(details: &Details, now: &str) -> bool {
    let (Some(closes), Ok(now)) = (
        details.closes_at.as_deref(),
        chrono::DateTime::parse_from_rfc3339(now),
    ) else {
        return false;
    };
    chrono::DateTime::parse_from_rfc3339(closes).is_ok_and(|closes| closes <= now)
}

/// Keep a freshly read listing. A listing opened before keeps its id, its
/// source, when it was first opened and its invitation token unless the
/// link brought a new one. Returns the opportunity id.
pub fn store_listing(
    conn: &Connection,
    link: &ListingRef,
    listing: &Listing,
    source: OpportunitySource,
    domain_checked_at: Option<&str>,
    now: &str,
) -> Result<String, String> {
    let existing: Option<String> = conn
        .query_row(
            "SELECT id FROM opportunities WHERE cloud_origin = ?1 AND listing_id = ?2",
            params![link.cloud_origin, link.listing_id],
            |r| r.get(0),
        )
        .optional()
        .map_err(|e| e.to_string())?;
    let id = existing.unwrap_or_else(|| uuid::Uuid::new_v4().to_string());
    let closed = past_closing(&listing.details, now).then_some(now);
    conn.execute(
        "INSERT INTO opportunities (id, cloud_origin, org_id, listing_id, invite_token, version_id,
             revision, organisation, title, details_json, stages_json, groups_json, notices_json,
             domain, verification_level, domain_checked_at, source, opened_at, refreshed_at, closed_at)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, ?16, ?17, ?18, ?18, ?19)
         ON CONFLICT(cloud_origin, listing_id) DO UPDATE SET
             org_id = excluded.org_id,
             invite_token = COALESCE(excluded.invite_token, opportunities.invite_token),
             version_id = excluded.version_id,
             revision = excluded.revision,
             organisation = excluded.organisation,
             title = excluded.title,
             details_json = excluded.details_json,
             stages_json = excluded.stages_json,
             groups_json = excluded.groups_json,
             notices_json = excluded.notices_json,
             domain = excluded.domain,
             verification_level = excluded.verification_level,
             domain_checked_at = excluded.domain_checked_at,
             refreshed_at = excluded.refreshed_at,
             closed_at = COALESCE(opportunities.closed_at, excluded.closed_at)",
        params![
            id,
            link.cloud_origin,
            link.org_id,
            link.listing_id,
            link.invite,
            listing.version_id,
            listing.revision,
            listing.organisation,
            listing.title,
            to_json(&listing.details)?,
            to_json(&listing.stages)?,
            to_json(&listing.groups)?,
            to_json(&listing.notices)?,
            listing.domain,
            listing.verification_level.map(VerificationLevel::as_str),
            domain_checked_at,
            source.as_str(),
            now,
            closed,
        ],
    )
    .map_err(|e| e.to_string())?;
    Ok(id)
}

/// Keep the DID the Cloud names for the opportunity's organisation, and when
/// this device found it listed by the organisation's domain (`None` when it
/// did not, which clears an earlier finding).
pub fn set_identity(
    conn: &Connection,
    id: &str,
    did: Option<&str>,
    bound_at: Option<&str>,
) -> Result<(), String> {
    conn.execute(
        "UPDATE opportunities SET org_did = ?2, domain_bound_at = ?3 WHERE id = ?1",
        params![id, did, bound_at],
    )
    .map_err(|e| e.to_string())?;
    Ok(())
}

/// The listing is closed or gone: keep the copy, marked closed once.
pub fn mark_closed(conn: &Connection, id: &str, now: &str) -> Result<(), String> {
    conn.execute(
        "UPDATE opportunities SET closed_at = COALESCE(closed_at, ?2), refreshed_at = ?2 WHERE id = ?1",
        params![id, now],
    )
    .map_err(|e| e.to_string())?;
    Ok(())
}

/// Deletes the local copy and nothing else.
pub fn remove(conn: &Connection, id: &str) -> Result<(), String> {
    conn.execute("DELETE FROM opportunities WHERE id = ?1", params![id])
        .map_err(|e| e.to_string())?;
    Ok(())
}

/// The link parts of a stored opportunity, invitation included, for a later
/// read of the same listing. Never returned to the frontend.
pub(crate) fn stored_ref(conn: &Connection, id: &str) -> Result<Option<ListingRef>, String> {
    conn.query_row(
        "SELECT cloud_origin, org_id, listing_id, invite_token FROM opportunities WHERE id = ?1",
        params![id],
        |r| {
            Ok(ListingRef {
                cloud_origin: r.get(0)?,
                org_id: r.get(1)?,
                listing_id: r.get(2)?,
                invite: r.get(3)?,
            })
        },
    )
    .optional()
    .map_err(|e| e.to_string())
}

pub fn store_facts(conn: &Connection, origin: &str, facts: &EmployerFacts) -> Result<(), String> {
    conn.execute(
        "INSERT INTO employer_facts (cloud_origin, org_id, facts_json, fetched_at)
         VALUES (?1, ?2, ?3, ?4)
         ON CONFLICT(cloud_origin, org_id) DO UPDATE SET
             facts_json = excluded.facts_json, fetched_at = excluded.fetched_at",
        params![
            origin,
            facts.org_id,
            serde_json::to_string(facts).map_err(|e| e.to_string())?,
            facts.fetched_at
        ],
    )
    .map_err(|e| e.to_string())?;
    Ok(())
}

pub fn read_facts(
    conn: &Connection,
    origin: &str,
    org_id: &str,
) -> Result<Option<EmployerFacts>, String> {
    let raw: Option<String> = conn
        .query_row(
            "SELECT facts_json FROM employer_facts WHERE cloud_origin = ?1 AND org_id = ?2",
            params![origin, org_id],
            |r| r.get(0),
        )
        .optional()
        .map_err(|e| e.to_string())?;
    Ok(raw.and_then(|raw| serde_json::from_str(&raw).ok()))
}

pub fn detail(conn: &Connection, id: &str) -> Result<OpportunityDetail, String> {
    let opportunity = require(conn, id)?;
    let facts = read_facts(conn, &opportunity.cloud_origin, &opportunity.org_id)?;
    Ok(OpportunityDetail { opportunity, facts })
}

/// Organisations whose Cloud id this device holds from opportunities it opened.
pub fn known_organisations(conn: &Connection) -> Result<Vec<KnownOrganisation>, String> {
    let mut seen: HashMap<(String, String), KnownOrganisation> = HashMap::new();
    let mut order = Vec::new();
    for o in list(conn)? {
        let key = (o.cloud_origin.clone(), o.org_id.clone());
        if let std::collections::hash_map::Entry::Vacant(slot) = seen.entry(key.clone()) {
            order.push(key);
            slot.insert(KnownOrganisation {
                cloud_origin: o.cloud_origin,
                org_id: o.org_id,
                name: o.organisation,
                verification_level: o.verification_level,
                domain: o.domain,
            });
        }
    }
    Ok(order.into_iter().filter_map(|k| seen.remove(&k)).collect())
}

/// Mark which directory entries this device already opened.
pub fn mark_opened(
    conn: &Connection,
    origin: &str,
    items: &mut [DirectoryOpening],
) -> Result<(), String> {
    for item in items {
        item.opportunity_id = conn
            .query_row(
                "SELECT id FROM opportunities WHERE cloud_origin = ?1 AND listing_id = ?2",
                params![origin, item.listing_id],
                |r| r.get(0),
            )
            .optional()
            .map_err(|e| e.to_string())?;
    }
    Ok(())
}

// ── Gap ──────────────────────────────────────────────────────────────

/// The learner's gap against an opening: per asked skill, the highest level
/// an active credential of theirs holds. Worked out here; sent nowhere.
pub fn gap(conn: &Connection, id: &str, now: &str) -> Result<OpportunityGap, String> {
    let opportunity = require(conn, id)?;
    let did = SettingsStore::get(conn, keys::IDENTITY_LOCAL_DID);
    let mut credentials = conn
        .prepare(
            "SELECT id, credential_type, json_extract(signed_vc_json, '$.credentialSubject.level')
               FROM credentials
              WHERE subject_did = ?1 AND skill_id = ?2 AND revoked = 0 AND suspended = 0
                AND (expiration_date IS NULL OR expiration_date > ?3)
              ORDER BY issuance_date DESC, id",
        )
        .map_err(|e| e.to_string())?;
    let mut name = conn
        .prepare("SELECT name FROM skills WHERE id = ?1")
        .map_err(|e| e.to_string())?;

    let mut groups = Vec::new();
    for group in &opportunity.groups {
        let mut rows = Vec::new();
        for requirement in &group.requirements {
            let skill_name: Option<String> = name
                .query_row(params![requirement.skill_id], |r| r.get(0))
                .optional()
                .map_err(|e| e.to_string())?;
            let held: Vec<GapCredential> = if did.is_empty() {
                Vec::new()
            } else {
                credentials
                    .query_map(params![did, requirement.skill_id, now], |r| {
                        Ok((
                            r.get::<_, String>(0)?,
                            r.get::<_, String>(1)?,
                            r.get::<_, Option<i64>>(2)?,
                        ))
                    })
                    .map_err(|e| e.to_string())?
                    .filter_map(Result::ok)
                    .filter_map(|(id, credential_type, level)| {
                        let level = level.filter(|l| (0..=5).contains(l))? as u8;
                        Some(GapCredential {
                            id,
                            credential_type,
                            level,
                        })
                    })
                    .collect()
            };
            let held_bloom = held.iter().map(|c| c.level).max();
            let state = match (skill_name.is_some(), held_bloom) {
                (false, _) => GapState::UnknownSkill,
                (true, Some(level)) if level >= requirement.min_bloom => GapState::Met,
                (true, Some(_)) => GapState::Below,
                (true, None) => GapState::Missing,
            };
            let credentials = if state == GapState::Met {
                held.into_iter()
                    .filter(|c| c.level >= requirement.min_bloom)
                    .collect()
            } else {
                held
            };
            rows.push(GapRow {
                skill_id: requirement.skill_id.clone(),
                skill_name,
                min_bloom: requirement.min_bloom,
                held_bloom,
                state,
                credentials,
            });
        }
        let met = rows.iter().filter(|r| r.state == GapState::Met).count() as u32;
        groups.push(GroupProgress {
            mode: group.mode.clone(),
            priority: group.priority.clone(),
            minimum: group.minimum,
            total: rows.len() as u32,
            met,
            rows,
        });
    }
    Ok(OpportunityGap {
        opportunity_id: opportunity.id,
        groups,
    })
}

// ── Commands ─────────────────────────────────────────────────────────

/// Runs a job for a command. Refused on a profile without Opportunities, so
/// what it holds from before stays kept and unread.
async fn on_db<T, F>(state: &State<'_, AppState>, label: &'static str, f: F) -> Result<T, String>
where
    T: Send + 'static,
    F: FnOnce(&crate::db::Database) -> Result<T, String> + Send + 'static,
{
    state
        .db_executor
        .execute(
            DatabaseWorkload::Learner,
            state.profile_lease(),
            label,
            move |db| {
                crate::outbound::permit(db.conn(), &Purpose::Opportunities)?;
                f(db)
            },
        )
        .await
}

/// What this device found in the domain's own DNS record.
#[derive(Debug, Default)]
struct DomainCheck {
    /// The domain publishes an Alexandria organisation record.
    checked_at: Option<String>,
    /// That record lists the DID the Cloud names for the organisation.
    bound_at: Option<String>,
}

/// This device's own check of the domain the organisation's Cloud states.
/// Only a stated, domain-verified (or better) organisation is checked. The
/// domain is bound by this device only when its descriptor lists the
/// `did:peer:4` the Cloud names for the organisation; a descriptor that does
/// not, or a listing that names no DID, says only that the domain publishes
/// one.
async fn domain_check(state: &State<'_, AppState>, listing: &Listing) -> DomainCheck {
    let Some(domain) = listing.domain.as_deref() else {
        return DomainCheck::default();
    };
    if !matches!(
        listing.verification_level,
        Some(VerificationLevel::DomainVerified | VerificationLevel::EntityVerified)
    ) {
        return DomainCheck::default();
    }
    // Asking for the named DID refetches a cached copy that does not list it,
    // so a key the organisation added since is seen.
    let named: Vec<&str> = listing
        .identity
        .iter()
        .filter(|i| Some(i.domain.as_str()) == listing.domain.as_deref())
        .map(|i| i.did.as_str())
        .collect();
    match crate::org_trust::refresh_descriptor(state, domain, &named).await {
        Ok(descriptor) => judge_domain(listing, &descriptor, &now_rfc3339()),
        Err(error) => {
            log::debug!("opportunity domain check for {domain}: {error}");
            DomainCheck::default()
        }
    }
}

fn judge_domain(
    listing: &Listing,
    descriptor: &alexandria_verify::org::OrgDescriptor,
    now: &str,
) -> DomainCheck {
    let bound = listing.identity.as_ref().is_some_and(|i| {
        Some(i.domain.as_str()) == listing.domain.as_deref()
            && descriptor.domain == i.domain
            && descriptor.keys.iter().any(|k| k == &i.did)
    });
    DomainCheck {
        checked_at: Some(now.to_string()),
        bound_at: bound.then(|| now.to_string()),
    }
}

/// Openings are read from Cloud only while organisations are on, on a
/// profile that has Opportunities.
pub(crate) fn may_read(conn: &Connection) -> Result<Permit, String> {
    let permit = crate::outbound::permit(conn, &Purpose::Opportunities)?;
    if SettingsStore::get(conn, keys::ORGANISATIONS_ENABLED) {
        Ok(permit)
    } else {
        Err("organisations_off: organisations are turned off on this device".into())
    }
}

/// Read and keep a listing, with its employer's facts when Cloud answers.
async fn read_and_store(
    state: &State<'_, AppState>,
    link: ListingRef,
    source: OpportunitySource,
) -> Result<String, String> {
    let permit = on_db(state, "opportunity.may_read", |db| may_read(db.conn())).await?;
    let (listing, facts) = tokio::join!(
        fetch_listing(&permit, &link),
        fetch_facts(&permit, &link.cloud_origin, &link.org_id)
    );
    let mut listing = listing.map_err(|e| e.to_string())?;
    // The public listing names no domain; the facts read names the one Cloud
    // verified for the organisation.
    let (facts, facts_domain) = match facts {
        Ok((facts, domain)) => (Some(facts), domain),
        Err(_) => (None, None),
    };
    if listing.domain.is_none() {
        listing.domain =
            facts_domain.or_else(|| listing.identity.as_ref().map(|i| i.domain.clone()));
    }
    let checked = domain_check(state, &listing).await;
    on_db(state, "opportunity.store", move |db| {
        let now = now_rfc3339();
        let id = store_listing(
            db.conn(),
            &link,
            &listing,
            source,
            checked.checked_at.as_deref(),
            &now,
        )?;
        let did = listing
            .identity
            .as_ref()
            .filter(|i| Some(i.domain.as_str()) == listing.domain.as_deref())
            .map(|i| i.did.as_str());
        set_identity(db.conn(), &id, did, checked.bound_at.as_deref())?;
        if let Some(facts) = facts {
            store_facts(db.conn(), &link.cloud_origin, &facts)?;
        }
        Ok(id)
    })
    .await
}

/// Read an `opportunity` link without contacting anybody: the host it
/// names, whether that is the network's own Cloud, and the local copy.
#[tauri::command]
pub async fn opportunity_check_link(
    state: State<'_, AppState>,
    cloud: String,
    org: String,
    listing: String,
) -> Result<OpportunityLinkCheck, String> {
    let link = listing_ref(&cloud, &org, &listing, None)?;
    on_db(&state, "opportunity.check_link", move |db| {
        check_link(db.conn(), &link)
    })
    .await
}

/// Open a listing: read it from its Cloud, keep it, and return the copy.
#[tauri::command]
pub async fn opportunity_open(
    state: State<'_, AppState>,
    cloud: String,
    org: String,
    listing: String,
    invite: Option<String>,
    source: Option<String>,
) -> Result<OpportunityDetail, String> {
    let link = listing_ref(&cloud, &org, &listing, invite.as_deref())?;
    let source = OpportunitySource::parse(source.as_deref().unwrap_or("link"));
    let id = read_and_store(&state, link, source).await?;
    on_db(&state, "opportunity.get", move |db| detail(db.conn(), &id)).await
}

#[tauri::command]
pub async fn opportunity_get(
    state: State<'_, AppState>,
    id: String,
) -> Result<OpportunityDetail, String> {
    on_db(&state, "opportunity.get", move |db| detail(db.conn(), &id)).await
}

#[tauri::command]
pub async fn opportunity_list(state: State<'_, AppState>) -> Result<Vec<Opportunity>, String> {
    on_db(&state, "opportunity.list", |db| list(db.conn())).await
}

/// Read the listing again. A listing Cloud no longer serves is marked closed
/// and kept; a failed read changes nothing.
#[tauri::command]
pub async fn opportunity_refresh(
    state: State<'_, AppState>,
    id: String,
) -> Result<OpportunityDetail, String> {
    let lookup = id.clone();
    let (link, source) = on_db(&state, "opportunity.ref", move |db| {
        let link = stored_ref(db.conn(), &lookup)?
            .ok_or_else(|| "not_found: no such opportunity on this device".to_string())?;
        Ok((link, require(db.conn(), &lookup)?.source))
    })
    .await?;
    match read_and_store(&state, link, source).await {
        Ok(_) => {}
        Err(error) if error.starts_with("not_available") => {
            let closing = id.clone();
            on_db(&state, "opportunity.close", move |db| {
                mark_closed(db.conn(), &closing, &now_rfc3339())
            })
            .await?;
        }
        Err(error) => return Err(error),
    }
    on_db(&state, "opportunity.get", move |db| detail(db.conn(), &id)).await
}

#[tauri::command]
pub async fn opportunity_remove(state: State<'_, AppState>, id: String) -> Result<(), String> {
    on_db(&state, "opportunity.remove", move |db| {
        remove(db.conn(), &id)
    })
    .await
}

/// One page of an organisation's public directory.
#[tauri::command]
pub async fn opportunity_directory(
    state: State<'_, AppState>,
    cloud: Option<String>,
    org: String,
    offset: Option<i64>,
) -> Result<DirectoryPage, String> {
    let permit = on_db(&state, "opportunity.may_read", |db| may_read(db.conn())).await?;
    let origin = match cloud {
        Some(cloud) => normalise_cloud(&cloud)?,
        None => on_db(&state, "opportunity.cloud", |db| {
            crate::cloud::origin(db.conn())
                .ok_or_else(|| "no_cloud: this network has no Cloud".to_string())
        })
        .await
        .and_then(|o| normalise_cloud(&o))?,
    };
    let org_id = check_uuid(&org, "organisation")?;
    let (mut items, next_offset) = fetch_directory(
        &permit,
        &origin,
        &org_id,
        offset.unwrap_or(0).clamp(0, 1000),
    )
    .await
    .map_err(|e| e.to_string())?;
    let marked_origin = origin.clone();
    let items = on_db(&state, "opportunity.directory_mark", move |db| {
        mark_opened(db.conn(), &marked_origin, &mut items)?;
        Ok(items)
    })
    .await?;
    Ok(DirectoryPage {
        cloud_origin: origin,
        org_id,
        items,
        next_offset,
    })
}

/// Organisations whose openings this device can read.
#[tauri::command]
pub async fn opportunity_known_organisations(
    state: State<'_, AppState>,
) -> Result<Vec<KnownOrganisation>, String> {
    on_db(&state, "opportunity.known_orgs", |db| {
        known_organisations(db.conn())
    })
    .await
}

/// The learner's gap against an opening, computed on this device.
#[tauri::command]
pub async fn opportunity_gap(
    state: State<'_, AppState>,
    id: String,
) -> Result<OpportunityGap, String> {
    on_db(&state, "opportunity.gap", move |db| {
        gap(db.conn(), &id, &now_rfc3339())
    })
    .await
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db::Database;
    use serde_json::json;
    use tokio::io::{AsyncReadExt, AsyncWriteExt};

    const ORG: &str = "6f1d3c1e-8b8e-4b0a-9c55-0d6e8f1b2a01";
    const LISTING: &str = "1b6a2f44-1d4c-4f5e-8a7b-2c3d4e5f6a7b";

    fn db() -> Database {
        let db = Database::open_in_memory().unwrap();
        db.run_migrations().unwrap();
        crate::outbound::tests::holder_aged(db.conn(), 30);
        db
    }

    fn link(origin: &str) -> ListingRef {
        listing_ref(origin, ORG, LISTING, None).unwrap()
    }

    #[test]
    fn openings_are_read_only_while_organisations_are_on() {
        let db = db();
        assert!(may_read(db.conn()).is_ok());
        SettingsStore::set(db.conn(), keys::ORGANISATIONS_ENABLED, false).unwrap();
        let refused = may_read(db.conn()).unwrap_err();
        assert!(refused.starts_with("organisations_off"));
    }

    #[test]
    fn openings_are_not_read_before_the_holder_is_16() {
        let db = db();
        crate::outbound::tests::holder_aged(db.conn(), 15);
        let refused = may_read(db.conn()).unwrap_err();
        assert!(refused.starts_with("openings_not_available"), "{refused}");
        crate::outbound::tests::holder_aged(db.conn(), 16);
        assert!(may_read(db.conn()).is_ok());
    }

    fn wire(closes_at: &str) -> Value {
        json!({
            "id": LISTING,
            "orgId": ORG,
            "versionId": "v-1",
            "organisation": "Kestrel Labs",
            "title": "Platform engineer",
            "terms": "",
            "workplace": {
                "pay": { "basis": "paid", "from": "3000000", "to": "3800000", "currency": "INR",
                         "per": "year", "equity": "", "offer": "" },
                "payText": "3,000,000–3,800,000 INR a year",
                "location": "Bengaluru, hybrid",
                "schedule": "Full time",
                "eligibility": "",
                "responsibilities": "Run the platform.",
                "startDate": "",
                "accommodations": ""
            },
            "groups": [
                { "mode": "all", "minimum": 2, "priority": "essential",
                  "requirements": [{ "skillId": "sk_rust", "minBloom": 3 }, { "skillId": "sk_sql", "minBloom": 2 }] },
                { "mode": "atLeast", "minimum": 1, "priority": "preferred",
                  "requirements": [{ "skillId": "sk_vue", "minBloom": 2 }, { "skillId": "tx.unknown", "minBloom": 2 }] }
            ],
            "config": {
                "visibility": "public", "effortMinutes": 180, "closesAt": closes_at,
                "nativeRequirements": "Interviews need the Alexandria app",
                "stages": [{ "key": "apply", "label": "Apply", "timing": "", "expectedMinutes": 20, "accommodations": "", "browserOnly": true }]
            },
            "revision": 3,
            "changeNotices": [{ "id": "n1", "listingRevision": 3, "category": "process", "summary": "Pairing moved to stage 3.", "details": "", "effectiveAt": null, "createdAt": "2026-12-10T00:00:00Z" }],
            "verification": "domainVerified"
        })
    }

    /// A stand-in for Cloud's portal: answers each path from the table,
    /// any number of times; an unknown path is the uniform 404.
    async fn stub(routes: Vec<(&'static str, u16, Value)>) -> String {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let origin = format!("http://{}", listener.local_addr().unwrap());
        tokio::spawn(async move {
            loop {
                let Ok((mut socket, _)) = listener.accept().await else {
                    return;
                };
                let routes = routes.clone();
                tokio::spawn(async move {
                    let mut buf = vec![0u8; 16 * 1024];
                    let n = socket.read(&mut buf).await.unwrap_or(0);
                    let request = String::from_utf8_lossy(&buf[..n]).to_string();
                    let path = request.split_whitespace().nth(1).unwrap_or("").to_string();
                    let (status, body) = routes
                        .iter()
                        .find(|(p, _, _)| *p == path)
                        .map(|(_, s, b)| (*s, b.to_string()))
                        .unwrap_or((404, "{\"error\":\"not found\"}".into()));
                    let reply = format!(
                        "HTTP/1.1 {status} X\r\ncontent-type: application/json\r\ncontent-length: {}\r\nconnection: close\r\n\r\n{body}",
                        body.len()
                    );
                    let _ = socket.write_all(reply.as_bytes()).await;
                });
            }
        });
        origin
    }

    #[test]
    fn links_are_checked_before_anything_is_sent() {
        assert!(listing_ref("http://jobs.example", ORG, LISTING, None).is_err());
        assert!(listing_ref("https://jobs.example/path", ORG, LISTING, None).is_err());
        assert!(listing_ref("https://user@jobs.example", ORG, LISTING, None).is_err());
        assert!(listing_ref("https://jobs.example", "not-a-uuid", LISTING, None).is_err());
        let ok = listing_ref("https://Jobs.Example/", ORG, LISTING, Some("short")).unwrap();
        assert_eq!(ok.cloud_origin, "https://jobs.example");
        assert_eq!(ok.invite, None, "a malformed token is dropped, not sent");
        let token = "A".repeat(43);
        assert_eq!(
            listing_ref("https://jobs.example", ORG, LISTING, Some(&token))
                .unwrap()
                .invite,
            Some(token)
        );
    }

    #[test]
    fn a_link_from_another_cloud_is_flagged_and_the_network_cloud_is_not() {
        let db = db();
        let network = crate::cloud::origin(db.conn());
        let foreign = check_link(db.conn(), &link("https://jobs.kestrel.example")).unwrap();
        assert!(!foreign.network_cloud);
        assert_eq!(foreign.host, "jobs.kestrel.example");
        assert_eq!(foreign.opportunity_id, None);
        if let Some(origin) = network {
            assert!(check_link(db.conn(), &link(&origin)).unwrap().network_cloud);
        }
    }

    #[test]
    fn the_listing_is_read_from_an_allowlist() {
        let listing =
            listing_from_wire(&wire("2027-01-15T00:00:00Z"), &link("https://c.example")).unwrap();
        assert_eq!(listing.title, "Platform engineer");
        assert_eq!(
            listing.verification_level,
            Some(VerificationLevel::DomainVerified)
        );
        assert_eq!(listing.domain, None, "the public listing names no domain");
        assert_eq!(listing.details.pay_range, "3,000,000–3,800,000 INR a year");
        let pay = listing.details.pay.as_ref().unwrap();
        assert_eq!(
            (pay.currency.as_str(), pay.per.as_deref()),
            ("INR", Some("year"))
        );
        assert_eq!(listing.groups[0].minimum, 2);
        assert_eq!(listing.groups[1].mode, "at_least");
        assert_eq!(listing.details.effort_minutes, Some(180));
        assert_eq!(listing.stages[0].expected_minutes, Some(20));
        assert_eq!(listing.notices.len(), 1);
        assert_eq!(listing.details.pay_basis, None);

        let mut unstated = wire("2027-01-15T00:00:00Z");
        unstated.as_object_mut().unwrap().remove("verification");
        unstated["workplace"]["pay"] = json!({ "basis": "equityOnly", "equity": "1–2%" });
        unstated["workplace"]["payText"] = json!("Equity only · 1–2%");
        let listing = listing_from_wire(&unstated, &link("https://c.example")).unwrap();
        assert_eq!(
            listing.verification_level, None,
            "no level reads as not stated"
        );
        assert_eq!(listing.details.pay_basis.as_deref(), Some("equity_only"));
        assert_eq!(listing.details.pay_range, "1–2%");

        let mut cofounder = wire("2027-01-15T00:00:00Z");
        cofounder["workplace"]["pay"] =
            json!({ "basis": "cofounder", "offer": "Shared ownership", "equity": "" });
        let listing = listing_from_wire(&cofounder, &link("https://c.example")).unwrap();
        assert_eq!(listing.details.pay_basis.as_deref(), Some("cofounder"));
        assert_eq!(listing.details.pay_range, "Shared ownership");

        let mut other = wire("2027-01-15T00:00:00Z");
        other["id"] = json!("2b6a2f44-1d4c-4f5e-8a7b-2c3d4e5f6a7b");
        assert!(listing_from_wire(&other, &link("https://c.example")).is_err());
    }

    #[test]
    fn the_domain_is_checked_by_this_device_only_when_it_lists_the_named_did() {
        // The Cloud's hosted organisation in the cross-repo vectors, and
        // another organisation's DID.
        const DID: &str = "did:peer:4zQmWCc88EWhEY3HLoDuZyfMt9j3NJKdEZ8E62dsik5Jafz1";
        let other_did =
            crate::credentials::Issuer::from_key(ed25519_dalek::SigningKey::from_bytes(&[8; 32]))
                .did()
                .as_str()
                .to_string();
        let record = |key: &str| {
            crate::org_trust::descriptor_from_records(
                "kestrel.example",
                &[format!("v=alexandria-org1; name=Kestrel; key={key}")],
            )
            .unwrap()
        };
        let read = |identity: Value| {
            let mut value = wire("2027-01-15T00:00:00Z");
            value["organisationIdentity"] = identity;
            let mut listing = listing_from_wire(&value, &link("https://c.example")).unwrap();
            listing.domain = Some("kestrel.example".into());
            listing
        };
        let named = read(json!({ "domain": "Kestrel.Example", "did": DID }));
        assert_eq!(
            named.identity,
            Some(OrgIdentity {
                domain: "kestrel.example".into(),
                did: DID.into()
            })
        );

        let lists = judge_domain(&named, &record(DID), "now");
        assert_eq!(lists.checked_at.as_deref(), Some("now"));
        assert_eq!(lists.bound_at.as_deref(), Some("now"));

        let other = judge_domain(&named, &record(&other_did), "now");
        assert_eq!(other.checked_at.as_deref(), Some("now"));
        assert_eq!(other.bound_at, None, "a record listing another key");

        let unnamed = read(Value::Null);
        assert_eq!(unnamed.identity, None);
        assert_eq!(judge_domain(&unnamed, &record(DID), "now").bound_at, None);

        let elsewhere = read(json!({ "domain": "other.example", "did": DID }));
        assert_eq!(
            judge_domain(&elsewhere, &record(DID), "now").bound_at,
            None,
            "an identity for another domain"
        );

        for bad in [
            json!({ "domain": "kestrel.example", "did": "key z6Mk" }),
            json!({ "domain": "kestrel.example", "did": "did:key:z6MkvDqGT54cXesYGvABpF1UapVNwjCqRcafi4Px6Thv5T3Z" }),
            json!({ "domain": "kestrel.example", "did": format!("{DID}:zLongForm") }),
            json!({ "domain": "kestrel.example", "did": format!(" {DID}") }),
            json!({ "domain": "kestrel.example" }),
            json!({ "did": DID }),
            json!("kestrel.example"),
        ] {
            assert_eq!(read(bad).identity, None);
        }
    }

    #[test]
    fn a_withheld_median_stays_unknown_and_counts_never_go_negative() {
        let facts = facts_from_wire(
            &json!({
                "orgId": ORG, "windowDays": 365, "minimumSample": 5, "measuredAt": "x",
                "responseTime": { "responded": 3, "awaiting": 1, "medianHours": null },
                "feedback": { "owed": 20, "onTime": 18, "late": 1, "overdue": 1 },
                "interviews": { "booked": 24, "employerNoShows": 0 }
            }),
            ORG,
            "now",
        );
        assert_eq!(facts.response_hours_median, None);
        assert_eq!(facts.feedback_on_time, 18);
        assert_eq!(facts.interviews_held, 24);
    }

    #[tokio::test]
    async fn open_reads_and_keeps_a_listing_and_a_closed_listing_is_marked_and_kept() {
        let origin = stub(vec![
            ("/api/portal/listing", 200, wire("2027-01-15T00:00:00Z")),
            (
                "/api/portal/employer-facts",
                200,
                json!({ "orgId": ORG, "verifiedDomain": "Kestrel.Example",
                        "responseTime": { "medianHours": 48.0, "responded": 9 } }),
            ),
        ])
        .await;
        let db = db();
        let link = link(&origin);
        let listing = fetch_listing(&Permit::for_test(), &link).await.unwrap();
        let (facts, domain) = fetch_facts(&Permit::for_test(), &origin, ORG)
            .await
            .unwrap();
        assert_eq!(domain.as_deref(), Some("kestrel.example"));
        let now = "2026-12-20T10:00:00Z";
        let id = store_listing(
            db.conn(),
            &link,
            &listing,
            OpportunitySource::Link,
            None,
            now,
        )
        .unwrap();
        store_facts(db.conn(), &origin, &facts).unwrap();

        // Opening the same link again keeps one copy under the same id.
        let again = store_listing(
            db.conn(),
            &link,
            &listing,
            OpportunitySource::Directory,
            None,
            now,
        )
        .unwrap();
        assert_eq!(id, again);
        let detail = detail(db.conn(), &id).unwrap();
        assert_eq!(detail.opportunity.source, OpportunitySource::Link);
        assert_eq!(detail.facts.unwrap().response_hours_median, Some(48.0));
        assert_eq!(list(db.conn()).unwrap().len(), 1);
        assert!(check_link(db.conn(), &link)
            .unwrap()
            .opportunity_id
            .is_some());

        // Cloud no longer serves it: the uniform 404 reads as gone.
        let gone = stub(vec![]).await;
        assert_eq!(
            fetch_listing(&Permit::for_test(), &super::tests::link(&gone)).await,
            Err(FetchError::Gone)
        );
        mark_closed(db.conn(), &id, "2026-12-21T00:00:00Z").unwrap();
        let kept = get(db.conn(), &id).unwrap().unwrap();
        assert_eq!(kept.closed_at.as_deref(), Some("2026-12-21T00:00:00Z"));
        assert_eq!(kept.title, "Platform engineer");

        remove(db.conn(), &id).unwrap();
        assert!(get(db.conn(), &id).unwrap().is_none());
    }

    #[test]
    fn a_listing_past_its_closing_time_is_stored_closed() {
        let db = db();
        let link = link("https://c.example");
        let listing = listing_from_wire(&wire("2026-12-01T00:00:00Z"), &link).unwrap();
        let id = store_listing(
            db.conn(),
            &link,
            &listing,
            OpportunitySource::Link,
            None,
            "2026-12-20T00:00:00Z",
        )
        .unwrap();
        assert!(get(db.conn(), &id).unwrap().unwrap().closed_at.is_some());
    }

    #[test]
    fn the_invitation_never_leaves_in_a_command_result() {
        let db = db();
        let token = "B".repeat(43);
        let link = listing_ref("https://c.example", ORG, LISTING, Some(&token)).unwrap();
        let listing = listing_from_wire(&wire("2027-01-15T00:00:00Z"), &link).unwrap();
        let id = store_listing(
            db.conn(),
            &link,
            &listing,
            OpportunitySource::Link,
            None,
            "2026-12-20T00:00:00Z",
        )
        .unwrap();
        let shown = serde_json::to_string(&detail(db.conn(), &id).unwrap()).unwrap();
        assert!(!shown.contains(&token));
        assert_eq!(
            stored_ref(db.conn(), &id).unwrap().unwrap().invite,
            Some(token.clone())
        );
        // A later link without the token keeps the stored one.
        let plain = listing_ref("https://c.example", ORG, LISTING, None).unwrap();
        store_listing(
            db.conn(),
            &plain,
            &listing,
            OpportunitySource::Link,
            None,
            "2026-12-20T00:00:00Z",
        )
        .unwrap();
        assert_eq!(
            stored_ref(db.conn(), &id).unwrap().unwrap().invite,
            Some(token)
        );
    }

    #[test]
    fn an_opening_resolves_to_a_goal_with_every_asked_skill() {
        let db = db();
        let link = link("https://c.example");
        let listing = listing_from_wire(&wire("2027-01-15T00:00:00Z"), &link).unwrap();
        let id = store_listing(
            db.conn(),
            &link,
            &listing,
            OpportunitySource::Link,
            None,
            "2026-12-20T00:00:00Z",
        )
        .unwrap();
        let goal = crate::commands::goal_templates::resolve_opportunity(db.conn(), &id).unwrap();
        assert_eq!(goal.label, "Platform engineer · Kestrel Labs");
        assert_eq!(
            goal.goal_skill_ids,
            ["sk_rust", "sk_sql", "sk_vue", "tx.unknown"]
        );
        assert_eq!(goal.resolution_provenance, "opportunity");
        assert!(
            crate::commands::goal_templates::resolve_opportunity(db.conn(), "missing").is_err()
        );
    }

    fn credential(db: &Database, id: &str, skill: &str, level: u8, revoked: bool) {
        let vc = json!({ "credentialSubject": { "id": "did:test:me", "skillId": skill, "level": level } });
        db.conn()
            .execute(
                "INSERT INTO credentials (id, issuer_did, subject_did, credential_type, claim_kind, skill_id,
                     issuance_date, signed_vc_json, integrity_hash, revoked)
                 VALUES (?1, 'did:test:issuer', 'did:test:me', 'AssessmentCredential', 'skill', ?2,
                     '2026-11-01T00:00:00Z', ?3, 'h', ?4)",
                params![id, skill, vc.to_string(), revoked as i64],
            )
            .unwrap();
    }

    #[test]
    fn the_gap_names_met_below_missing_and_unknown_skills() {
        let db = db();
        db.conn()
            .execute_batch(
                "INSERT INTO subject_fields (id, name) VALUES ('sf', 'Field');
                 INSERT INTO subjects (id, name, subject_field_id) VALUES ('sub', 'Subject', 'sf');
                 INSERT INTO skills (id, name, subject_id) VALUES ('sk_rust', 'Rust', 'sub'), ('sk_sql', 'SQL', 'sub'), ('sk_vue', 'Vue', 'sub');",
            )
            .unwrap();
        SettingsStore::set(
            db.conn(),
            keys::IDENTITY_LOCAL_DID,
            "did:test:me".to_string(),
        )
        .unwrap();
        credential(&db, "c1", "sk_rust", 4, false);
        credential(&db, "c2", "sk_sql", 1, false);
        credential(&db, "c3", "sk_vue", 5, true);
        let link = link("https://c.example");
        let listing = listing_from_wire(&wire("2027-01-15T00:00:00Z"), &link).unwrap();
        let id = store_listing(
            db.conn(),
            &link,
            &listing,
            OpportunitySource::Link,
            None,
            "2026-12-20T00:00:00Z",
        )
        .unwrap();

        let gap = gap(db.conn(), &id, "2026-12-20T00:00:00Z").unwrap();
        let rows: Vec<_> = gap.groups.iter().flat_map(|g| &g.rows).collect();
        assert_eq!(rows[0].state, GapState::Met);
        assert_eq!(rows[0].credentials[0].id, "c1");
        assert_eq!(rows[1].state, GapState::Below);
        assert_eq!(rows[1].held_bloom, Some(1));
        assert_eq!(
            rows[2].state,
            GapState::Missing,
            "a revoked credential counts for nothing"
        );
        assert_eq!(rows[3].state, GapState::UnknownSkill);
        assert_eq!(rows[3].skill_name, None);
        assert_eq!((gap.groups[0].met, gap.groups[0].minimum), (1, 2));
        assert_eq!((gap.groups[1].met, gap.groups[1].minimum), (0, 1));
    }
}
