//! The `Ledger` port: the single chain interface every Cardano caller uses.
//!
//! Anchoring, completion observation, relay-registry refresh, and stake-key
//! registry reads talk to Cardano only through this trait. Production uses the
//! configured chain client; tests use an in-memory ledger. Replacing the
//! provider means adding another implementation, not changing callers.

use std::future::Future;
use std::sync::{Arc, OnceLock};

use alexandria_verify::vc::anchor::{
    verify_cardano_tx_bytes, IntegrityAnchor, CARDANO_ANCHOR_METADATA_VERSION,
};

use super::chain_http::{ChainEndpoint, ChainHttpClient, ChainHttpError};
pub use super::chain_http::{
    LabelMetadataTx, PolicyAsset, TransactionReceipt, TxInput, TxOutput, TxUtxos,
};
use super::relay_submit::{self, RelayTarget};
use super::types::{ProtocolParameters, UTxO};

/// Version of the label-1697 anchor record this build writes and reads.
pub const ANCHOR_RECORD_VERSION: i64 = CARDANO_ANCHOR_METADATA_VERSION;

/// Chain reads and writes. Every future is `Send` so background passes can
/// hold one across `.await`.
pub trait Ledger: Sync {
    fn utxos(&self, address: &str) -> impl Future<Output = Result<Vec<UTxO>, String>> + Send;
    fn protocol_params(&self) -> impl Future<Output = Result<ProtocolParameters, String>> + Send;
    fn tip_slot(&self) -> impl Future<Output = Result<u64, String>> + Send;
    /// Submit signed bytes; the ledger's transaction id on acceptance.
    fn submit(&self, tx: &[u8]) -> impl Future<Output = Result<String, String>> + Send;
    /// Inclusion receipt; `None` while the transaction is not on chain.
    fn receipt(
        &self,
        tx_hash: &str,
    ) -> impl Future<Output = Result<Option<TransactionReceipt>, String>> + Send;
    /// The signed bytes of an included transaction.
    fn tx_cbor(
        &self,
        tx_hash: &str,
    ) -> impl Future<Output = Result<Option<Vec<u8>>, String>> + Send;
    /// Transaction outputs (including inline datums) and input addresses;
    /// `None` when the transaction is not on chain.
    fn tx_outputs(
        &self,
        tx_hash: &str,
    ) -> impl Future<Output = Result<Option<TxUtxos>, String>> + Send;
    /// Transactions carrying metadata under `label`, newest first. Callers
    /// verify provenance because anyone can post metadata under any label.
    fn latest_tx_by_label(
        &self,
        label: u64,
    ) -> impl Future<Output = Result<Vec<LabelMetadataTx>, String>> + Send;
    /// All assets minted under `policy_id`.
    fn policy_assets(
        &self,
        policy_id: &str,
    ) -> impl Future<Output = Result<Vec<PolicyAsset>, String>> + Send;
    /// The transaction that minted `unit`; `None` when unknown or unminted.
    fn asset_mint_tx(
        &self,
        unit: &str,
    ) -> impl Future<Output = Result<Option<String>, String>> + Send;
}

/// Construct a production ledger backed by the given ordered HTTP endpoints
/// plus the embedded network profile's Cardano N2N relays for concurrent
/// submission. Callers depend on [`Ledger`], not on the underlying client type.
pub fn from_endpoints(
    endpoints: Vec<ChainEndpoint>,
) -> Result<impl Ledger + Clone + Send + 'static, String> {
    let (relays, magic) = relay_submit::profile_relays();
    from_endpoints_with_relays(endpoints, relays, magic)
}

/// Construct a production ledger backed by explicit HTTP endpoints and Cardano
/// N2N relays.
pub fn from_endpoints_with_relays(
    endpoints: Vec<ChainEndpoint>,
    relays: Vec<RelayTarget>,
    network_magic: u64,
) -> Result<impl Ledger + Clone + Send + 'static, String> {
    ChainHttpClient::new(endpoints)
        .map(|client| client.with_relays(relays, network_magic))
        .map_err(|e| e.to_string())
}

