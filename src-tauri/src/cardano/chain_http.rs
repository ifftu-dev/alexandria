use std::time::Duration;

use reqwest::{Client, RequestBuilder};
use rusqlite::Connection;
use serde::Deserialize;
use thiserror::Error;

use super::types::{ChainTip, ProtocolParameters, UTxO};
use crate::network_profile::{ChainProviderKind, NetworkProfile};
use crate::settings::registry::keys::{CARDANO_CHAIN_API_KEY, CARDANO_CHAIN_ENDPOINT};
use crate::settings::store::SettingsStore;

/// Environment variable naming a custom Cardano HTTP chain endpoint base URL.
pub const CHAIN_ENDPOINT_ENV: &str = "ALEXANDRIA_CHAIN_ENDPOINT";
/// Optional environment variable carrying an API key for the endpoint override.
pub const CHAIN_API_KEY_ENV: &str = "ALEXANDRIA_CHAIN_API_KEY";

/// One Cardano HTTP provider endpoint and its optional API key.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ChainEndpoint {
    pub base_url: String,
    pub api_key: Option<String>,
}

impl ChainEndpoint {
    /// Construct a keyless endpoint (no auth header is sent on requests).
    pub fn keyless(base_url: impl Into<String>) -> Self {
        Self::new(base_url, None)
    }

    /// Construct an endpoint with an optional API key. Trailing slashes on
    /// `base_url` and blank API keys are normalized away.
    pub fn new(base_url: impl Into<String>, api_key: Option<String>) -> Self {
        let base_url = base_url.into().trim().trim_end_matches('/').to_string();
        let api_key = api_key
            .map(|k| k.trim().to_string())
            .filter(|k| !k.is_empty());
        Self { base_url, api_key }
    }
}

fn read_non_empty_env(name: &str) -> Option<String> {
    std::env::var(name)
        .ok()
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
}

/// Resolve the ordered Cardano HTTP endpoints to contact, from:
/// 1. Device override: `cardano.chain_endpoint` setting (with optional
///    `cardano.chain_api_key`, falling back to `ALEXANDRIA_CHAIN_API_KEY`).
/// 2. Environment override: `ALEXANDRIA_CHAIN_ENDPOINT` (with optional
///    `cardano.chain_api_key` / `ALEXANDRIA_CHAIN_API_KEY`).
/// 3. The embedded network profile's `chain_providers` list (keyless, in order).
///
/// An explicit device or environment override replaces the profile list so
/// local or custom endpoints do not silently fall back to public nodes.
pub fn resolve_endpoints(conn: Option<&Connection>) -> Vec<ChainEndpoint> {
    let profile = crate::network_profile::embedded_preprod().ok();
    resolve_endpoints_with(
        conn,
        profile,
        read_non_empty_env(CHAIN_ENDPOINT_ENV),
        read_non_empty_env(CHAIN_API_KEY_ENV),
    )
}

/// Whether at least one chain HTTP provider is configured via the network
/// profile or a device/environment endpoint override.
pub fn is_chain_configured(conn: Option<&Connection>) -> bool {
    !resolve_endpoints(conn).is_empty()
}

fn resolve_endpoints_with(
    conn: Option<&Connection>,
    profile: Option<&NetworkProfile>,
    env_endpoint: Option<String>,
    env_api_key: Option<String>,
) -> Vec<ChainEndpoint> {
    let setting_endpoint = conn
        .map(|c| SettingsStore::get(c, CARDANO_CHAIN_ENDPOINT))
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty());
    let setting_api_key = conn
        .map(|c| SettingsStore::get(c, CARDANO_CHAIN_API_KEY))
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty());

    if let Some(override_url) = setting_endpoint.or(env_endpoint) {
        let api_key = setting_api_key.or(env_api_key);
        return vec![ChainEndpoint::new(override_url, api_key)];
    }

    let Some(profile) = profile else {
        return Vec::new();
    };
    profile
        .chain_providers
        .iter()
        .filter(|entry| entry.kind == ChainProviderKind::CardanoHttp)
        .map(|entry| ChainEndpoint::keyless(&entry.base_url))
        .collect()
}

