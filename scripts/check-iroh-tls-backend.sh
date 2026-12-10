#!/usr/bin/env bash
# Fail if `tls-ring` is enabled on `iroh` anywhere in the workspace graph, or
# if `tls-aws-lc-rs` is missing.
#
# iroh's presets silently prefer `ring` whenever both TLS features are enabled,
# dropping hybrid key exchange (X25519MLKEM768) back to classical X25519. Any
# single manifest that omits `default-features = false` on `iroh` (or enables
# `ring` on `web-transport-iroh`) unifies `tls-ring` back on for every crate.
set -euo pipefail

ROOT="$(cd "$(dirname "$0")/.." && pwd)"
cd "$ROOT"

tree_output="$(cargo tree --locked -e features -i iroh "$@")"

if printf '%s\n' "$tree_output" | grep -q 'iroh feature "tls-ring"'; then
  echo 'ERROR: iroh has feature "tls-ring" enabled in the dependency graph.' >&2
  echo 'Set `default-features = false` and `"tls-aws-lc-rs"` on every iroh dependency.' >&2
  echo >&2
  printf '%s\n' "$tree_output" >&2
  exit 1
fi

if ! printf '%s\n' "$tree_output" | grep -q 'iroh feature "tls-aws-lc-rs"'; then
  echo 'ERROR: iroh does not have feature "tls-aws-lc-rs" enabled.' >&2
  echo >&2
  printf '%s\n' "$tree_output" >&2
  exit 1
fi

echo 'iroh TLS backend ok: tls-aws-lc-rs enabled, tls-ring absent'
