//! Applying to a Cloud listing from the app, and taking it back.
//!
//! The app generates the application's private token, sends Cloud only its
//! hash when starting, and presents the token in the body of every later call
//! (see [`portal`]). The token lives in `application_tokens`, which never
//! syncs and is never returned by a command. One application belongs to one
//! profile on one device.
//!
//! Every change Cloud has not acknowledged is recorded before it is sent and
//! retried with the same request key, so a withdrawal or a stopped share
//! shows as pending until Cloud confirms it, also across restarts
//! ([`retry_pending`] runs on each discovery pass). A submission is recorded
//! before it is sent too: until Cloud has said whether it holds it, the
//! application is neither edited nor sent again ([`settle_submission`]).
//! Changes to one application take turns ([`turn`]); a withdrawal does not
//! wait for its turn.
//!
//! An application from a learner aged 16 or 17 is sent only after a guardian
//! allowed its exact content (see [`guardian`]).

pub(crate) mod guardian;
pub mod messages;
pub mod portal;
pub mod signature;
pub mod store;

use std::collections::{BTreeSet, HashMap};
use std::sync::{Arc, LazyLock};

use serde::Deserialize;
use uuid::Uuid;

use crate::db::executor::{DatabaseExecutor, DatabaseWorkload};
use crate::domain::application::{
    Application, ApplicationDetail, ApplicationForm, ApplicationShare, ApplicationState,
    EmployerAnswer, EmployerViewPreview, LearningPlan, SharePhase, SharePreview,
};
use crate::notifications::{NewNotification, Recorded};
use crate::outbound::{self, Purpose};
use crate::profile::scope::ProfileLease;
use portal::{Change, Portal, PortalError};
use store::{Held, Shared};

/// Errors the screens tell apart. Each is a stable code the frontend words.
pub mod errors {
    pub const NOT_BACKED_UP: &str = "recovery_phrase_not_backed_up";
    pub const UNAVAILABLE: &str = "application_unavailable";
    pub const REFUSED: &str = "application_refused";
    pub const WRONG_STATE: &str = "application_wrong_state";
    pub const CREDENTIAL: &str = "credential_unavailable";
}

fn code(error: PortalError) -> String {
    match error {
        PortalError::Refused | PortalError::Conflict => errors::REFUSED,
        _ => errors::UNAVAILABLE,
    }
    .to_string()
}

/// The opening an application is made to, as the opportunity page knows it.
#[derive(Debug, Clone, Deserialize)]
pub struct Opening {
    pub cloud_origin: String,
    pub org_id: String,
    pub listing_id: String,
    pub listing_revision: i64,
    pub invite_token: Option<String>,
    pub opportunity_id: Option<String>,
    pub organisation: String,
    pub title: String,
}

/// Runs DB work for one application under the lease.
#[derive(Clone, Copy)]
pub(crate) struct Ctx<'a> {
    executor: &'a DatabaseExecutor,
    lease: &'a ProfileLease,
    workload: DatabaseWorkload,
    taking_back: bool,
}

impl<'a> Ctx<'a> {
    pub(crate) fn new(
        executor: &'a DatabaseExecutor,
        lease: &'a ProfileLease,
        workload: DatabaseWorkload,
    ) -> Self {
        Self {
            executor,
            lease,
            workload,
            taking_back: false,
        }
    }

    /// For withdrawing an application and stopping a share, which any profile
    /// can. Its portal calls reach nothing else ([`Purpose::TakeBack`]).
    fn taking_back(self) -> Self {
        Self {
            taking_back: true,
            ..self
        }
    }

    fn purpose(&self) -> Purpose {
        if self.taking_back {
            Purpose::TakeBack
        } else {
            Purpose::Opportunities
        }
    }

    async fn db<T, F>(&self, label: &'static str, f: F) -> Result<T, String>
    where
        T: Send + 'static,
        F: FnOnce(&rusqlite::Connection) -> Result<T, String> + Send + 'static,
    {
        let purpose = self.purpose();
        self.executor
            .execute(self.workload, self.lease.clone(), label, move |db| {
                // Refused on a profile without Opportunities, whatever the job.
                outbound::permit(db.conn(), &purpose)?;
                f(db.conn())
            })
            .await
    }

    async fn held(&self, id: &str) -> Result<Held, String> {
        let id = id.to_string();
        let purpose = self.purpose();
        self.db("applications.held", move |c| store::held(c, &id, &purpose))
            .await
    }

    async fn detail(&self, id: &str) -> Result<ApplicationDetail, String> {
        let id = id.to_string();
        self.db("applications.detail", move |c| store::detail(c, &id))
            .await
    }

    /// The signed body of one of the holder's own live credentials.
    async fn wallet_body(&self, holder: &str, credential_id: &str) -> Result<String, String> {
        let (holder, id) = (holder.to_string(), credential_id.to_string());
        self.db("applications.wallet", move |c| {
            store::active_body(c, &holder, &id).map_err(|_| errors::CREDENTIAL.to_string())
        })
        .await
    }
}

fn portal(held: &Held) -> Portal<'_> {
    Portal {
        origin: &held.application.cloud_origin,
        org_id: &held.application.org_id,
        token: &held.token,
        permit: &held.permit,
    }
}

fn now() -> String {
    crate::clock::now_rfc3339()
}

fn state_of(status: &str) -> ApplicationState {
    match status {
        "draft" => ApplicationState::Draft,
        "submitted" => ApplicationState::Submitted,
        "withdrawn" => ApplicationState::Withdrawn,
        _ => ApplicationState::Closed,
    }
}

fn require(held: &Held, allowed: &[ApplicationState]) -> Result<(), String> {
    if allowed.contains(&held.application.state) {
        Ok(())
    } else {
        Err(errors::WRONG_STATE.into())
    }
}