/// Minimal shape of an entry in `GET /assets/policy/{policy_id}`.
#[derive(Debug, Clone, Deserialize)]
pub struct PolicyAsset {
    /// Concatenated `policy_id + asset_name_hex` (hex).
    pub asset: String,
    /// Current supply as a string-encoded integer.
    #[serde(default)]
    pub quantity: String,
}

/// Outputs attached to a confirmed transaction, surfaced by
/// `GET /txs/{hash}/utxos`. We consume the outputs side — inline datums
/// and asset lists — and the inputs side (source addresses) for tx
/// provenance checks.
#[derive(Debug, Clone, Deserialize)]
pub struct TxUtxos {
    #[serde(default)]
    pub inputs: Vec<TxInput>,
    #[serde(default)]
    pub outputs: Vec<TxOutput>,
}

/// A single input from `GET /txs/{hash}/utxos`. Only the source address
/// is needed — verifying it proves who authored (signed) the tx.
#[derive(Debug, Clone, Deserialize)]
pub struct TxInput {
    pub address: String,
    /// Collateral inputs are also listed; skip them when checking
    /// authorship of the spend.
    #[serde(default)]
    pub collateral: bool,
}

/// One transaction carrying metadata under a queried label, from
/// `GET /metadata/txs/labels/{label}`.
#[derive(Debug, Clone, Deserialize)]
pub struct LabelMetadataTx {
    pub tx_hash: String,
    /// The metadata content under the label, as JSON.
    #[serde(default)]
    pub json_metadata: serde_json::Value,
}

/// A single output from `GET /txs/{hash}/utxos`.
#[derive(Debug, Clone, Deserialize)]
pub struct TxOutput {
    pub address: String,
    #[serde(default)]
    pub amount: Vec<super::types::AmountEntry>,
    /// Hex-encoded CBOR of the inline datum, when present.
    #[serde(default)]
    pub inline_datum: Option<String>,
    /// Hash of the inline datum when present on the output.
    #[serde(default)]
    pub data_hash: Option<String>,
    pub output_index: u32,
}

#[derive(Error, Debug)]
pub enum ChainHttpError {
    #[error("HTTP request failed: {0}")]
    Http(#[from] reqwest::Error),
    #[error("chain API error (status {status}): {body}")]
    Api { status: u16, body: String },
    #[error("deserialization failed: {0}")]
    Deserialize(String),
    #[error("no chain HTTP provider configured")]
    NoProviders,
    #[error("invalid chain endpoint URL: {0}")]
    InvalidEndpoint(String),
    #[error("chain API pagination limit reached for {endpoint} after {max_pages} pages")]
    PaginationLimit {
        endpoint: &'static str,
        max_pages: u32,
    },
}

/// Keyless HTTP client for Cardano chain providers speaking the standard
/// REST JSON/CBOR wire shape (such as Dolos minibf).
///
/// Providers are tried in order; connection errors, timeouts, HTTP 429, and
/// HTTP 5xx fail over to the next configured provider. API keys are optional
/// and omitted completely when unset.
#[derive(Debug, Clone)]
pub struct ChainHttpClient {
    client: Client,
    endpoints: Vec<ChainEndpoint>,
    limits: RequestLimits,
}

/// Per-request deadlines for every chain-provider call, submissions and
/// queries alike. A timed-out submission is never treated as a rejection:
/// callers journal the signed bytes first and reconcile the same
/// transaction afterwards (D13).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RequestLimits {
    /// Deadline for establishing the TCP/TLS connection.
    pub connect: Duration,
    /// Deadline for the whole request, from sending until the response
    /// body has been read.
    pub total: Duration,
}

impl RequestLimits {
    /// Approved production limits: 10-second connection, 30-second request.
    pub const PRODUCTION: Self = Self {
        connect: Duration::from_secs(10),
        total: Duration::from_secs(30),
    };
}

/// Minimal ledger receipt from `GET /txs/{hash}`; inclusion is not synonymous
/// with successful Plutus execution.
#[derive(Debug, Clone, Deserialize)]
pub struct TransactionReceipt {
    pub hash: String,
    pub slot: u64,
    pub valid_contract: bool,
    /// Block time, POSIX seconds.
    #[serde(default)]
    pub block_time: Option<u64>,
}

const MAX_POLICY_ASSET_PAGES: u32 = 100;

fn should_failover_status(status: u16) -> bool {
    status == 429 || (500..=599).contains(&status)
}

