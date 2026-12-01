<#
.SYNOPSIS
  Lean-ness bench for the native GPUI app (ticket 238). Windows counters only:
  Win32_Process WorkingSetSize/PrivatePageCount over the process tree, Get-Process CPU time deltas,
  and the app's own --startup-report (ms from process creation to first presented frame, GetProcessTimes).

  -Mode startup  sequence.exe --quiet-window --startup-report --exit-after 3, median first frame ms.
  -Mode idle     app open with fake CLIs, sampled every -StepSec for -Seconds.
  -Mode chat     due automations (seeded in the throwaway store) run STREAM turns on the fake claude;
                 samples mark whether an agent child process was alive.
  -Mode scenes   render build: per scene, median child wall ms and the app's own render ms.
  -Mode rivals   Task Manager style counters for other installed apps: tree WS, private bytes, CPU delta.
  -Mode size     exe byte sizes and sha256.

  The app never sees the person's data: SEQUENCE_DEBUG_PROFILE moves the store and the data dir into a
  throwaway profile, and PATH is rebuilt to the repo's fake CLIs (fake-bin) plus System32 and python.
#>
param(
  [Parameter(Mandatory = $true)][string]$Exe,
  [ValidateSet('startup', 'idle', 'chat', 'scenes', 'rivals', 'size')][string]$Mode,
  [int]$Runs = 7,
  [int]$Seconds = 300,
  [int]$StepSec = 15,
  [string]$Scenes = '101,102,401,301,501,601',
  [string]$Work = '',
  [switch]$NoThrottle,
  [switch]$FirstLaunch
)
$ErrorActionPreference = 'Stop'
$root = (Resolve-Path "$PSScriptRoot/../..").Path
if (-not $Work) { $Work = Join-Path ([IO.Path]::GetTempPath()) ("lean-238-" + [guid]::NewGuid().ToString('N').Substring(0, 8)) }
$profileDir = Join-Path $Work 'profile'
$homeDir = Join-Path $profileDir 'home'
New-Item -ItemType Directory -Force "$profileDir/fake-bin", "$homeDir/.claude", "$homeDir/.codex", "$profileDir/data", "$profileDir/proj" | Out-Null

