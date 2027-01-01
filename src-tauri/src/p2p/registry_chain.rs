//! Chain-side ingestion for the stake-pubkey registry.
//!
//! Reconciles the `stake_pubkey_registry` table against on-chain
//! registrations. The chain side is the canonical source of truth
//! per `docs/stake-pubkey-registry.md` §4.1 — entries here override
//! anything pulled from the bundled snapshot.
//!
//! Four pieces live in this module:
//!
//! - [`ChainEntry`] — the parsed registration record extracted from a
//!   registration UTxO's inline datum.
//! - [`apply_chain_entries`] — pure function that applies a batch of
//!   chain entries to the local registry, calling
//!   [`crate::p2p::registry::upsert_chain_entry`] and
//!   [`crate::p2p::registry::evict_contradicted_snapshot`] as needed.
//! - [`fetch_chain_entries`] — walks the `stake_pubkey_registration`
//!   script address through a [`Ledger`], decodes each inline datum,
//!   witness-verifies the creating tx, and emits one [`ChainEntry`]
//!   per surviving UTxO.
//! - [`refresh_loop`] — profile background job that polls the ledger at
//!   a configurable interval and feeds [`apply_chain_entries`]. The
//!   provider setting and interval are read from the profile, and the
//!   ledger is built from them, **per tick**, so the task survives
//!   operators unlocking a profile or tuning settings after boot. Its
//!   database reads and writes run as profile-fenced executor jobs; no
//!   database access spans the chain round-trip.
//!
//! Before-profile-unlock the task uses [`BOOTSTRAP_REFRESH_SECS`] as
//! the inter-tick sleep instead of the configured interval, so a
//! newly-set `cardano.chain_endpoint` is picked up within
//! tens of seconds rather than waiting out the default hour.

use std::time::Duration;

use rusqlite::Connection;

use super::inbound::InboundDatabase;
use super::registry::{evict_contradicted_snapshot, upsert_chain_entry};
use crate::cardano::ledger::Ledger;
use crate::cardano::stake_pubkey::{self, Network};

/// Default cadence for the background refresh task. Used when no
/// per-profile `registry.refresh_secs` setting is present. Production
/// reads the setting fresh on every tick in [`refresh_tick`] so a value
/// change takes effect on the next refresh without a restart.
pub const DEFAULT_REFRESH_SECS: u64 = 3600;

/// Lower bound on the per-tick sleep. Stops a misconfigured setting
/// (e.g. 0 or 1) from hot-looping the chain provider.
pub const MIN_REFRESH_SECS: u64 = 60;

/// Inter-tick sleep used while the refresh task is still in its
/// "bootstrap" phase — either no chain provider is configured
/// or no profile has been unlocked yet. Shorter than `MIN_REFRESH_SECS`
/// because the loop produces zero chain traffic in this state
/// (the factory returns `None`), so a faster poll just means a
/// newly-unlocked profile picks up its setting in tens of seconds
/// rather than waiting out the full refresh interval.
pub const BOOTSTRAP_REFRESH_SECS: u64 = 30;

// Compile-time guard: the fast-bootstrap path only wins if its sleep
// is strictly less than the floor we'd otherwise hit. If someone
// raises `MIN_REFRESH_SECS` without raising `BOOTSTRAP_REFRESH_SECS`
// past it (or vice-versa), the bootstrap optimisation collapses.
const _: () = assert!(
    BOOTSTRAP_REFRESH_SECS < MIN_REFRESH_SECS,
    "BOOTSTRAP_REFRESH_SECS must be strictly less than MIN_REFRESH_SECS",
);

/// One on-chain registration as parsed from a UTxO at the
/// `stake_pubkey_registration` script address. Mirrors the fields of
/// the Aiken `StakePubkeyRegistrationDatum`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ChainEntry {
    pub stake_address: String,
    pub public_key_hex: String,
    pub valid_from: u64,
    /// `None` here matches `valid_until = 0` on-chain (open-ended).
    pub valid_until: Option<u64>,
    /// Hash of the transaction that created the registration UTxO.
    pub on_chain_tx: String,
}