fn should_failover_error(error: &reqwest::Error) -> bool {
    error.is_connect() || error.is_timeout() || error.is_request() || error.is_body()
}

fn apply_auth(req: RequestBuilder, endpoint: &ChainEndpoint) -> RequestBuilder {
    match &endpoint.api_key {
        Some(key) => req.header("project_id", key),
        None => req,
    }
}

impl ChainHttpClient {
    /// Create a client backed by an ordered list of providers with the
    /// production [`RequestLimits`].
    pub fn new(endpoints: Vec<ChainEndpoint>) -> Result<Self, ChainHttpError> {
        Self::build(endpoints, RequestLimits::PRODUCTION)
    }

    /// Create a client targeting a single endpoint with an optional API key
    /// and production [`RequestLimits`].
    pub fn with_endpoint(
        base_url: String,
        api_key: Option<String>,
    ) -> Result<Self, ChainHttpError> {
        Self::new(vec![ChainEndpoint::new(base_url, api_key)])
    }

    /// Create a client with custom endpoints and request deadlines.
    pub fn with_limits(
        endpoints: Vec<ChainEndpoint>,
        limits: RequestLimits,
    ) -> Result<Self, ChainHttpError> {
        Self::build(endpoints, limits)
    }

    fn build(endpoints: Vec<ChainEndpoint>, limits: RequestLimits) -> Result<Self, ChainHttpError> {
        if endpoints.is_empty() {
            return Err(ChainHttpError::NoProviders);
        }
        let mut normalized = Vec::with_capacity(endpoints.len());
        for endpoint in endpoints {
            let clean = ChainEndpoint::new(endpoint.base_url, endpoint.api_key);
            if !(clean.base_url.starts_with("https://") || clean.base_url.starts_with("http://")) {
                return Err(ChainHttpError::InvalidEndpoint(clean.base_url));
            }
            normalized.push(clean);
        }
        crate::install_tls_provider();
        // Every request made through this client inherits both deadlines.
        let client = Client::builder()
            .connect_timeout(limits.connect)
            .timeout(limits.total)
            .build()
            .map_err(ChainHttpError::Http)?;

        Ok(Self {
            client,
            endpoints: normalized,
            limits,
        })
    }

    /// Deadlines applied to every request made through this client.
    pub fn request_limits(&self) -> RequestLimits {
        self.limits
    }

    /// Configured provider endpoints in failover order.
    pub fn endpoints(&self) -> &[ChainEndpoint] {
        &self.endpoints
    }

    /// Execute one HTTP request across configured endpoints in order, failing
    /// over on connection errors, timeouts, HTTP 429, and HTTP 5xx.
    async fn send_with_failover<F>(&self, mut build: F) -> Result<reqwest::Response, ChainHttpError>
    where
        F: FnMut(&Client, &ChainEndpoint) -> RequestBuilder,
    {
        let mut last_error: Option<ChainHttpError> = None;
        let total = self.endpoints.len();
        for (index, endpoint) in self.endpoints.iter().enumerate() {
            let has_next = index + 1 < total;
            let req = apply_auth(build(&self.client, endpoint), endpoint);
            match req.send().await {
                Ok(resp) => {
                    let status = resp.status().as_u16();
                    if has_next && should_failover_status(status) {
                        let body = resp.text().await.unwrap_or_default();
                        log::debug!(
                            "chain provider {} returned HTTP {status}; failing over",
                            endpoint.base_url
                        );
                        last_error = Some(ChainHttpError::Api { status, body });
                        continue;
                    }
                    return Ok(resp);
                }
                Err(error) => {
                    if has_next && should_failover_error(&error) {
                        log::debug!(
                            "chain provider {} failed ({error}); failing over",
                            endpoint.base_url
                        );
                        last_error = Some(ChainHttpError::Http(error));
                        continue;
                    }
                    return Err(ChainHttpError::Http(error));
                }
            }
        }
        Err(last_error.unwrap_or(ChainHttpError::NoProviders))
    }

