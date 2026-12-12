//! Direct Cardano node-to-node (N2N) transaction submission via Ouroboros
//! `TxSubmission` v2 (`pallas-network`).
//!
//! Each submission opens a short-lived one-shot TCP session directly against a
//! configured Cardano relay using `Bearer` + `Plexer` (subscribing only to
//! `Handshake`, `KeepAlive`, and `TxSubmission`). This avoids persistent
//! background sockets on mobile while guaranteeing clean task teardown on
//! completion, error, timeout, or cancellation.
//!
//! Because N2N `TxSubmission` returns no ledger rejection reason, callers must
//! evaluate scripts locally first and treat chain inclusion (`Ledger::receipt`)
//! as the sole confirmation authority. A refused handshake (for example, when a
//! relay drops N2N v14 or runs a different network magic) is surfaced as a
//! per-route error (`RelaySubmitError::HandshakeRefused`) so submission can
//! still succeed through another relay or the HTTP chain provider.

use std::fmt;
use std::net::{IpAddr, SocketAddr};
use std::time::{Duration, Instant};

use pallas_network::facades::DEFAULT_KEEP_ALIVE_INTERVAL_SEC;
use pallas_network::miniprotocols::handshake::{self, n2n};
use pallas_network::miniprotocols::txsubmission::{self, EraTxBody, EraTxId, Request, TxIdAndSize};
use pallas_network::miniprotocols::{
    keepalive, PROTOCOL_N2N_HANDSHAKE, PROTOCOL_N2N_KEEP_ALIVE, PROTOCOL_N2N_TX_SUBMISSION,
};
use pallas_network::multiplexer::{Bearer, Plexer, RunningPlexer};
use pallas_traverse::MultiEraTx;
use thiserror::Error;
use tokio::net::lookup_host;
use tokio::task::{JoinHandle, JoinSet};
use tokio::time::{sleep, timeout};

use crate::network_profile::{embedded_preprod, CardanoRelayProfile};

/// Maximum number of resolved DNS addresses attempted during Happy Eyeballs.
const MAX_DIAL_ADDRS: usize = 8;

/// Delay between starting successive Happy Eyeballs TCP connection attempts.
const HAPPY_EYEBALLS_STAGGER: Duration = Duration::from_millis(250);

/// Maximum `TxSubmission` request/reply rounds in one single-tx session.
const MAX_PROTOCOL_ROUNDS: usize = 32;

/// Brief grace window after an early non-blocking ack to receive the peer's
/// blocking `RequestTxIds` and close gracefully with `MsgDone`.
const GRACEFUL_DONE_WAIT: Duration = Duration::from_secs(2);

/// Brief flush window after enqueueing `MsgDone` so the background `Muxer`
/// task writes and flushes the frame before `PlexerGuard::shutdown` aborts it
/// (which triggers `SO_LINGER(0)` TCP `RST`).
const DONE_FLUSH_WAIT: Duration = Duration::from_millis(50);

/// One Cardano node-to-node relay endpoint (`host` + TCP `port`).
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct RelayTarget {
    pub host: String,
    pub port: u16,
}

impl RelayTarget {
    pub fn new(host: impl Into<String>, port: u16) -> Self {
        Self {
            host: host.into(),
            port,
        }
    }
}

impl From<&CardanoRelayProfile> for RelayTarget {
    fn from(profile: &CardanoRelayProfile) -> Self {
        Self {
            host: profile.host.clone(),
            port: profile.port,
        }
    }
}

impl From<CardanoRelayProfile> for RelayTarget {
    fn from(profile: CardanoRelayProfile) -> Self {
        Self {
            host: profile.host,
            port: profile.port,
        }
    }
}

impl fmt::Display for RelayTarget {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        if self.host.contains(':') && !self.host.starts_with('[') {
            write!(f, "[{}]:{}", self.host, self.port)
        } else {
            write!(f, "{}:{}", self.host, self.port)
        }
    }
}

/// Deadlines governing a single one-shot relay submission session.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RelaySubmitLimits {
    /// Per-address TCP connect deadline during Happy Eyeballs dialing.
    pub connect: Duration,
    /// Deadline for the N2N handshake after TCP connects.
    pub handshake: Duration,
    /// Overall ceiling for the entire relay submission session.
    ///
    /// Haskell `cardano-node` relays typically wait ~60 s after `MsgInit`
    /// before issuing their first `MsgRequestTxIds`, so the production ceiling
    /// is 75 s.
    pub total: Duration,
}

