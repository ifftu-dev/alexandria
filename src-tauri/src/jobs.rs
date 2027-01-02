//! The approved list of background jobs.
//!
//! A job that outlives the command or setup step that started it is spawned
//! through [`ProfileOperations::spawn_job`] or [`spawn_app_job`], and both
//! need a variant from here. Each variant says what the job does while its
//! feature is unused; the answer should be nothing, or close to it.
//!
//! [`ProfileOperations::spawn_job`]: crate::profile::operations::ProfileOperations::spawn_job

use std::fmt::Debug;
use std::future::Future;

/// A job that belongs to an open profile and is joined when it locks.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum ProfileJob {
    // Started whenever a profile opens.
    /// Offers this device's stored plugin files to peers, then ends. With
    /// none stored it ends at once.
    PluginFileOffer,
    /// Refreshes the key registry from the chain at the interval the settings
    /// give. With no chain provider it only re-reads the settings.
    RegistryRefresh,
    /// Sends learning records to their recipients. With no recipient it makes
    /// one small check a minute.
    RecordSender,
    /// Settles and reshares discussion events every 30 seconds. With no
    /// events that is one pass over empty tables.
    DiscussionRelay,
    /// Attends active tutoring sessions. With none it waits to be woken, with
    /// no timer and no query.
    TutoringPresence,

    // Started with the P2P node.
    /// Starts the P2P node, then ends.
    P2pStart,
    /// Reannounces public course releases to a new catalog subscriber. Waits
    /// until one appears.
    ReleaseAnnouncer,
    /// Applies inbound gossip in arrival order. Waits until a message comes.
    GossipDispatcher,
    /// Routes P2P node events to the app. Waits until one comes.
    P2pEvents,
    /// Exchanges content with peers while the profile is active and stops while
    /// it waits for a guardian. Looks which applies every
    /// 30 seconds.
    ContentExchange,
    /// Refreshes the authorised relay issuers from the chain once, then ends.
    RelayIssuerRefresh,
    /// Recovers the release terms of frozen review work once, then ends. With
    /// no such work that is one query.
    ReviewTermsRecovery,
    /// Keeps classrooms in step with their owners. With no classroom it makes
    /// one small check every three seconds.
    ClassroomSync,

    // Started when a course arrives, or by something the person does.
    /// Keeps the index of course fingerprints in step with the courses this
    /// device knows, then ends. Nobody who neither publishes nor receives
    /// courses starts it.
    CourseFingerprints,
    /// Writes one chat answer, then ends.
    ChatAnswer,
    /// Collects relay receipts for a renamed username and publishes it, then
    /// ends.
    UsernamePublish,

    /// A job made up by a test.
    #[cfg(test)]
    Fixture,
}

/// A job started at app launch that runs until the app quits, whichever
/// profile is open.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum AppJob {
    /// The minute-by-minute pass: chain queue, credential status lists,
    /// organisation and device sync, guardian exchange, cloud notices. With
    /// no profile open it only looks for one.
    ProfilePass,
    /// Retries pending guardian links. Looks once a second whether one is
    /// being watched or was asked for, without a query.
    GuardianPairing,
    /// Shares who is online and delivers guardian presence rules. Looks once a
    /// second whether either is due; with no profile open it does nothing else.
    OnlinePresence,
    /// Indexes text for meaning search, in preview builds only. With no search
    /// pack installed it looks for one every three seconds.
    MeaningIndex,
}

/// Start a job that runs for the life of the app.
pub(crate) fn spawn_app_job(job: AppJob, work: impl Future<Output = ()> + Send + 'static) {
    tauri::async_runtime::spawn(logged(job, work));
}

/// `work`, with a log line when it starts and when it ends, is cancelled or
/// panics.
pub(crate) async fn logged(job: impl Debug, work: impl Future<Output = ()>) {
    struct Running<J: Debug>(J);
    impl<J: Debug> Drop for Running<J> {
        fn drop(&mut self) {
            log::debug!("background job stopped: {:?}", self.0);
        }
    }
    log::debug!("background job started: {job:?}");
    let _running = Running(job);
    work.await;
}
