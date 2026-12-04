param([string]$Dir = "$env:TEMP\bim-gui-smoke")

# Real-run check: agent + gui.exe + renderer on the real desktop. No dialog,
# no crash, agent unaffected, no duplicate renderer, RSS measured for gui.exe.

$root = Split-Path -Parent $PSScriptRoot
$agentExe = Join-Path $root "target\debug\agent.exe"
$guiExe = Join-Path $root "target\debug\gui.exe"
$rendererExe = Join-Path $root "target\debug\renderer.exe"
$keeperExe = Join-Path $root "target\debug\keeper.exe"

New-Item -ItemType Directory -Force $Dir | Out-Null
Remove-Item "$Dir\*" -Recurse -Force -ErrorAction SilentlyContinue
$env:BIM_CONFIG_DIR = $Dir
$env:BIM_LOG_DIR = $Dir
$env:BIM_RENDERER = $rendererExe

$video = Get-ChildItem "$env:TEMP\bim-mpv-test" -Filter *.mp4 -ErrorAction SilentlyContinue |
    Where-Object { $_.Name -notlike "broken*" } | Select-Object -First 1
if (-not $video) { throw "no test video" }

$name = "bim-wallpaper-$((Get-Process -Id $PID).SessionId)"
function Send-Request([string]$Json, [int]$TimeoutMs = 8000) {
    $client = New-Object System.IO.Pipes.NamedPipeClientStream('.', $name, [System.IO.Pipes.PipeDirection]::InOut)
    $client.Connect($TimeoutMs)
    $bytes = [Text.Encoding]::UTF8.GetBytes($Json)
    $client.Write([BitConverter]::GetBytes([uint32]$bytes.Length), 0, 4); $client.Write($bytes, 0, $bytes.Length); $client.Flush()
    $header = New-Object byte[] 4; $got = 0; while ($got -lt 4) { $got += $client.Read($header, $got, 4 - $got) }
    $len = [BitConverter]::ToUInt32($header, 0); $buffer = New-Object byte[] $len; $read = 0; while ($read -lt $len) { $read += $client.Read($buffer, $read, $len - $read) }
    $client.Dispose(); [Text.Encoding]::UTF8.GetString($buffer)
}

$agent = Start-Process -FilePath $agentExe -PassThru -WindowStyle Hidden
try {
    Start-Sleep -Seconds 2
    Send-Request ('{"ImportVideos":{"paths":["' + $video.FullName.Replace('\', '\\') + '"]}}') 60000 | Out-Null
    Start-Sleep -Seconds 2
    $state = $null
    $dl = (Get-Date).AddSeconds(15)
    while ((Get-Date) -lt $dl) {
        try {
            $state = Send-Request '"GetState"' 2000 | ConvertFrom-Json
            if ($state.StateChanged.library.Count -ge 1) { break }
        } catch { }
        Start-Sleep -Milliseconds 400
    }
    $wid = $state.StateChanged.library[0].id
    $mon = $state.StateChanged.monitors[0].key
    Send-Request ('{"Assign":{"monitor":' + ($mon | ConvertTo-Json -Compress -Depth 5) + ',"wallpaper":"' + $wid + '"}}') 10000 | Out-Null
    Start-Sleep -Seconds 2
    $renderersBefore = @(Get-Process -Name renderer -ErrorAction SilentlyContinue).Count

    $gui = Start-Process -FilePath $guiExe -PassThru -WindowStyle Hidden
    try {
        Start-Sleep -Seconds 8
        $alive = -not $gui.HasExited
        $p = Get-Process -Id $gui.Id -ErrorAction SilentlyContinue
        $rssMB = if ($p) { [math]::Round($p.WorkingSet64 / 1MB, 1) } else { 0 }
        Write-Host "gui.exe alive: $alive; RSS ~ ${rssMB} MB"
        $agentOk = [bool](Send-Request '"GetState"' 3000)
        $renderersAfter = @(Get-Process -Name renderer -ErrorAction SilentlyContinue).Count
        Write-Host "agent still answers: $agentOk; renderers $renderersBefore -> $renderersAfter"
        # close gui
        if ($p) { $p.CloseMainWindow() | Out-Null; Start-Sleep -Seconds 3 }
        $gone = $gui.HasExited -or (-not (Get-Process -Id $gui.Id -ErrorAction SilentlyContinue))
        Write-Host "gui.exe closed -> gone: $gone; renderers still: $(@(Get-Process -Name renderer -ErrorAction SilentlyContinue).Count)"
    } finally {
        if (-not $gui.HasExited) { $gui.Kill(); $gui.WaitForExit(3000) | Out-Null }
    }
    Send-Request '"Shutdown"' 3000 | Out-Null
    Start-Sleep -Seconds 2
} finally {
    Get-Process -Name agent,gui,renderer,keeper -ErrorAction SilentlyContinue | Stop-Process -Force
}
Write-Host "--- gui.log ---"; Get-Content (Join-Path $Dir "gui.log") -Tail 8 -ErrorAction SilentlyContinue
Write-Host "--- leftovers ---"; $l = @(Get-Process -Name agent,gui,renderer,keeper -ErrorAction SilentlyContinue); Write-Host "$($l.Count)"; $l | ForEach-Object { Stop-Process -Id $_.Id -Force }