/// Apply a batch of chain entries to the local registry. Returns the
/// number of rows upserted plus the number of contradicted snapshot
/// rows evicted.
pub fn apply_chain_entries(
    conn: &Connection,
    entries: &[ChainEntry],
    now: u64,
) -> Result<ApplyStats, rusqlite::Error> {
    let mut stats = ApplyStats::default();
    for entry in entries {
        upsert_chain_entry(
            conn,
            &entry.stake_address,
            &entry.public_key_hex,
            entry.valid_from,
            entry.valid_until,
            &entry.on_chain_tx,
            now,
        )?;
        stats.upserted += 1;
        let evicted = evict_contradicted_snapshot(
            conn,
            &entry.stake_address,
            &entry.public_key_hex,
            entry.valid_from,
            entry.valid_until,
        )?;
        stats.evicted += evicted;
    }
    Ok(stats)
}

#[derive(Debug, Default, PartialEq, Eq)]
pub struct ApplyStats {
    pub upserted: usize,
    pub evicted: usize,
}

/// Walk the `stake_pubkey_registration` script address on `ledger`, decode
/// inline datums, verify the creating tx was signed by the claimed stake key,
/// and return one [`ChainEntry`] per surviving registration UTxO.
///
/// Entries whose witness check fails are dropped with a `WARN` log — they
/// can't bind privileged authority because possession of the stake key
/// wasn't proven on chain.
pub async fn fetch_chain_entries<L: Ledger>(
    ledger: &L,
    network: Network,
) -> Result<Vec<ChainEntry>, String> {
    let script_addr =
        stake_pubkey::script_address(network).map_err(|e| format!("script address: {e}"))?;

    let utxos = ledger
        .utxos(&script_addr)
        .await
        .map_err(|e| format!("utxos: {e}"))?;
    if utxos.is_empty() {
        return Ok(vec![]);
    }

    let mut out = Vec::new();
    for utxo in utxos {
        let Some(datum_hex) = utxo.inline_datum.as_deref() else {
            log::debug!(
                "registry refresh: UTxO {}:{} has no inline datum — skipping",
                utxo.tx_hash,
                utxo.tx_index
            );
            continue;
        };
        // Per-UTxO datum parse failures are logged at debug, not warn:
        // scanning the script address routinely encounters UTxOs whose
        // inline datum is not a registry entry (other formats / unrelated
        // outputs), and warning on each one every refresh tick floods the
        // logs. Operational failures (fetch/witness) stay at warn below.
        let datum_bytes = match hex::decode(datum_hex) {
            Ok(b) => b,
            Err(e) => {
                log::debug!("registry refresh: bad datum hex on {}: {e}", utxo.tx_hash);
                continue;
            }
        };
        let datum = match stake_pubkey::decode_datum(&datum_bytes) {
            Ok(d) => d,
            Err(e) => {
                log::debug!(
                    "registry refresh: non-registry datum on {}: {e}",
                    utxo.tx_hash
                );
                continue;
            }
        };
        let stake_address =
            match stake_pubkey::stake_address_from_key_hash(&datum.stake_key_hash, network) {
                Ok(s) => s,
                Err(e) => {
                    log::debug!(
                        "registry refresh: bad stake key hash on {}: {e}",
                        utxo.tx_hash
                    );
                    continue;
                }
            };
        // Witness check: fetch raw tx CBOR and confirm the
        // creating tx was signed by the claimed stake key.
        // Without this an attacker can post a UTxO at the script
        // address with any datum they like.
        let tx_cbor = match ledger.tx_cbor(&utxo.tx_hash).await {
            Ok(Some(b)) => b,
            Ok(None) => {
                log::warn!(
                    "registry refresh: tx_cbor({}) not found — skipping entry",
                    utxo.tx_hash
                );
                continue;
            }
            Err(e) => {
                log::warn!(
                    "registry refresh: tx_cbor({}) failed: {e} — skipping entry",
                    utxo.tx_hash
                );
                continue;
            }
        };
        match stake_pubkey::tx_witnesses_include_stake_key(&tx_cbor, &datum.stake_key_hash) {
            stake_pubkey::WitnessCheck::SignedByStakeKey => {}
            other => {
                log::warn!(
                    "registry refresh: rejecting {} on tx {} — witness check: {:?}",
                    stake_address,
                    utxo.tx_hash,
                    other
                );
                continue;
            }
        }
        out.push(ChainEntry {
            stake_address,
            public_key_hex: hex::encode(datum.public_key),
            valid_from: datum.valid_from.max(0) as u64,
            valid_until: if datum.valid_until > 0 {
                Some(datum.valid_until as u64)
            } else {
                None
            },
            on_chain_tx: utxo.tx_hash,
        });
    }
    Ok(out)
}

