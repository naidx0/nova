# Measures seq-relay memory: idle, with 2 clients in a room, and after forwarding 1000 frames of 4 KB.
# Usage: powershell -NoProfile -File scripts/measure-relay.ps1 [-Exe <path to seq-relay.exe>] [-Port 7979]
# Needs node 22+ (global WebSocket). Talks to 127.0.0.1 only. Temporary files go to %TEMP%\seq-relay-measure.
param([string]$Exe = [System.IO.Path]::Combine($PSScriptRoot, '..', 'target', 'release', 'seq-relay.exe'), [int]$Port = 7979)
$scripts = $PSScriptRoot
$dir = Join-Path $env:TEMP 'seq-relay-measure'
New-Item -ItemType Directory -Force $dir | Out-Null
$err = Join-Path $dir 'relay.err'
$relay = Start-Process -FilePath $Exe -ArgumentList @('--listen', "127.0.0.1:$Port") -PassThru -NoNewWindow -RedirectStandardError $err
function Snap($label) {
    $p = Get-Process -Id $relay.Id
    $p.Refresh()
    "{0}: WorkingSet {1} B, PrivateBytes {2} B, Threads {3}" -f $label, $p.WorkingSet64, $p.PrivateMemorySize64, $p.Threads.Count
}
function WaitFor($file, $text, $secs) {
    $end = (Get-Date).AddSeconds($secs)
    while ((Get-Date) -lt $end) {
        if ((Test-Path $file) -and ((Get-Content $file -Raw) -match $text)) { return $true }
        Start-Sleep -Milliseconds 100
    }
    return $false
}
try {
    if (-not (WaitFor $err 'listening' 10)) { throw "relay did not start: $(Get-Content $err -Raw)" }
    Start-Sleep -Seconds 2
    Snap 'idle, no clients'
    $out1 = Join-Path $dir 'clients1.out'
    $c1 = Start-Process -FilePath node -ArgumentList @((Join-Path $scripts 'relay-clients.mjs'), "ws://127.0.0.1:$Port", '2', '0') -PassThru -NoNewWindow -RedirectStandardOutput $out1
    if (-not (WaitFor $out1 'idle' 20)) { throw "clients did not join: $(Get-Content $out1 -Raw)" }
    Start-Sleep -Seconds 2
    Snap 'idle, 2 clients in one room'
    $out2 = Join-Path $dir 'clients2.out'
    $c2 = Start-Process -FilePath node -ArgumentList @((Join-Path $scripts 'relay-clients.mjs'), "ws://127.0.0.1:$Port", '2', '1000', '4096') -PassThru -NoNewWindow -RedirectStandardOutput $out2
    if (-not (WaitFor $out2 'idle' 60)) { throw "forwarding did not finish: $(Get-Content $out2 -Raw)" }
    Start-Sleep -Seconds 2
    Snap 'after forwarding 1000 frames of 4 KB, 4 clients connected'
    (Get-Content $out2 -Raw).Trim()
} finally {
    foreach ($p in @($c1, $c2, $relay)) { if ($p -and -not $p.HasExited) { Stop-Process -Id $p.Id -Force -ErrorAction SilentlyContinue } }
}
