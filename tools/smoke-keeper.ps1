param([string]$Dir = "$env:TEMP\bim-keeper-smoke")

# Verifies the DoD line: kill agent.exe -> keeper revives it -> wallpaper is back
# within 15 seconds and no renderer is left behind.

$root = Split-Path -Parent $PSScriptRoot
$agentExe = Join-Path $root "target\debug\agent.exe"
$keeperExe = Join-Path $root "target\debug\keeper.exe"
$rendererExe = Join-Path $root "target\debug\renderer.exe"

New-Item -ItemType Directory -Force $Dir | Out-Null
Remove-Item "$Dir\*" -Recurse -Force -ErrorAction SilentlyContinue
$env:BIM_CONFIG_DIR = $Dir
$env:BIM_LOG_DIR = $Dir
$env:BIM_RENDERER = $rendererExe

$video = Get-ChildItem "$env:TEMP\bim-mpv-test" -Filter *.mp4 -ErrorAction SilentlyContinue |
    Select-Object -First 1
if (-not $video) { throw "no test video in $env:TEMP\bim-mpv-test" }

# config.toml is written by the smoke-agent run, so build it through the agent's
# own importer instead: start once, import, assign, then kill it.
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

$agent = Start-Process -FilePath $agentExe -PassThru
try {
    Wait-State { param($s) $true } | Out-Null
    $json = (Send-Request ('{"ImportVideos":{"paths":["' + $video.FullName.Replace('\','\\') + '"]}}') 60000)
    $state = Wait-State { param($s) $s -match '"library":\[\{' }
    $library = ($state | ConvertFrom-Json).StateChanged.library
    $wallpaper = $library[0].id
    $monitor = ($state | ConvertFrom-Json).StateChanged.monitors[0].key
    Send-Request ('{"Assign":{"monitor":' + ($monitor | ConvertTo-Json -Compress -Depth 5) + ',"wallpaper":"' + $wallpaper + '"}}') 10000 | Out-Null
    $state = Wait-State { param($s) $s -match '"state":"Running"' }
    $before = ($state | ConvertFrom-Json).StateChanged.renderers | Where-Object { $_.state -eq "Running" }
    Write-Host "renderer before: pid=$($before[0].pid)"

    # Kill the renderer: the agent must restart it after the first backoff (1s).
    $killAt = Get-Date
    Stop-Process -Id $before[0].pid -Force
    $restartDeadline = (Get-Date).AddSeconds(15)
    $afterRestart = $null
    while ((Get-Date) -lt $restartDeadline) {
        try {
            $json = Send-Request '"GetState"' 2000 | ConvertFrom-Json
            $running = $json.StateChanged.renderers | Where-Object { $_.state -eq "Running" -and $_.pid -ne $before[0].pid }
            if ($running) { $afterRestart = $running[0]; break }
        } catch { }
        Start-Sleep -Milliseconds 300
    }
    if ($afterRestart) {
        $restartElapsed = ((Get-Date) - $killAt).TotalSeconds
        Write-Host ("renderer restarted in {0:N1}s; pid={1} (target <= 5s)" -f $restartElapsed, $afterRestart.pid)
    } else {
        Write-Host "FAIL: the agent never restarted the renderer"
    }

    $agentPid = $agent.Id
    $keeper = Start-Process -FilePath $keeperExe -ArgumentList "--pid", $agentPid, "--exe", $agentExe -PassThru
    Start-Sleep -Milliseconds 500
    $killAt = Get-Date
    Stop-Process -Id $agentPid -Force
    Write-Host "killed agent pid=$agentPid"

    $state = Wait-State { param($s) $s -match '"state":"Running"' } 20
    $after = ($state | ConvertFrom-Json).StateChanged.renderers | Where-Object { $_.state -eq "Running" }
    # "Wallpaper is back" means the renderer is producing metrics again.
    $metricsAt = $null
    while (((Get-Date) - $killAt).TotalSeconds -lt 20) {
        try {
            $metrics = Send-Request '"GetMetrics"' 2000
            if ($metrics -match '"snapshot"') { $metricsAt = Get-Date; break }
        } catch { }
        Start-Sleep -Milliseconds 300
    }
    $elapsed = if ($metricsAt) { ($metricsAt - $killAt).TotalSeconds } else { 999 }
    Write-Host ("revived in {0:N1}s; renderer pid={1}" -f $elapsed, $after[0].pid)
    if ($elapsed -gt 15) { Write-Host "FAIL: revival took longer than 15s" }
    if ($after[0].pid -eq $before[0].pid) { Write-Host "note: renderer pid did not change" }

    $rendererProc = Get-Process -Id $after[0].pid -ErrorAction SilentlyContinue
    Write-Host "renderer alive: $([bool]$rendererProc)"
    Send-Request '"Shutdown"' 5000 | Out-Null
    Start-Sleep -Seconds 2
    $left = @(Get-Process -Name renderer -ErrorAction SilentlyContinue)
    Write-Host "renderers left after shutdown: $($left.Count)"
    $left | ForEach-Object { Stop-Process -Id $_.Id -Force }
} finally {
    Get-Process -Name agent,keeper -ErrorAction SilentlyContinue | Stop-Process -Force
}
Write-Host "--- keeper.log ---"
Get-Content "$Dir\keeper.log" -ErrorAction SilentlyContinue
Write-Host "--- agent.log (tail) ---"
Get-Content "$Dir\agent.log" -Tail 12 -ErrorAction SilentlyContinue