    /// Fetch all UTxOs at the given bech32 address.
    pub async fn get_utxos(&self, address: &str) -> Result<Vec<UTxO>, ChainHttpError> {
        let resp = self
            .send_with_failover(|client, endpoint| {
                let url = format!("{}/addresses/{}/utxos", endpoint.base_url, address);
                client.get(url).header("Content-Type", "application/json")
            })
            .await?;

        let status = resp.status().as_u16();
        if status == 404 {
            // Address has no UTxOs (never funded)
            return Ok(vec![]);
        }
        if status != 200 {
            let body = resp.text().await.unwrap_or_default();
            return Err(ChainHttpError::Api { status, body });
        }

        resp.json::<Vec<UTxO>>()
            .await
            .map_err(|e| ChainHttpError::Deserialize(e.to_string()))
    }

    /// Fetch the current epoch's protocol parameters.
    pub async fn get_protocol_params(&self) -> Result<ProtocolParameters, ChainHttpError> {
        let resp = self
            .send_with_failover(|client, endpoint| {
                let url = format!("{}/epochs/latest/parameters", endpoint.base_url);
                client.get(url).header("Content-Type", "application/json")
            })
            .await?;

        let status = resp.status().as_u16();
        if status != 200 {
            let body = resp.text().await.unwrap_or_default();
            return Err(ChainHttpError::Api { status, body });
        }

        resp.json::<ProtocolParameters>()
            .await
            .map_err(|e| ChainHttpError::Deserialize(e.to_string()))
    }

    /// Fetch the chain tip (current slot number).
    pub async fn get_tip_slot(&self) -> Result<u64, ChainHttpError> {
        let resp = self
            .send_with_failover(|client, endpoint| {
                let url = format!("{}/blocks/latest", endpoint.base_url);
                client.get(url).header("Content-Type", "application/json")
            })
            .await?;

        let status = resp.status().as_u16();
        if status != 200 {
            let body = resp.text().await.unwrap_or_default();
            return Err(ChainHttpError::Api { status, body });
        }

        let tip: ChainTip = resp
            .json()
            .await
            .map_err(|e| ChainHttpError::Deserialize(e.to_string()))?;

        Ok(tip.slot)
    }

    /// Submit a signed transaction (raw CBOR bytes) to the network.
    ///
    /// Returns the transaction hash on success.
    pub async fn submit_tx(&self, tx_cbor: &[u8]) -> Result<String, ChainHttpError> {
        let resp = self
            .send_with_failover(|client, endpoint| {
                let url = format!("{}/tx/submit", endpoint.base_url);
                client
                    .post(url)
                    .header("Content-Type", "application/cbor")
                    .body(tx_cbor.to_vec())
            })
            .await?;

        let status = resp.status().as_u16();
        let body = resp.text().await.unwrap_or_default();

        if status != 200 && status != 202 {
            return Err(ChainHttpError::Api { status, body });
        }

        // The provider returns the tx hash as a JSON string (with quotes)
        let tx_hash = body.trim().trim_matches('"').to_string();
        Ok(tx_hash)
    }

    /// Evaluate a transaction to get execution unit estimates for Plutus scripts.
    /// Calls `/utils/txs/evaluate` with the unsigned tx CBOR.
    pub async fn evaluate_tx(&self, tx_cbor: &[u8]) -> Result<Vec<(u64, u64)>, ChainHttpError> {
        let resp = self
            .send_with_failover(|client, endpoint| {
                let url = format!("{}/utils/txs/evaluate", endpoint.base_url);
                client
                    .post(url)
                    .header("Content-Type", "application/cbor")
                    .body(tx_cbor.to_vec())
            })
            .await?;

        let status = resp.status().as_u16();
        if status != 200 {
            let body = resp.text().await.unwrap_or_default();
            return Err(ChainHttpError::Api { status, body });
        }

        // Returns: { "result": { "EvaluationResult": { "spend:0": { "memory": N, "steps": N }, ... } } }
        let body: serde_json::Value = resp
            .json()
            .await
            .map_err(|e| ChainHttpError::Deserialize(e.to_string()))?;

        let mut units = Vec::new();
        if let Some(result) = body.get("result").and_then(|r| r.get("EvaluationResult")) {
            if let Some(obj) = result.as_object() {
                for (_key, val) in obj {
                    let mem = val.get("memory").and_then(|v| v.as_u64()).unwrap_or(0);
                    let steps = val.get("steps").and_then(|v| v.as_u64()).unwrap_or(0);
                    units.push((mem, steps));
                }
            }
        }

        Ok(units)
    }

