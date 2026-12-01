<#
.SYNOPSIS
  Light measurements of the native app and the probe (no build, no slot needed). The sampling is the spike's
  (spike/measure.ps1 on branch spike/gpui): Win32_Process WorkingSetSize and PrivatePageCount summed over the
  process tree, three samples two seconds apart, median; MB are 10^6 bytes.

  -Mode startup  -Exe <sequence.exe>   app runs with --quiet-window --startup-report --exit-after 2; ms from process
                                       creation to the first presented frame (GetProcessTimes in the app), median.
  -Mode phases   -Exe <nova-probe.exe> probe "startup" runs: the same first frame plus phase marks, median per mark.
                 -ExtraArgs "--prewarm-d3d" tries the D3D prewarm thread.
  -Mode idle     -Exe <sequence.exe>   app idles -IdleSeconds on its first page, then the tree is sampled.
  -Mode frames   -Exe <nova-probe.exe> -ExtraArgs "thread --messages 2000" (or "idle --route home --secs 10"):
                 runs with ZED_MEASUREMENTS=1 and cuts GPUI's "frame duration" lines at the probe's marks:
                 frames drawn and draw-plus-present ms (p50, p95, max) per phase; also samples the tree.
  -NoThrottle opts the started process out of Windows power throttling (EcoQoS execution speed and timer
  resolution), which Windows applies to a process with no foreground window, as the quiet window is.
  Every run sets SEQUENCE_DATA to a folder whose ui-settings.json says onboarded, so first launch does not
  open onboarding (pass -FirstLaunch to measure that instead), and shows the window on the secondary display
  without focus.
#>
param(
  [Parameter(Mandatory = $true)][string]$Exe,
  [ValidateSet('startup', 'phases', 'idle', 'frames')][string]$Mode = 'startup',
  [int]$Runs = 7,
  [int]$IdleSeconds = 10,
  [string]$ExtraArgs = '',
  [string]$Out = '',
  [switch]$FirstLaunch,
  [switch]$NoThrottle
)
$ErrorActionPreference = 'Stop'
function Median($xs) { $s = @($xs | Sort-Object); $s[[int][math]::Floor(($s.Count - 1) / 2)] }
function Pct($xs, [double]$q) { $s = @($xs | Sort-Object); if (-not $s.Count) { return [double]::NaN }; $s[[int][math]::Round(($s.Count - 1) * $q)] }

$data = Join-Path ([IO.Path]::GetTempPath()) ("nova-perf-data-" + [guid]::NewGuid().ToString('N').Substring(0, 8))
New-Item -ItemType Directory -Force $data | Out-Null
if (-not $FirstLaunch) { Set-Content -Encoding ascii "$data/ui-settings.json" '{"onboarded":true}' }
$env:SEQUENCE_DATA = $data

function Get-Tree([int]$rootPid) {
  $all = @(Get-CimInstance Win32_Process)
  $kids = @{}
  foreach ($p in $all) { $k = [int]$p.ParentProcessId; if (-not $kids.ContainsKey($k)) { $kids[$k] = @() }; $kids[$k] += $p }
  $out = @(); $todo = New-Object System.Collections.Queue
  $self = $all | Where-Object { [int]$_.ProcessId -eq $rootPid } | Select-Object -First 1
  if (-not $self) { return @() }
  $todo.Enqueue($self)
  while ($todo.Count) {
    $p = $todo.Dequeue()
    $out += [pscustomobject]@{ Pid = [int]$p.ProcessId; Ws = [uint64]$p.WorkingSetSize; Private = [uint64]$p.PrivatePageCount }
    $id = [int]$p.ProcessId
    if ($kids.ContainsKey($id)) { foreach ($c in $kids[$id]) { $todo.Enqueue($c) } }
  }
  return $out
}

