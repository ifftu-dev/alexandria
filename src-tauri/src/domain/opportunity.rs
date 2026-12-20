//! Opportunities: an organisation's public opening, as this device keeps it.
//!
//! An opening reaches the app by an `opportunity` link or from an
//! organisation's public directory. The app reads it anonymously from the
//! Cloud origin it names and keeps a copy here. The copy never syncs.
//! Mirrored in `src/types/index.ts`.

use serde::{Deserialize, Serialize};

/// How far the organisation has proven who it is, as its Cloud states it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum VerificationLevel {
    Unverified,
    DomainVerified,
    EntityVerified,
}

impl VerificationLevel {
    /// Reads the wire value in either spelling Cloud may use.
    pub fn parse(value: &str) -> Option<Self> {
        match value {
            "unverified" => Some(Self::Unverified),
            "domainVerified" | "domain_verified" => Some(Self::DomainVerified),
            "entityVerified" | "entity_verified" => Some(Self::EntityVerified),
            _ => None,
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Unverified => "unverified",
            Self::DomainVerified => "domain_verified",
            Self::EntityVerified => "entity_verified",
        }
    }
}

/// An opening's pay as its Cloud structures it. Amounts are decimal text in
/// whole units of `currency` ("90000"); empty when not stated.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct OpportunityPay {
    /// `paid`, `equity_only` or `cofounder`.
    pub basis: String,
    pub from: String,
    pub to: String,
    /// ISO 4217, such as EUR or INR.
    pub currency: String,
    /// `year`, `month`, `week`, `day` or `hour`; `None` when not stated.
    pub per: Option<String>,
    /// Equity on offer, in the employer's words.
    pub equity: String,
    /// What a cofounder role offers instead of a salary.
    pub offer: String,
}

/// Where the learner found the opening.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum OpportunitySource {
    Link,
    Directory,
}

impl OpportunitySource {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Link => "link",
            Self::Directory => "directory",
        }
    }

    pub fn parse(value: &str) -> Self {
        if value == "directory" {
            Self::Directory
        } else {
            Self::Link
        }
    }
}

/// One stage of the recruitment process.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct OpportunityStage {
    pub key: String,
    pub label: String,
    pub timing: String,
    pub expected_minutes: Option<i64>,
}

/// One asked skill, at a Bloom rank from 0 (remember) to 5 (create).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SkillRequirement {
    pub skill_id: String,
    pub min_bloom: u8,
}

/// Skills grouped as the employer grouped them.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RequirementGroup {
    /// `all`, `any` or `at_least`.
    pub mode: String,
    /// How many of the group's skills the employer asks for.
    pub minimum: u32,
    /// `essential`, `mandatory`, `preferred`, `learnable` or `alternative`.
    pub priority: String,
    pub requirements: Vec<SkillRequirement>,
}

/// A change the employer published after the listing went out.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ChangeNotice {
    pub id: String,
    pub category: String,
    pub summary: String,
    pub details: String,
    pub effective_at: Option<String>,
    pub created_at: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Opportunity {
    pub id: String,
    pub cloud_origin: String,
    pub org_id: String,
    pub listing_id: String,
    pub version_id: String,
    pub revision: i64,
    pub organisation: String,
    pub title: String,
    /// The pay as one line: Cloud's own text for a paid opening, the
    /// equity or what a cofounder role offers otherwise.
    pub pay_range: String,
    /// `equity_only` or `cofounder` for an opening that pays no salary.
    pub pay_basis: Option<String>,
    /// The structured pay, when the listing gives it.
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
    pub stages: Vec<OpportunityStage>,
    pub groups: Vec<RequirementGroup>,
    pub notices: Vec<ChangeNotice>,
    /// The domain the organisation's Cloud states for it, when it states one.
    pub domain: Option<String>,
    /// `None` when the listing does not state a level.
    pub verification_level: Option<VerificationLevel>,
    /// When this device last found the domain's own record naming the
    /// organisation; `None` when it has not.
    pub domain_checked_at: Option<String>,
    /// When this device last found the domain's record listing the key the
    /// Cloud names as the organisation's; `None` when it has not.
    pub domain_bound_at: Option<String>,
    pub source: OpportunitySource,
    pub opened_at: String,
    pub refreshed_at: String,
    pub closed_at: Option<String>,
}