    /// List every asset ever minted under a policy ID.
    ///
    /// Used by the completion observer to discover new completion
    /// witnesses. Paginates with `count=100` until an empty or short page
    /// comes back so the observer catches up after a long offline stretch.
    pub async fn list_policy_assets(
        &self,
        policy_id: &str,
    ) -> Result<Vec<PolicyAsset>, ChainHttpError> {
        self.list_policy_assets_with_page_limit(policy_id, MAX_POLICY_ASSET_PAGES)
            .await
    }

    async fn list_policy_assets_with_page_limit(
        &self,
        policy_id: &str,
        max_pages: u32,
    ) -> Result<Vec<PolicyAsset>, ChainHttpError> {
        if max_pages == 0 {
            return Err(ChainHttpError::PaginationLimit {
                endpoint: "policy assets",
                max_pages,
            });
        }
        let mut out: Vec<PolicyAsset> = Vec::new();
        let mut page: u32 = 1;
        loop {
            let resp = self
                .send_with_failover(|client, endpoint| {
                    let url = format!(
                        "{}/assets/policy/{}?count=100&page={}",
                        endpoint.base_url, policy_id, page
                    );
                    client.get(url)
                })
                .await?;

            let status = resp.status().as_u16();
            if status == 404 {
                return Ok(out);
            }
            if status != 200 {
                let body = resp.text().await.unwrap_or_default();
                return Err(ChainHttpError::Api { status, body });
            }

            let batch: Vec<PolicyAsset> = resp
                .json()
                .await
                .map_err(|e| ChainHttpError::Deserialize(e.to_string()))?;

            if batch.is_empty() {
                return Ok(out);
            }
            let done = batch.len() < 100;
            out.extend(batch);
            if done {
                return Ok(out);
            }
            if page == max_pages {
                return Err(ChainHttpError::PaginationLimit {
                    endpoint: "policy assets",
                    max_pages,
                });
            }
            page += 1;
        }
    }

    /// Fetch the first transaction hash for an asset from `GET /assets/{unit}/txs`.
    ///
    /// Completion witnesses are one-shot mints per (learner, course), so the
    /// earliest transaction carrying the unit is its mint transaction.
    pub async fn get_asset_mint_tx(
        &self,
        asset_unit: &str,
    ) -> Result<Option<String>, ChainHttpError> {
        let resp = self
            .send_with_failover(|client, endpoint| {
                let url = format!("{}/assets/{}/txs", endpoint.base_url, asset_unit);
                client.get(url)
            })
            .await?;

        let status = resp.status().as_u16();
        if status == 404 {
            return Ok(None);
        }
        if status != 200 {
            let body = resp.text().await.unwrap_or_default();
            return Err(ChainHttpError::Api { status, body });
        }

        let txs: Vec<String> = resp
            .json()
            .await
            .map_err(|e| ChainHttpError::Deserialize(e.to_string()))?;

        Ok(txs.into_iter().next())
    }

    /// Fetch tx outputs (including any inline datums) for a confirmed
    /// transaction. Used by the completion observer to read back the
    /// `CompletionDatum` carried on the witness output.
    pub async fn get_tx_utxos(&self, tx_hash: &str) -> Result<TxUtxos, ChainHttpError> {
        let resp = self
            .send_with_failover(|client, endpoint| {
                let url = format!("{}/txs/{}/utxos", endpoint.base_url, tx_hash);
                client.get(url)
            })
            .await?;

        let status = resp.status().as_u16();
        if status != 200 {
            let body = resp.text().await.unwrap_or_default();
            return Err(ChainHttpError::Api { status, body });
        }

        resp.json::<TxUtxos>()
            .await
            .map_err(|e| ChainHttpError::Deserialize(e.to_string()))
    }

    /// Fetch transactions carrying metadata under `label`, most recent
    /// first. Uses `GET /metadata/txs/labels/{label}?order=desc`. Returns
    /// up to the first page (100) — registry updates are rare, and only
    /// the latest valid entry is used. A 404 (no such label yet) maps to
    /// an empty list.
    pub async fn get_metadata_by_label(
        &self,
        label: u64,
    ) -> Result<Vec<LabelMetadataTx>, ChainHttpError> {
        let resp = self
            .send_with_failover(|client, endpoint| {
                let url = format!(
                    "{}/metadata/txs/labels/{}?order=desc&count=100",
                    endpoint.base_url, label
                );
                client.get(url)
            })
            .await?;
        let status = resp.status().as_u16();
        if status == 404 {
            return Ok(vec![]);
        }
        if status != 200 {
            let body = resp.text().await.unwrap_or_default();
            return Err(ChainHttpError::Api { status, body });
        }
        resp.json::<Vec<LabelMetadataTx>>()
            .await
            .map_err(|e| ChainHttpError::Deserialize(e.to_string()))
    }

