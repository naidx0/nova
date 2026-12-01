<#
.SYNOPSIS
  Heavy step 2: the factory's debug loop. Clean test build, test run, the debug scene renderer, a one-line edit
  in a leaf (scenes) and in the root (kit) with incremental off (the repo's .cargo/config.toml) and on, then the
  scene renderer A/B: the app's renderer against the probe's (one reused window, one draw per later tile, PNG
  encoding on worker threads), single process and sharded.

  Runs on an exported tree, never on a lane's worktree, because the edits are real edits:
    git archive <sha> native assets | tar -x -C <tree>; copy .cargo/config.toml and tools/perf/probe into it.
  heavy.ps1 -Owner debug -Step tools/perf/step-debug.ps1 -Logs <dir>   with PERF_REPO=<tree>
  PERF_SCENES: the A/B scene subset (default below). PERF_SHARDS: parallel probe processes (default 3).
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
$env:PATH = "$env:USERPROFILE\.cargo\bin;$env:PATH"
$env:SEQUENCE_DATA = "$Logs/data"
New-Item -ItemType Directory -Force "$Logs/data" | Out-Null
Set-Content -Encoding ascii "$Logs/data/ui-settings.json" '{"onboarded":true}'
$subset = if ($env:PERF_SCENES) { $env:PERF_SCENES } else { '001,006,013,101,102,301,401,501,601,620' }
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
  Note ("{0} exit={1} secs={2:N1} incremental={3} cmd=cargo {4}" -f $label, $code, $sw.Elapsed.TotalSeconds, $env:CARGO_INCREMENTAL, ($cargoArgs -join ' '))
  return $code
}
function Run([string]$label, [string]$exe, [string]$exeArgs) {
  $sw = [Diagnostics.Stopwatch]::StartNew()
  $p = Start-Process -FilePath $exe -ArgumentList $exeArgs -PassThru -Wait -NoNewWindow -RedirectStandardOutput "$Logs/$label.out" -RedirectStandardError "$Logs/$label.err"
  Note ("{0} exit={1} secs={2:N1} cmd={3} {4}" -f $label, $p.ExitCode, $sw.Elapsed.TotalSeconds, (Split-Path $exe -Leaf), $exeArgs)
}
function Edit([string]$file, [string]$from, [string]$to) {
  $bytes = [IO.File]::ReadAllBytes($file)
  $text = [Text.Encoding]::UTF8.GetString($bytes)
  if (-not $text.Contains($from)) { throw "edit anchor not found in $file" }
  [IO.File]::WriteAllBytes($file, [Text.Encoding]::UTF8.GetBytes($text.Replace($from, $to)))
}
$leaf = "$native/scenes/src/pages/chat.rs"
$root = "$native/kit/src/theme.rs"
function EditRound([string]$tag) {
  Edit $leaf '"What should we work on?"' '"What should we work on next?"'
  $null = Timed "$tag-leaf-shot" $native @('build', '-j', "$Jobs", '-p', 'sequence', '--features', 'shot')
  $null = Timed "$tag-leaf-tests" $native @('test', '-j', "$Jobs", '--no-run')
  Edit $leaf '"What should we work on next?"' '"What should we work on?"'
  Edit $root 'bg: hex(0xffffff),' 'bg: hex(0xfffffe),'
  $null = Timed "$tag-root-shot" $native @('build', '-j', "$Jobs", '-p', 'sequence', '--features', 'shot')
  $null = Timed "$tag-root-tests" $native @('test', '-j', "$Jobs", '--no-run')
  Edit $root 'bg: hex(0xfffffe),' 'bg: hex(0xffffff),'
}

# 1. Clean debug test build, the test run, the debug scene renderer (the integration script's three steps).
$null = Timed 'clean-tests' $native @('test', '-j', "$Jobs", '--no-run', '--timings')
Get-ChildItem "$Target/cargo-timings" -Filter 'cargo-timing-*.html' -ErrorAction SilentlyContinue | Sort-Object LastWriteTime | Select-Object -Last 1 | Copy-Item -Destination "$Logs/timings-clean-tests.html" -Force
$null = Timed 'test-run' $native @('test', '-j', "$Jobs")
$null = Timed 'shot-build' $native @('build', '-j', "$Jobs", '-p', 'sequence', '--features', 'shot')
$null = Timed 'probe-shot-build' $probe @('build', '-j', "$Jobs", '--features', 'shot')

# 2. One-line edits, incremental off (repo config) and on.
$env:CARGO_INCREMENTAL = $null
EditRound 'inc0'
$env:CARGO_INCREMENTAL = '1'
$null = Timed 'inc1-prime-shot' $native @('build', '-j', "$Jobs", '-p', 'sequence', '--features', 'shot')
$null = Timed 'inc1-prime-tests' $native @('test', '-j', "$Jobs", '--no-run')
EditRound 'inc1'
$env:CARGO_INCREMENTAL = $null
# Leave the tree as the export (incremental off) so the binaries below match the sources.
$null = Timed 'shot-build-final' $native @('build', '-j', "$Jobs", '-p', 'sequence', '--features', 'shot')
$null = Timed 'probe-shot-build-final' $probe @('build', '-j', "$Jobs", '--features', 'shot')

# 3. Scene renderer A/B on the subset, then everything.
$app = "$Target/debug/sequence.exe"
$pr = "$Target/debug/nova-probe.exe"
Run 'render-app-subset' $app "--scenes $subset --out $Logs/png/app-subset"
Run 'render-probe-fresh-subset' $pr "shots --fresh-window --passes-first 2 --passes 2 --encoders 0 --scenes $subset --out $Logs/png/probe-fresh-subset"
Run 'render-probe-reuse-subset' $pr "shots --scenes $subset --out $Logs/png/probe-reuse-subset"
# The app's debug renderer on every scene is the integration script's own number (integ/<sha>/render.log).
Run 'render-probe-reuse-all' $pr "shots --scenes all --out $Logs/png/probe-reuse-all"
$sw = [Diagnostics.Stopwatch]::StartNew()
$ps = @()
for ($i = 0; $i -lt $shards; $i++) {
  $ps += Start-Process -FilePath $pr -ArgumentList "shots --scenes all --shard $i/$shards --out $Logs/png/probe-shards-all" -PassThru -NoNewWindow -RedirectStandardOutput "$Logs/render-shard-$i.out" -RedirectStandardError "$Logs/render-shard-$i.err"
}
$ps | ForEach-Object { $_.WaitForExit() }
Note ("render-probe-shards-all shards={0} exits={1} secs={2:N1}" -f $shards, (($ps | ForEach-Object { $_.ExitCode }) -join ','), $sw.Elapsed.TotalSeconds)
Copy-Item $app "$Logs/sequence-debug-shot.exe" -Force
Copy-Item $pr "$Logs/nova-probe-debug-shot.exe" -Force