/// Profile settings one refresh tick needs, read in a single executor job.
pub(crate) struct RefreshSettings {
    /// Resolved chain HTTP endpoints from device override, environment, or profile.
    pub(crate) endpoints: Vec<crate::cardano::chain_http::ChainEndpoint>,
    /// Configured `registry.refresh_secs`.
    pub(crate) interval_secs: u64,
}

/// What a refresh tick observed; decides the following sleep.
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum TickOutcome {
    /// No chain traffic was useful: no fetcher could be built, or the
    /// profile database was unavailable (locked, replaced, or busy).
    Bootstrap,
    /// The tick reached the chain; wait the configured interval.
    Completed { interval_secs: u64 },
}

/// Inter-tick sleep. Bootstrap ticks retry after [`BOOTSTRAP_REFRESH_SECS`]
/// so a late profile unlock or a newly-set chain endpoint is picked
/// up within tens of seconds; otherwise the configured interval applies,
/// clamped up to [`MIN_REFRESH_SECS`].
pub(crate) fn next_delay(outcome: &TickOutcome) -> Duration {
    match outcome {
        TickOutcome::Bootstrap => Duration::from_secs(BOOTSTRAP_REFRESH_SECS),
        TickOutcome::Completed { interval_secs } => {
            Duration::from_secs((*interval_secs).max(MIN_REFRESH_SECS))
        }
    }
}

/// Run the background refresh loop as a profile job.
///
/// `ledger_factory` is invoked **once per tick** with that tick's
/// settings, so the task picks up configuration changes without an
/// app restart. A `None` return value means "not configured this tick"
/// — the loop logs at debug and continues.
///
/// The first tick runs immediately so a freshly-started node catches up
/// before privileged-topic traffic flows; the sleep applies *between*
/// ticks. Failures are logged and swallowed — registry state is unchanged
/// on error, and the next tick retries.
pub(crate) async fn refresh_loop<L, F>(db: InboundDatabase, network: Network, ledger_factory: F)
where
    L: Ledger + Send + 'static,
    F: Fn(&RefreshSettings) -> Option<L> + Send + Sync + 'static,
{
    loop {
        let outcome = refresh_tick(&db, network, &ledger_factory).await;
        tokio::time::sleep(next_delay(&outcome)).await;
    }
}

