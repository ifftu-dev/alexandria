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
//! ([`retry_pending`] runs on each discovery pass).

pub mod portal;
pub mod store;

use std::collections::BTreeSet;

use serde::Deserialize;
use uuid::Uuid;

use crate::db::executor::{DatabaseExecutor, DatabaseWorkload};
use crate::domain::application::{
    Application, ApplicationDetail, ApplicationForm, ApplicationShare, ApplicationState,
    EmployerAnswer, EmployerViewPreview, SharePhase, SharePreview,
};
use crate::profile::scope::ProfileLease;
use portal::{Portal, PortalError};
use store::Held;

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
        PortalError::Refused => errors::REFUSED,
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
    pub executor: &'a DatabaseExecutor,
    pub lease: &'a ProfileLease,
    pub workload: DatabaseWorkload,
}

impl Ctx<'_> {
    async fn db<T, F>(&self, label: &'static str, f: F) -> Result<T, String>
    where
        T: Send + 'static,
        F: FnOnce(&rusqlite::Connection) -> Result<T, String> + Send + 'static,
    {
        self.executor
            .execute(self.workload, self.lease.clone(), label, move |db| {
                f(db.conn())
            })
            .await
    }

    async fn held(&self, id: &str) -> Result<Held, String> {
        let id = id.to_string();
        self.db("applications.held", move |c| store::held(c, &id))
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
    let existing = ctx
        .db("applications.start.check", move |c| {
            if !crate::settings::SettingsStore::get(
                c,
                crate::settings::registry::keys::SECURITY_RECOVERY_PHRASE_BACKED_UP,
            ) {
                return Err(errors::NOT_BACKED_UP.to_string());
            }
            store::open_draft(c, &o, &org, &listing)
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

/// One change with the revision this device holds, read again once if
/// another change came first.
async fn change(
    ctx: Ctx<'_>,
    held: &Held,
    action: &str,
    data: Option<&ApplicationForm>,
    staged: &[Uuid],
) -> Result<i64, PortalError> {
    let p = portal(held);
    match p
        .change(action, Uuid::new_v4(), held.revision, data, staged)
        .await
    {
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
            p.change(action, Uuid::new_v4(), current, data, staged)
                .await
        }
        other => other,
    }
}

/// Save the answers to the draft.
pub(crate) async fn save(
    ctx: Ctx<'_>,
    id: &str,
    form: ApplicationForm,
) -> Result<ApplicationDetail, String> {
    let held = ctx.held(id).await?;
    require(&held, &[ApplicationState::Draft])?;
    let revision = change(ctx, &held, "save", Some(&form), &[])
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
    require(&held, &[ApplicationState::Draft])?;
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
    let held = ctx.held(id).await?;
    require(&held, &[ApplicationState::Draft])?;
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
        unstage(ctx, id, &found.share.id).await?;
    }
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
    let held = ctx.held(id).await?;
    require(&held, &[ApplicationState::Draft])?;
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
/// Cloud's receipt.
pub(crate) async fn submit(ctx: Ctx<'_>, holder: &str, id: &str) -> Result<Application, String> {
    let held = ctx.held(id).await?;
    require(&held, &[ApplicationState::Draft])?;
    let shares = {
        let id = id.to_string();
        ctx.db("applications.shares", move |c| store::shares(c, &id))
            .await?
    };
    let staged: Vec<_> = shares
        .iter()
        .filter(|s| s.share.phase == SharePhase::Staged)
        .collect();
    let staged_ids: Vec<Uuid> = staged
        .iter()
        .filter_map(|s| s.remote_id.as_deref()?.parse().ok())
        .collect();
    let p = portal(&held);
    let revision = match change(ctx, &held, "submit", Some(&held.form), &staged_ids).await {
        Ok(revision) => revision,
        // A retry after a lost answer: Cloud already has the submission.
        Err(error) => match p.read().await {
            Ok(read) if read.status == "submitted" => read.revision,
            _ => return Err(code(error)),
        },
    };
    let timeline = p.timeline().await.map_err(code)?;
    // Match Cloud's disclosures to the staged credentials by their bodies.
    let disclosures = p.disclosures().await.unwrap_or_default();
    let mut shared = Vec::new();
    for share in &staged {
        let Ok(body) = ctx.wallet_body(holder, &share.share.credential_id).await else {
            continue;
        };
        if let Some(d) = disclosures.iter().find(|d| d.credential == body) {
            shared.push((
                share.share.id.clone(),
                d.id.to_string(),
                d.expires_at.clone(),
            ));
        }
    }
    let submitted_at = timeline.submitted_at.clone().unwrap_or_else(now);
    let id2 = id.to_string();
    ctx.db("applications.submitted", move |c| {
        store::set_submitted(
            c,
            &store::Submitted {
                id: &id2,
                revision,
                receipt_id: timeline.receipt_id.as_deref(),
                submitted_at: &submitted_at,
                stage: Some((&timeline.current_stage.key, &timeline.current_stage.label)),
                events: &timeline.events,
                shared: &shared,
            },
        )
    })
    .await?;
    Ok(ctx.held(id).await?.application)
}

/// Stop one share without withdrawing. Shows as stopping until Cloud
/// acknowledges; a failed stop is retried on the next discovery pass.
pub(crate) async fn revoke_share(
    ctx: Ctx<'_>,
    id: &str,
    share_id: &str,
) -> Result<ApplicationShare, String> {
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
    let held = ctx.held(id).await?;
    require(
        &held,
        &[
            ApplicationState::Draft,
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
            store::mark_withdraw_pending(c, &id2, &key, revision, &at)
        })
        .await?;
    }
    let _ = send_withdrawal(ctx, id).await;
    Ok(ctx.held(id).await?.application)
}

/// Send a recorded withdrawal with its key and revision, so a retry after a
/// lost answer replays rather than repeats.
async fn send_withdrawal(ctx: Ctx<'_>, id: &str) -> Result<(), String> {
    let held = ctx.held(id).await?;
    if held.application.state != ApplicationState::WithdrawPending {
        return Ok(());
    }
    let (Some(key), Some(revision)) = (
        held.withdraw_key.as_deref().and_then(|k| k.parse().ok()),
        held.withdraw_revision,
    ) else {
        return Err(errors::WRONG_STATE.into());
    };
    let p = portal(&held);
    let acknowledged = match p.change("withdraw", key, revision, None, &[]).await {
        Ok(revision) => Some(Some(revision)),
        Err(PortalError::RevisionConflict { .. }) | Err(PortalError::Refused) => {
            match p.read().await {
                Ok(read) if read.status == "withdrawn" => Some(Some(read.revision)),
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
                        .await;
                }
                Ok(read) => {
                    // Another change came first: send again on the current
                    // revision, under a new key.
                    let (id2, key, rev) =
                        (id.to_string(), Uuid::new_v4().to_string(), read.revision);
                    let at = now();
                    ctx.db("applications.withdraw.rekey", move |c| {
                        store::mark_withdraw_pending(c, &id2, &key, rev, &at)
                    })
                    .await?;
                    None
                }
                Err(_) => None,
            }
        }
        Err(_) => None,
    };
    match acknowledged {
        Some(revision) => {
            let (id2, at) = (id.to_string(), now());
            ctx.db("applications.withdrawn", move |c| {
                store::mark_withdrawn(c, &id2, revision, &at)
            })
            .await
        }
        None => Err(errors::UNAVAILABLE.into()),
    }
}

fn held_events(
    c: &rusqlite::Connection,
    id: &str,
) -> Vec<crate::domain::application::ApplicationEvent> {
    store::held(c, id).map(|h| h.events).unwrap_or_default()
}

/// Retry what Cloud has not acknowledged, then read the public state.
pub(crate) async fn sync(ctx: Ctx<'_>, id: &str) -> Result<ApplicationDetail, String> {
    let _ = send_withdrawal(ctx, id).await;
    let held = ctx.held(id).await?;
    let _ = send_revokes(ctx, &held).await;
    if matches!(
        held.application.state,
        ApplicationState::Draft | ApplicationState::Submitted | ApplicationState::Closed
    ) {
        if let Ok(timeline) = portal(&held).timeline().await {
            let (id2, at) = (id.to_string(), now());
            ctx.db("applications.synced", move |c| {
                store::set_synced(
                    c,
                    &id2,
                    state_of(&timeline.status),
                    (&timeline.current_stage.key, &timeline.current_stage.label),
                    timeline.receipt_id.as_deref(),
                    &timeline.events,
                    &at,
                )
            })
            .await?;
        }
    }
    ctx.detail(id).await
}

/// Every pending withdrawal and stopped share, retried. Runs on each
/// discovery pass; answers how many applications still wait.
pub(crate) async fn retry_pending(ctx: Ctx<'_>) -> Result<usize, String> {
    let ids = ctx.db("applications.pending", store::pending).await?;
    let mut waiting = 0;
    for id in ids {
        let withdrawn = send_withdrawal(ctx, &id).await;
        let held = ctx.held(&id).await?;
        let revoked = send_revokes(ctx, &held).await;
        if withdrawn.is_err() || revoked.is_err() {
            waiting += 1;
        }
    }
    Ok(waiting)
}

#[cfg(test)]
mod tests;
