<#
.SYNOPSIS
  Measure the Sequence Next release on Windows and write a markdown table: binary sizes, then the
  summed WorkingSet of the app, its WebView2 processes and seqd, idle and with a chat running.

.DESCRIPTION
  Builds nothing. Run after a release build:   powershell -File scripts\measure-footprint.ps1
  The app starts with a throw-away profile (USERPROFILE, APPDATA, LOCALAPPDATA, SEQUENCE_DATA in a
  temp folder, and the debug hook's SEQUENCE_DEBUG_PROFILE, which is what moves the chat store; a
  DevTools port opens on loopback), so your chats, accounts and WebView2 data are neither read nor changed. PATH is
  cut down to the fake claude (tests\fixtures\fake-bins, run with python), python and the system
  folders, so no real CLI, account, credential or network is used. The chat message is sent
  through UI Automation (composer text plus the Send button): no keystrokes, no focus change.

  -App          sequence-next.exe (default: <target>\release\sequence-next.exe; target is
                $env:CARGO_TARGET_DIR or <repo>\target)
  -Seqd         seqd.exe (default: next to -App, else <target>\release\seqd.exe)
  -Out          markdown file to write (default docs\footprint-windows.md)
  -IdleSeconds  settle time before the idle sample (default 20)
  -NoChat       skip the in-chat sample
  -ManualChat   do not script the chat; wait for you to send a message in the window, then Enter
  Exit code: 0 measured and within budget (seqd under its per-platform cap), 1 when seqd is over its cap or
  a required file is missing. The app exe (24 MiB) and the installer (10 MiB) are report-only: over budget prints a WARNING and exits 0. A sample that could not be taken is reported as "not measured: why".

  WorkingSet counts pages shared between processes once per process (WebView2 shares a lot), so the
  sum is an upper bound; private bytes are listed beside it.
#>
[CmdletBinding()]
param(
  [string]$App,
  [string]$Seqd,
  [string]$Out,
  [int]$IdleSeconds = 20,
  [switch]$NoChat,
  [switch]$ManualChat
)
$ErrorActionPreference = "Stop"
Set-StrictMode -Version 2.0
$root = Split-Path -Parent $PSScriptRoot
$target = if ($env:CARGO_TARGET_DIR) { $env:CARGO_TARGET_DIR } else { Join-Path $root "target" }
if (-not $App) { $App = Join-Path $target "release\sequence-next.exe" }
if (-not $Out) { $Out = Join-Path $root "docs\footprint-windows.md" }
$AppLimit = 17MB
$InstallerLimit = 10MB

function Fail([string]$what, [string]$fix = "") {
  Write-Host "ERROR: $what" -ForegroundColor Red
  if ($fix) { Write-Host "  Next: $fix" -ForegroundColor Yellow }
  exit 1
}
function Size([string]$p) { if ($p -and (Test-Path $p)) { (Get-Item $p).Length } else { $null } }
function Sha8([string]$p) { if ($p -and (Test-Path $p)) { (Get-FileHash -Algorithm SHA256 $p).Hash.Substring(0, 8) } else { "-" } }
function Fmt($bytes) { if ($null -eq $bytes) { "not measured" } else { "{0:N0} B ({1:N2} MiB)" -f $bytes, ($bytes / 1MB) } }
function Median($xs) { $s = @($xs | Sort-Object); $s[[int][math]::Floor(($s.Count - 1) / 2)] }

if (-not (Test-Path $App)) { Fail "app not found: $App" "build it first (scripts\setup-windows.ps1) or pass -App." }
if (-not $Seqd) {
  $beside = Join-Path (Split-Path -Parent $App) "seqd.exe"
  $Seqd = if (Test-Path $beside) { $beside } else { Join-Path $target "release\seqd.exe" }
}
if (-not (Test-Path $Seqd)) { Fail "seqd not found: $Seqd" "pass -Seqd, or build with: cargo build --release -p sequence-daemon" }