/// Construct a production ledger backed by a single HTTP endpoint and optional API key.
pub fn for_endpoint(
    base_url: String,
    api_key: Option<String>,
) -> Result<impl Ledger + Clone + Send + 'static, String> {
    ChainHttpClient::with_endpoint(base_url, api_key).map_err(|e| e.to_string())
}

impl<L: Ledger + Send> Ledger for Arc<L> {
    fn utxos(&self, address: &str) -> impl Future<Output = Result<Vec<UTxO>, String>> + Send {
        (**self).utxos(address)
    }
    fn protocol_params(&self) -> impl Future<Output = Result<ProtocolParameters, String>> + Send {
        (**self).protocol_params()
    }
    fn tip_slot(&self) -> impl Future<Output = Result<u64, String>> + Send {
        (**self).tip_slot()
    }
    fn submit(&self, tx: &[u8]) -> impl Future<Output = Result<String, String>> + Send {
        (**self).submit(tx)
    }
    fn receipt(
        &self,
        tx_hash: &str,
    ) -> impl Future<Output = Result<Option<TransactionReceipt>, String>> + Send {
        (**self).receipt(tx_hash)
    }
    fn tx_cbor(
        &self,
        tx_hash: &str,
    ) -> impl Future<Output = Result<Option<Vec<u8>>, String>> + Send {
        (**self).tx_cbor(tx_hash)
    }
    fn tx_outputs(
        &self,
        tx_hash: &str,
    ) -> impl Future<Output = Result<Option<TxUtxos>, String>> + Send {
        (**self).tx_outputs(tx_hash)
    }
    fn latest_tx_by_label(
        &self,
        label: u64,
    ) -> impl Future<Output = Result<Vec<LabelMetadataTx>, String>> + Send {
        (**self).latest_tx_by_label(label)
    }
    fn policy_assets(
        &self,
        policy_id: &str,
    ) -> impl Future<Output = Result<Vec<PolicyAsset>, String>> + Send {
        (**self).policy_assets(policy_id)
    }
    fn asset_mint_tx(
        &self,
        unit: &str,
    ) -> impl Future<Output = Result<Option<String>, String>> + Send {
        (**self).asset_mint_tx(unit)
    }
}

/// The tip as one background pass sees it: requested from the ledger the
/// first time a step needs it, then shared by every later step of the pass.
/// A pass that needs no tip makes no request.
pub(crate) struct PassTip<'a, L> {
    ledger: &'a L,
    slot: OnceLock<Result<u64, String>>,
}

impl<'a, L: Ledger> PassTip<'a, L> {
    pub(crate) fn new(ledger: &'a L) -> Self {
        Self {
            ledger,
            slot: OnceLock::new(),
        }
    }

    /// The pass's tip, or the error its one request returned.
    pub(crate) async fn get(&self) -> Result<u64, String> {
        if let Some(slot) = self.slot.get() {
            return slot.clone();
        }
        let read = self.ledger.tip_slot().await;
        self.slot.get_or_init(|| read).clone()
    }
}

