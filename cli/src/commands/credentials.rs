//! `alexandria credentials` (alias `alexandria vc`) — the full Verifiable Credential
//! lifecycle.
//!
//! Opens the SQLCipher-encrypted database against the same vault password
//! the app uses, then delegates to the functions in
//! `app_lib::credentials` so there is one source of truth
//! between the GUI's IPC handlers and the CLI. Commands that mint a
//! credential additionally unlock Stronghold to obtain the issuer signing
//! key — see [`crate::vault`].
//!
//! Subcommands:
//!   list                    — every credential in the store
//!   get <id>                — one VC as JSON
//!   issue --request FILE    — mint and sign a new VC
//!   revoke <id> --reason    — status-list revocation (permanent)
//!   suspend <id>            — reversible suspension
//!   reinstate <id>          — lift a suspension
//!   import <file>           — verify and store credentials from a file
//!   export --out FILE       — §20.4 survivability bundle
//!   verify <bundle.json>    — offline-verify a bundle, no DB needed

use std::fs;
use std::path::{Path, PathBuf};

use anyhow::{Context, Result};
use clap::Subcommand;
use serde_json::json;

use crate::context::ProjectContext;
use crate::output;
use crate::vault;

#[derive(Subcommand)]
pub enum CredentialsCommand {
    /// List every credential in the local store
    List {
        /// Only credentials issued to this subject DID
        #[arg(long)]
        subject: Option<String>,

        /// Only credentials attesting this skill id
        #[arg(long)]
        skill: Option<String>,
    },

    /// Print one credential as pretty JSON
    Get {
        /// Credential URN (e.g. `urn:uuid:abc-…`)
        id: String,
    },

    /// Issue and sign a new credential
    ///
    /// The request is read as JSON so the full `IssueCredentialRequest`
    /// shape (credential type, claim, evidence refs, supersession,
    /// integrity binding and policy) is expressible without flattening it
    /// into a wall of flags that would drift from the struct.
    Issue {
        /// Path to a JSON `IssueCredentialRequest`, or `-` for stdin
        #[arg(long)]
        request: PathBuf,
    },

    /// Revoke a credential permanently via its status list
    Revoke {
        /// Credential URN
        id: String,

        /// Why it was revoked — recorded in the status list entry
        #[arg(long)]
        reason: String,
    },

    /// Suspend a credential (reversible, unlike revocation)
    Suspend {
        /// Credential URN
        id: String,

        /// Auto-expire the suspension at this time (ISO 8601 UTC)
        #[arg(long)]
        until: Option<String>,

        /// Why it was suspended
        #[arg(long)]
        reason: Option<String>,
    },

    /// Lift a suspension
    Reinstate {
        /// Credential URN
        id: String,
    },

    /// Verify and store credentials from a file
    Import {
        /// Path to a credential, bundle, or presentation JSON file
        file: PathBuf,
    },

    /// Write a §20.4 survivability bundle to disk
    Export {
        /// Output path for the JCS-canonical bundle JSON
        #[arg(long)]
        out: PathBuf,
    },

    /// Offline-verify a bundle with no Alexandria infrastructure
    Verify {
        /// Path to a bundle JSON file, or `-` to read it from stdin
        bundle: PathBuf,

        /// Verify as of this moment (ISO 8601 UTC), rather than now.
        ///
        /// Changes whether a credential had expired and whether a suspension
        /// window was still open. The issuer key does not depend on time: a
        /// `did:key` is its key.
        #[arg(long)]
        at: Option<String>,
    },
}

pub fn execute(
    cmd: &CredentialsCommand,
    ctx: &ProjectContext,
    password_file: Option<&Path>,
) -> Result<()> {
    match cmd {
        CredentialsCommand::List { subject, skill } => {
            run_list(ctx, password_file, subject.as_deref(), skill.as_deref())
        }
        CredentialsCommand::Get { id } => run_get(ctx, password_file, id),
        CredentialsCommand::Issue { request } => run_issue(ctx, password_file, request),
        CredentialsCommand::Revoke { id, reason } => run_revoke(ctx, password_file, id, reason),
        CredentialsCommand::Suspend { id, until, reason } => {
            run_suspend(ctx, password_file, id, until.as_deref(), reason.as_deref())
        }
        CredentialsCommand::Reinstate { id } => run_reinstate(ctx, password_file, id),
        CredentialsCommand::Import { file } => run_import(ctx, password_file, file),
        CredentialsCommand::Export { out } => run_export(ctx, password_file, out),
        CredentialsCommand::Verify { bundle, at } => run_verify(bundle, at.as_deref()),
    }
}

// ---- Helpers ------------------------------------------------------------

/// Read a JSON argument from a file, or from stdin when the path is `-`.
fn read_json_arg(path: &Path) -> Result<String> {
    if path.as_os_str() == "-" {
        use std::io::Read;
        let mut buf = String::new();
        std::io::stdin()
            .read_to_string(&mut buf)
            .context("read JSON from stdin")?;
        Ok(buf)
    } else {
        fs::read_to_string(path).with_context(|| format!("read {}", path.display()))
    }
}

