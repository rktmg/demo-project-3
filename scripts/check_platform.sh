#!/usr/bin/env bash
# Runs the automated checks on macOS (or Linux) and writes everything into check_report_<os>.txt.
# Usage:  scripts/check_platform.sh          (codec tests + app build + full workspace tests; takes a while)
#         scripts/check_platform.sh --quick  (codec and format tests only; about a minute)
# The script only runs cargo; it installs nothing and needs no network once the toolchain is installed.
set -u
cd "$(dirname "$0")/.."
OS="$(uname -s)"
OUT="check_report_${OS}.txt"
QUICK=0
[ "${1:-}" = "--quick" ] && QUICK=1
: > "$OUT"
log() { printf '%s\n' "$*" | tee -a "$OUT"; }
step() { # step "title" cmd...
  local title="$1"; shift
  log ""; log "=== $title"; log "\$ $*"
  "$@" >> "$OUT" 2>&1
  local rc=$?
  if [ $rc -eq 0 ]; then log "RESULT: OK  ($title)"; else log "RESULT: FAILED rc=$rc  ($title)"; fi
  return 0
}
log "yamaar platform check  $(date)"
log "os: $(uname -a)"
log "rustc: $(rustc --version 2>&1)"
log "cargo: $(cargo --version 2>&1)"
if [ "$OS" = "Darwin" ]; then log "macOS: $(sw_vers -productVersion 2>&1)  arch: $(uname -m)"; fi
step "build yamaar-app (release)" cargo build --release -p yamaar-app -p yamaar-plugin-worker
step "codec + format tests (release)" cargo test --release -p yamaar-media
step "asset decode tests (release)" cargo test --release -p yamaar-app --test decode_formats
if [ $QUICK -eq 0 ]; then
  step "whole workspace tests (release)" cargo test --release --workspace
  step "clippy -D warnings" cargo clippy --workspace --all-targets -- -D warnings
fi
step "audio devices" ./target/release/yamaar devices
log ""
log "=== summary: test result lines"
grep -E "^test result:" "$OUT" | sort | uniq -c | tee -a /dev/null | sed 's/^/  /' | tee -a "$OUT" >/dev/null
grep -cE "^test result: FAILED" "$OUT" | sed 's/^/failed test binaries: /' | tee -a "$OUT"
grep -E "RESULT:" "$OUT"
log ""
log "Send me the file $OUT (it is in the project folder). Also say what you saw/heard in the manual checklist."