    /// Fetch the raw CBOR of a confirmed transaction.
    ///
    /// Uses `GET /txs/{hash}/cbor`, which returns JSON of shape
    /// `{"cbor": "<hex>"}`. Returns the decoded CBOR bytes ready for
    /// `pallas_primitives::conway::Tx::decode`.
    pub async fn get_tx_cbor(&self, tx_hash: &str) -> Result<Vec<u8>, ChainHttpError> {
        let resp = self
            .send_with_failover(|client, endpoint| {
                let url = format!("{}/txs/{}/cbor", endpoint.base_url, tx_hash);
                client.get(url)
            })
            .await?;
        let status = resp.status().as_u16();
        if status != 200 {
            let body = resp.text().await.unwrap_or_default();
            return Err(ChainHttpError::Api { status, body });
        }
        #[derive(serde::Deserialize)]
        struct CborWrapper {
            cbor: String,
        }
        let wrapped: CborWrapper = resp
            .json()
            .await
            .map_err(|e| ChainHttpError::Deserialize(e.to_string()))?;
        hex::decode(wrapped.cbor.trim()).map_err(|e| ChainHttpError::Deserialize(e.to_string()))
    }

    pub async fn get_transaction_receipt(
        &self,
        tx_hash: &str,
    ) -> Result<Option<TransactionReceipt>, ChainHttpError> {
        let resp = self
            .send_with_failover(|client, endpoint| {
                let url = format!("{}/txs/{}", endpoint.base_url, tx_hash);
                client.get(url)
            })
            .await?;

        match resp.status().as_u16() {
            200 => {
                let receipt: TransactionReceipt = resp
                    .json()
                    .await
                    .map_err(|e| ChainHttpError::Deserialize(e.to_string()))?;
                if receipt.hash != tx_hash {
                    return Err(ChainHttpError::Deserialize(
                        "transaction receipt hash mismatch".into(),
                    ));
                }
                Ok(Some(receipt))
            }
            404 => Ok(None),
            status => {
                let body = resp.text().await.unwrap_or_default();
                Err(ChainHttpError::Api { status, body })
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cardano::test_chain::{FakeChain, Reply, SHORT_LIMITS};
    use crate::db::Database;
    use crate::network_profile::ChainProviderProfile;

    #[test]
    fn empty_endpoints_is_error() {
        let result = ChainHttpClient::new(Vec::new());
        assert!(matches!(result.unwrap_err(), ChainHttpError::NoProviders));
    }

    #[test]
    fn invalid_endpoint_url_is_error() {
        let result = ChainHttpClient::with_endpoint("ftp://chain.example".into(), None);
        assert!(matches!(
            result.unwrap_err(),
            ChainHttpError::InvalidEndpoint(_)
        ));
    }

    #[test]
    fn valid_keyless_client_creation() {
        let client = ChainHttpClient::with_endpoint("https://chain.example/".into(), None).unwrap();
        assert_eq!(
            client.endpoints(),
            &[ChainEndpoint::keyless("https://chain.example")]
        );
    }

    #[test]
    fn production_client_uses_approved_connect_and_request_limits() {
        assert_eq!(
            RequestLimits::PRODUCTION,
            RequestLimits {
                connect: Duration::from_secs(10),
                total: Duration::from_secs(30),
            }
        );
        let client = ChainHttpClient::with_endpoint("https://chain.example".into(), None).unwrap();
        assert_eq!(client.request_limits(), RequestLimits::PRODUCTION);
    }

    #[tokio::test]
    async fn keyless_request_carries_no_key_header() {
        let chain = FakeChain::start(|_, _, _| Reply::Json(200, r#"{"slot": 42}"#.into())).await;
        let client = ChainHttpClient::with_limits(
            vec![ChainEndpoint::keyless(chain.base_url())],
            SHORT_LIMITS,
        )
        .unwrap();

        let slot = client.get_tip_slot().await.unwrap();
        assert_eq!(slot, 42);
        let headers = chain.headers();
        assert_eq!(headers.len(), 1);
        for (name, _) in &headers[0] {
            let lower = name.to_ascii_lowercase();
            assert!(
                !matches!(
                    lower.as_str(),
                    "project_id" | "authorization" | "x-api-key" | "api-key"
                ),
                "unexpected auth/key header sent on keyless request: {name}"
            );
        }
    }

    #[tokio::test]
    async fn keyed_override_sends_project_id_header() {
        let chain = FakeChain::start(|_, _, _| Reply::Json(200, r#"{"slot": 99}"#.into())).await;
        let client = ChainHttpClient::with_limits(
            vec![ChainEndpoint::new(
                chain.base_url(),
                Some("override-key-123".into()),
            )],
            SHORT_LIMITS,
        )
        .unwrap();

        let slot = client.get_tip_slot().await.unwrap();
        assert_eq!(slot, 99);
        let headers = chain.headers();
        assert_eq!(headers.len(), 1);
        assert!(
            headers[0]
                .iter()
                .any(|(k, v)| k.eq_ignore_ascii_case("project_id") && v == "override-key-123"),
            "expected project_id header, got {:?}",
            headers[0]
        );
    }

    #[tokio::test]
    async fn failover_from_503_to_second_provider() {
        let primary = FakeChain::start(|_, _, _| {
            Reply::Json(503, r#"{"error":"service unavailable"}"#.into())
        })
        .await;
        let secondary =
            FakeChain::start(|_, _, _| Reply::Json(200, r#"{"slot": 12345}"#.into())).await;
        let client = ChainHttpClient::with_limits(
            vec![
                ChainEndpoint::keyless(primary.base_url()),
                ChainEndpoint::keyless(secondary.base_url()),
            ],
            SHORT_LIMITS,
        )
        .unwrap();

        let slot = client.get_tip_slot().await.unwrap();
        assert_eq!(slot, 12345);
        assert_eq!(primary.requests(), vec!["GET /blocks/latest"]);
        assert_eq!(secondary.requests(), vec!["GET /blocks/latest"]);
    }

    #[tokio::test]
    async fn failover_from_429_timeout_and_connect_error() {
        let rate_limited =
            FakeChain::start(|_, _, _| Reply::Json(429, r#"{"error":"rate limited"}"#.into()))
                .await;
        let stalled = FakeChain::start(|_, _, _| Reply::Stall).await;
        let healthy = FakeChain::start(|_, _, _| Reply::Json(200, r#"{"slot": 777}"#.into())).await;

        let limits = RequestLimits {
            connect: Duration::from_secs(1),
            total: Duration::from_millis(150),
        };
        let client = ChainHttpClient::with_limits(
            vec![
                ChainEndpoint::keyless("http://127.0.0.1:1"),
                ChainEndpoint::keyless(rate_limited.base_url()),
                ChainEndpoint::keyless(stalled.base_url()),
                ChainEndpoint::keyless(healthy.base_url()),
            ],
            limits,
        )
        .unwrap();

        let slot = client.get_tip_slot().await.unwrap();
        assert_eq!(slot, 777);
        assert_eq!(rate_limited.requests(), vec!["GET /blocks/latest"]);
        assert_eq!(stalled.requests(), vec!["GET /blocks/latest"]);
        assert_eq!(healthy.requests(), vec!["GET /blocks/latest"]);
    }

    #[tokio::test]
    async fn does_not_failover_on_404() {
        let primary =
            FakeChain::start(|_, _, _| Reply::Json(404, r#"{"status_code":404}"#.into())).await;
        let secondary = FakeChain::start(|_, _, _| {
            Reply::Json(
                200,
                r#"{"hash":"aa","slot":1,"valid_contract":true}"#.into(),
            )
        })
        .await;
        let client = ChainHttpClient::with_limits(
            vec![
                ChainEndpoint::keyless(primary.base_url()),
                ChainEndpoint::keyless(secondary.base_url()),
            ],
            SHORT_LIMITS,
        )
        .unwrap();

        let receipt = client
            .get_transaction_receipt(&"a".repeat(64))
            .await
            .unwrap();
        assert!(receipt.is_none());
        assert_eq!(primary.requests().len(), 1);
        assert!(secondary.requests().is_empty());
    }

    #[test]
    fn resolve_endpoints_precedence() {
        let db = Database::open_in_memory().unwrap();
        db.run_migrations().unwrap();
        let mut profile = crate::network_profile::embedded_preprod().unwrap().clone();
        profile.chain_providers = vec![
            ChainProviderProfile {
                base_url: "https://node-a.example".into(),
                kind: ChainProviderKind::CardanoHttp,
            },
            ChainProviderProfile {
                base_url: "https://node-b.example".into(),
                kind: ChainProviderKind::CardanoHttp,
            },
        ];

        // 1. Profile providers used keyless in order when no override is set.
        assert_eq!(
            resolve_endpoints_with(Some(db.conn()), Some(&profile), None, None),
            vec![
                ChainEndpoint::keyless("https://node-a.example"),
                ChainEndpoint::keyless("https://node-b.example"),
            ]
        );

        // 2. Env override replaces profile list and carries optional env key.
        assert_eq!(
            resolve_endpoints_with(
                Some(db.conn()),
                Some(&profile),
                Some("https://env.example/".into()),
                Some("env-key".into()),
            ),
            vec![ChainEndpoint::new(
                "https://env.example",
                Some("env-key".into())
            )]
        );

        // 3. Device setting overrides env var; device API key overrides env API key.
        SettingsStore::set(
            db.conn(),
            CARDANO_CHAIN_ENDPOINT,
            "https://device.example".to_string(),
        )
        .unwrap();
        assert_eq!(
            resolve_endpoints_with(
                Some(db.conn()),
                Some(&profile),
                Some("https://env.example".into()),
                Some("env-key".into()),
            ),
            vec![ChainEndpoint::new(
                "https://device.example",
                Some("env-key".into())
            )]
        );
        SettingsStore::set(db.conn(), CARDANO_CHAIN_API_KEY, "device-key".to_string()).unwrap();
        assert_eq!(
            resolve_endpoints_with(
                Some(db.conn()),
                Some(&profile),
                Some("https://env.example".into()),
                Some("env-key".into()),
            ),
            vec![ChainEndpoint::new(
                "https://device.example",
                Some("device-key".into())
            )]
        );
    }

    #[tokio::test]
    async fn total_request_limit_applies_to_submit_and_query() {
        let chain = FakeChain::start(|_, _, _| Reply::Stall).await;
        let limits = RequestLimits {
            connect: Duration::from_secs(2),
            total: Duration::from_millis(200),
        };
        let client = chain.client(limits);
        assert_eq!(client.request_limits(), limits);
        let started = std::time::Instant::now();
        let submit = client.submit_tx(&[0x84]).await.unwrap_err();
        assert!(
            matches!(&submit, ChainHttpError::Http(error) if error.is_timeout()),
            "{submit}"
        );
        let query = client
            .get_transaction_receipt(&"a".repeat(64))
            .await
            .unwrap_err();
        assert!(
            matches!(&query, ChainHttpError::Http(error) if error.is_timeout()),
            "{query}"
        );
        assert!(started.elapsed() < Duration::from_secs(5));
        assert_eq!(
            chain.requests(),
            vec![
                "POST /tx/submit".to_string(),
                format!("GET /txs/{}", "a".repeat(64))
            ]
        );
    }

    #[tokio::test]
    async fn policy_asset_scan_stops_at_its_page_limit() {
        let page = serde_json::to_string(
            &(0..100)
                .map(|index| {
                    serde_json::json!({
                        "asset": format!("policy{index:02}"),
                        "quantity": "1"
                    })
                })
                .collect::<Vec<_>>(),
        )
        .unwrap();
        let chain = FakeChain::start(move |method, path, _| {
            assert_eq!(method, "GET");
            assert!(path.starts_with("/assets/policy/policy?count=100&page="));
            Reply::Json(200, page.clone())
        })
        .await;
        let client = chain.client(SHORT_LIMITS);

        let error = client
            .list_policy_assets_with_page_limit("policy", 2)
            .await
            .unwrap_err();

        assert!(matches!(
            error,
            ChainHttpError::PaginationLimit {
                endpoint: "policy assets",
                max_pages: 2
            }
        ));
        assert_eq!(chain.requests().len(), 2);
    }
}
