<#
.SYNOPSIS
  Where a running app's memory sits (ticket 250). Same isolation as lean.ps1 -Mode idle:
  fake CLIs on PATH, SEQUENCE_DEBUG_PROFILE on a throwaway profile, quiet window.

  Reports the standard counters (WorkingSet64, PrivatePageCount) and then where the private
  committed bytes live: a VirtualQueryEx walk buckets regions by type (MEM_PRIVATE anon
  allocations: heaps, stacks, GPU/runtime buffers; MEM_MAPPED shared sections: fonts, file
  mappings; MEM_IMAGE: exe and dll pages), and lists the biggest committed private regions
  and the loaded modules.

  -Seconds paces the WS sampling first so the reading is settled, not startup churn.
  -Scene 101 opens the app on one screen with the back end off (no store, services or peers):
  the difference from a full-boot run is what the back end holds. It needs an exe with the scene
  catalog (cargo build --release -p sequence --features catalog, ticket 1059): a plain release exe
  opens the launch route instead, and the script stops with an error rather than map the wrong screen.
#>
param(
  [Parameter(Mandatory = $true)][string]$Exe,
  [int]$Seconds = 120,
  [int]$StepSec = 15,
  [string]$Scene = '',
  [string]$Work = ''
)
$ErrorActionPreference = 'Stop'
$root = (Resolve-Path "$PSScriptRoot/../..").Path
if (-not $Work) { $Work = Join-Path ([IO.Path]::GetTempPath()) ("mem-map-" + [guid]::NewGuid().ToString('N').Substring(0, 8)) }
$profileDir = Join-Path $Work 'profile'
$homeDir = Join-Path $profileDir 'home'
New-Item -ItemType Directory -Force "$profileDir/fake-bin", "$homeDir/.claude", "$homeDir/.codex", "$profileDir/data" | Out-Null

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
Set-Content -Encoding ascii "$profileDir/data/ui-settings.json" '{"onboarded":true}'

Add-Type @"
using System;
using System.Runtime.InteropServices;
public static class MemMap250 {
  [StructLayout(LayoutKind.Sequential)]
  public struct MBI {
    public IntPtr BaseAddress; public IntPtr AllocationBase; public uint AllocationProtect;
    public IntPtr RegionSize; public uint State; public uint Protect; public uint Type;
  }
  [DllImport("kernel32.dll", SetLastError = true)] public static extern IntPtr OpenProcess(uint access, bool inherit, int pid);
  [DllImport("kernel32.dll", SetLastError = true)] public static extern bool CloseHandle(IntPtr h);
  [DllImport("kernel32.dll", SetLastError = true)] public static extern IntPtr VirtualQueryEx(IntPtr proc, IntPtr addr, out MBI mbi, IntPtr len);
}
"@

function Get-RegionSummary([int]$procId) {
  $h = [MemMap250]::OpenProcess(0x0410, $false, $procId)  # PROCESS_QUERY_INFORMATION|PROCESS_VM_READ
  if ($h -eq [IntPtr]::Zero) { throw "OpenProcess failed" }
  try {
    $addr = [IntPtr]::Zero
    $commit = @{ private = 0L; mapped = 0L; image = 0L }
    $reserve = @{ private = 0L; mapped = 0L; image = 0L }
    $regions = @()
    while ($true) {
      $mbi = New-Object MemMap250+MBI
      $r = [MemMap250]::VirtualQueryEx($h, $addr, [ref]$mbi, [IntPtr][Int64]([Runtime.InteropServices.Marshal]::SizeOf($mbi)))
      if ($r -eq [IntPtr]::Zero) { break }
      $size = [int64]$mbi.RegionSize
      $kind = switch ([int64]$mbi.Type) { 0x1000000 { 'image' } 0x40000 { 'mapped' } 0x20000 { 'private' } default { $null } }
      if ($kind) {
        if ($mbi.State -eq 0x1000) { $commit[$kind] += $size } else { $reserve[$kind] += $size }
        if ($kind -eq 'private' -and $mbi.State -eq 0x1000 -and $size -ge 512KB) {
          $regions += [pscustomobject]@{ base = '0x{0:x}' -f [int64]$mbi.BaseAddress; mb = [math]::Round($size / 1MB, 1); prot = '0x{0:x}' -f $mbi.Protect }
        }
      }
      $next = [int64]$mbi.BaseAddress + $size
      if ($next -lt [int64]$addr) { break }
      $addr = [IntPtr]$next
    }
    return @{ Commit = $commit; Reserve = $reserve; BigPrivate = ($regions | Sort-Object mb -Descending) }
  } finally { $null = [MemMap250]::CloseHandle($h) }
}