impl Ledger for ChainHttpClient {
    async fn utxos(&self, address: &str) -> Result<Vec<UTxO>, String> {
        match self.get_utxos(address).await {
            Ok(utxos) => Ok(utxos),
            // HTTP providers answer 404 for an address that never held funds.
            Err(ChainHttpError::Api { status: 404, .. }) => Ok(Vec::new()),
            Err(e) => Err(e.to_string()),
        }
    }
    async fn protocol_params(&self) -> Result<ProtocolParameters, String> {
        self.get_protocol_params().await.map_err(|e| e.to_string())
    }
    async fn tip_slot(&self) -> Result<u64, String> {
        self.get_tip_slot().await.map_err(|e| e.to_string())
    }
    async fn submit(&self, tx: &[u8]) -> Result<String, String> {
        super::submission::fanout_submit(
            || async move { self.submit_tx(tx).await.map_err(|e| e.to_string()) },
            self.cardano_relays(),
            self.cardano_network_magic(),
            self.relay_limits(),
            tx,
        )
        .await
    }
    async fn receipt(&self, tx_hash: &str) -> Result<Option<TransactionReceipt>, String> {
        self.get_transaction_receipt(tx_hash)
            .await
            .map_err(|e| e.to_string())
    }
    async fn tx_cbor(&self, tx_hash: &str) -> Result<Option<Vec<u8>>, String> {
        match self.get_tx_cbor(tx_hash).await {
            Ok(bytes) => Ok(Some(bytes)),
            Err(ChainHttpError::Api { status: 404, .. }) => Ok(None),
            Err(e) => Err(e.to_string()),
        }
    }
    async fn tx_outputs(&self, tx_hash: &str) -> Result<Option<TxUtxos>, String> {
        match self.get_tx_utxos(tx_hash).await {
            Ok(utxos) => Ok(Some(utxos)),
            Err(ChainHttpError::Api { status: 404, .. }) => Ok(None),
            Err(e) => Err(e.to_string()),
        }
    }
    async fn latest_tx_by_label(&self, label: u64) -> Result<Vec<LabelMetadataTx>, String> {
        self.get_metadata_by_label(label)
            .await
            .map_err(|e| e.to_string())
    }
    async fn policy_assets(&self, policy_id: &str) -> Result<Vec<PolicyAsset>, String> {
        self.list_policy_assets(policy_id)
            .await
            .map_err(|e| e.to_string())
    }
    async fn asset_mint_tx(&self, unit: &str) -> Result<Option<String>, String> {
        self.get_asset_mint_tx(unit)
            .await
            .map_err(|e| e.to_string())
    }
}

/// Observe an anchor on the ledger: the transaction must be included with a
/// valid script outcome, and its signed CBOR bytes must verify offline as a
/// label-1697 version-2 anchor record for `network`. `Ok(None)` when it is not
/// (yet) on chain or is not an anchor.
pub async fn observe_anchor<L: Ledger>(
    ledger: &L,
    network: &str,
    tx_hash: &str,
) -> Result<Option<IntegrityAnchor>, String> {
    let Some(receipt) = ledger.receipt(tx_hash).await? else {
        return Ok(None);
    };
    if !receipt.valid_contract {
        return Ok(None);
    }
    let Some(cbor) = ledger.tx_cbor(tx_hash).await? else {
        return Ok(None);
    };
    let anchored_at = receipt.block_time.and_then(posix_secs_rfc3339);
    Ok(parse_anchor_tx(
        &cbor,
        network,
        tx_hash,
        anchored_at,
        receipt.block_height,
        Some(receipt.slot),
    ))
}

fn posix_secs_rfc3339(secs: u64) -> Option<String> {
    chrono::DateTime::from_timestamp(i64::try_from(secs).ok()?, 0)
        .map(|t| t.to_rfc3339_opts(chrono::SecondsFormat::Secs, true))
}

/// Read and verify a version-2 anchor record out of signed Cardano transaction
/// bytes using `alexandria-verify`'s pure-Rust offline CBOR verifier. The
/// bytes must hash to `tx_hash`, match `network`, bind `auxiliary_data_hash`,
/// carry a valid `did:peer:4` issuer DID, and carry valid Ed25519 witnesses
/// covering all `required_signers`.
pub fn parse_anchor_tx(
    cbor: &[u8],
    network: &str,
    tx_hash: &str,
    anchored_at: Option<String>,
    block_height: Option<u64>,
    slot: Option<u64>,
) -> Option<IntegrityAnchor> {
    let parsed = verify_cardano_tx_bytes(cbor, tx_hash, network, None).ok()?;
    Some(IntegrityAnchor::Cardano {
        network: network.to_string(),
        root: parsed.root,
        leaf_count: parsed.leaf_count,
        issuer_did: parsed.issuer_did,
        required_signers: parsed.required_signers,
        tx_hash: parsed.tx_hash,
        signed_tx_cbor: hex::encode(cbor),
        anchored_at,
        block_height,
        slot,
    })
}