/// One refresh pass: read settings, fetch from the chain, apply. Each
/// database phase is its own Background-lane job; none spans the fetch.
pub(crate) async fn refresh_tick<L, F>(
    db: &InboundDatabase,
    network: Network,
    ledger_factory: &F,
) -> TickOutcome
where
    L: Ledger,
    F: Fn(&RefreshSettings) -> Option<L>,
{
    let settings = match db
        .run("registry.refresh-settings", |database| {
            Ok(RefreshSettings {
                endpoints: crate::cardano::chain_http::resolve_endpoints(Some(database.conn())),
                interval_secs: crate::settings::SettingsStore::get(
                    database.conn(),
                    crate::settings::registry::keys::REGISTRY_REFRESH_SECS,
                ),
            })
        })
        .await
    {
        Ok(settings) => settings,
        Err(error) => {
            log::debug!(
                "registry refresh: profile database unavailable ({error}); \
                 polling again in {BOOTSTRAP_REFRESH_SECS}s"
            );
            return TickOutcome::Bootstrap;
        }
    };
    let completed = TickOutcome::Completed {
        interval_secs: settings.interval_secs,
    };
    let Some(ledger) = ledger_factory(&settings) else {
        log::debug!(
            "registry refresh: skipping tick — no chain provider configured \
                 (set in Settings → Cardano or via ALEXANDRIA_CHAIN_ENDPOINT); \
                 polling again in {BOOTSTRAP_REFRESH_SECS}s"
        );
        return TickOutcome::Bootstrap;
    };
    let entries = match fetch_chain_entries(&ledger, network).await {
        Ok(e) => e,
        Err(e) => {
            log::warn!("registry refresh: fetch failed: {e}");
            return completed;
        }
    };
    if entries.is_empty() {
        return completed;
    }
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs();
    match db
        .run("registry.apply-chain-entries", move |database| {
            Ok(apply_chain_entries(database.conn(), &entries, now).map_err(|e| e.to_string()))
        })
        .await
    {
        Ok(Ok(stats)) => log::info!(
            "registry refresh: upserted {} chain rows, evicted {} snapshot rows",
            stats.upserted,
            stats.evicted
        ),
        Ok(Err(e)) => log::warn!("registry refresh: apply failed: {e}"),
        // The profile was locked or replaced, or the lane was busy, after the
        // fetch. Nothing was written; retry soon. A fast retry costs one
        // chain call per BOOTSTRAP_REFRESH_SECS until the database is
        // available again — an acceptable trade for prompt pickup.
        Err(error) => {
            log::warn!("registry refresh: chain entries not applied: {error}");
            return TickOutcome::Bootstrap;
        }
    }
    completed
}

#[cfg(test)]
mod tests {
    use std::sync::{Arc, Mutex};

    use pallas_crypto::key::ed25519::SecretKeyExtended;
    use pallas_wallet::PrivateKey;

    use super::*;
    use crate::cardano::fake_ledger::{ada, FakeLedger};
    use crate::cardano::ledger::{LabelMetadataTx, PolicyAsset, TransactionReceipt, TxUtxos};
    use crate::cardano::test_chain;
    use crate::cardano::types::{ProtocolParameters, UTxO};
    use crate::db::Database;
    use crate::p2p::registry::{lookup, upsert_snapshot_entry, SnapshotEntry};

    fn test_db() -> Database {
        let db = Database::open_in_memory().expect("in-memory db");
        db.run_migrations().expect("migrations");
        db
    }

    fn entry(stake: &str, pubkey: &str, from: u64, until: Option<u64>, tx: &str) -> ChainEntry {
        ChainEntry {
            stake_address: stake.into(),
            public_key_hex: pubkey.into(),
            valid_from: from,
            valid_until: until,
            on_chain_tx: tx.into(),
        }
    }

    /// Build, submit, and index one real stake-pubkey registration transaction
    /// on a [`FakeLedger`]. Returns `(ledger, stake_address, pubkey_hex, tx_hash)`.
    async fn seeded_registration_ledger(
        pubkey: [u8; 32],
        valid_from: i64,
        valid_until: i64,
    ) -> (Arc<FakeLedger>, String, String, String) {
        let wallet = test_chain::wallet();
        let ledger = FakeLedger::at_tip(1_000);
        ledger.set_utxos(&wallet.payment_address, vec![ada(0x11, 0, 10_000_000)]);
        let payment_key = PrivateKey::Extended(
            SecretKeyExtended::from_bytes(wallet.payment_key_extended).unwrap(),
        );
        let stake_key =
            PrivateKey::Extended(SecretKeyExtended::from_bytes(wallet.stake_key_extended).unwrap());
        let built = stake_pubkey::build_registration_tx(
            &ledger,
            &wallet.payment_address,
            &wallet.payment_key_hash,
            &payment_key,
            &wallet.stake_key_hash,
            &stake_key,
            &pubkey,
            valid_from,
            valid_until,
            Network::Preprod,
        )
        .await
        .expect("build registration tx");
        let tx_hash = ledger.submit(&built.tx_cbor).await.expect("submit");
        ledger.include(&tx_hash, 1_010);
        ledger.catch_up();
        (
            Arc::new(ledger),
            wallet.stake_address.clone(),
            hex::encode(pubkey),
            tx_hash,
        )
    }

