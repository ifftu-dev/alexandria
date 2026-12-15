//! What a credential operation refuses, and what fails beneath it.
//!
//! [`CredentialError`] is the error every function at the module's interface
//! returns. Its display is the text the credential commands returned before
//! it existed; the commands convert it to a string at their boundary.

use std::fmt;

/// A change to an issued credential's standing. Each is issuer-bound.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StatusChange {
    Revoke,
    Suspend,
    Reinstate,
}

impl fmt::Display for StatusChange {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Revoke => "revoke",
            Self::Suspend => "suspend",
            Self::Reinstate => "reinstate",
        })
    }
}

/// What a superseding credential must share with the one it replaces
/// (§11.4), so no issuer can retire another's credential.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SupersessionRequires {
    SameIssuer,
    SameSubject,
    SameClaimKind,
}

impl fmt::Display for SupersessionRequires {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::SameIssuer => "same issuer",
            Self::SameSubject => "same subject",
            Self::SameClaimKind => "same claim kind",
        })
    }
}

/// The first requirement of an [`IssuancePolicy`](super::IssuancePolicy) a
/// credential does not meet, judged by the verifier library's shared rule.
pub use alexandria_verify::policy::PolicyRefusal;

#[derive(Debug, thiserror::Error)]
pub enum CredentialError {
    // --- The issuer ------------------------------------------------------
    #[error("vault is locked — unlock first")]
    VaultLocked,
    /// The vault or the wallet it holds could not give the issuer key.
    #[error("{0}")]
    Vault(String),

    // --- Issuance --------------------------------------------------------
    #[error("subject MUST be a DID (§10 non-transferability)")]
    SubjectNotDid,
    #[error("integrity_policy requires integrity_session_id to evaluate against")]
    PolicyWithoutSession,
    #[error("integrity session {0} not found")]
    SessionNotFound(String),
    #[error(transparent)]
    Policy(#[from] PolicyRefusal),
    /// The policy floor judged at attempt start does not match the one
    /// judged from the session at issuance. Needs the session, so the shared
    /// rule cannot judge it.
    #[error(
        "issuance policy: the '{required}' floor judged before the first item does not match issuance"
    )]
    PolicyFloorDisagrees { required: String },
    #[error("supersedes target {0} not found locally")]
    SupersededNotFound(String),
    #[error("§11.4: supersession requires {0} as the prior credential")]
    Supersession(SupersessionRequires),
    /// Building the envelope's id or integrity hash failed.
    #[error("{0}")]
    Envelope(String),
    #[error("sign: {0}")]
    Sign(alexandria_verify::vc::VcError),

    // --- Status lists ----------------------------------------------------
    #[error("status list {0} is full")]
    StatusListFull(String),
    #[error("list is not served by a host")]
    ListNotHosted,
    #[error("list belongs to another issuer")]
    ListOfAnotherIssuer,
    /// A status list's signing time is not an RFC 3339 instant in range.
    #[error("status list signing time {0}")]
    SigningTime(String),
    #[error("sign status list {list_id}: {source}")]
    SignStatusList {
        list_id: String,
        #[source]
        source: alexandria_verify::vc::VcError,
    },
    /// The host answered the push with a failure status.
    #[error("{origin} returned {status}: {body}")]
    HostRefused {
        origin: String,
        status: reqwest::StatusCode,
        body: String,
    },
    /// The Cloud HTTP client could not be built.
    #[error("{0}")]
    Cloud(String),
    #[error(transparent)]
    Http(#[from] reqwest::Error),
    /// A profile-scoped database job failed: the executor's jobs return
    /// strings.
    #[error("{0}")]
    Profile(String),

    // --- Self-issuance for observed completions --------------------------
    #[error("completion observation missing")]
    ObservationMissing,
    /// The caller's observation, the stored one and the learner disagree.
    #[error("completion issuance does not match the stored observation and learner")]
    ObservationMismatch,
    #[error(transparent)]
    Completion(#[from] crate::cardano::completion::CompletionError),
    /// Recording the learner's "credential issued" notification failed.
    #[error(transparent)]
    Notification(#[from] crate::notifications::NotificationError),

    // --- Untrusted payloads and bundles ---------------------------------
    /// The payload broke the structural limits or is not JSON.
    #[error("not a valid credential payload: {0}")]
    InvalidPayload(alexandria_verify::json::UntrustedJsonError),
    /// A credential in a payload (`index` within a list) broke the
    /// single-credential limits.
    #[error(
        "credential{}: {source}",
        .index.map(|index| format!(" {index}")).unwrap_or_default()
    )]
    CredentialEntry {
        index: Option<usize>,
        #[source]
        source: alexandria_verify::json::UntrustedJsonError,
    },
    #[error("not recognised as a credential, a list of credentials, or a §20.4 bundle")]
    Unrecognised,
    #[error("parse bundle: not a §20.4 credential bundle")]
    NotABundle,
    #[error("unsupported bundle format_version: {0}")]
    UnsupportedBundleVersion(String),
    /// A known bundle version whose fields do not have the shape it defines.
    #[error("malformed bundle: {0}")]
    MalformedBundle(String),
    #[error("canonicalize bundle: {0}")]
    Canonicalize(#[source] serde_json::Error),
    #[error("read anchor receipt: {0}")]
    AnchorReceipt(String),

    // --- Status changes --------------------------------------------------
    /// The caller is not the credential's issuer (ADR 0003).
    #[error("only the credential issuer may {0} it")]
    NotIssuer(StatusChange),
    #[error("credential {0} not found")]
    NotFound(String),
    /// Revocation needs the credential and the status list it sits in.
    #[error("credential {0} not found or has no status list")]
    NotRevocable(String),
    /// Suspension needs the credential to name a suspension list.
    #[error("credential {0} has no suspension status list")]
    NotSuspendable(String),
    /// The credential names a status list this store does not hold.
    #[error("status list {0} is not held here")]
    StatusListNotHeld(String),

    // --- Disclosure controls ---------------------------------------------
    #[error(
        "future credential sharing is paused in privacy settings; existing records are preserved"
    )]
    SharingDisabled,
    #[error("future sharing is stopped for credential {0}; existing records are preserved")]
    CredentialSharingStopped(String),
    #[error("full credential sharing is turned off; use selective disclosure instead")]
    SelectiveDisclosureRequired,
    #[error("credential share links are turned off in privacy settings")]
    ShareLinksDisabled,
    #[error("disclosure kind `{0}` is legacy and cannot be recorded for new deliveries")]
    LegacyDisclosureKind(String),
    #[error("disclosure requires at least one credential id")]
    EmptyDisclosureCredentials,

    // --- Failures beneath ------------------------------------------------
    #[error(transparent)]
    Database(#[from] rusqlite::Error),
    #[error(transparent)]
    Json(#[from] serde_json::Error),
    /// A `did:key` did not resolve to a key.
    #[error(transparent)]
    Did(#[from] alexandria_verify::did::DidError),
    /// A database step named for the log ("insert credential").
    #[error("{step}: {source}")]
    DatabaseStep {
        step: &'static str,
        #[source]
        source: rusqlite::Error,
    },
    /// A status-list bit could not be set.
    #[error(transparent)]
    StatusBit(alexandria_verify::vc::VcError),
}

impl CredentialError {
    /// A [`CredentialError::DatabaseStep`] for `map_err`.
    pub(crate) fn step(step: &'static str) -> impl FnOnce(rusqlite::Error) -> Self {
        move |source| Self::DatabaseStep { step, source }
    }
}
