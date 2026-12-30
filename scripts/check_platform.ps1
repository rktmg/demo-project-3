# Windows version of check_platform.sh. Run from PowerShell in the project folder:
#   powershell -ExecutionPolicy Bypass -File scripts\check_platform.ps1          (everything)
#   powershell -ExecutionPolicy Bypass -File scripts\check_platform.ps1 -Quick   (codec and format tests only)
# NOTE: written without being able to run it (no Windows machine in the author's environment). If it fails to start, run the cargo
# commands by hand (see docs/CHECK_ON_MAC_AND_WINDOWS.md) and send the output.
param([switch]$Quick)
$ErrorActionPreference = "Continue"
Set-Location (Join-Path $PSScriptRoot "..")
$Out = "check_report_Windows.txt"
"" | Out-File $Out -Encoding utf8
function Log($m) { $m | Tee-Object -FilePath $Out -Append }
function Step($title, $cmd) {
  Log ""; Log "=== $title"; Log "`$ $cmd"
  & cmd /c "$cmd 2>&1" | Out-File $Out -Append -Encoding utf8
  if ($LASTEXITCODE -eq 0) { Log "RESULT: OK  ($title)" } else { Log "RESULT: FAILED rc=$LASTEXITCODE  ($title)" }
}
Log "yamaar platform check  $(Get-Date)"
Log "os: $([System.Environment]::OSVersion.VersionString)"
Log "rustc: $(rustc --version)"
Log "cargo: $(cargo --version)"
Step "build yamaar-app (release)" "cargo build --release -p yamaar-app -p yamaar-plugin-worker"
Step "codec + format tests (release)" "cargo test --release -p yamaar-media"
Step "asset decode tests (release)" "cargo test --release -p yamaar-app --test decode_formats"
if (-not $Quick) {
  Step "whole workspace tests (release)" "cargo test --release --workspace"
  Step "clippy -D warnings" "cargo clippy --workspace --all-targets -- -D warnings"
}
Step "audio devices" "target\release\yamaar.exe devices"
Log ""
Log "=== summary"
Select-String -Path $Out -Pattern "^test result:" | ForEach-Object { $_.Line } | Group-Object | ForEach-Object { "  $($_.Count) x $($_.Name)" } | Tee-Object -FilePath $Out -Append
Select-String -Path $Out -Pattern "RESULT:" | ForEach-Object { $_.Line }
Log "Send me the file $Out (project folder) and what you saw/heard in the manual checklist."