/// Start a draft on Cloud: the first call that creates anything there. An
/// open draft for the same listing is resumed instead.
pub(crate) async fn start(ctx: Ctx<'_>, opening: Opening) -> Result<ApplicationDetail, String> {
    if !crate::cloud::is_allowed_origin(&opening.cloud_origin) {
        return Err(errors::UNAVAILABLE.into());
    }
    let origin = opening.cloud_origin.trim_end_matches('/').to_string();
    let (o, org, listing) = (
        origin.clone(),
        opening.org_id.clone(),
        opening.listing_id.clone(),
    );
    let (permit, existing) = ctx
        .db("applications.start.check", move |c| {
            let permit = outbound::permit(c, &Purpose::Opportunities)?;
            if !crate::settings::SettingsStore::get(
                c,
                crate::settings::registry::keys::SECURITY_RECOVERY_PHRASE_BACKED_UP,
            ) {
                return Err(errors::NOT_BACKED_UP.to_string());
            }
            Ok((permit, store::open_draft(c, &o, &org, &listing)?))
        })
        .await?;
    if let Some(id) = existing {
        return ctx.detail(&id).await;
    }

    let id = Uuid::new_v4().to_string();
    let token = portal::new_token();
    let created = now();
    {
        let (id, token, origin, opening, created) = (
            id.clone(),
            token.clone(),
            origin.clone(),
            opening.clone(),
            created.clone(),
        );
        ctx.db("applications.start.keep", move |c| {
            store::insert(
                c,
                &store::NewApplication {
                    id: &id,
                    opportunity_id: opening.opportunity_id.as_deref(),
                    cloud_origin: &origin,
                    org_id: &opening.org_id,
                    listing_id: &opening.listing_id,
                    listing_revision: opening.listing_revision,
                    organisation: &opening.organisation,
                    title: &opening.title,
                    created_at: &created,
                },
                &token,
            )
        })
        .await?;
    }
    let started = async {
        portal::start(
            &permit,
            &origin,
            &opening.org_id,
            &opening.listing_id,
            opening.listing_revision,
            opening.invite_token.as_deref(),
            &token,
            Uuid::new_v4(),
        )
        .await?;
        Portal {
            origin: &origin,
            org_id: &opening.org_id,
            token: &token,
            permit: &permit,
        }
        .read()
        .await
    }
    .await;
    match started {
        Ok(read) => {
            let id2 = id.clone();
            ctx.db("applications.start.read", move |c| {
                store::set_read(
                    c,
                    &id2,
                    read.revision,
                    &read.listing,
                    &read.data.unwrap_or_default().into(),
                )
            })
            .await?;
            ctx.detail(&id).await
        }
        Err(error) => {
            let id2 = id.clone();
            ctx.db("applications.start.undo", move |c| store::delete(c, &id2))
                .await?;
            Err(code(error))
        }
    }
}

type Turn = tokio::sync::OwnedMutexGuard<()>;

/// The application's turn: an edit, a submission and reading its state happen
/// one after another, each on what the one before left.
async fn turn(id: &str) -> Turn {
    static TURNS: LazyLock<std::sync::Mutex<HashMap<String, Arc<tokio::sync::Mutex<()>>>>> =
        LazyLock::new(Default::default);
    let turn = TURNS
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
        .entry(id.to_string())
        .or_default()
        .clone();
    turn.lock_owned().await
}

/// One edit with the revision this device holds, read again once if
/// another change came first.
async fn change(ctx: Ctx<'_>, held: &Held, change: &Change<'_>) -> Result<i64, PortalError> {
    let p = portal(held);
    match p.change(change, Uuid::new_v4(), held.revision).await {
        Err(PortalError::RevisionConflict { current }) => {
            let current = match current {
                Some(c) => c,
                None => p.read().await?.revision,
            };
            let id = held.application.id.clone();
            let _ = ctx
                .db("applications.revision", move |c| {
                    store::set_revision(c, &id, current)
                })
                .await;
            p.change(change, Uuid::new_v4(), current).await
        }
        other => other,
    }
}

/// A draft, or one waiting for a guardian: changing the latter makes it a
/// draft again first, because what the guardian was asked about is gone. What
/// became of a submission is found out before.
async fn editable(ctx: Ctx<'_>, id: &str) -> Result<Held, String> {
    settle_submission(ctx, id).await?;
    let id = id.to_string();
    ctx.db("applications.edit", move |c| {
        let held = store::held(c, &id, &Purpose::Opportunities)?;
        require(
            &held,
            &[ApplicationState::Draft, ApplicationState::AwaitingGuardian],
        )?;
        guardian::reopen(c, &id, chrono::Utc::now())?;
        Ok(held)
    })
    .await
}

/// Save the answers to the draft.
pub(crate) async fn save(
    ctx: Ctx<'_>,
    id: &str,
    form: ApplicationForm,
) -> Result<ApplicationDetail, String> {
    let _turn = turn(id).await;
    let held = ctx.held(id).await?;
    if held.application.state == ApplicationState::AwaitingGuardian && held.form == form {
        return ctx.detail(id).await;
    }
    let held = editable(ctx, id).await?;
    let revision = change(ctx, &held, &Change::Save(&form))
        .await
        .map_err(code)?;
    let id2 = id.to_string();
    ctx.db("applications.save", move |c| {
        store::set_form(c, &id2, revision, &form)
    })
    .await?;
    ctx.detail(id).await
}

/// The summary fields Cloud's preview names, as the reviewer reads them.
fn fields(summary: &serde_json::Value) -> Vec<String> {
    ["types", "issuer", "validFrom", "validUntil"]
        .into_iter()
        .filter(|k| {
            summary
                .get(*k)
                .is_some_and(|v| !v.is_null() && v.as_array().is_none_or(|a| !a.is_empty()))
        })
        .map(str::to_string)
        .collect()
}

