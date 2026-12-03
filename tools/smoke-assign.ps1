param([string]$Dir = "$env:TEMP\bim-assign-smoke")

$root = Split-Path -Parent $PSScriptRoot
$agentExe = Join-Path $root "target\debug\agent.exe"
$rendererExe = Join-Path $root "target\debug\renderer.exe"

New-Item -ItemType Directory -Force $Dir | Out-Null
Remove-Item "$Dir\*" -Recurse -Force -ErrorAction SilentlyContinue
$env:BIM_CONFIG_DIR = $Dir
$env:BIM_LOG_DIR = $Dir
$env:BIM_RENDERER = $rendererExe

$videos = @(Get-ChildItem "$env:TEMP\bim-mpv-test" -Filter *.mp4 | Where-Object { $_.Name -notlike "broken*" })
if ($videos.Count -lt 2) { throw "need two test videos" }

$name = "bim-wallpaper-$((Get-Process -Id $PID).SessionId)"
function Send-Request([string]$Json, [int]$TimeoutMs = 8000) {
    $client = New-Object System.IO.Pipes.NamedPipeClientStream('.', $name, [System.IO.Pipes.PipeDirection]::InOut)
    $client.Connect($TimeoutMs)
    $bytes = [Text.Encoding]::UTF8.GetBytes($Json)
    $client.Write([BitConverter]::GetBytes([uint32]$bytes.Length), 0, 4)
    $client.Write($bytes, 0, $bytes.Length); $client.Flush()
    $header = New-Object byte[] 4; $got = 0
    while ($got -lt 4) { $got += $client.Read($header, $got, 4 - $got) }
    $len = [BitConverter]::ToUInt32($header, 0)
    $buffer = New-Object byte[] $len; $read = 0
    while ($read -lt $len) { $read += $client.Read($buffer, $read, $len - $read) }
    $client.Dispose(); [Text.Encoding]::UTF8.GetString($buffer)
}
function Wait-State([scriptblock]$Ready, [int]$Seconds = 20) {
    $deadline = (Get-Date).AddSeconds($Seconds)
    while ((Get-Date) -lt $deadline) {
        try { $s = Send-Request '"GetState"' 2000; if (& $Ready $s) { return $s } } catch { }
        Start-Sleep -Milliseconds 300
    }
    throw "state never reached the expected shape"
}

$agent = Start-Process -FilePath $agentExe -PassThru -WindowStyle Hidden
try {
    Wait-State { param($s) $true } | Out-Null
    $paths = ($videos | ForEach-Object { '"' + $_.FullName.Replace('\', '\\') + '"' }) -join ','
    Send-Request ('{"ImportVideos":{"paths":[' + $paths + ']}}') 60000 | Out-Null
    $state = Wait-State { param($s) ($s | ConvertFrom-Json).StateChanged.library.Count -ge 2 }
    $parsed = $state | ConvertFrom-Json
    $w1 = $parsed.StateChanged.library[0].id
    $w2 = $parsed.StateChanged.library[1].id
    $monitor = $parsed.StateChanged.monitors[0].key
    $monJson = $monitor | ConvertTo-Json -Compress -Depth 5

    Send-Request ('{"Assign":{"monitor":' + $monJson + ',"wallpaper":"' + $w1 + '"}}') 10000 | Out-Null
    $state = Wait-State { param($s) $s -match '"state":"Running"' }
    $before = ($state | ConvertFrom-Json).StateChanged.renderers[0]
    Write-Host "playing wallpaper1 pid=$($before.pid)"

    # Change the assignment to the second wallpaper.
    Send-Request ('{"Assign":{"monitor":' + $monJson + ',"wallpaper":"' + $w2 + '"}}') 10000 | Out-Null
    $state = Wait-State { param($s) ($s | ConvertFrom-Json).StateChanged.renderers[0].pid -ne $before.pid }
    $after = ($state | ConvertFrom-Json).StateChanged.renderers[0]
    Write-Host "restarted for wallpaper2 pid=$($after.pid) (was $($before.pid))"

    $metrics = (Send-Request '"GetMetrics"' 3000) | ConvertFrom-Json
    Write-Host "metrics after restart: $($metrics.Metrics.Count) entries"
    Send-Request '"Shutdown"' 3000 | Out-Null
    Start-Sleep -Seconds 2
} finally {
    Get-Process -Name agent,renderer -ErrorAction SilentlyContinue | Stop-Process -Force
}
Write-Host "--- agent.log ---"
Get-Content (Join-Path $Dir "agent.log") -Tail 12 -ErrorAction SilentlyContinue