/// Render a credential as aligned key-value lines.
///
/// `VerifiableCredential` lives in `alexandria-verify` and reaches us through
/// `app_lib::domain::vc`; `credentials` only imports it privately.
fn print_vc_summary(vc: &alexandria_verify::vc::VerifiableCredential) {
    let class = vc
        .type_
        .iter()
        .find(|t| t.as_str() != "VerifiableCredential")
        .map(|s| s.as_str())
        .unwrap_or("Credential");
    output::kv("ID", vc.id.as_deref().unwrap_or("(no envelope id)"));
    output::kv("Type", class);
    output::kv("Issuer", vc.issuer.as_str());
    output::kv("Subject", vc.credential_subject.id.as_str());
    output::kv("Issued", &vc.valid_from);
    if let Some(exp) = &vc.valid_until {
        output::kv("Expires", exp);
    }
}

// ---- Subcommands --------------------------------------------------------

fn run_list(
    ctx: &ProjectContext,
    password_file: Option<&Path>,
    subject: Option<&str>,
    skill: Option<&str>,
) -> Result<()> {
    output::header("Credentials");
    let conn = vault::open_db(ctx, password_file)?;

    let creds = app_lib::credentials::store::list(&conn, subject, skill)
        .map_err(|e| anyhow::anyhow!(e))
        .context("credentials::store::list failed")?;

    if creds.is_empty() {
        output::info("No credentials in the local store.");
    }
    for vc in &creds {
        output::blank();
        print_vc_summary(vc);
    }
    if !creds.is_empty() {
        output::blank();
        output::success(&format!("{} credential(s)", creds.len()));
    }

    output::emit(&creds)
}

fn run_get(ctx: &ProjectContext, password_file: Option<&Path>, id: &str) -> Result<()> {
    let conn = vault::open_db(ctx, password_file)?;
    let vc = app_lib::credentials::store::get(&conn, id)
        .map_err(|e| anyhow::anyhow!(e))?
        .ok_or_else(|| anyhow::anyhow!("credential `{id}` not found"))?;

    if output::is_json() {
        return output::emit(&vc);
    }
    // Human mode still prints the full JSON to stdout — this subcommand has
    // always been the "give me the document" escape hatch.
    let pretty = serde_json::to_string_pretty(&vc).context("serialize VC")?;
    println!("{pretty}");
    Ok(())
}

fn run_issue(ctx: &ProjectContext, password_file: Option<&Path>, request: &Path) -> Result<()> {
    output::header("Issue credential");

    let raw = read_json_arg(request)?;
    let req: app_lib::credentials::IssueCredentialRequest =
        serde_json::from_str(&raw).context("parse IssueCredentialRequest JSON")?;

    // Unlocks Stronghold, not just the database — issuance signs.
    let signer = vault::unlock(ctx, password_file)?;
    let now = vault::now_rfc3339();

    let vc = app_lib::credentials::issue(&signer.conn, &signer.issuer, &req, &now)
        .map_err(|e| anyhow::anyhow!(e))
        .context("credentials::issue failed")?;

    output::blank();
    print_vc_summary(&vc);
    output::blank();
    output::success("Credential issued and signed");

    output::emit(&vc)
}

fn run_revoke(
    ctx: &ProjectContext,
    password_file: Option<&Path>,
    id: &str,
    reason: &str,
) -> Result<()> {
    output::header("Revoke credential");
    output::kv("ID", id);
    output::kv("Reason", reason);

    let signer = vault::unlock(ctx, password_file)?;
    let now = vault::now_rfc3339();

    app_lib::credentials::lifecycle::revoke(&signer.conn, signer.issuer.did(), id, reason, &now)
        .map_err(|e| anyhow::anyhow!(e))
        .context("credentials::lifecycle::revoke failed")?;

    output::blank();
    output::success("Revoked — this is permanent and cannot be reinstated");

    output::emit(&json!({ "id": id, "status": "revoked", "reason": reason, "at": now }))
}

fn run_suspend(
    ctx: &ProjectContext,
    password_file: Option<&Path>,
    id: &str,
    until: Option<&str>,
    reason: Option<&str>,
) -> Result<()> {
    output::header("Suspend credential");
    output::kv("ID", id);
    if let Some(u) = until {
        output::kv("Until", u);
    }
    if let Some(r) = reason {
        output::kv("Reason", r);
    }

    let signer = vault::unlock(ctx, password_file)?;
    let now = vault::now_rfc3339();

    app_lib::credentials::lifecycle::suspend(
        &signer.conn,
        signer.issuer.did(),
        id,
        until,
        reason,
        &now,
    )
    .map_err(|e| anyhow::anyhow!(e))
    .context("credentials::lifecycle::suspend failed")?;

    output::blank();
    output::success("Suspended — reversible with `alexandria credentials reinstate`");

    output::emit(&json!({
        "id": id,
        "status": "suspended",
        "until": until,
        "reason": reason,
        "at": now,
    }))
}

