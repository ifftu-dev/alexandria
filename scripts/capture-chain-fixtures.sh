#!/usr/bin/env bash
# Record what the chain provider answers for known preprod objects.
#
# Calls each live route the chain client uses once and writes one JSON
# fixture per route under src-tauri/tests/fixtures/chain/. It also records two
# script-evaluation cases (a confirmed anchor-sponsor spend and a confirmed
# completion mint): the transaction bytes, the resolved inputs, the units the
# transaction itself declares, and what the provider's evaluator returns when
# the inputs are supplied as the additional UTxO set.
#
# Read-only: never calls /tx/submit, builds nothing, uses no wallet key.
# The fixtures are public chain data; any API key is never written.
#
#   ALEXANDRIA_CHAIN_ENDPOINT=https://... scripts/capture-chain-fixtures.sh
#
# Environment:
#   ALEXANDRIA_CHAIN_ENDPOINT  required: Cardano HTTP chain endpoint base URL
#   ALEXANDRIA_CHAIN_API_KEY   optional: sent as project_id header when set
#   SPONSOR_ADDRESS        default: anchor_sponsor.address in the preprod profile
#   ANCHOR_TX, MINT_TX     confirmed sponsor-spend / completion-mint tx hashes
#   POLICY_ID, ASSET_UNIT  completion policy id (script_refs.rs) and one minted unit
#   REGISTRY_LABEL         relay-registry metadata label (p2p/relay_registry.rs)

set -euo pipefail

: "${ALEXANDRIA_CHAIN_ENDPOINT:?set ALEXANDRIA_CHAIN_ENDPOINT}"
BASE_URL="${ALEXANDRIA_CHAIN_ENDPOINT%/}"

ROOT="$(cd "$(dirname "$0")/.." && pwd)"
OUT="$ROOT/src-tauri/tests/fixtures/chain"
PROFILE="$ROOT/src-tauri/resources/networks/preprod.json"

SPONSOR_ADDRESS="${SPONSOR_ADDRESS:-$(jq -r '.anchor_sponsor.address' "$PROFILE")}"
ANCHOR_TX="${ANCHOR_TX:-762ad4e6068dccb07a7467597db138e344205b230a60f3dfedc1f31ca37ea141}"
MINT_TX="${MINT_TX:-c943e10421f08bb8af5b8f48aa51cc4cdc63d704e95ebf5511375fcba2783b83}"
POLICY_ID="${POLICY_ID:-6380450179a6933acdf76213732f8626e1486b9ed5cc7fe7f46c98e0}"
ASSET_UNIT="${ASSET_UNIT:-6380450179a6933acdf76213732f8626e1486b9ed5cc7fe7f46c98e088bd4aa8b651f442efb7566ed41ced051a9eb657190057ef9d9a86a929e72ced}"
REGISTRY_LABEL="${REGISTRY_LABEL:-1699}"

mkdir -p "$OUT/evaluate-anchor" "$OUT/evaluate-mint"
TMP="$(mktemp -d)"
trap 'rm -rf "$TMP"' EXIT

# curl reads the optional header from stdin so the key never appears in `ps`.
call() { # call <curl args...>; prints the HTTP status, writes the body to $TMP/body
  if [ -n "${ALEXANDRIA_CHAIN_API_KEY:-}" ]; then
    printf 'header = "project_id: %s"\n' "$ALEXANDRIA_CHAIN_API_KEY" |
      curl -sS -K - -o "$TMP/body" -w '%{http_code}' "$@"
  else
    curl -sS -o "$TMP/body" -w '%{http_code}' "$@"
  fi
}

# get <path> <outfile>: save a 200 response pretty-printed, fail otherwise.
get() {
  local status
  status="$(call "$BASE_URL$1")"
  if [ "$status" != 200 ]; then
    echo "GET $1 answered $status" >&2
    exit 1
  fi
  jq . "$TMP/body" >"$2"
  echo "ok  GET $1"
}

# fetch <path>: print a 200 body compactly, fail otherwise.
fetch() {
  local status
  status="$(call "$BASE_URL$1")"
  if [ "$status" != 200 ]; then
    echo "GET $1 answered $status" >&2
    exit 1
  fi
  jq -c . "$TMP/body"
}

# The client's live routes, one call each. Paged lists keep the first page.
get "/addresses/$SPONSOR_ADDRESS/utxos?count=10&page=1" "$OUT/addresses-utxos.json"
get "/epochs/latest/parameters" "$OUT/epochs-latest-parameters.json"
get "/blocks/latest" "$OUT/blocks-latest.json"
get "/metadata/txs/labels/$REGISTRY_LABEL?order=desc&count=5" "$OUT/metadata-label-$REGISTRY_LABEL.json"
get "/assets/policy/$POLICY_ID?count=10&page=1" "$OUT/assets-policy.json"
get "/assets/$ASSET_UNIT/history?order=asc" "$OUT/asset-history.json"
get "/assets/$ASSET_UNIT/txs" "$OUT/asset-txs.json"

