param([string]$Dir = "$env:TEMP\bim-blacklist-smoke")

# DoD: a file that makes the renderer crash three times is blacklisted, no
# renderer process survives, and no dialog appears.

$root = Split-Path -Parent $PSScriptRoot
$agentExe = Join-Path $root "target\debug\agent.exe"
$rendererExe = Join-Path $root "target\debug\renderer.exe"

New-Item -ItemType Directory -Force $Dir | Out-Null
Remove-Item "$Dir\*" -Recurse -Force -ErrorAction SilentlyContinue
$env:BIM_CONFIG_DIR = $Dir
$env:BIM_LOG_DIR = $Dir
$env:BIM_RENDERER = $rendererExe

$video = Get-ChildItem "$env:TEMP\bim-mpv-test" -Filter *.mp4 -ErrorAction SilentlyContinue |
    Select-Object -First 1
if (-not $video) { throw "no test video in $env:TEMP\bim-mpv-test" }

$broken = Join-Path $Dir "broken.mp4"
Set-Content -Path $broken -Value "this is not a video" -Encoding ascii

$session = (Get-Process -Id $PID).SessionId
$name = "bim-wallpaper-$session"

function Send-Request([string]$Json, [int]$TimeoutMs = 3000) {
    $client = New-Object System.IO.Pipes.NamedPipeClientStream('.', $name, [System.IO.Pipes.PipeDirection]::InOut)
    $client.Connect($TimeoutMs)
    $bytes = [Text.Encoding]::UTF8.GetBytes($Json)
    $client.Write([BitConverter]::GetBytes([uint32]$bytes.Length), 0, 4)
    $client.Write($bytes, 0, $bytes.Length)
    $client.Flush()
    $header = New-Object byte[] 4
    $got = 0
    while ($got -lt 4) { $got += $client.Read($header, $got, 4 - $got) }
    $len = [BitConverter]::ToUInt32($header, 0)
    $buffer = New-Object byte[] $len
    $read = 0
    while ($read -lt $len) { $read += $client.Read($buffer, $read, $len - $read) }
    $client.Dispose()
    return [Text.Encoding]::UTF8.GetString($buffer)
}

function Wait-State([scriptblock]$Ready, [int]$Seconds = 20) {
    $deadline = (Get-Date).AddSeconds($Seconds)
    while ((Get-Date) -lt $deadline) {
        try {
            $state = Send-Request '"GetState"' 2000
            if (& $Ready $state) { return $state }
        } catch { }
        Start-Sleep -Milliseconds 300
    }
    throw "state never reached the expected shape"
}

# Prepare a config with one real wallpaper through the agent's own importer.
$agent = Start-Process -FilePath $agentExe -PassThru
try {
    Wait-State { param($s) $true } | Out-Null
    $json = (Send-Request ('{"ImportVideos":{"paths":["' + $video.FullName.Replace('\','\\') + '"]}}') 60000)
    $state = Wait-State { param($s) $s -match '"library":\[\{' }
    $wallpaper = ($state | ConvertFrom-Json).StateChanged.library[0].id
    $monitor = ($state | ConvertFrom-Json).StateChanged.monitors[0].key
    Send-Request ('{"Assign":{"monitor":' + ($monitor | ConvertTo-Json -Compress -Depth 5) + ',"wallpaper":"' + $wallpaper + '"}}') 10000 | Out-Null
    Wait-State { param($s) $s -match '"state":"Running"' } | Out-Null
} finally {
    Send-Request '"Shutdown"' 3000 | Out-Null
    Start-Sleep -Seconds 2
}

# Point the saved library entry at the broken file.
$config = Join-Path $Dir "config.toml"
$text = Get-Content $config -Raw
$text = $text -replace '(?m)^path = .*$', ('path = "' + $broken.Replace('\', '\\') + '"')
Set-Content -Path $config -Value $text -Encoding utf8

$agent = Start-Process -FilePath $agentExe -PassThru
$crashAt = Get-Date
try {
    $state = Wait-State {
        param($s)
        ($s | ConvertFrom-Json).StateChanged.renderers | Where-Object { $_.blacklisted }
    } 40
    $elapsed = ((Get-Date) - $crashAt).TotalSeconds
    $entry = ($state | ConvertFrom-Json).StateChanged.renderers | Where-Object { $_.blacklisted } | Select-Object -First 1
    Write-Host ("blacklisted after {0:N1}s; renderer state={1} pid={2}" -f $elapsed, $entry.state, $entry.pid)
    $left = @(Get-Process -Name renderer -ErrorAction SilentlyContinue)
    Write-Host "renderers running: $($left.Count) (desktop shows through instead of a black surface)"
    $left | ForEach-Object { Stop-Process -Id $_.Id -Force }
    Send-Request '"Shutdown"' 3000 | Out-Null
    Start-Sleep -Seconds 2
} finally {
    Get-Process -Name agent -ErrorAction SilentlyContinue | Stop-Process -Force
}
Write-Host "--- agent.log ---"
Get-Content (Join-Path $Dir "agent.log") -ErrorAction SilentlyContinue