impl RelaySubmitLimits {
    pub const PRODUCTION: Self = Self {
        connect: Duration::from_secs(5),
        handshake: Duration::from_secs(10),
        total: Duration::from_secs(75),
    };
}

/// Failures from submitting a signed transaction to a single Cardano relay.
#[derive(Debug, Error)]
pub enum RelaySubmitError {
    #[error("invalid signed transaction CBOR: {0}")]
    InvalidTx(String),

    #[error("DNS lookup failed for relay {target}: {source}")]
    DnsResolution {
        target: String,
        #[source]
        source: std::io::Error,
    },

    #[error("failed to connect to relay {target}: {reason}")]
    Connect { target: String, reason: String },

    #[error("relay {target} refused N2N handshake: {reason}")]
    HandshakeRefused { target: String, reason: String },

    #[error("N2N handshake protocol error with relay {target}: {reason}")]
    HandshakeProtocol { target: String, reason: String },

    #[error("N2N tx-submission error with relay {target}: {reason}")]
    TxSubmission { target: String, reason: String },

    #[error("relay {target} timed out during {phase}")]
    Timeout { target: String, phase: &'static str },
}

/// Read the embedded network profile's configured Cardano N2N relays and
/// network magic. Returns an empty relay list if none are configured.
pub fn profile_relays() -> (Vec<RelayTarget>, u64) {
    match embedded_preprod() {
        Ok(profile) => (
            profile
                .cardano_relays
                .iter()
                .map(RelayTarget::from)
                .collect(),
            profile.cardano_network_magic,
        ),
        Err(_) => (Vec::new(), 0),
    }
}

/// Decoded transaction metadata needed for N2N `TxSubmission` v2.
#[derive(Debug, Clone)]
pub(crate) struct PreparedTx {
    /// HardForkCombinator 0-indexed N2N era tag (`Byron=0, ..., Conway=6`).
    pub n2n_era: u16,
    /// Raw 32-byte Blake2b-256 transaction hash.
    pub tx_hash: [u8; 32],
    /// Lowercase hex transaction hash.
    pub tx_hash_hex: String,
    /// Exact signed transaction CBOR bytes.
    pub tx_cbor: Vec<u8>,
    /// Byte length encoded in `TxIdAndSize`.
    pub tx_size: u32,
}

/// Decode `tx_cbor` once to derive its transaction hash and N2N era tag.
///
/// `pallas_traverse::Era` converts to `u16` using Cardano's 1-indexed block
/// header tags (`Byron=1, ..., Conway=7`), whereas Ouroboros N2N
/// `EraTxId`/`EraTxBody` uses 0-indexed HardForkCombinator tags
/// (`Byron=0, ..., Conway=6`), hence `block_era - 1`.
pub(crate) fn prepare_tx(tx_cbor: &[u8]) -> Result<PreparedTx, RelaySubmitError> {
    let tx = MultiEraTx::decode(tx_cbor).map_err(|e| RelaySubmitError::InvalidTx(e.to_string()))?;
    let block_era: u16 = tx.era().into();
    let n2n_era = block_era
        .checked_sub(1)
        .ok_or_else(|| RelaySubmitError::InvalidTx(format!("unexpected era tag {block_era}")))?;
    let tx_size = u32::try_from(tx_cbor.len())
        .map_err(|_| RelaySubmitError::InvalidTx("transaction exceeds u32 byte limit".into()))?;
    let tx_hash: [u8; 32] = *tx.hash();
    let tx_hash_hex = hex::encode(tx_hash);
    Ok(PreparedTx {
        n2n_era,
        tx_hash,
        tx_hash_hex,
        tx_cbor: tx_cbor.to_vec(),
        tx_size,
    })
}

/// Cancellation-safe teardown guard for a `pallas_network` multiplexer and its
/// keepalive loop.
///
/// `pallas_network::facades::PeerClient::abort` does not abort its keepalive
/// task, and dropping a `RunningPlexer` detaches its demuxer/muxer tasks until
/// a socket write fails. This guard ensures both are aborted on normal exit,
/// error, timeout, or caller-initiated cancellation.
struct PlexerGuard {
    plexer: Option<RunningPlexer>,
    keepalive: Option<JoinHandle<()>>,
}

impl PlexerGuard {
    fn new(plexer: RunningPlexer) -> Self {
        Self {
            plexer: Some(plexer),
            keepalive: None,
        }
    }

