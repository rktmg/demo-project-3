# Campaign 11.1: Windows evidence collection (PowerShell 5.1+ or 7). UNTESTED: no Windows machine was available to the author.
#   powershell -ExecutionPolicy Bypass -File scripts\verify_external.ps1 [-Quick] [-Out evidence-windows]
# Writes every log, SUMMARY.md and MANIFEST.txt (SHA-256) to the output folder. Exit code 0 only if every step passed.
param([switch]$Quick, [string]$Out = "")
Set-Location (Join-Path $PSScriptRoot "..")
$arch = $env:PROCESSOR_ARCHITECTURE
if ($Out -eq "") { $Out = "evidence-windows-$arch" }
New-Item -ItemType Directory -Force -Path $Out | Out-Null
$summary = Join-Path $Out "SUMMARY.md"
$script:fails = 0
"# External verification: Windows $arch`n`n``````" | Out-File $summary -Encoding utf8
"date: $((Get-Date).ToUniversalTime().ToString('s'))Z" | Out-File $summary -Append -Encoding utf8
[System.Environment]::OSVersion.VersionString | Out-File $summary -Append -Encoding utf8
(rustc -Vv) | Out-File $summary -Append -Encoding utf8
(cargo -V) | Out-File $summary -Append -Encoding utf8
"```````n`n| step | result | log |`n|---|---|---|" | Out-File $summary -Append -Encoding utf8
function Step($id, $title, $cmd) {
  $log = Join-Path $Out "$id.log"
  Write-Host "== $title : $cmd"
  cmd /c "$cmd > `"$log`" 2>&1"
  if ($LASTEXITCODE -eq 0) { "| $title | PASS | $id.log |" | Out-File $summary -Append -Encoding utf8 }
  else { "| $title | **FAIL (exit $LASTEXITCODE)** | $id.log |" | Out-File $summary -Append -Encoding utf8; $script:fails++ }
}
Step "01-fmt" "cargo fmt --check" "cargo fmt --all -- --check"
Step "02-build" "native release build (workspace)" "cargo build --release --workspace"
Step "03-s6-audit" "S-6 source audit (win32.rs text)" "cargo test --release -p yamaar-window --test win32_reentrancy_audit"
Step "05-beatstation" "Beat Station scroll / chip tests" "cargo test --release -p yamaar-gui-tests --test studioapp beat_station"
Step "06-render" "Beat Station pixel tests" "cargo test --release -p yamaar-gui-tests --test beatstation"
if (-not $Quick) {
  Step "07-clippy" "clippy -D warnings" "cargo clippy --workspace --all-targets -- -D warnings"
  Step "08-tests" "full workspace tests" "cargo test --release --workspace --no-fail-fast"
  Step "09-report" "platform_report (ladder)" "cargo run --release -p yamaar-tests --example platform_report -- `"$Out\platform_report`""
} else { "| clippy / full suite / platform_report | SKIPPED: -Quick | - |" | Out-File $summary -Append -Encoding utf8 }
"`nFailed steps: $script:fails" | Out-File $summary -Append -Encoding utf8
Get-ChildItem $Out -File | Where-Object { $_.Name -ne "MANIFEST.txt" } | ForEach-Object { "$((Get-FileHash $_.FullName -Algorithm SHA256).Hash.ToLower())  $($_.Name)" } | Out-File (Join-Path $Out "MANIFEST.txt") -Encoding ascii
Get-Content $summary
exit $(if ($script:fails -eq 0) { 0 } else { 1 })