/// Cloud's own check of one credential, before anything is staged.
pub(crate) async fn preview(
    ctx: Ctx<'_>,
    holder: &str,
    id: &str,
    credential_id: &str,
) -> Result<SharePreview, String> {
    let held = ctx.held(id).await?;
    require(
        &held,
        &[ApplicationState::Draft, ApplicationState::AwaitingGuardian],
    )?;
    let body = ctx.wallet_body(holder, credential_id).await?;
    let reply = portal(&held).preview(&body).await.map_err(code)?;
    Ok(SharePreview {
        credential_id: credential_id.to_string(),
        acceptable: reply.acceptable,
        fields: fields(&reply.summary),
        decision: reply.decision,
    })
}

/// Stage one chosen credential for `share_days`. Staged credentials are
/// invisible to the employer until submission.
pub(crate) async fn stage(
    ctx: Ctx<'_>,
    holder: &str,
    id: &str,
    credential_id: &str,
    share_days: i64,
) -> Result<ApplicationShare, String> {
    if !(1..=portal::MAX_SHARE_DAYS).contains(&share_days) {
        return Err(errors::REFUSED.into());
    }
    let _turn = turn(id).await;
    let held = ctx.held(id).await?;
    require(
        &held,
        &[ApplicationState::Draft, ApplicationState::AwaitingGuardian],
    )?;
    let existing = {
        let id = id.to_string();
        ctx.db("applications.shares", move |c| store::shares(c, &id))
            .await?
    };
    if let Some(found) = existing
        .iter()
        .find(|s| s.share.credential_id == credential_id)
    {
        if held.application.share_days == share_days {
            return Ok(found.share.clone());
        }
        take_out(ctx, id, &found.share.id).await?;
    }
    let held = editable(ctx, id).await?;
    let body = ctx.wallet_body(holder, credential_id).await?;
    let p = portal(&held);
    let checked = p.preview(&body).await.map_err(code)?;
    if !checked.acceptable {
        return Err(errors::REFUSED.into());
    }
    let remote = p
        .stage(Uuid::new_v4(), &body, share_days)
        .await
        .map_err(code)?;
    let share = ApplicationShare {
        id: Uuid::new_v4().to_string(),
        application_id: id.to_string(),
        credential_id: credential_id.to_string(),
        phase: SharePhase::Staged,
        decision: Some(checked.decision),
        expires_at: None,
        created_at: now(),
        revoked_at: None,
    };
    let kept = share.clone();
    ctx.db("applications.stage", move |c| {
        store::insert_staged(c, &kept, &remote.to_string(), share_days)
    })
    .await?;
    Ok(share)
}

/// Take a staged credential back out of the draft.
pub(crate) async fn unstage(ctx: Ctx<'_>, id: &str, share_id: &str) -> Result<(), String> {
    let _turn = turn(id).await;
    take_out(ctx, id, share_id).await
}

async fn take_out(ctx: Ctx<'_>, id: &str, share_id: &str) -> Result<(), String> {
    let held = editable(ctx, id).await?;
    let shares = {
        let id = id.to_string();
        ctx.db("applications.shares", move |c| store::shares(c, &id))
            .await?
    };
    let share = shares
        .into_iter()
        .find(|s| s.share.id == share_id && s.share.phase == SharePhase::Staged)
        .ok_or_else(|| errors::WRONG_STATE.to_string())?;
    if let Some(remote) = share.remote_id.as_deref().and_then(|r| r.parse().ok()) {
        match portal(&held).unstage(Uuid::new_v4(), remote).await {
            Ok(_) | Err(PortalError::Gone) => {}
            Err(error) => return Err(code(error)),
        }
    }
    let share_id = share_id.to_string();
    ctx.db("applications.unstage", move |c| {
        store::delete_share(c, &share_id)
    })
    .await
}

/// Exactly what the reviewer will receive: the answers to the questions the
/// form shows, the staged credentials and the blind-screening note.
pub fn employer_view(detail: &ApplicationDetail) -> EmployerViewPreview {
    let answers = &detail.form.answers;
    let shown: BTreeSet<&str> = detail
        .questions
        .iter()
        .filter(|q| {
            q.when
                .as_ref()
                .is_none_or(|w| answers.get(&w.id) == Some(&w.equals))
        })
        .map(|q| q.id.as_str())
        .collect();
    EmployerViewPreview {
        display_name: detail.form.display_name.trim().to_string(),
        email: detail.form.email.trim().to_string(),
        summary: detail.form.summary.clone(),
        answers: detail
            .questions
            .iter()
            .filter(|q| shown.contains(q.id.as_str()))
            .filter_map(|q| {
                let answer = answers.get(&q.id)?.trim();
                (!answer.is_empty()).then(|| EmployerAnswer {
                    label: q.label.clone(),
                    answer: answer.to_string(),
                })
            })
            .collect(),
        shares: detail
            .shares
            .iter()
            .filter(|s| s.phase == SharePhase::Staged)
            .cloned()
            .collect(),
        share_days: detail.application.share_days,
        blind_by_default: true,
    }
}

/// Send the draft with its staged credentials. Answers the application with
/// Cloud's receipt, waiting for a guardian when one has to allow it first, or
/// closed or withdrawn when it ended on Cloud before it was sent.
pub(crate) async fn submit(ctx: Ctx<'_>, id: &str) -> Result<Application, String> {
    let _turn = turn(id).await;
    settle_submission(ctx, id).await?;
    let held = ctx.held(id).await?;
    if matches!(
        held.application.state,
        ApplicationState::Submitted | ApplicationState::Closed | ApplicationState::Withdrawn
    ) {
        return Ok(held.application);
    }
    // Decided once more when the draft turns out to have changed on Cloud.
    if !send_submission(ctx, id).await? && !send_submission(ctx, id).await? {
        return Err(errors::UNAVAILABLE.into());
    }
    Ok(ctx.held(id).await?.application)
}