fn run_reinstate(ctx: &ProjectContext, password_file: Option<&Path>, id: &str) -> Result<()> {
    output::header("Reinstate credential");
    output::kv("ID", id);

    let signer = vault::unlock(ctx, password_file)?;
    let now = vault::now_rfc3339();
    app_lib::credentials::lifecycle::reinstate(&signer.conn, signer.issuer.did(), id, &now)
        .map_err(|e| anyhow::anyhow!(e))
        .context("credentials::lifecycle::reinstate failed")?;

    output::blank();
    output::success("Suspension lifted");

    output::emit(&json!({ "id": id, "status": "active" }))
}

fn run_import(ctx: &ProjectContext, password_file: Option<&Path>, file: &Path) -> Result<()> {
    output::header("Import credentials");
    output::kv("File", &file.display().to_string());

    let payload = read_json_arg(file)?;
    let conn = vault::open_db(ctx, password_file)?;
    let now = vault::now_rfc3339();

    let summary = app_lib::commands::import::import_credentials_impl(&conn, &payload, &now)
        .map_err(|e| anyhow::anyhow!(e))
        .context("import_credentials_impl failed")?;

    output::blank();
    output::kv("Imported", &summary.imported.to_string());
    output::kv("Already present", &summary.already_present.to_string());
    output::kv("Failed", &summary.failed.len().to_string());

    // Never summarize failures away: a user handing over ten credentials and
    // getting nine needs to know which one failed and why.
    if !summary.failed.is_empty() {
        output::blank();
        for failure in &summary.failed {
            output::warning(&format!("{:?}", failure));
        }
    }

    output::blank();
    if summary.failed.is_empty() {
        output::success(&format!("{} credential(s) imported", summary.imported));
    } else {
        output::warning(&format!(
            "{} credential(s) rejected — see above",
            summary.failed.len()
        ));
    }

    output::emit(&summary)
}

fn run_export(ctx: &ProjectContext, password_file: Option<&Path>, out: &Path) -> Result<()> {
    output::header("Export bundle");
    output::kv("Output", &out.display().to_string());
    // The issuer key signs this identity's own lists again as of now, as the
    // app's "Export all" does.
    let signer = vault::unlock(ctx, password_file)?;
    let bundle_json = export_all(&signer, &vault::now_rfc3339())?;

    if let Some(parent) = out.parent() {
        if !parent.as_os_str().is_empty() {
            fs::create_dir_all(parent)
                .with_context(|| format!("create dir {}", parent.display()))?;
        }
    }
    fs::write(out, &bundle_json).with_context(|| format!("write bundle to {}", out.display()))?;

    let bytes = bundle_json.len();
    output::success(&format!("Wrote {bytes} bytes"));

    output::emit(&json!({ "path": out.display().to_string(), "bytes": bytes }))
}

/// "Export all": a bundle of every credential in the vault, signed as of
/// `now`.
pub(crate) fn export_all(signer: &vault::Signer, now: &str) -> Result<String> {
    app_lib::credentials::bundle::export_all(&signer.conn, &signer.issuer, now)
        .map_err(|e| anyhow::anyhow!(e))
        .context("credentials::bundle::export_all failed")
}

/// Offline-verify a bundle, share file or credential.
///
/// Verification failures are a result, not a crash: the command exits 0 and
/// reports the counts, so a caller acts on `accepted` and `total` in the JSON.
fn run_verify(bundle_path: &Path, at: Option<&str>) -> Result<()> {
    output::header("Offline verify");
    output::kv("Input", &bundle_path.display().to_string());

    let json_text = read_json_arg(bundle_path)?;
    let now_owned;
    let now = if let Some(t) = at {
        t
    } else {
        now_owned = vault::now_rfc3339();
        &now_owned
    };
    output::kv("At", now);

    let report = app_lib::credentials::bundle::verify_offline(&json_text, now)
        .map_err(|e| anyhow::anyhow!(e))?;

    use app_lib::credentials::bundle::OfflineSource;
    output::kv(
        "Input kind",
        match report.source {
            OfflineSource::Bundle => "§20.4 bundle",
            OfflineSource::Credential => "single credential",
            OfflineSource::Credentials => "list of credentials",
        },
    );

    // Three counts in the verdicts table's words. Can't confirm yet is
    // listed apart from Not valid: an unknown is not a failure.
    let summary = verdict_summary(&report);
    output::blank();
    output::kv("Total", &summary.total.to_string());
    for (verdict, count) in summary.counts() {
        output::kv(verdict, &count.to_string());
    }
    if !summary.not_valid.is_empty() {
        output::header("Not valid");
        for VerdictLine { id, sentence } in &summary.not_valid {
            output::error(&format!("{id}: {sentence}"));
        }
    }
    if !summary.cant_confirm.is_empty() {
        output::header("Can't confirm yet");
        for VerdictLine { id, sentence } in &summary.cant_confirm {
            output::pending(&format!("{id}: {sentence}"));
        }
    }

    // What each credential's provenance and suspension are, in plain words.
    output::blank();
    for (result, view) in report.results.iter().zip(&report.trust) {
        output::kv(
            &credential_label(&result.credential_id),
            &trust_summary(view),
        );
    }

    output::blank();
    if summary.overall() == Verdict::Valid {
        output::success(&summary.closing());
    } else {
        output::warning(&summary.closing());
    }

    if report.revocation_unknown {
        output::faint(
            "No status list was supplied, so revocation and suspension are unknown \
             rather than confirmed absent. Verify a §20.4 bundle for a conclusive answer.",
        );
    }

    output::emit(&report)
}