impl Opportunity {
    /// Every asked skill once, in the employer's order.
    pub fn skill_ids(&self) -> Vec<String> {
        let mut ids: Vec<String> = Vec::new();
        for requirement in self.groups.iter().flat_map(|g| &g.requirements) {
            if !ids.contains(&requirement.skill_id) {
                ids.push(requirement.skill_id.clone());
            }
        }
        ids
    }

    /// The goal identity: Cloud origin and listing id.
    pub fn source_key(&self) -> String {
        format!("{}/{}", self.cloud_origin, self.listing_id)
    }
}

/// An employer's measured facts over the last year, as its Cloud computes
/// them. A median withheld for too few samples is `None`, never zero.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct EmployerFacts {
    pub org_id: String,
    pub window_days: i64,
    pub minimum_sample: i64,
    pub response_hours_median: Option<f64>,
    pub responded: i64,
    pub feedback_due: i64,
    pub feedback_on_time: i64,
    pub feedback_late: i64,
    pub feedback_overdue: i64,
    pub interviews_held: i64,
    pub employer_no_shows: i64,
    pub fetched_at: String,
}

/// An opportunity with its employer's facts, when the device has them.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct OpportunityDetail {
    pub opportunity: Opportunity,
    pub facts: Option<EmployerFacts>,
}

/// What an `opportunity` link names, read without contacting anybody.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct OpportunityLinkCheck {
    pub cloud_origin: String,
    /// The host to name when asking before contacting it.
    pub host: String,
    /// Whether the link names the network profile's own Cloud.
    pub network_cloud: bool,
    /// The local copy, when this device already opened the listing.
    pub opportunity_id: Option<String>,
}

/// One opening in an organisation's public directory.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DirectoryOpening {
    pub listing_id: String,
    pub organisation: String,
    pub title: String,
    pub effort_minutes: i64,
    pub closes_at: String,
    pub location: Option<String>,
    /// The local copy, when the learner already opened this one.
    pub opportunity_id: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DirectoryPage {
    pub cloud_origin: String,
    pub org_id: String,
    pub items: Vec<DirectoryOpening>,
    pub next_offset: Option<i64>,
}

/// An organisation whose Cloud id this device knows, so its openings can be read.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct KnownOrganisation {
    pub cloud_origin: String,
    pub org_id: String,
    pub name: String,
    pub verification_level: Option<VerificationLevel>,
    pub domain: Option<String>,
}

/// Where the learner stands against one asked skill.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum GapState {
    Met,
    Below,
    Missing,
    UnknownSkill,
}

/// A credential behind a gap row.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct GapCredential {
    pub id: String,
    pub credential_type: String,
    pub level: u8,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct GapRow {
    pub skill_id: String,
    /// `None` when the local taxonomy does not know the skill.
    pub skill_name: Option<String>,
    pub min_bloom: u8,
    pub held_bloom: Option<u8>,
    pub state: GapState,
    /// For a met row, the credentials at or above the asked level; otherwise
    /// every credential the learner holds for the skill.
    pub credentials: Vec<GapCredential>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct GroupProgress {
    pub mode: String,
    pub priority: String,
    pub minimum: u32,
    pub total: u32,
    pub met: u32,
    pub rows: Vec<GapRow>,
}

/// The learner's gap against an opening, worked out on this device.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct OpportunityGap {
    pub opportunity_id: String,
    pub groups: Vec<GroupProgress>,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn verification_reads_both_spellings() {
        assert_eq!(
            VerificationLevel::parse("domainVerified"),
            Some(VerificationLevel::DomainVerified)
        );
        assert_eq!(
            VerificationLevel::parse("entity_verified"),
            Some(VerificationLevel::EntityVerified)
        );
        assert_eq!(VerificationLevel::parse("trusted"), None);
    }
}