    struct DelayedLedger {
        inner: Arc<FakeLedger>,
        started: tokio::sync::Notify,
        release: tokio::sync::Notify,
    }

    impl Ledger for DelayedLedger {
        async fn utxos(&self, address: &str) -> Result<Vec<UTxO>, String> {
            self.started.notify_one();
            self.release.notified().await;
            self.inner.utxos(address).await
        }
        async fn protocol_params(&self) -> Result<ProtocolParameters, String> {
            self.inner.protocol_params().await
        }
        async fn tip_slot(&self) -> Result<u64, String> {
            self.inner.tip_slot().await
        }
        async fn submit(&self, tx: &[u8]) -> Result<String, String> {
            self.inner.submit(tx).await
        }
        async fn receipt(&self, tx_hash: &str) -> Result<Option<TransactionReceipt>, String> {
            self.inner.receipt(tx_hash).await
        }
        async fn tx_cbor(&self, tx_hash: &str) -> Result<Option<Vec<u8>>, String> {
            self.inner.tx_cbor(tx_hash).await
        }
        async fn tx_outputs(&self, tx_hash: &str) -> Result<Option<TxUtxos>, String> {
            self.inner.tx_outputs(tx_hash).await
        }
        async fn latest_tx_by_label(&self, label: u64) -> Result<Vec<LabelMetadataTx>, String> {
            self.inner.latest_tx_by_label(label).await
        }
        async fn policy_assets(&self, policy_id: &str) -> Result<Vec<PolicyAsset>, String> {
            self.inner.policy_assets(policy_id).await
        }
        async fn asset_mint_tx(&self, unit: &str) -> Result<Option<String>, String> {
            self.inner.asset_mint_tx(unit).await
        }
    }

    async fn registry_database(handle: &Arc<Mutex<Option<Database>>>) -> InboundDatabase {
        InboundDatabase::detached(Arc::clone(handle))
            .await
            .expect("registry database")
    }

    fn registered(handle: &Arc<Mutex<Option<Database>>>, stake: &str, key: &str) -> bool {
        let guard = handle.lock().expect("database slot");
        guard
            .as_ref()
            .and_then(|db| lookup(db.conn(), stake, key, 0).ok())
            .unwrap_or(false)
    }

    #[tokio::test]
    async fn profile_cleanup_cancels_inflight_registry_fetch_before_database_reuse() {
        let handle = Arc::new(Mutex::new(Some(test_db())));
        let operations = crate::profile::operations::ProfileOperations::default();
        let (inner, stake_address, pubkey_hex, _) =
            seeded_registration_ledger([0xaa; 32], 0, 0).await;
        let delayed = Arc::new(DelayedLedger {
            inner,
            started: tokio::sync::Notify::new(),
            release: tokio::sync::Notify::new(),
        });
        let factory = delayed.clone();
        let db = registry_database(&handle).await;
        operations
            .spawn_job(
                crate::jobs::ProfileJob::RegistryRefresh,
                refresh_loop(db, Network::Preprod, move |_| Some(factory.clone())),
            )
            .await;
        tokio::time::timeout(Duration::from_secs(5), delayed.started.notified())
            .await
            .expect("fetch starts");
        operations.stop_jobs().await;
        // Only the fixture keeps the ledger alive now: no detached request
        // can resume and apply its result through the shared database slot.
        assert_eq!(Arc::strong_count(&delayed), 1);
        *handle.lock().expect("database slot") = Some(test_db());
        delayed.release.notify_one();
        tokio::task::yield_now().await;
        let guard = handle.lock().expect("database slot");
        assert!(!lookup(
            guard.as_ref().expect("new database").conn(),
            &stake_address,
            &pubkey_hex,
            0
        )
        .expect("lookup old row"));
    }