$log = [IO.Path]::GetTempFileName()
$argLine = if ($Scene) { "--scene $Scene --quiet-window" } else { "--quiet-window" }
$p = Start-Process -FilePath $Exe -ArgumentList $argLine -PassThru -WindowStyle Normal -RedirectStandardOutput $log -RedirectStandardError "$log.err"
$null = $p.Handle
Write-Output "pid $($p.Id): sampling for ${Seconds}s then mapping"
$n = [math]::Max(1, [int]($Seconds / $StepSec))
for ($i = 0; $i -lt $n; $i++) {
  Start-Sleep -Seconds $StepSec
  # crates/seq-guards/tests/perf_probe_drift.rs holds these patterns to the lines native/app/src/main.rs prints.
  $bad = if ($Scene) { Select-String -Path "$log.err" -Pattern '--scene needs the scene catalog|unknown scene' -ErrorAction SilentlyContinue | Select-Object -First 1 }
  if ($bad) {
    $p.Kill()
    if ($bad.Line -like '*needs the scene catalog*') { throw "scene $Scene did not open ($($bad.Line)): build the exe with --features catalog" }
    throw $bad.Line
  }
  if ($p.HasExited) { Write-Output "exited early: $(Get-Content "$log.err" -ErrorAction SilentlyContinue | Select-Object -First 3)"; exit 1 }
  $row = Get-CimInstance Win32_Process -Filter "ProcessId = $($p.Id)"
  Write-Output ("t={0,4}s ws_mb={1:N1} private_mb={2:N1} threads={3}" -f ($i * $StepSec), ($row.WorkingSetSize / 1MB), ($row.PrivatePageCount / 1MB), $row.ThreadCount)
}
$map = Get-RegionSummary $p.Id
$c = $map.Commit; $r = $map.Reserve
Write-Output ("committed_mb: image={0:N1} mapped={1:N1} private={2:N1}  (image = exe+dll pages, mapped = shared sections such as fonts and file mappings, private = heaps, stacks, GPU and runtime buffers)" -f ($c.image / 1MB), ($c.mapped / 1MB), ($c.private / 1MB))
Write-Output ("reserved_mb:  image={0:N1} mapped={1:N1} private={2:N1}" -f ($r.image / 1MB), ($r.mapped / 1MB), ($r.private / 1MB))
Write-Output "biggest committed private regions (one VirtualAlloc each):"
foreach ($g in $map.BigPrivate | Select-Object -First 15) { Write-Output ("  {0} mb {1} {2}" -f $g.mb, $g.base, $g.prot) }
$mods = @()
try { $mods = @(Get-Process -Id $p.Id -Module | ForEach-Object { [pscustomobject]@{ name = $_.ModuleName; mb = [math]::Round((Get-Item $_.FileName -ErrorAction Stop).Length / 1MB, 1) } }) } catch {}
Write-Output ("modules: {0} loaded, {1:N1} MB on disk; biggest:" -f $mods.Count, (($mods | Measure-Object mb -Sum).Sum))
foreach ($m in $mods | Sort-Object mb -Descending | Select-Object -First 8) { Write-Output ("  {0,6:N1} {1}" -f $m.mb, $m.name) }
$p.Kill()
