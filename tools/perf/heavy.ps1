<#
.SYNOPSIS
  Runs one heavy step inside a program slot (.heavy/slot1..5: mkdir is the lock, owner.txt says who),
  waiting for a free slot, and always frees it. The step is a PowerShell script file run in this process.

  powershell -NoProfile -ExecutionPolicy Bypass -File tools/perf/heavy.ps1 -Owner "build release" -Step <step.ps1> -Logs <dir>
  Steps take -Logs; anything else they need comes from environment variables they document.
#>
param(
  [Parameter(Mandatory = $true)][string]$Owner,
  [Parameter(Mandatory = $true)][string]$Step,
  [Parameter(Mandatory = $true)][string]$Logs,
  [string]$Heavy = 'C:/Users/pcuser/Projects/sequence/workspaces/.heavy',
  [int]$WaitSeconds = 20
)
$ErrorActionPreference = 'Continue'
$slot = $null
$waited = [Diagnostics.Stopwatch]::StartNew()
while (-not $slot) {
  foreach ($n in 1..5) {
    try {
      New-Item -ItemType Directory "$Heavy/slot$n" -ErrorAction Stop | Out-Null
      Set-Content "$Heavy/slot$n/owner.txt" "perf-research $Owner $((Get-Date).ToUniversalTime().ToString('s'))Z"
      $slot = "$Heavy/slot$n"
      break
    } catch {}
  }
  if (-not $slot) { Start-Sleep -Seconds $WaitSeconds }
}
Write-Output ("slot {0} after {1:N0} s wait" -f $slot, $waited.Elapsed.TotalSeconds)
$code = 0
try {
  & $Step -Logs $Logs
  $code = $LASTEXITCODE
} finally {
  Remove-Item -LiteralPath $slot -Recurse -Force -Confirm:$false
}
exit $code
