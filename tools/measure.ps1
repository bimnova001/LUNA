# วัด RSS/VRAM ของ renderer ตามเวลาจริง (ใช้ log metrics ที่ renderer เขียนเอง)
# ใช้: pwsh tools/measure.ps1 -Video "C:\v\a.mp4" -Seconds 60 -MpvOpts "cache=no"

param(
    [Parameter(Mandatory = $true)][string]$Video,
    [int]$Seconds = 30,
    [string]$MpvOpts = ""
)

$ErrorActionPreference = "Stop"
$root = Split-Path -Parent (Split-Path -Parent $PSCommandPath)
$exe = Join-Path $root "target\release\renderer.exe"
if (-not (Test-Path $exe)) { throw "build first: cargo build --release -p bim_renderer" }

if ($MpvOpts) { $env:BIM_MPV_OPTS = $MpvOpts } else { Remove-Item Env:BIM_MPV_OPTS -ErrorAction SilentlyContinue }

$log = Join-Path $env:LOCALAPPDATA "BIMWallpaper\logs\renderer.log"
$before = if (Test-Path $log) { (Get-Content $log).Count } else { 0 }

$proc = Start-Process -FilePath $exe -ArgumentList @("--file", $Video, "--duration", "$Seconds") -PassThru -WindowStyle Hidden
$samples = @()
while (-not $proc.HasExited) {
    Start-Sleep -Seconds 5
    $p = Get-Process -Id $proc.Id -ErrorAction SilentlyContinue
    if ($p) {
        $samples += [pscustomobject]@{
            t    = [math]::Round(((Get-Date) - $proc.StartTime).TotalSeconds)
            rssMB = [math]::Round($p.WorkingSet64 / 1MB)
        }
    }
}
$proc.WaitForExit()

$metrics = if (Test-Path $log) { Get-Content $log | Select-Object -Skip $before | Select-String "metrics" } else { @() }
$samples | Format-Table -AutoSize
"--- renderer metrics (last 5) ---"
$metrics | Select-Object -Last 5