# The seqd cap is defined once, in scripts/check-footprint.mjs (seqdLimit): ask node for it so the
# two checks cannot drift (ticket 285). Node is already required to verify this repo.
$seqdCapUrl = ([uri](Join-Path $root "scripts\check-footprint.mjs")).AbsoluteUri
$SeqdLimit = $null
if (Get-Command node -ErrorAction SilentlyContinue) {
  $capOut = & node --input-type=module -e "import { seqdLimit } from '$seqdCapUrl'; console.log(seqdLimit('win32'))" 2>$null
  if ($LASTEXITCODE -eq 0 -and "$capOut" -match '^\d+$') { $SeqdLimit = [int64]$capOut }
}
if ($null -eq $SeqdLimit) { Fail "could not read the seqd size cap" "it is defined by scripts\check-footprint.mjs; install Node.js or put it on PATH." }

# ---------- sizes ----------
$seqdBytes = Size $Seqd
$appBytes = Size $App
$nsis = Get-ChildItem -Path (Join-Path (Split-Path -Parent $App) "bundle\nsis\*.exe") -ErrorAction SilentlyContinue | Sort-Object LastWriteTime | Select-Object -Last 1
$nsisBytes = if ($nsis) { $nsis.Length } else { $null }

# ---------- process tree ----------
# Rows for the app process and everything below it, summed by group.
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
    $name = ($p.Name -replace '\.exe$', '')
    $group = if ([int]$p.ProcessId -eq $rootPid) { "app" } elseif ($name -eq "msedgewebview2") { "webview2" } elseif ($name -eq "seqd") { "seqd" } else { "other" }
    $out += [pscustomobject]@{ Pid = [int]$p.ProcessId; Name = $name; Group = $group; Ws = [uint64]$p.WorkingSetSize; Private = [uint64]$p.PrivatePageCount }
    $id = [int]$p.ProcessId
    if ($kids.ContainsKey($id)) { foreach ($c in $kids[$id]) { $todo.Enqueue($c) } }
  }
  return $out
}
# Three samples two seconds apart; per group the median of the summed WorkingSet.
function Sample([int]$rootPid) {
  $runs = @()
  for ($i = 0; $i -lt 3; $i++) {
    $rows = @(Get-Tree $rootPid)
    if (-not $rows.Count) { throw "the app process exited" }
    $g = @{}
    foreach ($name in "app", "webview2", "seqd", "other") {
      $m = @($rows | Where-Object { $_.Group -eq $name })
      $g[$name] = [pscustomobject]@{ Count = $m.Count; Ws = [uint64](($m | Measure-Object Ws -Sum).Sum); Private = [uint64](($m | Measure-Object Private -Sum).Sum) }
    }
    $runs += , $g
    if ($i -lt 2) { Start-Sleep -Seconds 2 }
  }
  $res = @{}
  foreach ($name in "app", "webview2", "seqd", "other") {
    $res[$name] = [pscustomobject]@{
      Count = ($runs | ForEach-Object { $_[$name].Count } | Measure-Object -Maximum).Maximum
      Ws = [uint64](Median ($runs | ForEach-Object { $_[$name].Ws }))
      Private = [uint64](Median ($runs | ForEach-Object { $_[$name].Private }))
    }
  }
  $res["total"] = [pscustomobject]@{
    Count = $res["app"].Count + $res["webview2"].Count + $res["seqd"].Count
    Ws = $res["app"].Ws + $res["webview2"].Ws + $res["seqd"].Ws
    Private = $res["app"].Private + $res["webview2"].Private + $res["seqd"].Private
  }
  return $res
}