    fn set_keepalive(&mut self, handle: JoinHandle<()>) {
        if let Some(old) = self.keepalive.replace(handle) {
            old.abort();
        }
    }

    async fn shutdown(mut self) {
        if let Some(ka) = self.keepalive.take() {
            ka.abort();
        }
        if let Some(plexer) = self.plexer.take() {
            plexer.abort().await;
        }
    }
}

impl Drop for PlexerGuard {
    fn drop(&mut self) {
        if let Some(ka) = self.keepalive.take() {
            ka.abort();
        }
        if let Some(plexer) = self.plexer.take() {
            if let Ok(handle) = tokio::runtime::Handle::try_current() {
                handle.spawn(async move {
                    plexer.abort().await;
                });
            }
        }
    }
}

/// Interleave IPv4 and IPv6 addresses (RFC 8305 style) and cap total dials so
/// dual-stack DNS records never stall IPv4-only networks on unreachable AAAA
/// entries.
fn interleave_addresses(addrs: Vec<SocketAddr>) -> Vec<SocketAddr> {
    let mut v4 = Vec::new();
    let mut v6 = Vec::new();
    for addr in addrs {
        if addr.is_ipv4() {
            if !v4.contains(&addr) {
                v4.push(addr);
            }
        } else if !v6.contains(&addr) {
            v6.push(addr);
        }
    }

    let mut ordered = Vec::with_capacity((v4.len() + v6.len()).min(MAX_DIAL_ADDRS));
    let mut i4 = v4.into_iter();
    let mut i6 = v6.into_iter();
    while ordered.len() < MAX_DIAL_ADDRS {
        match (i4.next(), i6.next()) {
            (Some(a4), Some(a6)) => {
                ordered.push(a4);
                if ordered.len() < MAX_DIAL_ADDRS {
                    ordered.push(a6);
                }
            }
            (Some(a4), None) => ordered.push(a4),
            (None, Some(a6)) => ordered.push(a6),
            (None, None) => break,
        }
    }
    ordered
}

/// Resolve `target` and dial with staggered Happy Eyeballs concurrency.
async fn connect_happy_eyeballs(
    target: &RelayTarget,
    per_addr_timeout: Duration,
) -> Result<Bearer, RelaySubmitError> {
    let target_label = target.to_string();
    let candidates = if let Ok(ip) = target.host.parse::<IpAddr>() {
        vec![SocketAddr::new(ip, target.port)]
    } else {
        let resolved = timeout(
            per_addr_timeout,
            lookup_host((target.host.as_str(), target.port)),
        )
        .await
        .map_err(|_| RelaySubmitError::Timeout {
            target: target_label.clone(),
            phase: "dns resolution",
        })?
        .map_err(|source| RelaySubmitError::DnsResolution {
            target: target_label.clone(),
            source,
        })?;
        let addrs = interleave_addresses(resolved.collect());
        if addrs.is_empty() {
            return Err(RelaySubmitError::Connect {
                target: target_label,
                reason: "DNS lookup returned no addresses".into(),
            });
        }
        addrs
    };

    let mut set: JoinSet<Result<Bearer, String>> = JoinSet::new();
    let mut next_idx = 0usize;
    let mut last_error: Option<String> = None;

    let spawn_next = |idx: &mut usize, set: &mut JoinSet<Result<Bearer, String>>| {
        if let Some(&addr) = candidates.get(*idx) {
            *idx += 1;
            set.spawn(async move {
                match timeout(per_addr_timeout, Bearer::connect_tcp(addr)).await {
                    Ok(Ok(bearer)) => Ok(bearer),
                    Ok(Err(e)) => Err(format!("{addr}: {e}")),
                    Err(_) => Err(format!("{addr}: connect timed out")),
                }
            });
            true
        } else {
            false
        }
    };

    spawn_next(&mut next_idx, &mut set);

    while !set.is_empty() {
        if next_idx < candidates.len() {
            tokio::select! {
                joined = set.join_next() => {
                    match joined {
                        Some(Ok(Ok(bearer))) => {
                            set.abort_all();
                            return Ok(bearer);
                        }
                        Some(Ok(Err(err))) => {
                            last_error = Some(err);
                            spawn_next(&mut next_idx, &mut set);
                        }
                        Some(Err(join_err)) => {
                            last_error = Some(join_err.to_string());
                            spawn_next(&mut next_idx, &mut set);
                        }
                        None => break,
                    }
                }
                () = sleep(HAPPY_EYEBALLS_STAGGER) => {
                    spawn_next(&mut next_idx, &mut set);
                }
            }
        } else {
            match set.join_next().await {
                Some(Ok(Ok(bearer))) => {
                    set.abort_all();
                    return Ok(bearer);
                }
                Some(Ok(Err(err))) => {
                    last_error = Some(err);
                }
                Some(Err(join_err)) => {
                    last_error = Some(join_err.to_string());
                }
                None => break,
            }
        }
    }

    Err(RelaySubmitError::Connect {
        target: target_label,
        reason: last_error.unwrap_or_else(|| "all connection attempts failed".into()),
    })
}

/// Submit a signed Cardano transaction directly to one N2N relay.
///
/// Returns the locally derived lowercase hex transaction hash once the relay
/// acknowledges the transaction via `TxSubmission` v2 and the session closes
/// cleanly with `MsgDone`.
pub async fn submit_to_relay(
    target: &RelayTarget,
    network_magic: u64,
    tx_cbor: &[u8],
    limits: RelaySubmitLimits,
) -> Result<String, RelaySubmitError> {
    let prepared = prepare_tx(tx_cbor)?;
    submit_prepared_to_relay(target, network_magic, &prepared, limits).await
}

pub(crate) async fn submit_prepared_to_relay(
    target: &RelayTarget,
    network_magic: u64,
    tx: &PreparedTx,
    limits: RelaySubmitLimits,
) -> Result<String, RelaySubmitError> {
    let started = Instant::now();
    let target_label = target.to_string();

    let bearer = connect_happy_eyeballs(target, limits.connect.min(limits.total)).await?;

    let mut plexer = Plexer::new(bearer);
    let hs_channel = plexer.subscribe_client(PROTOCOL_N2N_HANDSHAKE);
    let ka_channel = plexer.subscribe_client(PROTOCOL_N2N_KEEP_ALIVE);
    let tx_channel = plexer.subscribe_client(PROTOCOL_N2N_TX_SUBMISSION);
    let mut guard = PlexerGuard::new(plexer.spawn());

    let remaining = || limits.total.saturating_sub(started.elapsed());

    // 1. N2N handshake (proposes v7..=v14 with initiator-only diffusion).
    let hs_deadline = limits.handshake.min(remaining());
    if hs_deadline.is_zero() {
        guard.shutdown().await;
        return Err(RelaySubmitError::Timeout {
            target: target_label,
            phase: "handshake",
        });
    }
    let mut hs_client = handshake::Client::new(hs_channel);
    let versions = n2n::VersionTable::v7_and_above(network_magic);
    let confirmation = match timeout(hs_deadline, hs_client.handshake(versions)).await {
        Ok(Ok(conf)) => conf,
        Ok(Err(err)) => {
            guard.shutdown().await;
            return Err(RelaySubmitError::HandshakeProtocol {
                target: target_label,
                reason: err.to_string(),
            });
        }
        Err(_) => {
            guard.shutdown().await;
            return Err(RelaySubmitError::Timeout {
                target: target_label,
                phase: "handshake",
            });
        }
    };

    match confirmation {
        handshake::Confirmation::Accepted(version, _) => {
            log::debug!("cardano relay {target_label} negotiated N2N v{version}");
        }
        handshake::Confirmation::Rejected(reason) => {
            guard.shutdown().await;
            return Err(RelaySubmitError::HandshakeRefused {
                target: target_label,
                reason: format!("{reason:?}"),
            });
        }
        handshake::Confirmation::QueryReply(_) => {
            guard.shutdown().await;
            return Err(RelaySubmitError::HandshakeProtocol {
                target: target_label,
                reason: "unexpected handshake query reply".into(),
            });
        }
    }

    // 2. KeepAlive loop so Haskell nodes' ~60 s wait before first RequestTxIds
    //    never trips an idle timeout.
    let ka_target = target_label.clone();
    guard.set_keepalive(tokio::spawn(async move {
        let mut client = keepalive::Client::new(ka_channel);
        let period = Duration::from_secs(DEFAULT_KEEP_ALIVE_INTERVAL_SEC);
        let mut interval = tokio::time::interval_at(tokio::time::Instant::now() + period, period);
        loop {
            interval.tick().await;
            if let Err(err) = client.keepalive_roundtrip().await {
                log::debug!("cardano relay {ka_target} keepalive ended: {err}");
                break;
            }
        }
    }));

    // 3. TxSubmission v2 pull-based exchange.
    let tx_deadline = remaining();
    if tx_deadline.is_zero() {
        guard.shutdown().await;
        return Err(RelaySubmitError::Timeout {
            target: target_label,
            phase: "txsubmission",
        });
    }

    let mut txsub = txsubmission::Client::new(tx_channel);
    let result = match timeout(
        tx_deadline,
        run_tx_submission(&mut txsub, tx, &target_label),
    )
    .await
    {
        Ok(res) => res,
        Err(_) => Err(RelaySubmitError::Timeout {
            target: target_label,
            phase: "txsubmission",
        }),
    };

    guard.shutdown().await;
    result
}

/// Drive Ouroboros N2N `TxSubmission` v2 for a single transaction until the
/// peer acknowledges it (`ack >= 1`) and we send `MsgDone`.
///
/// Waiting for acknowledgement and sending `MsgDone` before closing the bearer
/// is essential because `Bearer::configure_tcp` sets `SO_LINGER(0)`, which
/// turns an immediate close into a TCP `RST` that can discard `ReplyTxs` in
/// flight.
async fn run_tx_submission(
    txsub: &mut txsubmission::Client,
    tx: &PreparedTx,
    target_label: &str,
) -> Result<String, RelaySubmitError> {
    let map_err = |err: txsubmission::Error| RelaySubmitError::TxSubmission {
        target: target_label.to_owned(),
        reason: err.to_string(),
    };

    txsub.send_init().await.map_err(map_err)?;

    let our_id = EraTxId(tx.n2n_era, tx.tx_hash.to_vec());
    let mut announced = false;
    let mut acked: u16 = 0;

    for _ in 0..MAX_PROTOCOL_ROUNDS {
        match txsub.next_request().await.map_err(map_err)? {
            Request::TxIds(ack, req) => {
                acked = acked.saturating_add(ack);
                if !announced {
                    if req == 0 {
                        return Err(RelaySubmitError::TxSubmission {
                            target: target_label.to_owned(),
                            reason: "peer sent blocking RequestTxIds with count 0".into(),
                        });
                    }
                    txsub
                        .reply_tx_ids(vec![TxIdAndSize(our_id.clone(), tx.tx_size)])
                        .await
                        .map_err(map_err)?;
                    announced = true;
                } else if acked >= 1 {
                    txsub.send_done().await.map_err(map_err)?;
                    sleep(DONE_FLUSH_WAIT).await;
                    return Ok(tx.tx_hash_hex.clone());
                } else {
                    let _ = txsub.send_done().await;
                    sleep(DONE_FLUSH_WAIT).await;
                    return Err(RelaySubmitError::TxSubmission {
                        target: target_label.to_owned(),
                        reason: "peer sent blocking RequestTxIds without acknowledging transaction"
                            .into(),
                    });
                }
            }
            Request::TxIdsNonBlocking(ack, req) => {
                acked = acked.saturating_add(ack);
                if !announced && req > 0 {
                    txsub
                        .reply_tx_ids(vec![TxIdAndSize(our_id.clone(), tx.tx_size)])
                        .await
                        .map_err(map_err)?;
                    announced = true;
                } else {
                    // Handles pipelined RequestTxIdsNonBlocking(0, _) sent
                    // before the peer processes ReplyTxs, as well as post-ack
                    // non-blocking polls.
                    txsub.reply_tx_ids(Vec::new()).await.map_err(map_err)?;
                    if announced && acked >= 1 {
                        // Peer already acknowledged our tx; try briefly to send
                        // a graceful MsgDone if it follows up with blocking
                        // RequestTxIds.
                        if let Ok(Ok(Request::TxIds(..))) =
                            timeout(GRACEFUL_DONE_WAIT, txsub.next_request()).await
                        {
                            let _ = txsub.send_done().await;
                            sleep(DONE_FLUSH_WAIT).await;
                        }
                        return Ok(tx.tx_hash_hex.clone());
                    }
                }
            }
            Request::Txs(requested_ids) => {
                let bodies: Vec<EraTxBody> = requested_ids
                    .into_iter()
                    .filter(|id| *id == our_id)
                    .map(|_| EraTxBody(tx.n2n_era, tx.tx_cbor.clone()))
                    .collect();
                txsub.reply_txs(bodies).await.map_err(map_err)?;
            }
        }
    }

    Err(RelaySubmitError::TxSubmission {
        target: target_label.to_owned(),
        reason: format!("exceeded {MAX_PROTOCOL_ROUNDS} protocol rounds without acknowledgement"),
    })
}

#[cfg(test)]
mod tests {
    use std::net::{Ipv4Addr, Ipv6Addr};
    use std::sync::{Arc, Mutex};