REGISTRY_TX="$(jq -r '.[0].tx_hash' "$OUT/metadata-label-$REGISTRY_LABEL.json")"
for pair in "anchor:$ANCHOR_TX" "mint:$MINT_TX"; do
  name="${pair%%:*}"
  hash="${pair#*:}"
  get "/txs/$hash" "$OUT/tx-$name.json"
  get "/txs/$hash/cbor" "$OUT/tx-$name-cbor.json"
  get "/txs/$hash/utxos" "$OUT/tx-$name-utxos.json"
done
get "/txs/$REGISTRY_TX/utxos" "$OUT/tx-registry-utxos.json"

# Evaluation cases. Resolved inputs (spend, reference and collateral) come
# from the transactions that created them; a reference input's script is
# attached so the evaluator can run it.
resolve_inputs() { # resolve_inputs <tx hash> <outfile>
  local utxos="$TMP/tx-utxos.json" entries="$TMP/entries.ndjson"
  fetch "/txs/$1/utxos" >"$utxos"
  : >"$entries"
  jq -c '.inputs[] | {tx_hash, output_index}' "$utxos" | while read -r ref; do
    prev="$(jq -r .tx_hash <<<"$ref")"
    idx="$(jq -r .output_index <<<"$ref")"
    out="$(fetch "/txs/$prev/utxos" | jq -c --argjson i "$idx" --arg h "$prev" \
      '.outputs[] | select(.output_index == $i) |
       {tx_hash: $h, output_index, address, amount, data_hash, inline_datum, reference_script_hash}')"
    script_hash="$(jq -r '.reference_script_hash // empty' <<<"$out")"
    if [ -n "$script_hash" ]; then
      kind="$(fetch "/scripts/$script_hash" | jq -r .type)"
      cbor="$(fetch "/scripts/$script_hash/cbor" | jq -r .cbor)"
      out="$(jq -c --arg t "$kind" --arg c "$cbor" '. + {reference_script: {type: $t, cbor: $c}}' <<<"$out")"
    else
      out="$(jq -c '. + {reference_script: null}' <<<"$out")"
    fi
    echo "$out" >>"$entries"
  done
  jq -s . "$entries" >"$2"
}

# Ogmios additional-UTxO shape: [[{txId, index}, {address, value, ...}], ...]
additional_utxo_set() { # additional_utxo_set <resolved-inputs file>
  jq -c '[.[] | [
    {txId: .tx_hash, index: .output_index},
    ({address,
      value: {
        coins: (.amount[] | select(.unit == "lovelace") | .quantity | tonumber)
      }
      + (([.amount[] | select(.unit != "lovelace") |
          {key: (.unit[0:56] + (if (.unit | length) > 56 then "." + .unit[56:] else "" end)),
           value: (.quantity | tonumber)}] | from_entries) as $a |
         if ($a | length) > 0 then {assets: $a} else {} end)}
     + (if .inline_datum then {datum: .inline_datum}
        elif .data_hash then {datumHash: .data_hash} else {} end)
     + (if .reference_script then
          {script: {("plutus:" + (.reference_script.type | sub("plutusV"; "v"))): .reference_script.cbor}}
        else {} end))
  ]]' "$1"
}

evaluate_case() { # evaluate_case <dir name> <tx hash> <kind>
  local dir="$OUT/$1" hash="$2" kind="$3" cbor status
  resolve_inputs "$hash" "$dir/resolved-inputs.json"
  fetch "/txs/$hash/redeemers" |
    jq '[.[] | {purpose, tx_index, script_hash, unit_mem, unit_steps}]' >"$dir/declared-units.json"
  cbor="$(fetch "/txs/$hash/cbor" | jq -r .cbor)"
  jq -n --arg cbor "$cbor" --argjson set "$(additional_utxo_set "$dir/resolved-inputs.json")" \
    '{cbor: $cbor, additionalUtxoSet: $set}' >"$dir/request.json"
  # Read-only evaluation of an already-confirmed transaction.
  status="$(call -X POST -H 'Content-Type: application/json' \
    --data-binary @"$dir/request.json" "$BASE_URL/utils/txs/evaluate/utxos")"
  if jq -e . "$TMP/body" >/dev/null 2>&1; then
    jq . "$TMP/body" >"$dir/response.json"
  else
    cp "$TMP/body" "$dir/response.json"
  fi
  jq -n --arg tx "$hash" --arg kind "$kind" --argjson status "$status" \
    '{tx_hash: $tx, kind: $kind, evaluate_http_status: $status}' >"$dir/meta.json"
  echo "ok  POST /utils/txs/evaluate/utxos ($kind) -> $status"
}

evaluate_case evaluate-anchor "$ANCHOR_TX" sponsor-spend
evaluate_case evaluate-mint "$MINT_TX" completion-mint

echo "fixtures written to $OUT"
