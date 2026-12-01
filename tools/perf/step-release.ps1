<#
.SYNOPSIS
  Heavy step 1: the release app and the release probe, then what the binary spends its bytes on.
  Run inside a slot: heavy.ps1 -Owner release -Step tools/perf/step-release.ps1 -Logs <dir>
  Environment: PERF_REPO (another tree, for example a lane's exported snapshot with this probe copied in),
  PERF_PROBE_FEATURES (chat for a tree with the chat lane's ThreadView), PERF_SKIP_APP=1 (probe only).

  The release profile is the workspace's (opt-level z, with per-package s overrides for gpui-pre and its
  layout crates, fat LTO, one codegen unit, panic abort) with one change made by environment only:
  CARGO_PROFILE_RELEASE_STRIP=false, so the linker writes a PDB for cargo-bloat. On MSVC the PDB is a separate
  file; the code and the .exe are the shipped ones (size within a few hundred bytes).
  Commands run from inside the repo so its .cargo/config.toml (rust-lld, incremental off) applies, as the
  README's build does.
#>
param(
  [string]$Repo = $(if ($env:PERF_REPO) { $env:PERF_REPO } else { (Resolve-Path "$PSScriptRoot/../..").Path }),
  [string]$Target = 'C:/dev/target-perf-research',
  [Parameter(Mandatory = $true)][string]$Logs,
  [int]$Jobs = 8,
  [string]$ProbeFeatures = $env:PERF_PROBE_FEATURES
)
$ErrorActionPreference = 'Continue'
New-Item -ItemType Directory -Force $Logs | Out-Null
$env:CARGO_TARGET_DIR = $Target
$env:CARGO_PROFILE_RELEASE_STRIP = 'false'
$env:PATH = "$env:USERPROFILE\.cargo\bin;$env:PATH"

function Timed([string]$label, [string]$dir, [string[]]$cargoArgs) {
  Push-Location $dir
  $sw = [Diagnostics.Stopwatch]::StartNew()
  & cargo @cargoArgs *> "$Logs/$label.log"
  $code = $LASTEXITCODE
  Pop-Location
  $line = "{0} exit={1} secs={2:N1} cmd=cargo {3}" -f $label, $code, $sw.Elapsed.TotalSeconds, ($cargoArgs -join ' ')
  Add-Content "$Logs/steps.txt" $line
  Write-Host $line
  return $code
}

$native = "$Repo/native"
$probe = "$Repo/tools/perf/probe"
Copy-Item "$native/Cargo.lock" "$probe/Cargo.lock" -Force

$c = 0
if (-not $env:PERF_SKIP_APP) { $c = Timed 'release-app' $native @('build', '-j', "$Jobs", '--release', '-p', 'sequence', '--timings') }
if ($c -eq 0 -and -not $env:PERF_SKIP_APP) {
  $exe = "$Target/release/sequence.exe"
  Add-Content "$Logs/steps.txt" ("release-app exe={0} bytes={1} sha256={2}" -f $exe, (Get-Item $exe).Length, (Get-FileHash -Algorithm SHA256 $exe).Hash.Substring(0, 12))
  Copy-Item $exe "$Logs/sequence-release.exe" -Force
}
$probeArgs = @('build', '-j', "$Jobs", '--release')
if ($ProbeFeatures) { $probeArgs += @('--features', $ProbeFeatures) }
$c2 = Timed 'release-probe' $probe $probeArgs
if ($c2 -eq 0) { Copy-Item "$Target/release/nova-probe.exe" "$Logs/nova-probe-release.exe" -Force }
if ($c -eq 0 -and -not $env:PERF_SKIP_APP) {
  Push-Location $native
  & cargo bloat --release -p sequence --crates -n 60 *> "$Logs/bloat-crates.txt"
  Add-Content "$Logs/steps.txt" "bloat-crates exit=$LASTEXITCODE"
  & cargo bloat --release -p sequence -n 80 *> "$Logs/bloat-fns.txt"
  Add-Content "$Logs/steps.txt" "bloat-fns exit=$LASTEXITCODE"
  Pop-Location
}
Get-ChildItem "$Target/cargo-timings" -Filter 'cargo-timing-*.html' -ErrorAction SilentlyContinue | Sort-Object LastWriteTime | Select-Object -Last 1 | Copy-Item -Destination "$Logs/timings-release-app.html" -Force
exit ([int]($c -ne 0 -or $c2 -ne 0))
