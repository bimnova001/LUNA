# Soak test: 60 นาที ตาม gate ของ Phase 1 (RSS/VRAM ต้องไม่โต)
# ใช้: pwsh tools/soak.ps1 -Minutes 60

param(
    [Parameter(Mandatory = $true)][string]$Video,
    [int]$Minutes = 60
)

$ErrorActionPreference = "Stop"
$root = Split-Path -Parent (Split-Path -Parent $PSCommandPath)
$exe = Join-Path $root "target\release\renderer.exe"
$seconds = $Minutes * 60

$proc = Start-Process -FilePath $exe -ArgumentList @("--file", $Video, "--duration", "$seconds") -PassThru -WindowStyle Hidden
$rows = @()
$start = Get-Date
while (-not $proc.HasExited) {
    Start-Sleep -Seconds 60
    $p = Get-Process -Id $proc.Id -ErrorAction SilentlyContinue
    if ($p) {
        $rows += [pscustomobject]@{
            minute = [math]::Round(((Get-Date) - $start).TotalMinutes, 1)
            rssMB  = [math]::Round($p.WorkingSet64 / 1MB)
        }
    }
}
$proc.WaitForExit()

$first = ($rows | Select-Object -Skip 2 -First 1).rssMB
$last = ($rows | Select-Object -Last 1).rssMB
$max = ($rows | Measure-Object rssMB -Maximum).Maximum
$min = ($rows | Measure-Object rssMB -Minimum).Minimum

$result = [pscustomobject]@{
    minutes     = $Minutes
    min_rss_mb  = $min
    max_rss_mb  = $max
    first_rss   = $first
    last_rss    = $last
    growth_mb   = $last - $first
    exit_code   = $proc.ExitCode
}
$result | Format-List
$result | ConvertTo-Json | Set-Content (Join-Path $root "soak-result.json")
