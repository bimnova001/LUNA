param(
    [string]$ConfigDir = "$env:APPDATA\BIMWallpaper",
    [string]$LogDir = "$env:LOCALAPPDATA\BIMWallpaper\logs",
    [switch]$AgentOnly
)

# LUNA run helper. Perf is unchanged: renderer/agent stay as built; no dialogs.
# Budgets (see docs/superpowers/specs): renderer RSS <=260MB / VRAM <=350MB;
# agent <=30MB; gui.exe closed -> 0. Verify with tools/measure*.ps1 + smoke-gui.

$ErrorActionPreference = "Stop"
$root = Split-Path -Parent $PSScriptRoot
$bin = Join-Path $root "target\debug"
$agentExe = Join-Path $bin "agent.exe"
$guiExe = Join-Path $bin "gui.exe"
$rendererExe = Join-Path $bin "renderer.exe"
$keeperExe = Join-Path $bin "keeper.exe"

if (-not (Test-Path $agentExe)) { throw "build first: cargo build --workspace" }

# libmpv-2.dll discovery: exe dir or BIM_MPV_DIR or vendor/mpv/dev (dev).
$vendorMpv = Join-Path $root "vendor\mpv\dev"
if (Test-Path (Join-Path $vendorMpv "libmpv-2.dll")) { $env:BIM_MPV_DIR = $vendorMpv }
if (-not $env:BIM_MPV_DIR -and -not (Test-Path (Join-Path $bin "libmpv-2.dll"))) {
    Write-Warning "libmpv-2.dll not found next to agent.exe or in vendor/mpv/dev; set BIM_MPV_DIR (dev GPL; LGPL build before publishing)"
}
# ffmpeg/ffprobe for import-time thumbnails (optional; import falls back cleanly).
$ffmpegDir = "C:\ffmpeg\bin"
if (Test-Path (Join-Path $ffmpegDir "ffmpeg.exe")) { $env:PATH = "$ffmpegDir;$($env:PATH)" }

New-Item -ItemType Directory -Force $ConfigDir | Out-Null
New-Item -ItemType Directory -Force $LogDir | Out-Null
$env:BIM_CONFIG_DIR = $ConfigDir
$env:BIM_LOG_DIR = $LogDir
$env:BIM_RENDERER = $rendererExe

# ensure no stale leftovers before starting (no duplicate renderer)
Get-Process -Name agent,gui,renderer,keeper -ErrorAction SilentlyContinue | Stop-Process -Force

$agent = Start-Process -FilePath $agentExe -PassThru -WindowStyle Hidden
Write-Host "agent pid=$($agent.Id); renderer=$rendererExe; keeper=$keeperExe (agent-started when keep_agent_alive); pipe=bim-wallpaper-<session>"
Start-Sleep -Seconds 2

if (-not $AgentOnly) {
    $gui = Start-Process -FilePath $guiExe -PassThru -WindowStyle Hidden
    Write-Host "gui pid=$($gui.Id) LUNA; close -> gui.exe exits (0 RAM); agent keeps playing"
}
Write-Host "logs: $LogDir"
Write-Host "stop: Send Shutdown over pipe, or Stop-Process agent/gui/renderer/keeper (kill-on-close job reaps renderers)"
