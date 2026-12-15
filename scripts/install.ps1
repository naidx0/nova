# Install Nova on Windows, in one paste (PowerShell):
#
#   irm https://github.com/naidx0/nova/releases/latest/download/install.ps1 | iex
#
# It downloads Nova-x86_64-pc-windows-msvc.zip and its checksum, checks the SHA-256 before anything is unpacked, puts
# sequence.exe and seqd.exe in %LOCALAPPDATA%\Programs\SequenceNova (per user, no admin), adds Nova to the Start menu
# and opens it. A Nova already running from that folder is closed first. The build is not signed yet (docs/SIGNING.md):
# SmartScreen may ask once ("More info", then "Run anyway"). A first install opens on the first-run screens; your data
# stays where it is unless you ask for -Fresh.
#
# With flags: & ([scriptblock]::Create((irm <url>))) -Fresh
#   -Prefix <dir>     install there instead
#   -DryRun           say what it would do and stop
#   -NoOpen           do not open Nova afterwards
#   -Fresh            also remove Nova's own data (chats, settings, its .sequence folder) first; it lists exactly what
#                     it removes and asks once (-Yes answers for you)
#   -StartMenu <dir>  where the shortcut goes (tests point it at a temp folder)
# $env:SEQ_BASE_URL overrides where the builds are fetched from (a mirror, or a test's local folder as file:///).
param(
  [string]$Prefix = (Join-Path $env:LOCALAPPDATA 'Programs\SequenceNova'),
  [switch]$DryRun,
  [switch]$NoOpen,
  [switch]$Fresh,
  [switch]$Yes,
  [string]$StartMenu = (Join-Path $env:APPDATA 'Microsoft\Windows\Start Menu\Programs')
)
$ErrorActionPreference = 'Stop'
$ProgressPreference = 'SilentlyContinue'

function Fail([string]$m) { throw "Nova install: $m" }

$base = if ($env:SEQ_BASE_URL) { $env:SEQ_BASE_URL.TrimEnd('/') } else { 'https://github.com/naidx0/nova/releases/latest/download' }
$triple = 'x86_64-pc-windows-msvc'
$asset = "Nova-$triple.zip"
$id = 'app.sequence.next'

# Nova's data and nothing else: the app's store and seqd's folder.
$data = @((Join-Path $env:APPDATA $id), (Join-Path $env:LOCALAPPDATA $id), (Join-Path $env:USERPROFILE '.sequence')) | Where-Object { Test-Path -LiteralPath $_ }

if ($DryRun) {
  Write-Output "would download $base/$asset and its checksum, check it, install $Prefix and add Nova to $StartMenu"
  if ($Fresh) {
    if ($data) { Write-Output 'would remove:'; $data | ForEach-Object { Write-Output "  $_" } } else { Write-Output 'no Nova data to remove' }
  }
  return
}

function Fetch([string]$name, [string]$to) {
  if ($base -like 'file:*') {
    $src = ([Uri]"$base/$name").LocalPath
    if (-not (Test-Path -LiteralPath $src)) { Fail "could not download $base/$name" }
    Copy-Item -LiteralPath $src $to
  } else {
    [Net.ServicePointManager]::SecurityProtocol = [Net.SecurityProtocolType]::Tls12
    try { Invoke-WebRequest -UseBasicParsing -Uri "$base/$name" -OutFile $to } catch { Fail "could not download $base/$name" }
  }
}

if ($Fresh -and $data) {
  Write-Output "-Fresh removes Nova's data, and nothing else:"
  $data | ForEach-Object { Write-Output "  $_" }
  if (-not $Yes) {
    $answer = ''
    try { $answer = Read-Host 'Remove these? [y/N]' } catch { $answer = '' }
    if ($answer -notmatch '^(y|yes)$') { Fail 'nothing was removed or installed (answer y, or pass -Yes)' }
  }
  $data | ForEach-Object { Remove-Item -LiteralPath $_ -Recurse -Force }
  Write-Output "Removed Nova's data"
}

$tmp = Join-Path ([IO.Path]::GetTempPath()) ("nova-install-" + [Guid]::NewGuid().ToString('N'))
New-Item -ItemType Directory -Force $tmp | Out-Null
try {
  Write-Output "Downloading $asset"
  Fetch $asset (Join-Path $tmp $asset)
  Fetch "$asset.sha256" (Join-Path $tmp "$asset.sha256")
  $want = ((Get-Content -Raw (Join-Path $tmp "$asset.sha256")).Trim() -split '\s+')[0].ToLowerInvariant()
  $sha = [Security.Cryptography.SHA256]::Create()
  $archive = [IO.File]::OpenRead((Join-Path $tmp $asset))
  try {
    $got = [BitConverter]::ToString($sha.ComputeHash($archive)).Replace('-', '').ToLowerInvariant()
  } finally {
    $archive.Dispose()
    $sha.Dispose()
  }
  if (-not $want -or $want -ne $got) { Fail 'the download does not match its checksum; nothing was installed' }

  $unpacked = Join-Path $tmp 'unpacked'
  Add-Type -AssemblyName System.IO.Compression.FileSystem
  [IO.Compression.ZipFile]::ExtractToDirectory((Join-Path $tmp $asset), $unpacked)
  foreach ($exe in 'sequence.exe', 'seqd.exe', 'seq-bridge.exe', 'resources/app/main.cjs') {
    if (-not (Test-Path -LiteralPath (Join-Path $unpacked $exe))) { Fail "the download is not a whole Nova (no $exe)" }
  }

  $full = [IO.Path]::GetFullPath($Prefix)
  $running = Get-Process sequence, seqd, seq-bridge -ErrorAction SilentlyContinue | Where-Object { $_.Path -and $_.Path.StartsWith($full, [StringComparison]::OrdinalIgnoreCase) }
  if ($running) { $running | Stop-Process -Force; Start-Sleep -Seconds 1 }
  New-Item -ItemType Directory -Force $Prefix | Out-Null
  Get-ChildItem -LiteralPath $unpacked -Force | Copy-Item -Destination $Prefix -Recurse -Force

  New-Item -ItemType Directory -Force $StartMenu | Out-Null
  $shell = New-Object -ComObject WScript.Shell
  $lnk = $shell.CreateShortcut((Join-Path $StartMenu 'Nova.lnk'))
  $lnk.TargetPath = Join-Path $Prefix 'sequence.exe'
  $lnk.WorkingDirectory = $Prefix
  $lnk.Save()
} finally {
  Remove-Item -LiteralPath $tmp -Recurse -Force -ErrorAction SilentlyContinue
}
Write-Output "Installed $Prefix"
if ($NoOpen) {
  Write-Output "Open it from the Start menu (Nova), or: & '$Prefix\sequence.exe'"
} else {
  Start-Process -FilePath (Join-Path $Prefix 'sequence.exe') -WorkingDirectory $Prefix -NoNewWindow
}
