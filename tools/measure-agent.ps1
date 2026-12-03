param(
    [Parameter(Mandatory = $true)][string]$Dir,
    [int]$Seconds = 60
)

# Samples agent.exe RSS while it runs the config in $Dir (one renderer).
# Use a dir prepared by tools/smoke-agent.ps1 or tools/smoke-keeper.ps1.

$root = Split-Path -Parent $PSScriptRoot
$agentExe = Join-Path $root "target\debug\agent.exe"
$rendererExe = Join-Path $root "target\debug\renderer.exe"
if (-not (Test-Path (Join-Path $Dir "config.toml"))) { throw "$Dir has no config.toml" }

$env:BIM_CONFIG_DIR = $Dir
$env:BIM_LOG_DIR = $Dir
$env:BIM_RENDERER = $rendererExe

$agent = Start-Process -FilePath $agentExe -PassThru
Start-Sleep -Seconds 5
$samples = @()
$deadline = (Get-Date).AddSeconds($Seconds)
while ((Get-Date) -lt $deadline -and -not $agent.HasExited) {
    $p = Get-Process -Id $agent.Id -ErrorAction SilentlyContinue
    if ($p) {
        $samples += [pscustomobject]@{
            t          = [math]::Round(((Get-Date) - $agent.StartTime).TotalSeconds)
            rssMB      = [math]::Round($p.WorkingSet64 / 1MB, 1)
            privateMB  = [math]::Round($p.PrivateMemorySize64 / 1MB, 1)
        }
    }
    Start-Sleep -Seconds 5
}

$samples | Format-Table -AutoSize
$max = ($samples | Measure-Object -Property rssMB -Maximum).Maximum
$maxPrivate = ($samples | Measure-Object -Property privateMB -Maximum).Maximum
Write-Host ("agent RSS max {0} MB, private max {1} MB (budget 30 MB)" -f $max, $maxPrivate)

$renderers = @(Get-Process -Name renderer -ErrorAction SilentlyContinue)
Write-Host "renderers while running: $($renderers.Count)"
Stop-Process -Id $agent.Id -Force
Start-Sleep -Seconds 2
$left = @(Get-Process -Name renderer -ErrorAction SilentlyContinue)
Write-Host "renderers after killing the agent: $($left.Count) (job object must reap them)"
$left | ForEach-Object { Stop-Process -Id $_.Id -Force }