/// One credential's provenance and suspension as the bundle view states
/// them: exactly one of self-reported, device-attested and verified, or
/// issued by a named organisation, then the suspension state, then, below
/// the `live` rung, that a second device or person was not ruled out.
pub(crate) fn trust_summary(
    view: &alexandria_local::credential_trust::CredentialTrustView,
) -> String {
    use alexandria_local::credential_trust::{
        AttestationOutcome, Platform, Provenance, SuspensionState,
    };

    let platform = |platform: Platform| match platform {
        Platform::Ios => "Apple",
        Platform::Android => "Android",
    };
    let provenance = match &view.provenance {
        Some(Provenance::Organisation { name, domain }) => format!("Issued by {name} ({domain})"),
        Some(Provenance::DeviceAttested { platform: p }) => {
            format!("Device-attested and verified ({})", platform(*p))
        }
        Some(Provenance::SelfReported { attestation }) => match attestation {
            AttestationOutcome::VerifiedSessionBound { platform: p, .. } => format!(
                "Self-reported ({} attestation covers the session, not this credential)",
                platform(*p)
            ),
            AttestationOutcome::VerifiedCredentialBound {
                platform: p,
                companion: true,
            } => format!(
                "Self-reported (a paired {} phone was present; nothing is claimed about the desktop)",
                platform(*p)
            ),
            AttestationOutcome::Unverifiable { platform: p } => format!(
                "Self-reported ({} attestation evidence cannot be checked here)",
                platform(*p)
            ),
            _ => "Self-reported".to_string(),
        },
        None => "Not verified".to_string(),
    };
    let suspension = match view.suspension {
        SuspensionState::NotSuspended => "not suspended",
        SuspensionState::Suspended => "suspended",
        SuspensionState::Unknown { .. } => "suspension unknown",
        SuspensionState::NoList => "names no suspension list",
    };
    // Below `live`, the coverage statement's own line that a second device or
    // person was not ruled out (version 3 on).
    let second_device = view.coverage_statement.as_ref().and_then(|s| {
        s.not_checked
            .iter()
            .find(|line| line.starts_with(SECOND_DEVICE_LINE))
    });
    match second_device {
        Some(line) => format!("{provenance} · {suspension} · {line}"),
        None => format!("{provenance} · {suspension}"),
    }
}

/// How a coverage statement's second-device line begins (version 3 on), as
/// the app's `utils/sentinel/secondDevice.ts` reads it.
const SECOND_DEVICE_LINE: &str = "Whether a second device or person helped:";

/// An offline verification in the verification verdicts table's words
/// (protocol specification §14.12c): Valid, Can't confirm yet, Not valid.
///
/// The verdict follows the acceptance decision alone, so a pending result is
/// never counted or worded as valid, nor counted with rejections.
#[derive(Debug, PartialEq, Eq)]
pub(crate) struct VerdictSummary {
    pub total: usize,
    pub valid: usize,
    /// Pending credentials: what is missing and one next step.
    pub cant_confirm: Vec<VerdictLine>,
    /// Rejected credentials: one reason, worst first.
    pub not_valid: Vec<VerdictLine>,
}

/// One credential that is not valid, or can't be confirmed yet, and the
/// sentence that says why.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct VerdictLine {
    /// The credential's id, or a placeholder when it has none.
    pub id: String,
    pub sentence: String,
}

/// The three verdicts, worst last. A surface colours its headline by the
/// worst one present, and gives can't confirm yet its own colour.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Verdict {
    Valid,
    CantConfirm,
    NotValid,
}