/// Decide on the application as it stands and send it if it may be. Answers
/// false when Cloud holds a newer draft that has to be decided on again.
async fn send_submission(ctx: Ctx<'_>, id: &str) -> Result<bool, String> {
    let id2 = id.to_string();
    let prepared = ctx
        .db("applications.submit.prepare", move |c| {
            guardian::prepare(c, &id2, chrono::Utc::now())
        })
        .await?;
    let guardian::Submission::Send(ready) = prepared else {
        return Ok(true);
    };
    let guardian::Ready {
        held,
        staged,
        permit,
        key,
        approved,
    } = *ready;
    let staged_ids: Vec<Uuid> = staged
        .iter()
        .filter_map(|s| s.remote_id.as_deref()?.parse().ok())
        .collect();
    let submission = Change::Submit {
        form: &held.form,
        staged: &staged_ids,
        permit: &permit,
    };
    let p = portal(&held);
    match p.change(&submission, key, held.revision).await {
        Ok(revision) => {
            record_submission(ctx, id, revision).await?;
            Ok(true)
        }
        // The answer may be lost: Cloud can still take the submission, so a
        // draft there now does not settle it.
        Err(PortalError::Unavailable) => match p.read().await {
            Ok(read) if submitted(&read) => {
                record_submission(ctx, id, read.revision).await?;
                Ok(true)
            }
            _ => Err(errors::UNAVAILABLE.into()),
        },
        Err(PortalError::RevisionConflict { .. }) => {
            let read = match p.read().await {
                Ok(read) => Some(read),
                Err(PortalError::Gone) => None,
                Err(error) => return Err(code(error)),
            };
            let read = match read {
                Some(read) if read.status == "draft" => read,
                past => {
                    record_outcome(ctx, id, past.as_ref()).await?;
                    return Ok(true);
                }
            };
            let id2 = id.to_string();
            ctx.db("applications.submit.changed", move |c| {
                crate::db::with_transaction(c, || {
                    store::end_submission(c, &id2)?;
                    match read.data {
                        // What a guardian allowed is compared with the draft
                        // as it is now.
                        Some(form) if approved => {
                            store::set_form(c, &id2, read.revision, &form.into())?;
                            let now = chrono::Utc::now();
                            Ok(guardian::review(c, Some(&id2), now)?.is_empty())
                        }
                        _ => store::set_revision(c, &id2, read.revision).map(|()| false),
                    }
                })
            })
            .await
        }
        Err(error) => {
            settle_submission(ctx, id).await?;
            match ctx.held(id).await?.application.state {
                ApplicationState::Draft | ApplicationState::AwaitingGuardian => Err(code(error)),
                _ => Ok(true),
            }
        }
    }
}

/// Whether what Cloud says of an application is a submission: the employer can
/// close one, and a draft whose listing closed is closed too.
fn is_submission(status: &str, submitted_at: Option<&str>) -> bool {
    status == "submitted" || (status == "closed" && submitted_at.is_some())
}

fn submitted(read: &portal::ReadReply) -> bool {
    is_submission(&read.status, read.submitted_at.as_deref())
}

/// Keep what became of an application that is no draft on Cloud: a submission
/// with its receipt, else that it was closed or withdrawn before it was sent.
/// Without `read` Cloud no longer knows it, so nobody can read or send it.
async fn record_outcome(
    ctx: Ctx<'_>,
    id: &str,
    read: Option<&portal::ReadReply>,
) -> Result<(), String> {
    let (state, revision) = match read {
        Some(read) if submitted(read) => return record_submission(ctx, id, read.revision).await,
        Some(read) => (state_of(&read.status), Some(read.revision)),
        None => (ApplicationState::Withdrawn, None),
    };
    let id = id.to_string();
    ctx.taking_back()
        .db("applications.ended", move |c| {
            guardian::ended(c, &id, state, revision, chrono::Utc::now())
        })
        .await
}

/// Find out from Cloud what became of a submission whose outcome is not
/// known. Nothing to do without one; fails while Cloud cannot say. What is
/// found there is recorded in any state the profile is in, so that a
/// withdrawal it owes can be sent. A draft is saved again before it is one
/// here, which only a profile that may send does: that gives it a new
/// revision, so a submission still on its way no longer matches.
async fn settle_submission(ctx: Ctx<'_>, id: &str) -> Result<(), String> {
    let back = ctx.taking_back();
    let held = back.held(id).await?;
    if held.submit_key.is_none() {
        return Ok(());
    }
    let read = match portal(&held).read().await {
        Ok(read) if read.status == "draft" => read,
        Ok(read) => return record_outcome(back, id, Some(&read)).await,
        Err(PortalError::Gone) => return record_outcome(back, id, None).await,
        Err(error) => return Err(code(error)),
    };
    let held = ctx.held(id).await?;
    let revision = portal(&held)
        .change(&Change::Save(&held.form), Uuid::new_v4(), read.revision)
        .await
        .map_err(code)?;
    let id = id.to_string();
    ctx.db("applications.submit.not_sent", move |c| {
        crate::db::with_transaction(c, || {
            store::set_revision(c, &id, revision)?;
            guardian::not_sent(c, &id)
        })
    })
    .await
}

