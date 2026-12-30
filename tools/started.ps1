# Name, memory and age of Nova and of all that it started and that is still there, on Windows:
#   powershell -ExecutionPolicy Bypass -File tools\started.ps1
# Memory is what each holds for itself alone. Only names, never the words behind them.
$all = @{}
Get-CimInstance Win32_Process | ForEach-Object { $all[[uint32]$_.ProcessId] = $_ }
function IsNova($it) { $it.Name -match '^nova(-host|-window)?\.exe$' }
# A number is given again to another program: a parent is older than what it started.
function Below($it) {
    for ($n = 0; $it -and $n -lt 40; $n++) {
        if (IsNova $it) { return $true }
        $up = $all[[uint32]$it.ParentProcessId]
        if (-not $up -or $up.CreationDate -gt $it.CreationDate) { return $false }
        $it = $up
    }
    $false
}
$now = Get-Date
$rows = foreach ($it in ($all.Values | Sort-Object CreationDate)) {
    if (-not $it.CreationDate -or -not (Below $it)) { continue }
    $words = [string]$it.CommandLine
    $name = $it.Name
    if (IsNova $it) {
        $name = if ($words -match '^("[^"]*"|\S+)\s+"?host\b') { 'Nova, its engine' } elseif ($words -match '^("[^"]*"|\S+)\s+"?mcp\b') { 'Nova, tools of an agent' } else { 'Nova, its window' }
    } elseif ($name -match '^(node|bun|deno|python)\.exe$' -and $words -match '^("[^"]*"|\S+)\s+("[^"]*"|[^-\s]\S*)') {
        $name = "$name $(Split-Path -Leaf $Matches[2].Trim('"'))"
    }
    $age = $now - $it.CreationDate
    [pscustomobject]@{ name = $name; MB = [math]::Round($it.PrivatePageCount / 1MB, 1); age = '{0}.{1:hh\:mm\:ss}' -f $age.Days, $age }
}
$rows | Format-Table -AutoSize | Out-String -Width 200
"$(@($rows).Count) programs, $([math]::Round(($rows | Measure-Object MB -Sum).Sum)) MB"
