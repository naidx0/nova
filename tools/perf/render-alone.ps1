<#
.SYNOPSIS
  The isolation gate for scene renders: every variant in its own process (`--scene <id> --theme --chrome --shot`),
  -Parallel at a time, so no state can leak from one scene into the next. The variant list is taken from the file
  names of a previous full run (-From), whose renders it can then be compared with (compare_pngs.py).

  powershell -NoProfile -ExecutionPolicy Bypass -File tools/perf/render-alone.ps1 -Exe <sequence.exe with shot> -From <dir> -Out <dir> [-Parallel 4]
#>
param(
  [Parameter(Mandatory = $true)][string]$Exe,
  [Parameter(Mandatory = $true)][string]$From,
  [Parameter(Mandatory = $true)][string]$Out,
  [int]$Parallel = 4
)
$ErrorActionPreference = 'Stop'
New-Item -ItemType Directory -Force $Out | Out-Null
$names = Get-ChildItem $From -Filter *.png | ForEach-Object { $_.BaseName } | Sort-Object
$sw = [Diagnostics.Stopwatch]::StartNew()
$running = @()
$failed = 0
foreach ($n in $names) {
  $id = $n -replace '-win', '' -replace '-dark', ''
  $theme = if ($n -like '*-dark') { 'dark' } else { 'light' }
  $chrome = if ($n -like '*-win*') { 'win' } else { 'mac' }
  while (@($running | Where-Object { -not $_.HasExited }).Count -ge $Parallel) { Start-Sleep -Milliseconds 50 }
  $p = Start-Process -FilePath $Exe -ArgumentList "--scene $id --theme $theme --chrome $chrome --shot $Out/$n.png" -PassThru -NoNewWindow -RedirectStandardOutput "$Out/$n.out" -RedirectStandardError "$Out/$n.err"
  $null = $p.Handle
  $running += $p
}
$running | ForEach-Object { $_.WaitForExit(); if ($_.ExitCode -ne 0) { $failed++ } }
Remove-Item "$Out/*.out", "$Out/*.err" -ErrorAction SilentlyContinue
"render-alone variants={0} failed={1} parallel={2} secs={3:N1}" -f $names.Count, $failed, $Parallel, $sw.Elapsed.TotalSeconds