impl VerdictSummary {
    /// The three counts, labelled with the verdicts.
    pub fn counts(&self) -> [(&'static str, usize); 3] {
        [
            ("Valid", self.valid),
            ("Can't confirm yet", self.cant_confirm.len()),
            ("Not valid", self.not_valid.len()),
        ]
    }

    /// The worst verdict present: the headline's. Valid when every
    /// credential is (or there are none).
    pub fn overall(&self) -> Verdict {
        if !self.not_valid.is_empty() {
            Verdict::NotValid
        } else if !self.cant_confirm.is_empty() {
            Verdict::CantConfirm
        } else {
            Verdict::Valid
        }
    }

    /// The last line of the summary.
    pub fn closing(&self) -> String {
        if self.overall() == Verdict::Valid {
            "Every credential is valid.".to_string()
        } else {
            format!(
                "{} of {} valid; {} can't confirm yet, {} not valid.",
                self.valid,
                self.total,
                self.cant_confirm.len(),
                self.not_valid.len()
            )
        }
    }
}

/// Word each result of `report` as its verdict.
pub(crate) fn verdict_summary(
    report: &app_lib::credentials::bundle::OfflineVerification,
) -> VerdictSummary {
    use alexandria_verify::vc::AcceptanceDecision;

    let mut summary = VerdictSummary {
        total: report.results.len(),
        valid: 0,
        cant_confirm: Vec::new(),
        not_valid: Vec::new(),
    };
    for (index, result) in report.results.iter().enumerate() {
        let id = credential_label(&result.credential_id);
        match result.acceptance_decision {
            AcceptanceDecision::Accept => summary.valid += 1,
            AcceptanceDecision::Pending => summary.cant_confirm.push(VerdictLine {
                id,
                sentence: pending_sentence(&result.pending_reasons),
            }),
            AcceptanceDecision::Reject => summary.not_valid.push(VerdictLine {
                id,
                sentence: rejection_sentence(result, report.trust.get(index)),
            }),
        }
    }
    summary
}

fn credential_label(id: &str) -> String {
    if id.is_empty() {
        "(no envelope id)".to_string()
    } else {
        id.to_string()
    }
}

/// What a pending verification is missing, and the one thing to do about
/// it, worst first: an issuer this tool cannot identify, status information
/// not provably the issuer's, missing status information, then anything else.
fn pending_sentence(reasons: &[alexandria_verify::vc::VerificationPendingReason]) -> String {
    use alexandria_verify::vc::VerificationPendingReason as P;

    const NEW_SHARE: &str = "Ask the holder for a new share file.";
    const USE_APP: &str = "Check the credential with the Alexandria app.";
    let any = |wanted: &[P]| reasons.iter().any(|r| wanted.contains(r));

    let missing = if any(&[P::IssuerKeyMissing, P::IssuerKeyUnavailable]) {
        return format!("This tool cannot identify the issuer. {USE_APP}");
    } else if any(&[P::StatusListUnavailable, P::SuspensionListUnavailable]) {
        return format!(
            "The status information supplied is not provably the issuer's. {NEW_SHARE}"
        );
    } else if any(&[P::StatusListMissing, P::SuspensionListMissing]) {
        return format!("Status information is missing. {NEW_SHARE}");
    } else if any(&[P::SupersessionStateUnavailable]) {
        "Whether a newer credential replaces it could not be checked."
    } else if any(&[P::IntegrityAnchorUnavailable]) {
        "The public record it names could not be checked."
    } else {
        "The verifier did not say what is missing."
    };
    format!("{missing} {USE_APP}")
}

/// Each reason's place in the worst-first order (lower is worse) and its
/// sentence. The order follows the verdicts table: signature, issuer,
/// revoked, suspended, expired, then the rest. The match is exhaustive, so a
/// reason added to the verifier does not compile until it has both.
fn rejection_reason(
    reason: alexandria_local::credential_trust::TrustInvalidReason,
) -> (u8, &'static str) {
    use alexandria_local::credential_trust::TrustInvalidReason as R;
    match reason {
        R::InvalidSignature => (0, "The signature does not match the issuer's key."),
        R::IssuerUnresolved => (
            1,
            "The issuer could not be identified, so the signature was not checked.",
        ),
        R::Revoked => (2, "Revoked by its issuer."),
        R::Suspended => (3, "Suspended by its issuer, who may reinstate it."),
        R::Expired => (4, "Expired."),
        R::MissingRequiredSuite => (
            5,
            "A required cryptographic signature suite is missing from the proof set.",
        ),
        R::InvalidAttestation => (6, "Its device attestation evidence is invalid."),
        R::SubjectNotBound => (7, "It is not bound to a person: its subject is not a DID."),
        R::InvalidStatusReference => (8, "Its status reference is invalid."),
        R::Superseded => (9, "A newer credential replaces it."),
        R::IntegrityAnchorMissing => (10, "A required public record is missing."),
        R::TypeNotAllowed => (11, "This kind of credential is not accepted."),
        R::IssuerCustodySelfIssued => (
            12,
            "It says the issuer held the answers, but it is self-issued.",
        ),
        R::IssuerCustodyUnproven => (
            13,
            "It says the issuer held the answers, but names no hosted attempt.",
        ),
        R::HostedAttemptSelfIssued => (14, "It names a hosted attempt, but it is self-issued."),
        R::HostedAttemptInvalid => (15, "Its hosted attempt record is invalid."),
        R::HostedAttemptCustodyMismatch => (
            16,
            "Its hosted attempt record contradicts who it says held the answers.",
        ),
        R::InconsistentVerificationResult => {
            (17, "The check result does not match this credential.")
        }
    }
}

/// The one reason sentence for a rejected credential, worst first. The
/// reasons are the trust view's classification, which the verifier derives
/// from the result's checks under the default policy.
fn rejection_sentence(
    result: &alexandria_verify::vc::VerificationResult,
    view: Option<&alexandria_local::credential_trust::CredentialTrustView>,
) -> String {
    use alexandria_local::credential_trust::{
        AttestationOutcome, CredentialTrust, TrustInvalidReason as R,
    };

    let mut reasons: Vec<R> = match view.map(|v| &v.trust) {
        Some(CredentialTrust::Invalid { reasons }) => reasons.clone(),
        _ => Vec::new(),
    };
    // An issuer that could not be resolved means the signature was never
    // checked: report the issuer, not a signature failure that did not happen.
    if reasons.contains(&R::IssuerUnresolved) {
        reasons.retain(|r| *r != R::InvalidSignature);
    }

    let Some(worst) = reasons
        .into_iter()
        .min_by_key(|reason| rejection_reason(*reason).0)
    else {
        return if result.coverage_statement_mismatch {
            "Its coverage statement does not match the integrity assertion.".to_string()
        } else {
            "It fails verification.".to_string()
        };
    };
    match (worst, &result.attestation) {
        (R::InvalidAttestation, AttestationOutcome::Invalid { reason }) => format!(
            "Its device attestation evidence is invalid ({}).",
            reason.as_str()
        ),
        _ => rejection_reason(worst).1.to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn view(
        provenance: serde_json::Value,
        suspension: &str,
    ) -> alexandria_local::credential_trust::CredentialTrustView {
        serde_json::from_value(serde_json::json!({
            "trust": { "state": "invalid", "reasons": ["suspended"] },
            "provenance": provenance,
            "issuer": null,
            "organisation": null,
            "suspension": { "state": suspension },
            "coverage_statement": null,
        }))
        .unwrap()
    }

    #[test]
    fn the_bundle_view_states_one_provenance_and_the_suspension() {
        assert_eq!(
            trust_summary(&view(
                serde_json::json!({ "kind": "organisation", "name": "Org Ltd", "domain": "org.example" }),
                "suspended",
            )),
            "Issued by Org Ltd (org.example) · suspended"
        );
        assert_eq!(
            trust_summary(&view(
                serde_json::json!({ "kind": "device_attested", "platform": "android" }),
                "not_suspended",
            )),
            "Device-attested and verified (Android) · not suspended"
        );
        assert_eq!(
            trust_summary(&view(
                serde_json::json!({
                    "kind": "self_reported",
                    "attestation": { "outcome": "verified_session_bound", "platform": "ios" },
                }),
                "no_list",
            )),
            "Self-reported (Apple attestation covers the session, not this credential) · \
             names no suspension list"
        );
        assert_eq!(
            trust_summary(&view(
                serde_json::json!({
                    "kind": "self_reported",
                    "attestation": {
                        "outcome": "verified_credential_bound",
                        "platform": "ios",
                        "companion": true,
                    },
                }),
                "no_list",
            )),
            "Self-reported (a paired Apple phone was present; nothing is claimed about the \
             desktop) · names no suspension list"
        );
        assert_eq!(
            trust_summary(&view(serde_json::Value::Null, "not_suspended")),
            "Not verified · not suspended"
        );
    }

    /// Below `live` the summary says, in the coverage statement's own words,
    /// that a second device or person was not ruled out.
    #[test]
    fn the_summary_says_below_live_that_a_second_device_was_not_ruled_out() {
        let line = "Whether a second device or person helped: not ruled out. Only a live \
                    segment, where a person asks unscripted questions, rules it out.";
        let with_statement = |rung: &str| {
            let mut not_checked = vec!["Sound: nothing is recorded or transcribed."];
            if rung != "live" {
                not_checked.push(line);
            }
            serde_json::from_value::<alexandria_local::credential_trust::CredentialTrustView>(
                serde_json::json!({
                    "trust": { "state": "invalid", "reasons": ["suspended"] },
                    "provenance": { "kind": "organisation", "name": "Org Ltd", "domain": "org.example" },
                    "issuer": null,
                    "organisation": null,
                    "suspension": { "state": "not_suspended" },
                    "coverage_statement": {
                        "format": 1, "version": "3", "profile": "core", "rung": rung,
                        "checked": [], "not_checked": not_checked, "platform_ceilings": [],
                        "measurement": "No signal has a certified error rate yet.",
                        "certification": null, "certified_signals": {},
                    },
                }),
            )
            .unwrap()
        };
        assert_eq!(
            trust_summary(&with_statement("probed")),
            format!("Issued by Org Ltd (org.example) · not suspended · {line}")
        );
        assert_eq!(
            trust_summary(&with_statement("live")),
            "Issued by Org Ltd (org.example) · not suspended"
        );
    }

    /// A verifier result: every check passed unless `overrides` says otherwise.
    fn result(
        id: &str,
        decision: &str,
        overrides: serde_json::Value,
    ) -> alexandria_verify::vc::VerificationResult {
        let mut value = serde_json::json!({
            "credentialId": id,
            "validSignature": true,
            "issuerResolved": true,
            "revoked": false,
            "expired": false,
            "subjectBound": true,
            "integrityAnchored": false,
            "verificationTime": "2026-12-01T00:00:00Z",
            "acceptanceDecision": decision,
        });
        for (key, v) in overrides.as_object().unwrap() {
            value[key] = v.clone();
        }
        serde_json::from_value(value).unwrap()
    }

    /// A trust view classifying a credential as `trust`.
    fn trust(trust: serde_json::Value) -> alexandria_local::credential_trust::CredentialTrustView {
        serde_json::from_value(serde_json::json!({
            "trust": trust,
            "provenance": null,
            "issuer": null,
            "organisation": null,
            "suspension": { "state": "no_list" },
            "coverage_statement": null,
        }))
        .unwrap()
    }

    fn report(
        entries: Vec<(
            alexandria_verify::vc::VerificationResult,
            alexandria_local::credential_trust::CredentialTrustView,
        )>,
    ) -> app_lib::credentials::bundle::OfflineVerification {
        let (results, trust): (Vec<_>, Vec<_>) = entries.into_iter().unzip();
        app_lib::credentials::bundle::OfflineVerification {
            source: app_lib::credentials::bundle::OfflineSource::Bundle,
            total: results.len() as u32,
            accepted: 0,
            results,
            revocation_unknown: false,
            trust,
        }
    }

    fn valid(
        id: &str,
    ) -> (
        alexandria_verify::vc::VerificationResult,
        alexandria_local::credential_trust::CredentialTrustView,
    ) {
        (
            result(id, "accept", serde_json::json!({})),
            trust(serde_json::json!({
                "state": "verified_self_claim",
                "endorsement": { "outcome": "not_supplied" },
            })),
        )
    }

    fn pending(
        id: &str,
        reasons: &[&str],
    ) -> (
        alexandria_verify::vc::VerificationResult,
        alexandria_local::credential_trust::CredentialTrustView,
    ) {
        (
            result(
                id,
                "pending",
                serde_json::json!({ "pendingReasons": reasons }),
            ),
            trust(serde_json::json!({ "state": "pending", "reasons": reasons })),
        )
    }

    fn rejected(
        id: &str,
        flags: serde_json::Value,
        reasons: &[&str],
    ) -> (
        alexandria_verify::vc::VerificationResult,
        alexandria_local::credential_trust::CredentialTrustView,
    ) {
        (
            result(id, "reject", flags),
            trust(serde_json::json!({ "state": "invalid", "reasons": reasons })),
        )
    }

    /// One result of each kind: three counts in the verdicts table's words,
    /// and can't-confirm listed apart from not valid, each with its sentence.
    #[test]
    fn the_summary_counts_three_verdicts_and_lists_cant_confirm_apart() {
        let summary = verdict_summary(&report(vec![
            valid("urn:uuid:valid"),
            pending("urn:uuid:pending", &["status_list_missing"]),
            rejected(
                "urn:uuid:revoked",
                serde_json::json!({ "revoked": true }),
                &["revoked"],
            ),
        ]));

        assert_eq!(
            summary.counts(),
            [("Valid", 1), ("Can't confirm yet", 1), ("Not valid", 1)]
        );
        assert_eq!(
            summary.cant_confirm,
            vec![VerdictLine {
                id: "urn:uuid:pending".to_string(),
                sentence: "Status information is missing. Ask the holder for a new share file."
                    .to_string()
            }]
        );
        assert_eq!(
            summary.not_valid,
            vec![VerdictLine {
                id: "urn:uuid:revoked".to_string(),
                sentence: "Revoked by its issuer.".to_string()
            }]
        );
        assert_eq!(summary.overall(), Verdict::NotValid);
        assert_eq!(
            summary.closing(),
            "1 of 3 valid; 1 can't confirm yet, 1 not valid."
        );
    }

    /// The rule: a pending outcome is never counted or worded as valid.
    #[test]
    fn a_pending_result_is_never_valid() {
        let summary = verdict_summary(&report(vec![pending(
            "urn:uuid:p",
            &["suspension_list_missing"],
        )]));
        assert_eq!(summary.valid, 0);
        assert!(summary.not_valid.is_empty());
        assert_ne!(summary.closing(), "Every credential is valid.");

        let all_valid = verdict_summary(&report(vec![valid("urn:uuid:v")]));
        assert_eq!(all_valid.closing(), "Every credential is valid.");
    }

    /// The headline takes the worst verdict present; can't confirm yet is
    /// worse than valid and never as bad as not valid.
    #[test]
    fn the_overall_verdict_is_the_worst_present() {
        let overall = |entries| verdict_summary(&report(entries)).overall();
        assert_eq!(overall(vec![]), Verdict::Valid);
        assert_eq!(overall(vec![valid("urn:uuid:v")]), Verdict::Valid);
        assert_eq!(
            overall(vec![
                valid("urn:uuid:v"),
                pending("urn:uuid:p", &["status_list_missing"])
            ]),
            Verdict::CantConfirm
        );
        assert_eq!(
            overall(vec![
                pending("urn:uuid:p", &["status_list_missing"]),
                rejected("urn:uuid:r", serde_json::json!({}), &["expired"]),
            ]),
            Verdict::NotValid
        );
    }

    /// Every reason the verifier can give, read from the names its JSON
    /// accepts, so a reason added to the library is covered here unasked.
    fn every_rejection_reason() -> Vec<alexandria_local::credential_trust::TrustInvalidReason> {
        let refusal = serde_json::from_value::<
            alexandria_local::credential_trust::TrustInvalidReason,
        >(serde_json::json!("?"))
        .unwrap_err()
        .to_string();
        let names = refusal
            .split("expected one of ")
            .nth(1)
            .unwrap_or_else(|| panic!("unexpected serde message: {refusal}"));
        names
            .split(", ")
            .map(|name| {
                let name = name.trim_matches(|c: char| c == '\x60' || c.is_whitespace());
                serde_json::from_value(serde_json::json!(name))
                    .unwrap_or_else(|e| panic!("{name}: {e}"))
            })
            .collect()
    }

    /// Each reason has its own place in the worst-first order and its own
    /// sentence; the order starts as the verdicts table does.
    #[test]
    fn every_rejection_reason_has_its_own_place_and_sentence() {
        use alexandria_local::credential_trust::TrustInvalidReason as R;

        let every = every_rejection_reason();
        assert!(every.len() >= 17, "read {} reasons", every.len());
        let mut ranks: Vec<u8> = every.iter().map(|r| rejection_reason(*r).0).collect();
        ranks.sort_unstable();
        ranks.dedup();
        assert_eq!(ranks.len(), every.len(), "two reasons share a place");
        let mut sentences: Vec<&str> = every.iter().map(|r| rejection_reason(*r).1).collect();
        sentences.sort_unstable();
        sentences.dedup();
        assert_eq!(sentences.len(), every.len(), "two reasons share a sentence");

        let mut ordered = every.clone();
        ordered.sort_by_key(|r| rejection_reason(*r).0);
        assert_eq!(
            ordered[..5],
            [
                R::InvalidSignature,
                R::IssuerUnresolved,
                R::Revoked,
                R::Suspended,
                R::Expired
            ]
        );
    }

    #[test]
    fn an_invalid_attestation_names_its_reason() {
        let summary = verdict_summary(&report(vec![rejected(
            "urn:uuid:a",
            serde_json::json!({
                "attestation": { "outcome": "invalid", "reason": "wrong_nonce" }
            }),
            &["invalid_attestation"],
        )]));
        assert_eq!(
            summary.not_valid[0].sentence,
            "Its device attestation evidence is invalid (wrong_nonce)."
        );
    }

    /// Not valid gives one reason, worst first: signature, issuer, revoked,
    /// suspended, expired, then the rest.
    #[test]
    fn a_rejection_names_its_worst_reason() {
        let sentence = |flags: serde_json::Value, reasons: &[&str]| {
            let summary = verdict_summary(&report(vec![rejected("urn:uuid:r", flags, reasons)]));
            summary.not_valid[0].sentence.clone()
        };
        assert_eq!(
            sentence(
                serde_json::json!({ "validSignature": false, "revoked": true }),
                &["revoked", "invalid_signature"],
            ),
            "The signature does not match the issuer's key."
        );
        // An unresolved issuer means the signature was never checked, so it is
        // not reported as a signature failure.
        assert_eq!(
            sentence(
                serde_json::json!({ "issuerResolved": false, "validSignature": false }),
                &["issuer_unresolved", "invalid_signature"],
            ),
            "The issuer could not be identified, so the signature was not checked."
        );
        assert_eq!(
            sentence(
                serde_json::json!({ "suspended": true, "revoked": true, "expired": true }),
                &["expired", "suspended", "revoked"],
            ),
            "Revoked by its issuer."
        );
        assert_eq!(
            sentence(
                serde_json::json!({ "suspended": true, "expired": true }),
                &["expired", "suspended"],
            ),
            "Suspended by its issuer, who may reinstate it."
        );
        assert_eq!(
            sentence(
                serde_json::json!({ "expired": true, "superseded": true }),
                &["superseded", "expired"],
            ),
            "Expired."
        );
        assert_eq!(
            sentence(serde_json::json!({}), &["type_not_allowed"]),
            "This kind of credential is not accepted."
        );
    }

    /// Can't confirm yet says what is missing and one next step.
    #[test]
    fn each_pending_reason_has_one_next_step() {
        let sentence = |reasons: &[&str]| {
            let summary = verdict_summary(&report(vec![pending("urn:uuid:p", reasons)]));
            summary.cant_confirm[0].sentence.clone()
        };
        let missing = "Status information is missing. Ask the holder for a new share file.";
        let unavailable = "The status information supplied is not provably the issuer's. \
                           Ask the holder for a new share file.";
        let issuer = "This tool cannot identify the issuer. \
                      Check the credential with the Alexandria app.";
        assert_eq!(sentence(&["status_list_missing"]), missing);
        assert_eq!(sentence(&["suspension_list_missing"]), missing);
        assert_eq!(sentence(&["status_list_unavailable"]), unavailable);
        assert_eq!(
            sentence(&["suspension_list_missing", "suspension_list_unavailable"]),
            unavailable
        );
        assert_eq!(sentence(&["issuer_key_missing"]), issuer);
        assert_eq!(
            sentence(&["status_list_missing", "issuer_key_unavailable"]),
            issuer
        );
        assert_eq!(
            sentence(&["supersession_state_unavailable"]),
            "Whether a newer credential replaces it could not be checked. \
             Check the credential with the Alexandria app."
        );
        assert_eq!(
            sentence(&["integrity_anchor_unavailable"]),
            "The public record it names could not be checked. \
             Check the credential with the Alexandria app."
        );
    }
}
