<#
.SYNOPSIS
  Sequence Next: check a Windows machine, install what is missing, build the sidecar and the app.
  Safe to run again: it installs and rebuilds only what is not already in place.

.DESCRIPTION
  Run from the repo root:   powershell -ExecutionPolicy Bypass -File scripts\setup-windows.ps1
  Needs: Rust (rustup, MSVC host), Node.js 18+, Git, Visual Studio Build Tools (C++ workload),
  the WebView2 runtime. Missing ones are installed with winget; present ones are left alone.
  The script never elevates itself. Only Build Tools, Node.js, Git and WebView2 may show a UAC
  prompt (winget asks), and only when they are missing. With everything present no admin is used.

  -CheckOnly    report what is present or missing and exit (0 = all present). Changes nothing.
  -SkipInstall  never call winget; stop with the list of what is missing.
  -Copy         build from a copy of the repo at -Dest (no prompt). Use it for OneDrive folders.
  -NoCopy       build in place, even under OneDrive.
  -Dest         where -Copy puts the repo (default C:\dev\sequence-next). Refused when it is a
                drive root, contains or is inside the repo, or is a non-empty folder that is not
                an earlier copy (the copy mirrors, which deletes extra files there).
  Without -Copy / -NoCopy, a repo under OneDrive asks first. A run with no console input must
  pass one of the two.
#>
[CmdletBinding()]
param(
  [switch]$SkipInstall,
  [switch]$CheckOnly,
  [switch]$Copy,
  [switch]$NoCopy,
  [string]$Dest = "C:\dev\sequence-next"
)
$ErrorActionPreference = "Stop"
Set-StrictMode -Version 2.0
$root = Split-Path -Parent $PSScriptRoot

function Fail([string]$what, [string]$fix = "") {
  Write-Host "ERROR: $what" -ForegroundColor Red
  if ($fix) { Write-Host "  Next: $fix" -ForegroundColor Yellow }
  exit 1
}
function Have([string]$cmd) { [bool](Get-Command $cmd -ErrorAction SilentlyContinue) }
# Text output of a native command. PowerShell 5.1 turns native stderr into a terminating error
# under $ErrorActionPreference = Stop, so the preference is relaxed while it runs.
function Capture([scriptblock]$run) {
  $old = $ErrorActionPreference
  $ErrorActionPreference = "Continue"
  try { return (& $run 2>&1 | Out-String) } finally { $ErrorActionPreference = $old }
}
# A native command that fails does not stop PowerShell 5.1; check its exit code.
function Step([string]$what, [scriptblock]$run) {
  Write-Host "==> $what"
  & $run
  if ($LASTEXITCODE -ne 0) { Fail "$what failed (exit code $LASTEXITCODE)." "read the output above, fix it, run this script again." }
}
function Update-SessionPath {
  $p = @([Environment]::GetEnvironmentVariable("Path", "Machine"), [Environment]::GetEnvironmentVariable("Path", "User"))
  $cargo = Join-Path $env:USERPROFILE ".cargo\bin"
  if (Test-Path $cargo) { $p += $cargo }
  $env:Path = ($p | Where-Object { $_ }) -join ";"
}

function Test-Node {
  if (-not (Have node)) { return $false }
  $major = ((Capture { node --version }).Trim() -replace '^v', '').Split('.')[0]
  return ($major -match '^\d+$') -and ([int]$major -ge 18)
}
function Test-VsBuildTools {
  $vw = Join-Path ${env:ProgramFiles(x86)} "Microsoft Visual Studio\Installer\vswhere.exe"
  if (-not (Test-Path $vw)) { return $false }
  $found = Capture { & $vw -products * -latest -requires Microsoft.VisualStudio.Component.VC.Tools.x86.x64 -property installationPath }
  return [bool]$found.Trim()
}
function Test-WebView2 {
  $k = "{F3017226-FE2A-4295-8BDF-00C3A9A7E4C5}"
  foreach ($p in "HKLM:\SOFTWARE\WOW6432Node\Microsoft\EdgeUpdate\Clients\$k", "HKLM:\SOFTWARE\Microsoft\EdgeUpdate\Clients\$k", "HKCU:\Software\Microsoft\EdgeUpdate\Clients\$k") {
    $v = Get-ItemProperty -Path $p -Name pv -ErrorAction SilentlyContinue
    if ($v -and $v.pv -and $v.pv -ne "0.0.0.0") { return $true }
  }
  return $false
}

