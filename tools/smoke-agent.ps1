param([string]$Dir = "$env:TEMP\bim-agent-smoke")

New-Item -ItemType Directory -Force $Dir | Out-Null
Remove-Item "$Dir\*" -Recurse -Force -ErrorAction SilentlyContinue
$env:BIM_CONFIG_DIR = $Dir
$env:BIM_LOG_DIR = $Dir

$exe = Join-Path (Split-Path -Parent $PSScriptRoot) "target\debug\agent.exe"
$agent = Start-Process -FilePath $exe -PassThru
Start-Sleep -Seconds 2

function Send-Request([string]$Name, [string]$Json) {
    $client = New-Object System.IO.Pipes.NamedPipeClientStream('.', $Name, [System.IO.Pipes.PipeDirection]::InOut)
    $client.Connect(3000)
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

$session = (Get-Process -Id $PID).SessionId
$name = "bim-wallpaper-$session"
Write-Host "pipe: $name"
try {
    $state = Send-Request $name '"GetState"'
    Write-Host "state: $state"
} catch {
    Write-Host "state request failed: $($_.Exception.Message)"
}
try {
    $shutdown = Send-Request $name '"Shutdown"'
    Write-Host "shutdown: $shutdown"
} catch {
    Write-Host "shutdown failed: $($_.Exception.Message)"
}
if ($agent.WaitForExit(10000)) {
    Write-Host "agent exit: $($agent.ExitCode)"
} else {
    Write-Host "agent still running; killing"
    $agent.Kill()
}
Write-Host "--- agent.log ---"
Get-Content "$Dir\agent.log" -ErrorAction SilentlyContinue