# Fake claude/codex on PATH (fake-bin marks the run: fakeguard), signed-in markers only, no credential files.
$fb = Join-Path $root 'tests/fixtures/fake-bins'
foreach ($n in 'claude', 'codex') {
  Set-Content -Encoding ascii "$profileDir/fake-bin/$n.cmd" "@echo off`r`npython `"$fb/fake-$n`" %*"
  Set-Content -Encoding ascii "$homeDir/.$n/.signed-in" ''
}
$py = (Get-Command python -ErrorAction SilentlyContinue).Source
$env:PATH = @("$profileDir/fake-bin", $(if ($py) { Split-Path $py }), "$env:SystemRoot/System32", "$env:SystemRoot", "$env:SystemRoot/System32/WindowsPowerShell/v1.0") -join ';'
$env:SEQUENCE_DEBUG_PROFILE = $profileDir
$env:SEQUENCE_DATA = "$profileDir/data"
$env:USERPROFILE = $homeDir; $env:HOME = $homeDir
$env:APPDATA = "$homeDir/AppData/Roaming"; $env:LOCALAPPDATA = "$homeDir/AppData/Local"
if (-not $FirstLaunch) { Set-Content -Encoding ascii "$profileDir/data/ui-settings.json" '{"onboarded":true}' }

function Median($xs) { $s = @($xs | Sort-Object); $s[[int][math]::Floor(($s.Count - 1) / 2)] }
function Say([string]$s) { Write-Output $s }

if ($NoThrottle) {
  Add-Type @"
using System; using System.Runtime.InteropServices;
public static class Throttle238 {
  [StructLayout(LayoutKind.Sequential)] public struct State { public uint Version; public uint ControlMask; public uint StateMask; }
  [DllImport("kernel32.dll", SetLastError = true)] static extern bool SetProcessInformation(IntPtr h, int cls, ref State s, uint size);
  public static bool Off(IntPtr h) { var s = new State { Version = 1, ControlMask = 5, StateMask = 0 }; return SetProcessInformation(h, 4, ref s, 12); }
}
"@
}

function Start-App([string]$argLine) {
  $log = [IO.Path]::GetTempFileName()
  $p = Start-Process -FilePath $Exe -ArgumentList $argLine -PassThru -WindowStyle Normal -RedirectStandardOutput $log -RedirectStandardError "$log.err"
  $null = $p.Handle
  if ($NoThrottle) { $null = [Throttle238]::Off($p.Handle) }
  return @{ P = $p; Log = $log; Err = "$log.err" }
}

function Get-Tree([int]$rootPid) {
  $all = @(Get-CimInstance Win32_Process)
  $kids = @{}
  foreach ($p in $all) { $k = [int]$p.ParentProcessId; if (-not $kids.ContainsKey($k)) { $kids[$k] = @() }; $kids[$k] += $p }
  $self = $all | Where-Object { [int]$_.ProcessId -eq $rootPid } | Select-Object -First 1
  if (-not $self) { return @() }
  $out = @(); $todo = New-Object System.Collections.Queue; $todo.Enqueue($self)
  while ($todo.Count) {
    $p = $todo.Dequeue()
    $out += $p
    $id = [int]$p.ProcessId
    if ($kids.ContainsKey($id)) { foreach ($c in $kids[$id]) { $todo.Enqueue($c) } }
  }
  return $out
}

# One sample: tree sums plus per-process CPU seconds for deltas between samples.
function Sample-Tree([int]$rootPid, $prevCpu) {
  $rows = @(Get-Tree $rootPid)
  $ws = 0L; $pv = 0L; $cpuDelta = 0.0; $procs = @()
  foreach ($r in $rows) {
    $ws += [uint64]$r.WorkingSetSize; $pv += [uint64]$r.PrivatePageCount
    $procs += [pscustomobject]@{ Pid = [int]$r.ProcessId; Name = [string]$r.Name }
    try {
      $gp = Get-Process -Id ([int]$r.ProcessId) -ErrorAction Stop
      $c = $gp.TotalProcessorTime.TotalSeconds
      if ($prevCpu.Contains([int]$r.ProcessId)) { $cpuDelta += [math]::Max(0, $c - $prevCpu[[int]$r.ProcessId]) } else { $cpuDelta += $c }
      $prevCpu[[int]$r.ProcessId] = $c
    } catch {}
  }
  $agent = @($rows | Where-Object { $_.Name -match 'python|cmd|conhost|fake' -and [int]$_.ProcessId -ne $rootPid }).Count
  return [pscustomobject]@{ Procs = $rows.Count; AgentKids = $agent; WsMB = $ws / 1MB; PrivateMB = $pv / 1MB; CpuSec = $cpuDelta; Names = ($procs | ForEach-Object Name) -join ',' }
}

switch ($Mode) {
  'size' {
    foreach ($f in @($Exe, (Join-Path (Split-Path $Exe) 'seqd.exe')) | Where-Object { Test-Path $_ }) {
      $len = (Get-Item $f).Length
      $sha = [BitConverter]::ToString([Security.Cryptography.SHA256]::Create().ComputeHash([IO.File]::ReadAllBytes($f))).Replace('-', '').Substring(0, 16)
      Say ("{0}: {1:N0} B ({2:N2} MiB) sha256 {3}" -f $f, $len, ($len / 1MB), $sha)
    }
  }
  'startup' {
    $vals = @()
    for ($i = 1; $i -le $Runs; $i++) {
      $a = Start-App "--quiet-window --startup-report --exit-after 3"
      if (-not $a.P.WaitForExit(30000)) { $a.P.Kill(); throw "run $i did not exit" }
      $line = Get-Content $a.Log | Where-Object { $_ -match 'first_frame_ms_since_process_start=([0-9.]+)' } | Select-Object -First 1
      if (-not $line) { throw "run ${i}: no startup line; exit $($a.P.ExitCode)" }
      $null = $line -match 'first_frame_ms_since_process_start=([0-9.]+)'
      $vals += [double]$Matches[1]; Say "run ${i}: $line"
    }
    Say ("startup median of {0}: {1:N1} ms (min {2:N1}, max {3:N1}, first run {4:N1})" -f $Runs, (Median $vals), ($vals | Measure-Object -Minimum).Minimum, ($vals | Measure-Object -Maximum).Maximum, $vals[0])
  }
  { $_ -in 'idle', 'chat' } {
    if ($Mode -eq 'chat') {
      # Prime the throwaway store, then seed due automations whose prompts stream a long answer on the fake claude.
      $a = Start-App "--quiet-window --exit-after 8"
      $null = $a.P.WaitForExit(30000)
      $db = "$profileDir/app/sequence.db"
      if (-not (Test-Path $db)) { throw "no store at $db" }
      $now = [int64]([DateTimeOffset]::UtcNow.ToUnixTimeMilliseconds())
      # Two waves of four: the scheduler ticks every 30 s and runs up to 4 at once; each STREAM turn is a ~90 s reply.
      # data must be serde_json's canonical form (keys sorted): the claim re-serializes and compares the string.
      $rows = for ($i = 0; $i -lt 8; $i++) {
        $at = $now + 25000 + [int64]([math]::Floor($i / 4)) * 90000
        $data = '{"prompt":"STREAM 1200 75","trigger":{"at":' + $at + ',"kind":"once"}}'
        "('$($profileDir -replace "'", "''")/proj','bench$i','automation','Bench stream $i','','claude',1,'$data',$now,$now)"
      }
      $sql = "INSERT INTO control_items(project,id,kind,name,detail,agent,enabled,data,created_at,updated_at) VALUES" + ($rows -join ',')
      $sql | python -c "import sqlite3,sys; c=sqlite3.connect(sys.argv[1]); c.executescript(sys.stdin.read()); c.commit(); print(c.execute('select count(*) from control_items').fetchone())" $db
    }
    $a = Start-App "--quiet-window --startup-report"
    $prev = @{}
    $n = [math]::Max(1, [int]($Seconds / $StepSec))
    for ($i = 0; $i -lt $n; $i++) {
      Start-Sleep -Seconds $StepSec
      $s = Sample-Tree $a.P.Id $prev
      Say ("t={0,4}s procs={1} agent_kids={2} ws_mb={3:N1} private_mb={4:N1} cpu_pct_of_one_core={5:N1}" -f ($i * $StepSec), $s.Procs, $s.AgentKids, $s.WsMB, $s.PrivateMB, ($s.CpuSec / $StepSec * 100))
      if ($a.P.HasExited) { break }
    }
    if (-not $a.P.HasExited) { $a.P.Kill() }
    if ($Mode -eq 'chat') {
      $rpt = "select status,count(*) from automation_runs group by status" | python -c "import sqlite3,sys; print(sqlite3.connect(sys.argv[1]).execute(sys.stdin.read()).fetchall())" "$profileDir/app/sequence.db" 2>$null
      Say "automation_runs: $rpt"
    }
  }
  'scenes' {
    foreach ($id in ($Scenes -split ',')) {
      $walls = @(); $inner = @()
      for ($i = 0; $i -lt $Runs; $i++) {
        $out = Join-Path $Work "scene-$id-win-dark.png"
        $t = [Diagnostics.Stopwatch]::StartNew()
        $a = Start-App "--scene $id --theme dark --chrome win --shot `"$out`""
        if (-not $a.P.WaitForExit(120000)) { $a.P.Kill(); throw "scene $id run $i timed out" }
        $t.Stop()
        $line = Get-Content $a.Log | Where-Object { $_ -match '([0-9.]+) ms\)$' } | Select-Object -First 1
        if ($line -and $line -match '([0-9.]+) ms\)$') { $inner += [double]$Matches[1] }
        $walls += $t.Elapsed.TotalMilliseconds
      }
      Say ("scene {0}: render_ms median {1:N0} (min {2:N0}, max {3:N0}); wall_ms median {4:N0}" -f $id, (Median $inner), ($inner | Measure-Object -Minimum).Minimum, ($inner | Measure-Object -Maximum).Maximum, (Median $walls))
    }
  }
  'rivals' {
    foreach ($fam in 'claude', 'devin', 'Discord', 'slack', 'Cursor') {
      $ps = @(Get-Process | Where-Object { $_.Name -eq $fam -or $_.Name -like "$fam-*" })
      if (-not $ps.Count) { Say "${fam}: not running"; continue }
      $ws = ($ps | Measure-Object WorkingSet64 -Sum).Sum / 1MB
      $pv = ($ps | Measure-Object PrivateMemorySize64 -Sum).Sum / 1MB
      $c0 = ($ps | Measure-Object CPU -Sum).Sum; Start-Sleep -Seconds 10
      $ps2 = @(Get-Process | Where-Object { $_.Name -eq $fam -or $_.Name -like "$fam-*" })
      $cpu = (($ps2 | Measure-Object CPU -Sum).Sum - $c0) / 10 * 100
      Say ("{0}: procs={1} ws_mb={2:N0} private_mb={3:N0} cpu_pct_of_one_core={4:N1}" -f $fam, $ps2.Count, $ws, $pv, $cpu)
    }
  }
}
