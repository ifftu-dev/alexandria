//! Reader for the on-chain relay registry (metadata label
//! [`REGISTRY_LABEL`]). The governance key publishes a metadata-only tx
//! listing the relay PeerIds authorized to issue username receipts; this
//! module fetches the latest such tx via the ledger, verifies it was
//! authored by the pinned governance address, and feeds the result into
//! [`relay_registry::set_onchain_issuers`].
//!
//! Trust model: a label-[`REGISTRY_LABEL`] tx counts only if one of its
//! *inputs* is spent from the network profile's governance anchor — only the gov key can do
//! that, so a relay cannot publish a registry that names itself. Genesis
//! issuers stay trusted regardless (see [`relay_registry`]), so naming
//! keeps working when the chain is unreachable or the registry is empty.
//!
//! Publishing is intentionally NOT in the app: the gov key lives outside
//! the client and updates are issued with `cardano-cli`. This module is
//! read-only.

use libp2p::PeerId;

use super::ledger::Ledger;
use crate::p2p::relay_registry::{self, REGISTRY_LABEL};

/// Metadata payload shape under the label: `{ "v": 1, "seq": N,
/// "r": [ "<peer_id>", … ] }`. Returns `(seq, peer_ids)`.
///
/// Integers may arrive from the chain API as JSON numbers or strings
/// (metadata encodings differ); both are accepted.
pub fn parse_registry_metadata(json: &serde_json::Value) -> Option<(u64, Vec<String>)> {
    let seq = json.get("seq").and_then(|s| {
        s.as_u64()
            .or_else(|| s.as_str().and_then(|t| t.parse().ok()))
    })?;
    let relays = json.get("r")?.as_array()?;
    let peer_ids: Vec<String> = relays
        .iter()
        .filter_map(|v| v.as_str())
        // Only keep well-formed PeerIds — a malformed entry can never
        // match a real relay anyway, dropping it keeps the set clean.
        .filter(|s| s.parse::<PeerId>().is_ok())
        .map(|s| s.to_string())
        .collect();
    Some((seq, peer_ids))
}

/// Fetch the authoritative issuer set from chain. Returns the
/// `(seq, peer_ids)` of the highest-seq registry tx that was authored by
/// the configured governance anchor, or `None` when governance is disabled,
/// none exists, or the chain is unreachable.
pub async fn fetch_authorized_issuers<L: Ledger>(ledger: &L) -> Option<(u64, Vec<String>)> {
    let governance_anchor = relay_registry::governance_anchor_address()?;
    fetch_authorized_issuers_for(ledger, governance_anchor).await
}

/// Same as [`fetch_authorized_issuers`], parameterized over the trusted
/// governance anchor address so tests can exercise provenance verification
/// without mutating the network profile.
pub(crate) async fn fetch_authorized_issuers_for<L: Ledger>(
    ledger: &L,
    governance_anchor: &str,
) -> Option<(u64, Vec<String>)> {
    let txs = ledger.latest_tx_by_label(REGISTRY_LABEL).await.ok()?;

    let mut best: Option<(u64, Vec<String>)> = None;
    for tx in txs {
        let Some((seq, peer_ids)) = parse_registry_metadata(&tx.json_metadata) else {
            continue;
        };
        // Skip work if it can't beat what we already have.
        if best.as_ref().is_some_and(|(s, _)| seq <= *s) {
            continue;
        }
        // Provenance: a non-collateral input must come from the gov
        // address. Only the gov key can spend the gov UTxO, so this
        // proves authorship without trusting the metadata itself.
        let Ok(Some(utxos)) = ledger.tx_outputs(&tx.tx_hash).await else {
            continue;
        };
        let authored_by_gov = utxos
            .inputs
            .iter()
            .any(|i| !i.collateral && i.address == governance_anchor);
        if !authored_by_gov {
            continue;
        }
        best = Some((seq, peer_ids));
    }
    best
}