function Sample([int]$rootPid, [string]$label) {
  $ws = @(); $pv = @(); $n = 0
  for ($i = 0; $i -lt 3; $i++) {
    $rows = @(Get-Tree $rootPid)
    if (-not $rows.Count) { throw "the process exited before sampling" }
    $ws += [uint64](($rows | Measure-Object Ws -Sum).Sum); $pv += [uint64](($rows | Measure-Object Private -Sum).Sum); $n = [math]::Max($n, $rows.Count)
    if ($i -lt 2) { Start-Sleep -Seconds 2 }
  }
  "{0}: procs={1} ws_mb={2:N1} private_mb={3:N1}" -f $label, $n, ((Median $ws) / 1e6), ((Median $pv) / 1e6)
}

if ($NoThrottle) {
  Add-Type @"
using System; using System.Runtime.InteropServices;
public static class Throttle {
  [StructLayout(LayoutKind.Sequential)] public struct State { public uint Version; public uint ControlMask; public uint StateMask; }
  [DllImport("kernel32.dll", SetLastError = true)] static extern bool SetProcessInformation(IntPtr h, int cls, ref State s, uint size);
  // ProcessPowerThrottling = 4; EXECUTION_SPEED = 1, IGNORE_TIMER_RESOLUTION = 4; StateMask 0 = never throttle.
  public static bool Off(IntPtr h) { var s = new State { Version = 1, ControlMask = 5, StateMask = 0 }; return SetProcessInformation(h, 4, ref s, 12); }
}
"@
}

function Start-Exe([string]$exeArgs) {
  $log = [IO.Path]::GetTempFileName()
  $p = Start-Process -FilePath $Exe -ArgumentList $exeArgs -PassThru -RedirectStandardOutput $log -RedirectStandardError "$log.err"
  $null = $p.Handle
  if ($NoThrottle -and -not [Throttle]::Off($p.Handle)) { Write-Warning "SetProcessInformation failed" }
  return @{ P = $p; Log = $log; Err = "$log.err" }
}

function Parse-Duration([string]$s) {
  if ($s -match ('^([0-9.]+)(ns|' + [char]0xB5 + 's|us|ms|s)$')) {
    $v = [double]$Matches[1]
    switch ($Matches[2]) { 'ns' { return $v / 1e6 } 'ms' { return $v } 's' { return $v * 1000 } default { return $v / 1000 } }
  }
  return $null
}

$lines = New-Object System.Collections.Generic.List[string]
function Say([string]$s) { $lines.Add($s); Write-Output $s }
Say ("exe {0} ({1:N0} B, sha256 {2}) mode={3} {4} no_throttle={5}" -f $Exe, (Get-Item $Exe).Length, (Get-FileHash -Algorithm SHA256 $Exe).Hash.Substring(0, 12), $Mode, $ExtraArgs, [bool]$NoThrottle)