    use pallas_addresses::Address;
    use pallas_crypto::{hash::Hash, key::ed25519::SecretKey};
    use pallas_network::facades::PeerServer;
    use pallas_txbuilder::{BuildConway, Input, Output, StagingTransaction};
    use pallas_wallet::PrivateKey;
    use tokio::net::TcpListener;

    use super::*;
    use crate::cardano::tx_builder;

    const TEST_MAGIC: u64 = 1;

    fn sample_conway_tx() -> Vec<u8> {
        let built = StagingTransaction::new()
            .input(Input::new(Hash::from([0x42; 32]), 0))
            .output(Output::new(
                Address::from_bech32(
                    "addr_test1qz2fxv2umyhttkxyxp8x0dlpdt3k6cwng5pxj3jhsydzer3jcu5d8ps7zex2k2xt3uqxgjqnnj83ws8lhrn648jjxtwq2ytjqp",
                )
                .unwrap(),
                2_000_000,
            ))
            .fee(200_000)
            .invalid_from_slot(10_000)
            .network_id(0)
            .build_conway_raw()
            .unwrap();
        tx_builder::sign_raw_tx(
            &built.tx_bytes.0,
            &PrivateKey::Normal(SecretKey::from([7; 32])),
        )
        .unwrap()
    }

    fn fast_limits() -> RelaySubmitLimits {
        RelaySubmitLimits {
            connect: Duration::from_secs(2),
            handshake: Duration::from_secs(2),
            total: Duration::from_secs(5),
        }
    }