$prereqs = @(
  @{ Name = "Rust (rustup, cargo)"; Test = { (Have cargo) -and (Have rustc) }; Id = "Rustlang.Rustup"; Extra = @(); Uac = $false }
  @{ Name = "Node.js 18 or newer"; Test = { Test-Node }; Id = "OpenJS.NodeJS.LTS"; Extra = @(); Uac = $true }
  @{ Name = "Git"; Test = { Have git }; Id = "Git.Git"; Extra = @(); Uac = $true }
  @{ Name = "Visual Studio Build Tools (C++)"; Test = { Test-VsBuildTools }; Id = "Microsoft.VisualStudio.2022.BuildTools"; Uac = $true
     Extra = @("--override", "--quiet --wait --norestart --add Microsoft.VisualStudio.Workload.VCTools --includeRecommended") }
  @{ Name = "WebView2 runtime"; Test = { Test-WebView2 }; Id = "Microsoft.EdgeWebView2Runtime"; Extra = @(); Uac = $true }
)

Write-Host "Sequence Next setup. Source: $root"
Update-SessionPath
$missing = @($prereqs | Where-Object { -not (& $_.Test) })
foreach ($p in $prereqs) { Write-Host ("  {0,-34} {1}" -f $p.Name, $(if ($missing -contains $p) { "MISSING" } else { "ok" })) }
if ($CheckOnly) { exit $(if ($missing.Count) { 1 } else { 0 }) }

