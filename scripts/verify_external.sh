#!/usr/bin/env bash
# Campaign 11.1: one command that gathers the evidence Campaign 11 could not produce (macOS, Linux, other Unix).
#   scripts/verify_external.sh [--quick] [--out DIR]
# --quick : fmt, build and the targeted S-5 / S-6 / Beat Station tests only (about 5-10 minutes, no full suite).
# Everything is written to DIR (default evidence-<os>-<arch>) with a MANIFEST.txt of SHA-256 sums. Nothing is installed or edited.
# Exit status: 0 only when every step passed. A step that did not run is reported as SKIPPED, never as passed.
set -u
cd "$(dirname "$0")/.."
QUICK=0; OUT=""
while [ $# -gt 0 ]; do case "$1" in --quick) QUICK=1;; --out) OUT="$2"; shift;; *) echo "unknown option $1"; exit 2;; esac; shift; done
OS="$(uname -s)"; ARCH="$(uname -m)"
[ -n "$OUT" ] || OUT="evidence-${OS}-${ARCH}"
mkdir -p "$OUT"
SUMMARY="$OUT/SUMMARY.md"; FAILS=0
sha() { if command -v sha256sum >/dev/null; then sha256sum "$@"; else shasum -a 256 "$@"; fi; }
{
  echo "# External verification: $OS $ARCH"; echo; echo '```'
  echo "date: $(date -u +%FT%TZ)"; uname -a; rustc -Vv; cargo -V
  [ "$OS" = Darwin ] && sw_vers
  echo '```'; echo; echo "| step | result | log |"; echo "|---|---|---|"
} > "$SUMMARY"
step() { # step <id> <title> <cmd...>
  local id="$1" title="$2"; shift 2
  local log="$OUT/$id.log"
  echo "== $title: $*"
  "$@" > "$log" 2>&1; local rc=$?
  if [ $rc -eq 0 ]; then echo "| $title | PASS | $id.log |" >> "$SUMMARY"; else echo "| $title | **FAIL (exit $rc)** | $id.log |" >> "$SUMMARY"; FAILS=$((FAILS+1)); fi
}
skip() { echo "| $1 | SKIPPED: $2 | - |" >> "$SUMMARY"; }

step 01-fmt        "cargo fmt --check"                    cargo fmt --all -- --check
step 02-build      "native release build (workspace)"     cargo build --release --workspace
# S-6 audit runs everywhere (it reads source text); S-5 needs unix; the macOS-only test is compiled only on macOS.
step 03-s6-audit   "S-6 source audit (win32.rs text)"     cargo test --release -p yamaar-window --test win32_reentrancy_audit
if [ "$OS" != "MINGW" ] && [ "$(uname -s | cut -c1-5)" != "MINGW" ]; then
  step 04-s5-shm   "S-5 shared-memory protection tests"  cargo test --release -p yamaar-shm
else skip "S-5 shared-memory tests" "not a Unix shell"; fi
step 05-beatstation "Beat Station scroll / chip tests"    cargo test --release -p yamaar-gui-tests --test studioapp beat_station
step 06-render     "Beat Station pixel tests"             cargo test --release -p yamaar-gui-tests --test beatstation
if [ $QUICK -eq 0 ]; then
  step 07-clippy   "clippy -D warnings"                   cargo clippy --workspace --all-targets -- -D warnings
  step 08-tests    "full workspace tests"                 cargo test --release --workspace --no-fail-fast
  step 09-report   "platform_report (ladder)"             cargo run --release -p yamaar-tests --example platform_report -- "$OUT/platform_report"
else
  skip "clippy / full suite / platform_report" "--quick"
fi
if [ "$OS" = Darwin ]; then
  if grep -q "macos_block_is_fixed_size" "$OUT/04-s5-shm.log" 2>/dev/null && grep -q "macos_block_is_fixed_size.* ok" "$OUT/04-s5-shm.log"; then
    echo "| **S-5 on a real Mac** (shm_open size fixed, runtime self-test) | PASS | 04-s5-shm.log |" >> "$SUMMARY"
  else
    echo "| **S-5 on a real Mac** | **NOT CONFIRMED** (test missing or failed: it means shrink was not refused, see 04-s5-shm.log) | 04-s5-shm.log |" >> "$SUMMARY"; FAILS=$((FAILS+1))
  fi
fi
echo >> "$SUMMARY"; echo "Failed steps: $FAILS" >> "$SUMMARY"
( cd "$OUT" && sha $(ls | grep -v MANIFEST.txt) > MANIFEST.txt )
cat "$SUMMARY"
exit $([ $FAILS -eq 0 ] && echo 0 || echo 1)
