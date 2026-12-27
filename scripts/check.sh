#!/usr/bin/env bash
# Local mirror of CI's "Lint & Test" + "Security Audit" jobs, plus the
# release workflow regression tests from "Release Readiness" — run before
# pushing to catch what CI would catch.
#
#   ./scripts/check.sh          # everything
#   ./scripts/check.sh --fast   # skip the Rust test suite (slowest step)
#
# One intentional divergence: CI lints/tests with the
# `tutoring-video-static` feature, which needs a static ffmpeg that does
# not build on macOS dev machines. Locally we use the default (dev)
# feature set — same code minus the static-ffmpeg linkage. Anything that
# only breaks under the static feature will still surface in CI.

set -uo pipefail

ROOT="$(cd "$(dirname "$0")/.." && pwd)"
FAST=0
[[ "${1:-}" == "--fast" ]] && FAST=1

failures=()

step() {
  local name="$1"
  shift
  echo
  echo "──────────────────────────────────────────────"
  echo "▶ ${name}"
  echo "──────────────────────────────────────────────"
  if "$@"; then
    echo "✔ ${name}"
  else
    echo "✘ ${name}"
    failures+=("${name}")
  fi
}

cd "$ROOT"
step "cargo fmt --check" cargo fmt --all -- --check
step "iroh TLS backend (no tls-ring)" ./scripts/check-iroh-tls-backend.sh
step "cargo clippy -D warnings" cargo clippy --workspace --all-targets -- -D warnings
if [[ $FAST -eq 0 ]]; then
  step "cargo test" cargo test --workspace
fi

cd "$ROOT"
step "tauri command guard" node scripts/check-tauri-commands.mjs
step "tauri command guard regressions" node --test scripts/check-tauri-commands.test.mjs
step "i18n catalog parity" node scripts/i18n/check-parity.mjs
step "i18n no-raw-text" node scripts/i18n/check-no-raw-text.mjs
step "vue-tsc type-check" npx vue-tsc -b --noEmit
# `npm run build` and not just vue-tsc: the i18n catalogs are precompiled to
# render functions by unplugin-vue-i18n at BUILD time, so a message with an
# unescaped `{` — which vue-i18n reads as an interpolation placeholder — passes
# the type-check, the tests and the parity guard, then fails the release build.
# That is exactly how one slipped through.
step "frontend build" npm run build
step "frontend tests (vitest)" npm test
# From CI's "Release Readiness" job: the release and CI helper scripts' tests.
step "release workflow regression tests" python3 -m unittest discover -s scripts -p 'test_*.py'

if command -v cargo-audit >/dev/null 2>&1; then
  step "cargo audit" python3 scripts/audit-cargo.py
else
  echo
  echo "✘ cargo audit (cargo-audit is not installed)"
  echo "  Install with: cargo install cargo-audit"
  failures+=("cargo audit (tool missing)")
fi

echo
if [[ ${#failures[@]} -eq 0 ]]; then
  echo "All checks passed."
else
  echo "FAILED: ${failures[*]}"
  exit 1
fi