# OneDrive syncs target\ and node_modules\ (tens of thousands of files) and locks files mid-build.
$od = @($env:OneDrive, $env:OneDriveConsumer, $env:OneDriveCommercial) | Where-Object { $_ }
$underOneDrive = ($root -match '\\OneDrive') -or [bool]($od | Where-Object { $root.StartsWith($_, [StringComparison]::OrdinalIgnoreCase) })
if ($Copy -and $NoCopy) { Fail "-Copy and -NoCopy together." "pass only one." }
$doCopy = $Copy
if (-not $Copy -and -not $NoCopy -and $underOneDrive) {
  Write-Warning "This folder is under OneDrive: $root (it would sync target\ and node_modules\ and lock files during the build)."
  if ([Console]::IsInputRedirected) { Fail "no console input to ask about the OneDrive copy." "pass -Copy (build from a copy at $Dest) or -NoCopy." }
  $ans = Read-Host "Copy the source to $Dest and build there? [Y/n]"
  $doCopy = ($ans -eq "" -or $ans -match '^[Yy]')
}
if ($doCopy) {
  $s = [IO.Path]::GetFullPath($root).TrimEnd('\')
  $d = [IO.Path]::GetFullPath($Dest).TrimEnd('\')
  if ($d -ieq [IO.Path]::GetPathRoot($d).TrimEnd('\')) { Fail "-Dest is a drive root: $Dest" "choose a folder such as C:\dev\sequence-next." }
  if ($d -ieq $s -or $d.StartsWith("$s\", [StringComparison]::OrdinalIgnoreCase) -or $s.StartsWith("$d\", [StringComparison]::OrdinalIgnoreCase)) {
    Fail "-Dest and the repo contain each other: $Dest" "choose a folder outside the repo."
  }
  if ((Test-Path $d) -and (Get-ChildItem -Force $d | Select-Object -First 1) -and -not (Test-Path (Join-Path $d "scripts\setup-windows.ps1"))) {
    Fail "-Dest exists, is not empty and is not a copy of this repo: $Dest" "the copy mirrors the repo and would delete the files there. Choose an empty folder."
  }
  New-Item -ItemType Directory -Force -Path $d | Out-Null
  robocopy $root $d /MIR /XD node_modules target dist .git\objects\pack-tmp /NFL /NDL /NJH /NJS | Out-Null
  if ($LASTEXITCODE -ge 8) { Fail "robocopy failed (exit code $LASTEXITCODE)." "check disk space and that $Dest is writable." }
  Write-Host "Copied. Continuing in $d"
  $psExe = (Get-Process -Id $PID).Path
  $again = @("-NoCopy"); if ($SkipInstall) { $again += "-SkipInstall" }
  & $psExe -NoProfile -ExecutionPolicy Bypass -File (Join-Path $d "scripts\setup-windows.ps1") @again
  exit $LASTEXITCODE
}

if ($missing.Count) {
  $names = ($missing | ForEach-Object { $_.Name }) -join ", "
  if ($SkipInstall) { Fail "missing: $names" "install them, or run again without -SkipInstall." }
  if (-not (Have winget)) { Fail "winget not found, and these are missing: $names" "install 'App Installer' from the Microsoft Store, then run this script again." }
  foreach ($p in $missing) {
    if ($p.Uac) { Write-Host "    $($p.Name): winget may show a UAC prompt." }
    $extra = $p.Extra
    Step "winget install $($p.Id)" {
      winget install --id $p.Id -e --accept-package-agreements --accept-source-agreements --silent @extra
      # Already installed and no newer version are not failures: the check below decides.
      $global:LASTEXITCODE = 0
    }
    Update-SessionPath
    if (-not (& $p.Test)) {
      Fail "$($p.Name) is still not usable after winget." "open a new terminal and run this script again; if it persists, install it by hand (winget id $($p.Id))."
    }
  }
}

if (-not (Have rustup)) { Fail "rustup not on PATH." "open a new terminal and run this script again." }
if ((Capture { rustup show active-toolchain }) -match "no active toolchain|error:") { Step "rustup default stable" { rustup default stable } }
$triple = (rustc -vV | Select-String '^host: (.+)$').Matches[0].Groups[1].Value
if ($triple -ne "x86_64-pc-windows-msvc") {
  Fail "Rust host is $triple, the build needs x86_64-pc-windows-msvc." "run: rustup set default-host x86_64-pc-windows-msvc ; rustup default stable"
}
if (-not ((Capture { rustup target list --installed }) -match [regex]::Escape($triple))) { Step "rustup target add $triple" { rustup target add $triple } }
if (-not (Have cargo-tauri)) { Step "cargo install tauri-cli" { cargo install tauri-cli --version "^2" --locked } }

Set-Location $root
$ui = Join-Path $root "app\ui"
$stamp = Join-Path $ui "node_modules\.package-lock.json"
if (-not (Test-Path $stamp) -or (Get-Item $stamp).LastWriteTime -lt (Get-Item (Join-Path $ui "package-lock.json")).LastWriteTime) {
  Step "npm ci (app\ui)" { npm --prefix app\ui ci }
} else { Write-Host "==> UI dependencies are current" }
Step "build the seqd sidecar -> app\src-tauri\binaries\seqd-$triple.exe" { node scripts\sidecar.mjs release }
Push-Location app\src-tauri
try { Step "cargo tauri build (release, NSIS installer)" { cargo tauri build } } finally { Pop-Location }

$target = if ($env:CARGO_TARGET_DIR) { $env:CARGO_TARGET_DIR } else { Join-Path $root "target" }
$exe = Join-Path $target "release\sequence-next.exe"
if (-not (Test-Path $exe)) { Fail "the build reported success but $exe is missing." "check CARGO_TARGET_DIR and the cargo tauri output above." }
Write-Host ""
Write-Host "Done."
Write-Host "  App:       $exe (seqd.exe next to it)"
Write-Host "  Installer: $(Join-Path $target 'release\bundle\nsis')"
Write-Host "Run tests:   cargo test --workspace ; npm --prefix app\ui test"
Write-Host "Measure:     powershell -File scripts\measure-footprint.ps1"