# ---------- UI Automation, for the scripted chat ----------
# No keystrokes and no focus change: the composer is filled and Send is invoked through the
# window's accessibility tree (WebView2 builds it once a client asks, so it is asked twice).
Add-Type -AssemblyName UIAutomationClient, UIAutomationTypes
function Get-UiRoot([IntPtr]$hwnd, [int]$seconds) {
  $root = [System.Windows.Automation.AutomationElement]::FromHandle($hwnd)
  $deadline = (Get-Date).AddSeconds($seconds)
  while ((Get-Date) -lt $deadline) {
    if ($root.FindAll([System.Windows.Automation.TreeScope]::Descendants, [System.Windows.Automation.Condition]::TrueCondition).Count -gt 40) { return $root }
    Start-Sleep -Seconds 1
  }
  throw "the window's accessibility tree never filled in"
}
function Find-Ui($root, $type, [string]$name) {
  $c = New-Object System.Windows.Automation.PropertyCondition([System.Windows.Automation.AutomationElement]::ControlTypeProperty, $type)
  if ($name) { $c = New-Object System.Windows.Automation.AndCondition($c, (New-Object System.Windows.Automation.PropertyCondition([System.Windows.Automation.AutomationElement]::NameProperty, $name))) }
  return $root.FindFirst([System.Windows.Automation.TreeScope]::Descendants, $c)
}
function Wait-Ui([scriptblock]$probe, [int]$seconds, [string]$what) {
  $deadline = (Get-Date).AddSeconds($seconds)
  while ((Get-Date) -lt $deadline) { $v = & $probe; if ($v) { return $v }; Start-Sleep -Milliseconds 500 }
  throw "timed out waiting for $what"
}
function Ui-HasText($root, [string]$needle) {
  $c = New-Object System.Windows.Automation.PropertyCondition([System.Windows.Automation.AutomationElement]::ControlTypeProperty, [System.Windows.Automation.ControlType]::Text)
  foreach ($e in $root.FindAll([System.Windows.Automation.TreeScope]::Descendants, $c)) { if ($e.Current.Name -like "*$needle*") { return $true } }
  return $false
}