    #[test]
    fn prepare_tx_maps_conway_era_to_n2n_tag_6() {
        let cbor = sample_conway_tx();
        let expected_hash = tx_builder::compute_tx_hash(&cbor).unwrap();
        let prepared = prepare_tx(&cbor).unwrap();
        assert_eq!(prepared.n2n_era, 6, "Conway N2N era tag must be 6");
        assert_eq!(prepared.tx_hash_hex, expected_hash);
        assert_eq!(prepared.tx_size as usize, cbor.len());
    }

    #[test]
    fn interleave_addresses_alternates_ipv4_and_ipv6_and_caps() {
        let addrs: Vec<SocketAddr> = (1..=6)
            .map(|i| {
                SocketAddr::new(
                    IpAddr::V6(Ipv6Addr::new(0x2001, 0xdb8, 0, 0, 0, 0, 0, i)),
                    3001,
                )
            })
            .chain(
                (1..=6).map(|i| SocketAddr::new(IpAddr::V4(Ipv4Addr::new(198, 51, 100, i)), 3001)),
            )
            .collect();
        let interleaved = interleave_addresses(addrs);
        assert_eq!(interleaved.len(), MAX_DIAL_ADDRS);
        assert!(interleaved[0].is_ipv4());
        assert!(interleaved[1].is_ipv6());
        assert!(interleaved[2].is_ipv4());
        assert!(interleaved[3].is_ipv6());
    }