/// Cloud's disclosures matched to the staged credentials by their bodies, or
/// nothing when they could not be read.
async fn shared(ctx: Ctx<'_>, held: &Held) -> Option<Shared> {
    let disclosures = portal(held).disclosures().await.ok()?;
    let id = held.application.id.clone();
    ctx.db("applications.shared", move |c| {
        let mut shared = Shared::new();
        for share in store::shares(c, &id)? {
            if share.share.phase != SharePhase::Staged {
                continue;
            }
            let Some(body) = store::body(c, &share.share.credential_id)? else {
                continue;
            };
            if let Some(d) = disclosures.iter().find(|d| d.credential == body) {
                shared.push((share.share.id, d.id.to_string(), d.expires_at.clone()));
            }
        }
        Ok(shared)
    })
    .await
    .ok()
}

/// Cloud has the submission: keep its receipt and shares, and send the
/// withdrawal when one is owed.
async fn record_submission(ctx: Ctx<'_>, id: &str, revision: i64) -> Result<(), String> {
    let ctx = ctx.taking_back();
    let held = ctx.held(id).await?;
    let timeline = portal(&held).timeline().await.map_err(code)?;
    let shared = shared(ctx, &held).await;
    let submitted_at = timeline.submitted_at.clone().unwrap_or_else(now);
    let id2 = id.to_string();
    ctx.db("applications.submitted", move |c| {
        crate::db::with_transaction(c, || {
            store::set_submitted(
                c,
                &store::Submitted {
                    id: &id2,
                    revision,
                    receipt_id: timeline.receipt_id.as_deref(),
                    submitted_at: &submitted_at,
                    stage: Some((&timeline.current_stage.key, &timeline.current_stage.label)),
                    events: &portal::kept_events(&timeline.events),
                    shared: shared.as_ref(),
                },
            )?;
            guardian::sent(c, &id2, chrono::Utc::now())
        })
    })
    .await?;
    let _ = send_withdrawal(ctx, id).await;
    Ok(())
}

/// Send the waiting applications a guardian allowed (or only `only`).
/// Answers how many were sent, or found to have ended on Cloud before that.
pub(crate) async fn submit_approved(ctx: Ctx<'_>, only: Option<&str>) -> Result<usize, String> {
    let only = only.map(str::to_string);
    let allowed = ctx
        .db("applications.review", move |c| {
            guardian::review(c, only.as_deref(), chrono::Utc::now())
        })
        .await?;
    let mut done = 0;
    for id in allowed {
        match submit(ctx, &id).await {
            Ok(application) => match application.state {
                ApplicationState::Draft | ApplicationState::AwaitingGuardian => {}
                _ => done += 1,
            },
            Err(error) => log::debug!("approved application: {error}"),
        }
    }
    Ok(done)
}

/// Stop one share without withdrawing. Shows as stopping until Cloud
/// acknowledges; a failed stop is retried on the next discovery pass.
pub(crate) async fn revoke_share(
    ctx: Ctx<'_>,
    id: &str,
    share_id: &str,
) -> Result<ApplicationShare, String> {
    let ctx = ctx.taking_back();
    let held = ctx.held(id).await?;
    require(&held, &[ApplicationState::Submitted])?;
    let key = Uuid::new_v4().to_string();
    {
        let (share_id, key) = (share_id.to_string(), key.clone());
        ctx.db("applications.revoke.keep", move |c| {
            store::mark_revoke_pending(c, &share_id, &key)
        })
        .await?;
    }
    let _ = send_revokes(ctx, &held).await;
    let shares = {
        let id = id.to_string();
        ctx.db("applications.shares", move |c| store::shares(c, &id))
            .await?
    };
    shares
        .into_iter()
        .map(|s| s.share)
        .find(|s| s.id == share_id)
        .ok_or_else(|| errors::WRONG_STATE.to_string())
}

/// Send every stop Cloud has not acknowledged, each with its own key.
async fn send_revokes(ctx: Ctx<'_>, held: &Held) -> Result<(), String> {
    let ctx = ctx.taking_back();
    let shares = {
        let id = held.application.id.clone();
        ctx.db("applications.shares", move |c| store::shares(c, &id))
            .await?
    };
    let mut failed = false;
    for share in shares
        .iter()
        .filter(|s| s.share.phase == SharePhase::RevokePending)
    {
        let (Some(remote), Some(key)) = (
            share.remote_id.as_deref().and_then(|r| r.parse().ok()),
            share.revoke_key.as_deref().and_then(|k| k.parse().ok()),
        ) else {
            continue;
        };
        match portal(held).revoke(key, remote).await {
            // Gone: Cloud no longer holds the share (it expired or ended).
            Ok(_) | Err(PortalError::Gone) => {
                let (share_id, at) = (share.share.id.clone(), now());
                ctx.db("applications.revoked", move |c| {
                    store::mark_revoked(c, &share_id, &at)
                })
                .await?;
            }
            Err(_) => failed = true,
        }
    }
    if failed {
        Err(errors::UNAVAILABLE.into())
    } else {
        Ok(())
    }
}

/// Withdraw the application. Recorded as pending first, then sent; it shows
/// as withdrawn only once Cloud acknowledges.
pub(crate) async fn withdraw(ctx: Ctx<'_>, id: &str) -> Result<Application, String> {
    let ctx = ctx.taking_back();
    let held = ctx.held(id).await?;
    require(
        &held,
        &[
            ApplicationState::Draft,
            ApplicationState::AwaitingGuardian,
            ApplicationState::Submitted,
            ApplicationState::Closed,
            ApplicationState::WithdrawPending,
        ],
    )?;
    if held.application.state != ApplicationState::WithdrawPending {
        let (id2, key, revision, at) = (
            id.to_string(),
            Uuid::new_v4().to_string(),
            held.revision,
            now(),
        );
        ctx.db("applications.withdraw.keep", move |c| {
            guardian::reopen(c, &id2, chrono::Utc::now())?;
            store::mark_withdraw_pending(c, &id2, &key, revision, &at)
        })
        .await?;
    }
    let _ = send_withdrawal(ctx, id).await;
    Ok(ctx.held(id).await?.application)
}