# ---------- run the app in a throw-away profile ----------
$idle = $null; $chat = $null; $idleNote = ""; $chatNote = ""
$work = Join-Path ([IO.Path]::GetTempPath()) ("seq-footprint-" + [guid]::NewGuid().ToString("N").Substring(0, 8))
$home2 = Join-Path $work "home"
New-Item -ItemType Directory -Force -Path (Join-Path $home2 ".claude"), (Join-Path $home2 "AppData\Roaming"), (Join-Path $home2 "AppData\Local"), (Join-Path $work "bin") | Out-Null
# Empty marker files in the temp profile: the app adopts a login by the existence of
# .credentials.json, and the fake claude reports "signed in" when .signed-in exists.
Set-Content -Path (Join-Path $home2 ".claude\.signed-in") -Value "" -Encoding ASCII
Set-Content -Path (Join-Path $home2 ".claude\.credentials.json") -Value "" -Encoding ASCII
$minPath = (Join-Path $work "bin") + ";" + (Join-Path $env:SystemRoot "System32") + ";" + $env:SystemRoot
$wantChat = -not $NoChat
if ($wantChat -and -not $ManualChat) {
  if (-not (Get-Command python -ErrorAction SilentlyContinue)) { $wantChat = $false; $chatNote = "python is not on PATH (the fake claude is a Python script)" }
  else {
    Copy-Item (Join-Path $root "tests\fixtures\fake-bins\fake-claude") (Join-Path $work "bin\fake-claude")
    $minPath += ";" + (Split-Path -Parent (Get-Command python).Source)
    Set-Content -Path (Join-Path $work "bin\claude.cmd") -Value "@echo off`r`npython `"%~dp0fake-claude`" %*" -Encoding ASCII
  }
}
# APPDATA does not move the app's chat store (Windows gives the app its known folder): only the debug hook does, so the fake
# claude would answer into the person's own chats without it. An exe without the hook is refused, never run.
$hookText = [Text.Encoding]::GetEncoding(28591).GetString([IO.File]::ReadAllBytes($App))
if (-not $hookText.Contains("SEQUENCE_DEBUG_PORT")) { Fail "$App has no debug hook (no SEQUENCE_DEBUG_PORT in it), so it would open your own chats." "rebuild it from this tree." }
$hookText = $null
$portProbe = New-Object System.Net.Sockets.TcpListener([Net.IPAddress]::Loopback, 0); $portProbe.Start(); $hookPort = $portProbe.LocalEndpoint.Port; $portProbe.Stop()
$marker = Join-Path (Split-Path -Parent $App) "sequence-debug.allow"
$madeMarker = $false
if ($App -notmatch '[\\/]debug[\\/]' -and -not (Test-Path $marker)) { New-Item -ItemType File -Path $marker | Out-Null; $madeMarker = $true }
$saved = @{}
$vars = @{
  USERPROFILE = $home2; HOME = $home2; APPDATA = (Join-Path $home2 "AppData\Roaming"); LOCALAPPDATA = (Join-Path $home2 "AppData\Local")
  SEQUENCE_DATA = (Join-Path $home2 ".sequence")
  SEQUENCE_DEBUG_PORT = [string]$hookPort; SEQUENCE_DEBUG_PROFILE = $work
  PATH = $minPath
}
foreach ($k in $vars.Keys) { $saved[$k] = [Environment]::GetEnvironmentVariable($k, "Process"); [Environment]::SetEnvironmentVariable($k, $vars[$k], "Process") }
$proc = $null
try {
  Write-Host "==> starting $App (profile $work)"
  $proc = Start-Process -FilePath $App -PassThru -WindowStyle Normal
  $deadline = (Get-Date).AddSeconds(60)
  while ((Get-Date) -lt $deadline) {
    $proc.Refresh()
    if ($proc.HasExited) { break }
    if ($proc.MainWindowHandle -ne 0) { break }
    Start-Sleep -Milliseconds 500
  }
  if ($proc.HasExited) { $idleNote = "the app exited at start (code $($proc.ExitCode))" }
  elseif ($proc.MainWindowHandle -eq 0) { $idleNote = "no window within 60 s" }
  else {
    Write-Host "==> idle for $IdleSeconds s"
    Start-Sleep -Seconds $IdleSeconds
    try { $idle = Sample $proc.Id } catch { $idleNote = $_.Exception.Message }
    if ($idle -and $idle["seqd"].Count -eq 0) { $idleNote = "seqd was not running as a child of the app" }
  }
  if ($idle -and $ManualChat) {
    Read-Host "Send a message in the Sequence window, wait for the reply, then press Enter" | Out-Null
    try { $chat = Sample $proc.Id } catch { $chatNote = $_.Exception.Message }
  } elseif ($idle -and $wantChat) {
    try {
      $proc.Refresh()
      $uiRoot = Get-UiRoot $proc.MainWindowHandle 30
      $edit = Wait-Ui { Find-Ui $uiRoot ([System.Windows.Automation.ControlType]::Edit) "" } 30 "the composer"
      $edit.GetCurrentPattern([System.Windows.Automation.ValuePattern]::Pattern).SetValue("footprint check")
      $send = Wait-Ui { $b = Find-Ui $uiRoot ([System.Windows.Automation.ControlType]::Button) "Send"; if ($b -and $b.Current.IsEnabled) { $b } } 15 "an enabled Send button"
      $send.GetCurrentPattern([System.Windows.Automation.InvokePattern]::Pattern).Invoke()
      Wait-Ui { Ui-HasText $uiRoot "got: footprint check" } 60 "the reply from the fake claude" | Out-Null
      Start-Sleep -Seconds 3
      $chat = Sample $proc.Id
    } catch { $chatNote = $_.Exception.Message }
  } elseif ($idle -and -not $chatNote) { $chatNote = "skipped (-NoChat)" }
} finally {
  if ($proc -and -not $proc.HasExited) { & taskkill.exe /PID $proc.Id /T /F 2>&1 | Out-Null }
  foreach ($k in $vars.Keys) { [Environment]::SetEnvironmentVariable($k, $saved[$k], "Process") }
  if ($madeMarker) { Remove-Item -Force $marker -ErrorAction SilentlyContinue }
  Start-Sleep -Seconds 1
  Remove-Item -Recurse -Force $work -ErrorAction SilentlyContinue
}

# ---------- report ----------
$os = (Get-CimInstance Win32_OperatingSystem).Caption
$stamp = Get-Date -Format "yyyy-MM-dd HH:mm"
function Mem($s, $g, $what) { if ($s) { $s[$g].$what } else { $null } }
function Cell($s, $g, $what) { $v = Mem $s $g $what; if ($null -eq $v) { "not measured" } else { "{0:N0}" -f $v } }
$over = @()
if ($seqdBytes -gt $SeqdLimit) { $over += "seqd" }
if ($appBytes -gt $AppLimit) { Write-Host "WARNING app exe: $appBytes B > $AppLimit B budget (report only)" -ForegroundColor Yellow }
if ($nsisBytes -and $nsisBytes -gt $InstallerLimit) { Write-Host "WARNING installer: $nsisBytes B > $InstallerLimit B budget (report only)" -ForegroundColor Yellow }
$md = New-Object System.Collections.Generic.List[string]
$md.Add("# Footprint, Windows x86_64 MSVC")
$md.Add("")
$md.Add("Measured $stamp on $os by ``scripts/measure-footprint.ps1``. Builds: app ``$(Sha8 $App)``, seqd ``$(Sha8 $Seqd)``.")
$md.Add("")
$md.Add("| Item | Budget | Measured |")
$md.Add("|---|---|---|")
$md.Add("| ``seqd.exe`` release | per-platform cap (``check-footprint.mjs``) | $(Fmt $seqdBytes) |")
$md.Add("| App binary ``sequence-next.exe`` | 24 MiB, report only | $(Fmt $appBytes) |")
if ($nsisBytes) { $md.Add("| NSIS installer | 10 MiB, report only | $(Fmt $nsisBytes) |") }
$md.Add("| Idle WorkingSet, app + WebView2 + seqd | none | $(if ($idle) { Fmt (Mem $idle 'total' 'Ws') } else { 'not measured: ' + $idleNote }) |")
$md.Add("| In-chat WorkingSet, app + WebView2 + seqd | none | $(if ($chat) { Fmt (Mem $chat 'total' 'Ws') } else { 'not measured: ' + $chatNote }) |")
$md.Add("")
$md.Add("WorkingSet and private bytes by process group (bytes, median of 3 samples; the total is app + WebView2 + seqd):")
$md.Add("")
$md.Add("| Group | Processes | Idle WorkingSet | Idle private | In-chat WorkingSet | In-chat private |")
$md.Add("|---|---|---|---|---|---|")
foreach ($g in @(@("app", "sequence-next.exe"), @("webview2", "msedgewebview2.exe"), @("seqd", "seqd.exe"), @("total", "total"))) {
  $n = $g[0]
  $cnt = if ($chat) { Mem $chat $n "Count" } elseif ($idle) { Mem $idle $n "Count" } else { "-" }
  $md.Add("| $($g[1]) | $cnt | $(Cell $idle $n 'Ws') | $(Cell $idle $n 'Private') | $(Cell $chat $n 'Ws') | $(Cell $chat $n 'Private') |")
}
$md.Add("")
$md.Add("The chat is one prompt to the fake claude from ``tests/fixtures/fake-bins``, sent through UI Automation (which makes WebView2 build its accessibility tree, so the in-chat figure includes that); the agent process itself is not counted. WorkingSet counts pages shared between processes once per process, so the sums are upper bounds. The profile is empty, so these are first-run figures.")
New-Item -ItemType Directory -Force -Path (Split-Path -Parent $Out) | Out-Null
[IO.File]::WriteAllText($Out, (($md -join "`n") + "`n"), (New-Object Text.UTF8Encoding $false))
Write-Host ""
$md | ForEach-Object { Write-Host $_ }
Write-Host ""
Write-Host "Wrote $Out"
if ($over.Count) { Write-Host "OVER BUDGET: $($over -join ', ')" -ForegroundColor Red; exit 1 }
exit 0