/// Fetch the registry from chain and, on success, install it as the
/// on-chain issuer set. Returns the installed `(seq, peer_ids)` so the
/// caller can cache it (last-known-good). A failed/empty fetch leaves
/// the current set untouched — genesis issuers always remain trusted.
pub async fn refresh_from_chain<L: Ledger>(ledger: &L) -> Option<(u64, Vec<String>)> {
    let (seq, issuers) = fetch_authorized_issuers(ledger).await?;
    relay_registry::set_onchain_issuers(issuers.clone());
    Some((seq, issuers))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn valid_peer() -> String {
        libp2p::identity::Keypair::generate_ed25519()
            .public()
            .to_peer_id()
            .to_string()
    }

    #[test]
    fn parses_seq_and_relays() {
        let a = valid_peer();
        let b = valid_peer();
        let md = json!({ "v": 1, "seq": 7, "r": [a, b] });
        let (seq, relays) = parse_registry_metadata(&md).expect("parses");
        assert_eq!(seq, 7);
        assert_eq!(relays.len(), 2);
    }

    #[test]
    fn accepts_stringified_seq() {
        let md = json!({ "v": 1, "seq": "42", "r": [valid_peer()] });
        assert_eq!(parse_registry_metadata(&md).unwrap().0, 42);
    }

    #[test]
    fn drops_malformed_peer_ids() {
        let good = valid_peer();
        let md = json!({ "v": 1, "seq": 1, "r": [good, "not-a-peer-id", ""] });
        let (_, relays) = parse_registry_metadata(&md).unwrap();
        assert_eq!(relays.len(), 1);
    }

    #[test]
    fn missing_fields_yield_none() {
        assert!(parse_registry_metadata(&json!({ "v": 1, "r": [] })).is_none()); // no seq
        assert!(parse_registry_metadata(&json!({ "v": 1, "seq": 1 })).is_none());
        // no r
    }

    #[tokio::test]
    async fn fetch_selects_highest_seq_authored_by_governance_via_fake_ledger() {
        use crate::cardano::fake_ledger::FakeLedger;
        use crate::cardano::ledger::{LabelMetadataTx, TxInput, TxUtxos};

        let gov_addr = "addr_test1_governance_anchor";
        let attacker_addr = "addr_test1_attacker";
        let peer_v1 = valid_peer();
        let peer_v2 = valid_peer();
        let peer_spoof = valid_peer();

        let ledger = FakeLedger::at_tip(100);
        ledger.set_label_metadata(
            REGISTRY_LABEL,
            vec![
                // Spoofed higher seq from attacker (must be rejected).
                LabelMetadataTx {
                    tx_hash: "ff".repeat(32),
                    json_metadata: json!({ "v": 1, "seq": 99, "r": [peer_spoof] }),
                },
                // Collateral-only input from governance (must be rejected).
                LabelMetadataTx {
                    tx_hash: "ee".repeat(32),
                    json_metadata: json!({ "v": 1, "seq": 50, "r": [peer_spoof] }),
                },
                // Legitimate seq 2.
                LabelMetadataTx {
                    tx_hash: "02".repeat(32),
                    json_metadata: json!({ "v": 1, "seq": 2, "r": [peer_v2.clone()] }),
                },
                // Older legitimate seq 1.
                LabelMetadataTx {
                    tx_hash: "01".repeat(32),
                    json_metadata: json!({ "v": 1, "seq": 1, "r": [peer_v1] }),
                },
            ],
        );
        ledger.set_tx_outputs(
            &"ff".repeat(32),
            TxUtxos {
                inputs: vec![TxInput {
                    address: attacker_addr.into(),
                    collateral: false,
                }],
                outputs: vec![],
            },
        );
        ledger.set_tx_outputs(
            &"ee".repeat(32),
            TxUtxos {
                inputs: vec![TxInput {
                    address: gov_addr.into(),
                    collateral: true,
                }],
                outputs: vec![],
            },
        );
        ledger.set_tx_outputs(
            &"02".repeat(32),
            TxUtxos {
                inputs: vec![TxInput {
                    address: gov_addr.into(),
                    collateral: false,
                }],
                outputs: vec![],
            },
        );
        ledger.set_tx_outputs(
            &"01".repeat(32),
            TxUtxos {
                inputs: vec![TxInput {
                    address: gov_addr.into(),
                    collateral: false,
                }],
                outputs: vec![],
            },
        );

        let (seq, peers) = fetch_authorized_issuers_for(&ledger, gov_addr)
            .await
            .expect("legitimate governance registry found");
        assert_eq!(seq, 2);
        assert_eq!(peers, vec![peer_v2]);
    }
}