/// Send a recorded withdrawal with its key and revision, so a retry after a
/// lost answer replays rather than repeats. When another change came first it
/// is sent once more on the current revision, under a new key.
async fn send_withdrawal(ctx: Ctx<'_>, id: &str) -> Result<(), String> {
    let ctx = ctx.taking_back();
    if withdrawal_acknowledged(ctx, id).await? || withdrawal_acknowledged(ctx, id).await? {
        Ok(())
    } else {
        Err(errors::UNAVAILABLE.into())
    }
}

/// Answers false when the withdrawal has a new key and revision to be sent
/// with.
async fn withdrawal_acknowledged(ctx: Ctx<'_>, id: &str) -> Result<bool, String> {
    let held = ctx.held(id).await?;
    if held.application.state != ApplicationState::WithdrawPending {
        return Ok(true);
    }
    let (Some(key), Some(revision)) = (
        held.withdraw_key.as_deref().and_then(|k| k.parse().ok()),
        held.withdraw_revision,
    ) else {
        return Err(errors::WRONG_STATE.into());
    };
    let p = portal(&held);
    let acknowledged = match p.change(&Change::Withdraw, key, revision).await {
        Ok(revision) => Some(revision),
        // Cloud no longer knows the application: nobody can read it any more,
        // so there is nothing left to wait for.
        Err(PortalError::Gone) => None,
        Err(PortalError::RevisionConflict { .. })
        | Err(PortalError::Refused)
        | Err(PortalError::Conflict) => {
            match p.read().await {
                Ok(read) if read.status == "withdrawn" => Some(read.revision),
                Err(PortalError::Gone) => None,
                // The employer closed it first: there is nothing left to
                // withdraw, and Cloud has cleared its shares.
                Ok(read) if read.status == "closed" => {
                    let (id2, at) = (id.to_string(), now());
                    return ctx
                        .db("applications.withdraw.closed", move |c| {
                            store::set_synced(
                                c,
                                &id2,
                                ApplicationState::Closed,
                                ("closed", ""),
                                read.receipt_id.as_deref(),
                                &held_events(c, &id2),
                                &at,
                            )
                        })
                        .await
                        .map(|()| true);
                }
                Ok(read) => {
                    let (id2, key, rev) =
                        (id.to_string(), Uuid::new_v4().to_string(), read.revision);
                    let at = now();
                    ctx.db("applications.withdraw.rekey", move |c| {
                        store::mark_withdraw_pending(c, &id2, &key, rev, &at)
                    })
                    .await?;
                    return Ok(false);
                }
                Err(error) => return Err(code(error)),
            }
        }
        Err(error) => return Err(code(error)),
    };
    let (id2, at) = (id.to_string(), now());
    ctx.db("applications.withdrawn", move |c| {
        store::mark_withdrawn(c, &id2, acknowledged, &at)
    })
    .await?;
    Ok(true)
}

fn held_events(
    c: &rusqlite::Connection,
    id: &str,
) -> Vec<crate::domain::application::ApplicationEvent> {
    store::held(c, id, &Purpose::TakeBack)
        .map(|h| h.events)
        .unwrap_or_default()
}

/// Inbox rows recorded while following applications, for the caller to
/// announce.
pub(crate) type News = Vec<Recorded>;

/// Retry what Cloud has not acknowledged, then read the public state and
/// what Cloud says about the application since.
pub(crate) async fn sync(ctx: Ctx<'_>, id: &str) -> Result<(ApplicationDetail, News), String> {
    let turn = turn(id).await;
    let settled = settle_submission(ctx, id).await.is_ok();
    let _ = send_withdrawal(ctx, id).await;
    let held = ctx.held(id).await?;
    let _ = send_revokes(ctx, &held).await;
    let mut news = News::new();
    if matches!(
        held.application.state,
        ApplicationState::Draft
            | ApplicationState::AwaitingGuardian
            | ApplicationState::Submitted
            | ApplicationState::Closed
    ) {
        // Until Cloud has said what became of a submission there is no public
        // state to keep.
        let timeline = match settled {
            true => portal(&held).timeline().await,
            false => Err(PortalError::Unavailable),
        };
        let unsent = matches!(
            held.application.state,
            ApplicationState::Draft | ApplicationState::AwaitingGuardian
        );
        if unsent && matches!(timeline, Err(PortalError::Gone)) {
            record_outcome(ctx, id, None).await?;
        }
        let timeline = timeline.ok();
        match (held.application.state, &timeline) {
            (ApplicationState::Submitted, _) => finish_shares(ctx, &held).await?,
            // A submission this device has no record of.
            (_, Some(t)) if unsent && is_submission(&t.status, t.submitted_at.as_deref()) => {
                let read = portal(&held).read().await.map_err(code)?;
                if submitted(&read) {
                    record_submission(ctx, id, read.revision).await?;
                }
            }
            _ => {}
        }
        if let Some(timeline) = &timeline {
            let (id2, at, t) = (id.to_string(), now(), timeline.clone());
            ctx.db("applications.synced", move |c| {
                let state = state_of(&t.status);
                if matches!(
                    state,
                    ApplicationState::Closed | ApplicationState::Withdrawn
                ) {
                    guardian::reopen(c, &id2, chrono::Utc::now())?;
                }
                store::set_synced(
                    c,
                    &id2,
                    state,
                    (&t.current_stage.key, &t.current_stage.label),
                    t.receipt_id.as_deref(),
                    &portal::kept_events(&t.events),
                    &at,
                )
            })
            .await?;
        }
        drop(turn);
        news = follow(ctx, id, timeline.as_ref()).await?;
        check_signature(ctx, id).await;
    }
    Ok((ctx.detail(id).await?, news))
}