    #[tokio::test]
    async fn fetch_chain_entries_roundtrips_signed_and_rejects_forged_registration() {
        let (ledger, stake_address, pubkey_hex, tx_hash) =
            seeded_registration_ledger([0x42; 32], 10, 0).await;
        let entries = fetch_chain_entries(&ledger, Network::Preprod)
            .await
            .expect("fetch");
        assert_eq!(entries.len(), 1);
        assert_eq!(entries[0].stake_address, stake_address);
        assert_eq!(entries[0].public_key_hex, pubkey_hex);
        assert_eq!(entries[0].valid_from, 10);
        assert_eq!(entries[0].valid_until, None);
        assert_eq!(entries[0].on_chain_tx, tx_hash);

        // A registration UTxO claiming a different stake key than the tx's
        // witness set must be rejected by the witness check.
        let forged_hash = "99".repeat(32);
        let script_addr = stake_pubkey::script_address(Network::Preprod).unwrap();
        let forged_datum =
            stake_pubkey::encode_datum(&stake_pubkey::StakePubkeyRegistrationDatum {
                stake_key_hash: [0xee; 28],
                public_key: [0x55; 32],
                valid_from: 0,
                valid_until: 0,
            })
            .unwrap();
        let forged_ledger = FakeLedger::at_tip(1_000);
        forged_ledger.set_utxos(
            &script_addr,
            vec![UTxO {
                tx_hash: forged_hash.clone(),
                tx_index: 0,
                amount: vec![crate::cardano::types::AmountEntry {
                    unit: "lovelace".into(),
                    quantity: "3000000".into(),
                }],
                reference_script_hash: None,
                inline_datum: Some(hex::encode(&forged_datum)),
            }],
        );
        // Reuse the valid tx's CBOR (signed by a different stake key).
        let signed_cbor = ledger.tx_cbor(&tx_hash).await.unwrap().unwrap();
        forged_ledger.set_tx_cbor(&forged_hash, signed_cbor);
        let forged = fetch_chain_entries(&forged_ledger, Network::Preprod)
            .await
            .expect("fetch");
        assert!(forged.is_empty(), "forged registration must be rejected");
    }

    #[tokio::test]
    async fn fetch_chain_entries_skips_unrelated_utxos_without_per_tx_reads() {
        let (seeded, stake_address, pubkey_hex, valid_tx_hash) =
            seeded_registration_ledger([0x24; 32], 100, 0).await;
        let script_addr = stake_pubkey::script_address(Network::Preprod).unwrap();
        let valid_utxo = seeded
            .utxos(&script_addr)
            .await
            .unwrap()
            .into_iter()
            .next()
            .expect("seeded registration UTxO");
        let valid_datum_hex = valid_utxo
            .inline_datum
            .expect("FakeLedger populates inline_datum on registration UTxO");
        let valid_cbor_hex = hex::encode(seeded.tx_cbor(&valid_tx_hash).await.unwrap().unwrap());

        let utxos_body = serde_json::json!([
            {
                "tx_hash": "11".repeat(32),
                "tx_index": 0,
                "amount": [{"unit": "lovelace", "quantity": "2000000"}],
                "inline_datum": null
            },
            {
                "tx_hash": "22".repeat(32),
                "tx_index": 0,
                "amount": [{"unit": "lovelace", "quantity": "2000000"}]
            },
            {
                "tx_hash": "33".repeat(32),
                "tx_index": 0,
                "amount": [{"unit": "lovelace", "quantity": "2000000"}],
                "inline_datum": "not-valid-hex"
            },
            {
                "tx_hash": "44".repeat(32),
                "tx_index": 0,
                "amount": [{"unit": "lovelace", "quantity": "2000000"}],
                "inline_datum": "d8798100"
            },
            {
                "tx_hash": valid_tx_hash,
                "tx_index": valid_utxo.tx_index,
                "amount": [{"unit": "lovelace", "quantity": "3000000"}],
                "inline_datum": valid_datum_hex
            }
        ])
        .to_string();
        let cbor_body = serde_json::json!({ "cbor": valid_cbor_hex }).to_string();
        let utxos_path = format!("/addresses/{script_addr}/utxos");
        let valid_cbor_path = format!("/txs/{valid_tx_hash}/cbor");

        let chain = test_chain::FakeChain::start(move |method, path, _| match (method, path) {
            ("GET", p) if p == utxos_path => test_chain::Reply::Json(200, utxos_body.clone()),
            ("GET", p) if p == valid_cbor_path => test_chain::Reply::Json(200, cbor_body.clone()),
            _ => panic!("unexpected chain request: {method} {path}"),
        })
        .await;
        let client = chain.client(test_chain::SHORT_LIMITS);

        let entries = fetch_chain_entries(&client, Network::Preprod)
            .await
            .expect("fetch");

        assert_eq!(
            entries,
            vec![ChainEntry {
                stake_address,
                public_key_hex: pubkey_hex,
                valid_from: 100,
                valid_until: None,
                on_chain_tx: valid_tx_hash.clone(),
            }]
        );
        assert_eq!(
            chain.requests(),
            vec![
                format!("GET /addresses/{script_addr}/utxos"),
                format!("GET /txs/{valid_tx_hash}/cbor"),
            ]
        );
    }

