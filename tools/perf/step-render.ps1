<#
.SYNOPSIS
  Heavy step 3: the scene renderer in an optimised build without fat LTO (what a `[profile.render]` with
  `inherits = "release"`, `lto = false`, `codegen-units = 16` would give; set here by environment only), clean
  and after a one-line leaf edit, then the app's renderer and the probe's (one reused window, sharded) on every
  scene. In release GPUI uses its build-time shaders and no D3D debug layer (both are debug_assertions only).

  heavy.ps1 -Owner render -Step tools/perf/step-render.ps1 -Logs <dir>   with PERF_REPO=<exported tree>
  PERF_SHARDS: parallel probe processes (default 3).
#>
param(
  [string]$Repo = $env:PERF_REPO,
  [string]$Target = 'C:/dev/target-perf-research',
  [Parameter(Mandatory = $true)][string]$Logs,
  [int]$Jobs = 8
)
$ErrorActionPreference = 'Continue'
if (-not $Repo) { throw 'set PERF_REPO to an exported tree' }
New-Item -ItemType Directory -Force $Logs | Out-Null
$env:CARGO_TARGET_DIR = $Target
$env:CARGO_PROFILE_RELEASE_LTO = 'false'
$env:CARGO_PROFILE_RELEASE_CODEGEN_UNITS = '16'
$env:CARGO_PROFILE_RELEASE_STRIP = 'false'
$env:PATH = "$env:USERPROFILE\.cargo\bin;$env:PATH"
$env:SEQUENCE_DATA = "$Logs/data"
New-Item -ItemType Directory -Force "$Logs/data" | Out-Null
Set-Content -Encoding ascii "$Logs/data/ui-settings.json" '{"onboarded":true}'
$shards = if ($env:PERF_SHARDS) { [int]$env:PERF_SHARDS } else { 3 }
$native = "$Repo/native"
$probe = "$Repo/tools/perf/probe"
Copy-Item "$native/Cargo.lock" "$probe/Cargo.lock" -Force

function Note([string]$line) { Add-Content "$Logs/steps.txt" $line; Write-Host $line }
function Timed([string]$label, [string]$dir, [string[]]$cargoArgs) {
  Push-Location $dir
  $sw = [Diagnostics.Stopwatch]::StartNew()
  & cargo @cargoArgs *> "$Logs/$label.log"
  $code = $LASTEXITCODE
  Pop-Location
  Note ("{0} exit={1} secs={2:N1} cmd=cargo {3}" -f $label, $code, $sw.Elapsed.TotalSeconds, ($cargoArgs -join ' '))
  return $code
}
function Run([string]$label, [string]$exe, [string]$exeArgs) {
  $sw = [Diagnostics.Stopwatch]::StartNew()
  $p = Start-Process -FilePath $exe -ArgumentList $exeArgs -PassThru -Wait -NoNewWindow -RedirectStandardOutput "$Logs/$label.out" -RedirectStandardError "$Logs/$label.err"
  Note ("{0} exit={1} secs={2:N1} cmd={3} {4}" -f $label, $p.ExitCode, $sw.Elapsed.TotalSeconds, (Split-Path $exe -Leaf), $exeArgs)
}
function Edit([string]$file, [string]$from, [string]$to) {
  $text = [Text.Encoding]::UTF8.GetString([IO.File]::ReadAllBytes($file))
  if (-not $text.Contains($from)) { throw "edit anchor not found in $file" }
  [IO.File]::WriteAllBytes($file, [Text.Encoding]::UTF8.GetBytes($text.Replace($from, $to)))
}

$null = Timed 'render-build-clean' $native @('build', '-j', "$Jobs", '--release', '-p', 'sequence', '--features', 'shot', '--timings')
$null = Timed 'render-probe-build' $probe @('build', '-j', "$Jobs", '--release', '--features', 'shot')
$leaf = "$native/scenes/src/pages/chat.rs"
Edit $leaf '"What should we work on?"' '"What should we work on next?"'
$null = Timed 'render-build-leaf-edit' $native @('build', '-j', "$Jobs", '--release', '-p', 'sequence', '--features', 'shot')
Edit $leaf '"What should we work on next?"' '"What should we work on?"'
$null = Timed 'render-build-final' $native @('build', '-j', "$Jobs", '--release', '-p', 'sequence', '--features', 'shot')
$app = "$Target/release/sequence.exe"
$pr = "$Target/release/nova-probe.exe"
Copy-Item $app "$Logs/sequence-render-shot.exe" -Force
Copy-Item $pr "$Logs/nova-probe-render-shot.exe" -Force

Run 'render-app-all' $app "--scenes all --out $Logs/png/app-all"
Run 'render-probe-reuse-all' $pr "shots --scenes all --out $Logs/png/probe-reuse-all"
$sw = [Diagnostics.Stopwatch]::StartNew()
$ps = @()
for ($i = 0; $i -lt $shards; $i++) {
  $ps += Start-Process -FilePath $pr -ArgumentList "shots --scenes all --shard $i/$shards --out $Logs/png/probe-shards-all" -PassThru -NoNewWindow -RedirectStandardOutput "$Logs/render-shard-$i.out" -RedirectStandardError "$Logs/render-shard-$i.err"
}
$ps | ForEach-Object { $_.WaitForExit() }
Note ("render-probe-shards-all shards={0} exits={1} secs={2:N1}" -f $shards, (($ps | ForEach-Object { $_.ExitCode }) -join ','), $sw.Elapsed.TotalSeconds)