/// Match the staged credentials of a sent application to Cloud's shares when
/// that could not be done as it was sent.
async fn finish_shares(ctx: Ctx<'_>, held: &Held) -> Result<(), String> {
    let id = held.application.id.clone();
    let left = {
        let id = id.clone();
        ctx.db("applications.shares", move |c| store::shares(c, &id))
            .await?
    };
    if !left.iter().any(|s| s.share.phase == SharePhase::Staged) {
        return Ok(());
    }
    match shared(ctx, held).await {
        Some(shared) => {
            ctx.db("applications.shares.finish", move |c| {
                store::set_shared(c, &id, &shared)
            })
            .await
        }
        None => Ok(()),
    }
}

/// Read the schedule and the feedback of a sent application, keep what
/// they say, and record an inbox row for each new event worth telling.
async fn follow(
    ctx: Ctx<'_>,
    id: &str,
    timeline: Option<&portal::TimelineReply>,
) -> Result<News, String> {
    let held = ctx.held(id).await?;
    if held.application.submitted_at.is_none() {
        return Ok(News::new());
    }
    let p = portal(&held);
    let state = held.application.state;
    let rounds = match state {
        ApplicationState::Submitted => p.rounds().await.ok(),
        _ => None,
    };
    let feedback = match state {
        ApplicationState::Submitted | ApplicationState::Closed => p.feedback().await.ok(),
        _ => None,
    };
    let at = now();
    let mut found = Vec::new();
    if let Some(t) = timeline {
        found.extend(messages::from_timeline(&t.events, &t.status, &at));
    }
    if let Some(r) = &rounds {
        found.extend(messages::from_rounds(r, &at));
    }
    if let Some(f) = &feedback {
        found.extend(messages::from_feedback(f, &at));
    }
    let id = id.to_string();
    ctx.db("applications.follow", move |c| {
        if let Some(r) = &rounds {
            messages::set_rounds(c, &id, r, &at)?;
        }
        if let Some(f) = &feedback {
            messages::set_feedback(c, &id, f, &at)?;
        }
        let mut news = News::new();
        for (key, message) in messages::record(c, &id, &found, &at)? {
            let Some(kind) = messages::notification_kind(message.kind) else {
                continue;
            };
            let notification = NewNotification::new(kind, "", "")
                .route(messages::application_route(&id))
                .dedupe(format!("application:{id}:{key}"))
                .payload(serde_json::json!({ "application_id": id }));
            match crate::notifications::record_if_enabled(c, &notification) {
                Ok(Some(row)) => news.push(row),
                Ok(None) => {}
                Err(error) => log::debug!("application notification: {error}"),
            }
        }
        Ok(news)
    })
    .await
}