switch ($Mode) {
  'startup' {
    $vals = @()
    for ($i = 1; $i -le $Runs; $i++) {
      $a = Start-Exe "--quiet-window --startup-report --exit-after 2 $ExtraArgs"
      if (-not $a.P.WaitForExit(30000)) { $a.P.Kill(); throw "run $i did not exit" }
      $line = Get-Content $a.Log | Where-Object { $_ -match 'first_frame_ms_since_process_start=([0-9.]+)' } | Select-Object -First 1
      if (-not $line) { throw "run ${i}: no startup line; exit $($a.P.ExitCode)" }
      $vals += [double]$Matches[1]
      Say ("run {0}: {1}" -f $i, $line)
    }
    Say ("startup median of {0}: {1:N1} ms (min {2:N1}, max {3:N1}, first run {4:N1})" -f $Runs, (Median $vals), ($vals | Measure-Object -Minimum).Minimum, ($vals | Measure-Object -Maximum).Maximum, $vals[0])
  }
  'phases' {
    $marks = @{}
    for ($i = 1; $i -le $Runs; $i++) {
      $env:ZED_MEASUREMENTS = '1'
      $a = Start-Exe "startup --quiet-window --secs 2 $ExtraArgs"
      Remove-Item Env:ZED_MEASUREMENTS
      if (-not $a.P.WaitForExit(30000)) { $a.P.Kill(); throw "run $i did not exit" }
      $line = Get-Content $a.Log | Where-Object { $_ -like 'startup *' } | Select-Object -First 1
      if (-not $line) { throw "run ${i}: no startup line; exit $($a.P.ExitCode)" }
      $first = Get-Content -Encoding UTF8 $a.Err | Where-Object { $_ -match '^frame duration: (\S+)$' } | Select-Object -First 2
      $fd = @($first | ForEach-Object { if ($_ -match '^frame duration: (\S+)$') { Parse-Duration $Matches[1] } })
      $line += (" frame1_draw_ms={0:N1} frame2_draw_ms={1:N1}" -f $fd[0], $fd[1])
      Say ("run {0}: {1}" -f $i, $line)
      foreach ($m in [regex]::Matches($line, '([a-z_0-9]+)=([0-9.]+)')) {
        $k = $m.Groups[1].Value; if (-not $marks.ContainsKey($k)) { $marks[$k] = @() }; $marks[$k] += [double]$m.Groups[2].Value
      }
    }
    $order = @('main_at', 'platform', 'run', 'fonts', 'theme', 'window', 'view', 'open_returned', 'next_frame', 'first_frame_ms_since_process_start', 'frame1_draw_ms', 'frame2_draw_ms', 'prewarm_thread_ms')
    Say ("medians of {0}: {1}" -f $Runs, (($order | Where-Object { $marks.ContainsKey($_) } | ForEach-Object { "{0}={1:N1}" -f $_, (Median $marks[$_]) }) -join ' '))
  }
  'idle' {
    $a = Start-Exe "--quiet-window $ExtraArgs"
    Start-Sleep -Seconds $IdleSeconds
    Say (Sample $a.P.Id ("idle+{0}s" -f $IdleSeconds))
    $a.P.Kill()
  }
  'frames' {
    $env:ZED_MEASUREMENTS = '1'
    $a = Start-Exe "$ExtraArgs --quiet-window"
    Remove-Item Env:ZED_MEASUREMENTS
    $samples = @()
    while (-not $a.P.HasExited) {
      Start-Sleep -Milliseconds 500
      $tail = Get-Content -Encoding UTF8 $a.Err -ErrorAction SilentlyContinue | Where-Object { $_ -like 'probe-mark: idle*-begin' } | Select-Object -Last 1
      if ($tail -and $samples -notcontains $tail -and -not $a.P.HasExited) {
        $samples += $tail
        try {
          $a.P.Refresh(); $c0 = $a.P.TotalProcessorTime; $w0 = [Diagnostics.Stopwatch]::StartNew()
          $line = Sample $a.P.Id ("tree at " + ($tail -replace 'probe-mark: ', ''))
          $a.P.Refresh(); $cpu = ($a.P.TotalProcessorTime - $c0).TotalMilliseconds / $w0.Elapsed.TotalMilliseconds * 100
          Say ("{0} cpu_pct_of_one_core={1:N1}" -f $line, $cpu)
        } catch {}
      }
      if ($a.P.HasExited) { break }
    }
    $phase = 'startup'; $per = [ordered]@{}
    foreach ($l in Get-Content -Encoding UTF8 $a.Err) {
      if ($l -match '^probe-mark: (\S+)-begin$') { $phase = $Matches[1]; continue }
      if ($l -match '^probe-mark: (\S+)-end$') { $phase = 'between'; continue }
      if ($l -match '^probe: (.*)$') { Say $Matches[1]; continue }
      if ($l -match '^frame duration: (\S+)$') {
        $v = Parse-Duration $Matches[1]
        if ($null -ne $v) { if (-not $per.Contains($phase)) { $per[$phase] = New-Object System.Collections.Generic.List[double] }; $per[$phase].Add($v) }
      }
    }
    foreach ($k in $per.Keys) {
      $xs = $per[$k]
      Say ("frames {0}: drawn={1} draw_present_ms p50={2:N2} p95={3:N2} max={4:N2} sum={5:N0}" -f $k, $xs.Count, (Pct $xs 0.5), (Pct $xs 0.95), ($xs | Measure-Object -Maximum).Maximum, ($xs | Measure-Object -Sum).Sum)
    }
  }
}
Remove-Item -Recurse -Force $data -ErrorAction SilentlyContinue
if ($Out) { $lines | Add-Content $Out }