    #[tokio::test]
    async fn invalid_cbor_fails_before_connecting() {
        let target = RelayTarget::new("127.0.0.1", 1);
        let err = submit_to_relay(&target, TEST_MAGIC, b"not-cbor", fast_limits())
            .await
            .unwrap_err();
        assert!(matches!(err, RelaySubmitError::InvalidTx(_)), "{err:?}");
    }

    #[tokio::test]
    async fn loopback_relay_accepts_tx_including_pipelined_ack_and_records_exact_bytes() {
        let tx_cbor = sample_conway_tx();
        let expected_hash = tx_builder::compute_tx_hash(&tx_cbor).unwrap();
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = listener.local_addr().unwrap().port();
        type RecordedTxs = Arc<Mutex<Vec<(u16, Vec<u8>)>>>;
        let recorded: RecordedTxs = Arc::new(Mutex::new(Vec::new()));

        let server_recorded = recorded.clone();
        let server = tokio::spawn(async move {
            let mut peer = PeerServer::accept(&listener, TEST_MAGIC).await.unwrap();
            let txsub = peer.txsubmission();
            txsub.wait_for_init().await.unwrap();

            // First blocking request for tx IDs.
            txsub
                .acknowledge_and_request_tx_ids(true, 0, 3)
                .await
                .unwrap();
            let ids = match txsub.receive_next_reply().await.unwrap() {
                txsubmission::Reply::TxIds(ids) => ids,
                _ => panic!("expected Reply::TxIds"),
            };
            assert_eq!(ids.len(), 1);
            assert_eq!(ids[0].0 .0, 6, "expected Conway N2N era tag 6");

            // Request full tx body.
            txsub
                .request_txs(ids.into_iter().map(|t| t.0).collect())
                .await
                .unwrap();
            let bodies = match txsub.receive_next_reply().await.unwrap() {
                txsubmission::Reply::Txs(bodies) => bodies,
                _ => panic!("expected Reply::Txs"),
            };
            assert_eq!(bodies.len(), 1);
            server_recorded
                .lock()
                .unwrap()
                .push((bodies[0].0, bodies[0].1.clone()));

            // Simulate cardano-node pipelining a non-blocking poll with ack=0
            // before sending the blocking ack=1.
            txsub
                .acknowledge_and_request_tx_ids(false, 0, 2)
                .await
                .unwrap();
            match txsub.receive_next_reply().await.unwrap() {
                txsubmission::Reply::TxIds(empty) => assert!(empty.is_empty()),
                _ => panic!("expected empty Reply::TxIds"),
            }

            txsub
                .acknowledge_and_request_tx_ids(true, 1, 3)
                .await
                .unwrap();
            match txsub.receive_next_reply().await.unwrap() {
                txsubmission::Reply::Done => {}
                _ => panic!("expected Reply::Done"),
            }
            peer.abort().await;
        });

        let target = RelayTarget::new("127.0.0.1", port);
        let returned_hash = submit_to_relay(&target, TEST_MAGIC, &tx_cbor, fast_limits())
            .await
            .unwrap();
        server.await.unwrap();

        assert_eq!(returned_hash, expected_hash);
        let recorded = recorded.lock().unwrap();
        assert_eq!(recorded.len(), 1);
        assert_eq!(recorded[0].0, 6);
        assert_eq!(recorded[0].1, tx_cbor);
    }