/// Check the organisation's signature on received feedback against the keys
/// its domain lists, over exactly the record received, and that the signer is
/// the organisation's DID the listing named. A check that cannot run now (no
/// answer from the domain) stays unchecked and is tried again; nothing is
/// called verified without it.
async fn check_signature(ctx: Ctx<'_>, id: &str) {
    use signature::{Concluded, Precheck};
    let lookup = id.to_string();
    let Ok(Some((record, proof))) = ctx
        .db("applications.signature", move |c| {
            messages::unchecked_signature(c, &lookup)
        })
        .await
    else {
        return;
    };
    let lookup = id.to_string();
    // The opening's domain, and the organisation's DID its listing names.
    let (expected, org_did): (Option<String>, Option<String>) = ctx
        .db("applications.signature.domain", move |c| {
            c.query_row(
                "SELECT o.domain, o.org_did FROM applications a \
                 JOIN opportunities o ON o.id = a.opportunity_id WHERE a.id = ?1",
                [&lookup],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .or(Ok((None, None)))
            .map_err(|e: rusqlite::Error| e.to_string())
        })
        .await
        .unwrap_or((None, None));
    let checked = match signature::precheck(&record, proof, expected.as_deref()) {
        Precheck::Failed => messages::Checked::Failed,
        Precheck::AskDomain { proof, domain } => {
            let Ok(descriptor) = crate::org_trust::refresh_descriptor_for(
                ctx.executor,
                ctx.workload,
                ctx.lease.clone(),
                &domain,
                &[proof.verification_method.as_str()],
            )
            .await
            else {
                // The domain did not answer: leave it unchecked for next time.
                return;
            };
            match signature::conclude(&record, &proof, &descriptor, org_did.as_deref()) {
                Concluded::Verified => messages::Checked::Verified {
                    name: descriptor.name.clone(),
                    domain,
                    criteria: messages::criteria(
                        &serde_json::from_value::<Vec<portal::FeedbackCriterionWire>>(
                            record["criteria"].clone(),
                        )
                        .unwrap_or_default(),
                    ),
                },
                Concluded::Unconfirmed => messages::Checked::Unconfirmed,
                Concluded::Failed => messages::Checked::Failed,
            }
        }
    };
    let id = id.to_string();
    let _ = ctx
        .db("applications.signature.keep", move |c| {
            messages::set_signature(c, &id, &checked)
        })
        .await;
}

pub use signature::RECORD_FORMAT;

/// Follow every sent application on a discovery pass. Answers the inbox
/// rows recorded, for the caller to announce.
pub(crate) async fn follow_all(ctx: Ctx<'_>) -> News {
    // Nothing is read for applications while organisations are off.
    let on = ctx
        .db("applications.organisations_on", |conn| {
            Ok(crate::settings::SettingsStore::get(
                conn,
                crate::settings::registry::keys::ORGANISATIONS_ENABLED,
            ))
        })
        .await;
    if on != Ok(true) {
        return News::new();
    }
    let Ok(ids) = ctx.db("applications.followed", messages::followed).await else {
        return News::new();
    };
    let mut news = News::new();
    for id in ids {
        match sync(ctx, &id).await {
            Ok((_, found)) => news.extend(found),
            Err(error) => log::debug!("application follow-up: {error}"),
        }
    }
    news
}

/// Report that the employer did not join a booked interview whose start has
/// passed. One report per interview. The report is kept before it is sent:
/// when Cloud cannot be reached it waits, shown as sent and not yet
/// confirmed, and is sent again on each discovery pass.
pub(crate) async fn report_no_show(
    ctx: Ctx<'_>,
    id: &str,
    round_id: &str,
) -> Result<ApplicationDetail, String> {
    let held = ctx.held(id).await?;
    require(&held, &[ApplicationState::Submitted])?;
    let round: Uuid = round_id
        .parse()
        .map_err(|_| errors::WRONG_STATE.to_string())?;
    let (id2, round2, at) = (id.to_string(), round.to_string(), now());
    ctx.db("applications.no_show.check", move |c| {
        if !messages::no_show_reportable(c, &id2, &round2, &at) {
            return Err(errors::WRONG_STATE.to_string());
        }
        messages::mark_no_show_pending(c, &id2, &round2, &at)
    })
    .await?;
    send_no_show(ctx, &held, round).await?;
    ctx.detail(id).await
}

/// Send a kept no-show report and keep Cloud's answer. Unreachable leaves it
/// waiting; a refusal drops it and says why.
async fn send_no_show(ctx: Ctx<'_>, held: &store::Held, round: Uuid) -> Result<(), String> {
    let id = held.application.id.clone();
    let round_id = round.to_string();
    match portal(held).report_no_show(round).await {
        Ok(recorded_at) => {
            let (id2, round2) = (id.clone(), round_id.clone());
            let title = ctx
                .db("applications.no_show.title", move |c| {
                    Ok(messages::rounds(c, &id2)?
                        .into_iter()
                        .find(|r| r.round_id == round2)
                        .map(|r| r.title)
                        .unwrap_or_default())
                })
                .await?;
            ctx.db("applications.no_show.keep", move |c| {
                messages::record_no_show(c, &id, &round_id, &title, &recorded_at)
            })
            .await
        }
        // The interview already has a no-show recorded: by the employer, or
        // by an earlier send whose answer never arrived.
        Err(PortalError::Conflict) => {
            ctx.db("applications.no_show.recorded", move |c| {
                messages::mark_no_show_already_recorded(c, &id, &round_id)
            })
            .await
        }
        Err(PortalError::Unavailable) => Ok(()),
        Err(error) => {
            ctx.db("applications.no_show.drop", move |c| {
                messages::drop_no_show(c, &id, &round_id)
            })
            .await?;
            Err(code(error))
        }
    }
}

/// The learning plan from received feedback, worked out on this device.
pub(crate) async fn learning_plan(ctx: Ctx<'_>, id: &str) -> Result<LearningPlan, String> {
    let (id, at) = (id.to_string(), now());
    ctx.db("applications.plan", move |c| messages::plan(c, &id, &at))
        .await
}

/// Remember that the learner made a plan from the feedback.
pub(crate) async fn plan_made(ctx: Ctx<'_>, id: &str) -> Result<(), String> {
    let (id, at) = (id.to_string(), now());
    ctx.db("applications.plan.made", move |c| {
        messages::mark_plan_made(c, &id, &at)
    })
    .await
}

/// Mark every message on the application read.
pub(crate) async fn messages_read(ctx: Ctx<'_>, id: &str) -> Result<(), String> {
    let (id, at) = (id.to_string(), now());
    ctx.db("applications.messages.read", move |c| {
        messages::mark_read(c, &id, &at)
    })
    .await
}

/// Send the withdrawals and stopped shares Cloud has not acknowledged, after
/// finding out about submissions whose outcome is not known. Runs in any
/// state the profile is in. Answers how many still wait.
pub(crate) async fn take_back(ctx: Ctx<'_>) -> Result<usize, String> {
    let back = ctx.taking_back();
    let ids = back.db("applications.pending", store::pending).await?;
    let mut waiting = 0;
    for id in ids {
        let settled = {
            let _turn = turn(&id).await;
            settle_submission(ctx, &id).await
        };
        let withdrawn = send_withdrawal(ctx, &id).await;
        let held = back.held(&id).await?;
        let revoked = send_revokes(ctx, &held).await;
        if settled.is_err() || withdrawn.is_err() || revoked.is_err() {
            waiting += 1;
        }
    }
    Ok(waiting)
}

/// Every submission of unknown outcome, pending withdrawal and stopped share,
/// retried. Runs on each discovery pass; answers how many applications still
/// wait.
pub(crate) async fn retry_pending(ctx: Ctx<'_>) -> Result<usize, String> {
    let mut waiting = take_back(ctx).await?;
    let no_shows = ctx
        .db("applications.no_show.pending", messages::pending_no_shows)
        .await?;
    for (id, round) in no_shows {
        let (Ok(held), Ok(round)) = (ctx.held(&id).await, round.parse::<Uuid>()) else {
            continue;
        };
        // Refusals are dropped inside; only a report still waiting counts.
        let _ = send_no_show(ctx, &held, round).await;
        let (id2, round2) = (id.clone(), round.to_string());
        let still = ctx
            .db("applications.no_show.still", move |c| {
                Ok(messages::pending_no_shows(c)?.contains(&(id2.clone(), round2.clone())))
            })
            .await?;
        if still {
            waiting += 1;
        }
    }
    Ok(waiting)
}

#[cfg(test)]
mod tests;