    #[test]
    fn apply_inserts_fresh_chain_entries() {
        let db = test_db();
        let entries = vec![
            entry("stake1u_a", "aa", 0, None, "tx1"),
            entry("stake1u_b", "bb", 0, Some(100), "tx2"),
        ];
        let stats = apply_chain_entries(db.conn(), &entries, 50).unwrap();
        assert_eq!(stats.upserted, 2);
        assert_eq!(stats.evicted, 0);
        assert!(lookup(db.conn(), "stake1u_a", "aa", 10).unwrap());
        assert!(lookup(db.conn(), "stake1u_b", "bb", 50).unwrap());
    }

    #[test]
    fn apply_upgrades_matching_snapshot_row() {
        let db = test_db();
        // Pre-seed with a snapshot row.
        upsert_snapshot_entry(
            db.conn(),
            &SnapshotEntry {
                stake_address: "stake1u_a".into(),
                public_key_hex: "aa".into(),
                valid_from: 0,
                valid_until: Some(100),
                on_chain_tx: None,
            },
            None,
        )
        .unwrap();

        let entries = vec![entry("stake1u_a", "aa", 0, Some(100), "tx-chain")];
        apply_chain_entries(db.conn(), &entries, 999).unwrap();

        // Row exists with source upgraded to 'chain'.
        let (source, tx): (String, Option<String>) = db
            .conn()
            .query_row(
                "SELECT source, on_chain_tx FROM stake_pubkey_registry \
                 WHERE stake_address = 'stake1u_a' AND public_key_hex = 'aa'",
                [],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .unwrap();
        assert_eq!(source, "chain");
        assert_eq!(tx.as_deref(), Some("tx-chain"));
    }

    #[test]
    fn apply_evicts_contradicting_snapshot() {
        let db = test_db();
        // Snapshot says alice's key is `aaaa`; chain says it's `bbbb`.
        upsert_snapshot_entry(
            db.conn(),
            &SnapshotEntry {
                stake_address: "stake1u_alice".into(),
                public_key_hex: "aaaa".into(),
                valid_from: 0,
                valid_until: Some(100),
                on_chain_tx: None,
            },
            None,
        )
        .unwrap();
        let entries = vec![entry("stake1u_alice", "bbbb", 0, Some(100), "tx-real")];
        let stats = apply_chain_entries(db.conn(), &entries, 999).unwrap();
        assert_eq!(stats.upserted, 1);
        assert_eq!(stats.evicted, 1);
        // Old snapshot binding gone; chain binding wins.
        assert!(!lookup(db.conn(), "stake1u_alice", "aaaa", 50).unwrap());
        assert!(lookup(db.conn(), "stake1u_alice", "bbbb", 50).unwrap());
    }

    #[tokio::test]
    async fn unconfigured_or_unavailable_ticks_use_bootstrap_cadence() {
        // Regression for the P2 round-2 finding: without
        // `BOOTSTRAP_REFRESH_SECS`, a profile unlocked after the
        // first tick had to wait the full `DEFAULT_REFRESH_SECS`
        // (~1h) before the next tick picked up its chain provider
        // configuration.
        use std::sync::atomic::{AtomicUsize, Ordering};

        let handle = Arc::new(Mutex::new(Some(test_db())));
        let db = registry_database(&handle).await;
        let unconfigured = |_: &RefreshSettings| -> Option<Arc<FakeLedger>> { None };
        assert_eq!(
            refresh_tick(&db, Network::Preprod, &unconfigured).await,
            TickOutcome::Bootstrap
        );

        // A locked profile is refused before the ledger factory is consulted,
        // so a late unlock is also picked up on the bootstrap cadence.
        let locked = InboundDatabase::pin_on_first_use(
            crate::db::executor::DatabaseExecutor::new(Arc::clone(&handle)),
            crate::profile::operations::ProfileOperations::default(),
        );
        let calls = AtomicUsize::new(0);
        let counting = |_: &RefreshSettings| -> Option<Arc<FakeLedger>> {
            calls.fetch_add(1, Ordering::SeqCst);
            None
        };
        assert_eq!(
            refresh_tick(&locked, Network::Preprod, &counting).await,
            TickOutcome::Bootstrap
        );
        assert_eq!(calls.load(Ordering::SeqCst), 0);

        assert_eq!(
            next_delay(&TickOutcome::Bootstrap),
            Duration::from_secs(BOOTSTRAP_REFRESH_SECS)
        );
        assert_eq!(
            next_delay(&TickOutcome::Completed { interval_secs: 1 }),
            Duration::from_secs(MIN_REFRESH_SECS)
        );
        assert_eq!(
            next_delay(&TickOutcome::Completed {
                interval_secs: DEFAULT_REFRESH_SECS
            }),
            Duration::from_secs(DEFAULT_REFRESH_SECS)
        );
    }

    #[tokio::test]
    async fn refresh_picks_up_fetcher_after_late_arrival() {
        // Regression for the P2 bug where the refresh launcher
        // resolved the chain client once at boot and returned forever if
        // no provider was configured yet. The ledger_factory is
        // queried on every tick — a `None` early and a `Some` later
        // means the entry should still land without restart.
        use std::sync::atomic::{AtomicUsize, Ordering};

        let handle = Arc::new(Mutex::new(Some(test_db())));
        let db = registry_database(&handle).await;
        let calls = AtomicUsize::new(0);
        let (ledger, stake_address, pubkey_hex, _) =
            seeded_registration_ledger([0xfe; 32], 0, 0).await;
        // First call returns None (operator hasn't configured
        // a provider yet); subsequent calls return the real ledger.
        let factory = |_: &RefreshSettings| -> Option<Arc<FakeLedger>> {
            if calls.fetch_add(1, Ordering::SeqCst) == 0 {
                None
            } else {
                Some(ledger.clone())
            }
        };

        assert_eq!(
            refresh_tick(&db, Network::Preprod, &factory).await,
            TickOutcome::Bootstrap
        );
        assert!(!registered(&handle, &stake_address, &pubkey_hex));
        assert!(matches!(
            refresh_tick(&db, Network::Preprod, &factory).await,
            TickOutcome::Completed { .. }
        ));
        assert!(
            registered(&handle, &stake_address, &pubkey_hex),
            "refresh must apply entries after a late config arrival"
        );
        assert_eq!(calls.load(Ordering::SeqCst), 2);
    }

    #[tokio::test]
    async fn refresh_loop_applies_fetcher_output() {
        let handle = Arc::new(Mutex::new(Some(test_db())));
        let (ledger, stake_address, pubkey_hex, _) =
            seeded_registration_ledger([0xff; 32], 0, 0).await;
        let db = registry_database(&handle).await;
        let h = tokio::spawn(refresh_loop(db, Network::Preprod, move |_| {
            Some(ledger.clone())
        }));
        // Spin until the row lands or we time out (~1s budget).
        let mut found = false;
        for _ in 0..50 {
            if registered(&handle, &stake_address, &pubkey_hex) {
                found = true;
                break;
            }
            tokio::time::sleep(std::time::Duration::from_millis(20)).await;
        }
        h.abort();
        assert!(found, "refresh task should have applied the entry");
    }
}
