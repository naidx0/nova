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
#   -NoPath           do not put seqd on your PATH
#   -PathKey <key>    the registry key whose Path gets seqd's folder (tests point it at a key of their own)
# $env:SEQ_BASE_URL overrides where the builds are fetched from (a mirror, or a test's local folder as file:///).
# $env:NOVA_VERSION (0.3.0 or v0.3.0) installs that release instead of the latest; $env:NOVA_INSTALL_DIR is the
# default -Prefix. seqd, Nova's command line, gets a seqd.cmd in <prefix>\bin, and that folder joins your user PATH.
param(
  [string]$Prefix = $(if ($env:NOVA_INSTALL_DIR) { $env:NOVA_INSTALL_DIR } else { Join-Path $env:LOCALAPPDATA 'Programs\SequenceNova' }),
  [switch]$DryRun,
  [switch]$NoOpen,
  [switch]$Fresh,
  [switch]$Yes,
  [switch]$NoPath,
  [string]$PathKey = 'HKCU:\Environment',
  [string]$StartMenu = (Join-Path $env:APPDATA 'Microsoft\Windows\Start Menu\Programs')
)
$ErrorActionPreference = 'Stop'
$ProgressPreference = 'SilentlyContinue'

function Fail([string]$m) { throw "Nova install: $m" }

# Sets System.AppUserModel.ID (PKEY_AppUserModel_ID, {9F4C2855-9F79-4B39-A8D0-E1D42DE1D5F3} 5) on a shortcut.
$shortcutId = @'
using System;
using System.Runtime.InteropServices;
using System.Runtime.InteropServices.ComTypes;

public static class NovaShortcut {
  [ComImport, Guid("00021401-0000-0000-C000-000000000046")]
  class ShellLink {}

  [StructLayout(LayoutKind.Sequential, Pack = 4)]
  struct PropertyKey { public Guid fmtid; public uint pid; }

  // A PROPVARIANT holding a VT_LPWSTR: the type at 0, the pointer at 8, 24 bytes in all on x64.
  [StructLayout(LayoutKind.Explicit, Size = 24)]
  struct PropVariant { [FieldOffset(0)] public ushort vt; [FieldOffset(8)] public IntPtr value; }

  [ComImport, InterfaceType(ComInterfaceType.InterfaceIsIUnknown), Guid("886D8EEB-8CF2-4446-8D02-CDBA1DBDCF99")]
  interface IPropertyStore {
    void GetCount(out uint count);
    void GetAt(uint index, out PropertyKey key);
    void GetValue(ref PropertyKey key, out PropVariant value);
    void SetValue(ref PropertyKey key, ref PropVariant value);
    void Commit();
  }

  public static void SetAppId(string path, string id) {
    object link = new ShellLink();
    try {
      ((IPersistFile)link).Load(path, 2);
      PropertyKey key = new PropertyKey();
      key.fmtid = new Guid("9F4C2855-9F79-4B39-A8D0-E1D42DE1D5F3");
      key.pid = 5;
      PropVariant value = new PropVariant();
      value.vt = 31;
      value.value = Marshal.StringToCoTaskMemUni(id);
      try {
        ((IPropertyStore)link).SetValue(ref key, ref value);
        ((IPropertyStore)link).Commit();
      } finally {
        Marshal.FreeCoTaskMem(value.value);
      }
      ((IPersistFile)link).Save(path, true);
    } finally {
      Marshal.ReleaseComObject(link);
    }
  }
}
'@

$base = if ($env:SEQ_BASE_URL) { $env:SEQ_BASE_URL.TrimEnd('/') } else { 'https://github.com/naidx0/nova/releases/latest/download' }
if ($env:NOVA_VERSION -and -not $env:SEQ_BASE_URL) {
  $v = $env:NOVA_VERSION -replace '^v', ''
  if ($v -notmatch '^(0|[1-9]\d*)\.(0|[1-9]\d*)\.(0|[1-9]\d*)$') { Fail "NOVA_VERSION must be a release such as 0.3.0, not $($env:NOVA_VERSION)" }
  $base = "https://github.com/naidx0/nova/releases/download/v$v"
}
$bin = Join-Path $Prefix 'bin'
$triple = 'x86_64-pc-windows-msvc'
$asset = "Nova-$triple.zip"
$id = 'app.sequence.next'

# Nova's data and nothing else: the app's store and seqd's folder.
$data = @((Join-Path $env:APPDATA $id), (Join-Path $env:LOCALAPPDATA $id), (Join-Path $env:USERPROFILE '.sequence')) | Where-Object { Test-Path -LiteralPath $_ }

if ($DryRun) {
  Write-Output "would download $base/$asset and its checksum, check it, install $Prefix and add Nova to $StartMenu"
  if (-not $NoPath) { Write-Output "would put seqd on your PATH ($bin)" }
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
  $lnkPath = Join-Path $StartMenu 'Nova.lnk'
  $shell = New-Object -ComObject WScript.Shell
  $lnk = $shell.CreateShortcut($lnkPath)
  $lnk.TargetPath = Join-Path $Prefix 'sequence.exe'
  $lnk.WorkingDirectory = $Prefix
  # Nova's own .ico, not the exe's: Windows caches an exe's icon by its path, so an update over a build that wore
  # Electron's icon would keep showing it.
  $ico = Join-Path $Prefix 'resources\app\icons\nova.ico'
  if (Test-Path -LiteralPath $ico) { $lnk.IconLocation = "$ico,0" }
  $lnk.Save()
  # The AppUserModelID main.cjs gives Nova's windows: without the same id on the shortcut, a pinned Nova and the
  # running one are two taskbar buttons. WScript.Shell cannot set it, so the shortcut's property store does.
  if (-not ('NovaShortcut' -as [type])) { Add-Type -TypeDefinition $shortcutId }
  [NovaShortcut]::SetAppId($lnkPath, $id)

  # seqd on the PATH without the app's own DLLs: a one-line shim in bin, and only bin joins the user PATH.
  New-Item -ItemType Directory -Force $bin | Out-Null
  Set-Content -LiteralPath (Join-Path $bin 'seqd.cmd') -Value '@"%~dp0..\seqd.exe" %*' -Encoding Ascii
  if (-not $NoPath) {
    $key = Get-Item -LiteralPath $PathKey
    # Read the raw value so %VARIABLES% in it stay unexpanded, and write it back as the same expandable kind.
    $old = [string]$key.GetValue('Path', '', 'DoNotExpandEnvironmentNames')
    $parts = @($old -split ';' | Where-Object { $_ })
    if ($parts -notcontains $bin) {
      New-ItemProperty -LiteralPath $PathKey -Name Path -PropertyType ExpandString -Value (($parts + $bin) -join ';') -Force | Out-Null
      # Setting any user variable tells open programs (Explorer, new terminals) that the environment changed.
      [Environment]::SetEnvironmentVariable('NovaInstallPathChanged', $null, 'User')
      Write-Output "Added $bin to your PATH (open a new terminal to run seqd)"
    }
    if (($env:Path -split ';') -notcontains $bin) { $env:Path = "$env:Path;$bin" }
  }
} finally {
  Remove-Item -LiteralPath $tmp -Recurse -Force -ErrorAction SilentlyContinue
}
Write-Output "Installed $Prefix"
if ($NoOpen) {
  Write-Output "Open it from the Start menu (Nova), or: & '$Prefix\sequence.exe'"
} else {
  Start-Process -FilePath (Join-Path $Prefix 'sequence.exe') -WorkingDirectory $Prefix -NoNewWindow
}