    #[tokio::test]
    async fn refused_handshake_returns_handshake_refused_error() {
        let tx_cbor = sample_conway_tx();
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = listener.local_addr().unwrap().port();

        // Server expects mainnet magic (764824073), so it refuses preprod
        // magic 1 with MsgRefuse. Flush before aborting so MsgRefuse reaches
        // the client (PeerServer::accept aborts immediately before the muxer
        // flushes MsgRefuse).
        let server = tokio::spawn(async move {
            let (bearer, _) = Bearer::accept_tcp(&listener).await.unwrap();
            let mut peer = PeerServer::new(bearer);
            let accepted = peer
                .handshake()
                .handshake(n2n::VersionTable::v7_and_above(764_824_073))
                .await
                .unwrap();
            assert!(accepted.is_none());
            sleep(Duration::from_millis(100)).await;
            peer.abort().await;
        });

        let target = RelayTarget::new("127.0.0.1", port);
        let err = submit_to_relay(&target, TEST_MAGIC, &tx_cbor, fast_limits())
            .await
            .unwrap_err();
        server.await.unwrap();

        assert!(
            matches!(err, RelaySubmitError::HandshakeRefused { .. }),
            "expected HandshakeRefused, got {err:?}"
        );
    }

    #[tokio::test]
    async fn unreachable_relay_returns_connect_error() {
        let tx_cbor = sample_conway_tx();
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = listener.local_addr().unwrap().port();
        drop(listener);

        let target = RelayTarget::new("127.0.0.1", port);
        let err = submit_to_relay(&target, TEST_MAGIC, &tx_cbor, fast_limits())
            .await
            .unwrap_err();
        assert!(
            matches!(err, RelaySubmitError::Connect { .. }),
            "expected Connect error, got {err:?}"
        );
    }
}
