# Installs Nova on Windows 10 or 11, for you alone and without an administrator:
#   irm https://github.com/naidx0/nova/releases/latest/download/install.ps1 | iex
# It fetches one file, packed when it can, checks its sum and starts it. Nova then puts itself into your Start menu and into
# the list of installed programs. $env:NOVA_FROM names another folder to fetch from.
& {
    $ErrorActionPreference = 'Stop'
    # The bar of Windows PowerShell makes a download many times slower.
    $ProgressPreference = 'SilentlyContinue'
    [Net.ServicePointManager]::SecurityProtocol = [Net.ServicePointManager]::SecurityProtocol -bor [Net.SecurityProtocolType]::Tls12
    $from = if ($env:NOVA_FROM) { $env:NOVA_FROM.TrimEnd('/') } else { 'https://github.com/naidx0/nova/releases/latest/download' }
    if (-not [Environment]::Is64BitOperatingSystem) { throw 'Nova needs 64-bit Windows.' }
    $room = Join-Path ([IO.Path]::GetTempPath()) ('nova-install-' + [Guid]::NewGuid().ToString('N'))
    New-Item -ItemType Directory -Path $room | Out-Null
    try {
        Write-Host 'Downloading Nova'
        $file = Join-Path $room 'Nova.exe'
        $sums = Join-Path $room 'sums'
        Invoke-WebRequest "$from/SHA256SUMS" -OutFile $sums -UseBasicParsing
        $line = Get-Content $sums | Where-Object { ($_ -split '\s+')[1] -eq 'Nova.exe' } | Select-Object -First 1
        $want = if ($line) { ($line -split '\s+')[0] } else { '' }
        $right = $false
        try {
            # The same file, packed: little more than a third of it. Whatever is wrong with it, the whole one comes instead.
            Invoke-WebRequest "$from/Nova.exe.gz" -OutFile "$file.gz" -UseBasicParsing
            $packed = $opens = $to = $null
            try {
                $packed = [IO.File]::OpenRead("$file.gz")
                $opens = New-Object IO.Compression.GZipStream $packed, ([IO.Compression.CompressionMode]::Decompress)
                $to = [IO.File]::Create($file)
                $opens.CopyTo($to)
            } finally {
                foreach ($it in $to, $opens, $packed) { if ($it) { $it.Dispose() } }
            }
            $right = (Get-FileHash $file -Algorithm SHA256).Hash -eq $want
        } catch { }
        if (-not $right) {
            Invoke-WebRequest "$from/Nova.exe" -OutFile $file -UseBasicParsing
            $right = (Get-FileHash $file -Algorithm SHA256).Hash -eq $want
        }
        if (-not $right) {
            throw 'The downloaded file does not match the published one. Nothing was installed.'
        }
        # It copies itself to its place first and comes back when that is done.
        Start-Process $file
        Write-Host 'Nova is opening. You can find it in the Start menu.'
        Start-Sleep -Seconds 5
    } finally {
        # What still runs from here cannot go yet. Windows clears this folder by itself.
        Remove-Item $room -Recurse -Force -ErrorAction SilentlyContinue
    }
}
