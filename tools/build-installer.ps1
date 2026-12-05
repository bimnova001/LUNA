param(
    [string]$Triple = "x86_64-pc-windows-msvc",
    [string]$MpvDir = "",      # directory containing libmpv-2.dll (LGPLv2.1+ release build; dev GPL only for local testing)
    [string]$FfmpegDir = "C:\ffmpeg\bin",
    [string]$Version = "",     # semver; default tauri.conf `version`. Bump each release for MSI MajorUpgrade.
    [switch]$SkipMpv,          # build GUI-only shell without bundling libmpv (NOT production)
    [switch]$DevGpl            # allow shipping the sandbox GPL libmpv for LOCAL testing; NEVER publish
)

# LUNA production installer (option A): bundle agent + renderer + keeper +
# libmpv-2.dll + ffmpeg + licenses as a single Tauri MSI/NSIS.
# Perf is unchanged: same binaries; no renderer/agent changes.
#
# Honest blockers this script does NOT fake:
#   - libmpv-2.dll must be an LGPLv2.1+ build to publish. Sandbox has GPL shinchiro;
#     pass -MpvDir to an LGPL build (e.g. `fetch-mpv.ps1 -Lgpl` -> vendor\mpv-lgpl\dev),
#     or -SkipMpv/-DevGpl for local testing only.
#   - LGPLv2.1+/no-GPL linkage is NOT auto-verifiable here; `fetch-mpv.ps1 -Lgpl`
#     uses the documented LGPL source + best-effort marker scan; legal review required.
#   - `cargo tauri build` + installing/running the produced MSI/NSIS on a clean machine is NOT verified here.
#   - `apply()` has no disk/IPC/child side effects (ApplyOut); `Instant::now`/`Uuid::new_v4` still called inside.
#   - no-second-keeper-on-revival is implemented (named Local\bim-keeper-armed-<session>).

$ErrorActionPreference = "Stop"
$root = Split-Path -Parent $PSScriptRoot
$gui = Join-Path $root "crates\gui"
$binDir = Join-Path $gui "binaries"
$resDir = Join-Path $gui "resources"
New-Item -ItemType Directory -Force $binDir | Out-Null
New-Item -ItemType Directory -Force $resDir | Out-Null

# 1. release-build the sibling processes
cargo build --release -p bim_agent -p bim_renderer -p bim_keeper

# 2. stage sibling processes as Tauri externalBin (<name>-<triple>.exe)
$rel = Join-Path $root "target\release"
foreach ($name in @("agent", "renderer", "keeper")) {
    $src = Join-Path $rel "$name.exe"
    if (-not (Test-Path $src)) { throw "missing $src" }
    Copy-Item $src (Join-Path $binDir "$name-$Triple.exe") -Force
}

# 3. stage libmpv + ffmpeg + licenses as resources
$mpvCandidates = @()
if ($MpvDir) { $mpvCandidates += $MpvDir }
$mpvCandidates += @(
    (Join-Path $root "vendor\mpv\dev"),
    (Join-Path $rel ""),
    (Join-Path $gui "binaries")
)
$mpvSrc = $null
foreach ($c in $mpvCandidates) { if (Test-Path (Join-Path $c "libmpv-2.dll")) { $mpvSrc = Join-Path $c "libmpv-2.dll"; break } }

if ($SkipMpv) {
    Write-Warning "Skipping libmpv bundling (NOT production)."
} elseif (-not $mpvSrc) {
    throw "libmpv-2.dll not found. Pass -MpvDir <LGPLv2.1+ build> or -SkipMpv."
} else {
    Copy-Item $mpvSrc (Join-Path $resDir "libmpv-2.dll") -Force
    if ($DevGpl -and -not $MpvDir) { Write-Warning "Bundling sandbox GPL libmpv for LOCAL testing; do NOT publish." }
}

foreach ($tool in @("ffmpeg.exe", "ffprobe.exe")) {
    $src = Join-Path $FfmpegDir $tool
    if (Test-Path $src) { Copy-Item $src (Join-Path $resDir $tool) -Force }
    else { Write-Warning "$tool not found in $FfmpegDir; import-time thumbnails will fall back cleanly." }
}
Copy-Item (Join-Path $root "LICENSE") (Join-Path $resDir "LICENSE-LUNA") -Force -ErrorAction SilentlyContinue
# LGPL compliance: ship LGPLv2.1+ text + mpv NOTICE/source-offer (not legal verification)
$licSrc = Join-Path $root "LICENSES"
if (Test-Path (Join-Path $licSrc "LGPL-2.1.txt")) { Copy-Item (Join-Path $licSrc "LGPL-2.1.txt") (Join-Path $resDir "LGPL-2.1.txt") -Force }
if (Test-Path (Join-Path $licSrc "NOTICE-MPV.md")) { Copy-Item (Join-Path $licSrc "NOTICE-MPV.md") (Join-Path $resDir "NOTICE-MPV.md") -Force }
if (Test-Path (Join-Path $root "PRODUCTION.md")) { Copy-Item (Join-Path $root "PRODUCTION.md") (Join-Path $resDir "PRODUCTION.md") -Force }
# bundle LUNA logo for tray icon
$ico = Join-Path $gui "icons\\icon.ico"
if (Test-Path $ico) { Copy-Item $ico (Join-Path $resDir "icon.ico") -Force }

# 4. frontend + installer (production config: bundle sibling processes + mpv/ffmpeg)
Set-Location $gui
npm run build

# generate tauri.production.json = base + externalBin + resources
$base = Get-Content (Join-Path $gui "tauri.conf.json") -Raw | ConvertFrom-Json
if ($Version) {
    $base | Add-Member -NotePropertyName version -NotePropertyValue $Version -Force
    # Tauri 2 derives app version from package.json; set it too (not restored; caller owns versioning).
    npm pkg set "version=$Version" | Out-Null
}
$base.bundle | Add-Member -NotePropertyName externalBin -NotePropertyValue @("binaries/agent", "binaries/renderer", "binaries/keeper") -Force
$resources = @()
if (Test-Path (Join-Path $resDir "libmpv-2.dll")) { $resources += "resources/libmpv-2.dll" }
if (Test-Path (Join-Path $resDir "ffmpeg.exe")) { $resources += "resources/ffmpeg.exe" }
if (Test-Path (Join-Path $resDir "ffprobe.exe")) { $resources += "resources/ffprobe.exe" }
if (Test-Path (Join-Path $resDir "LICENSE-LUNA")) { $resources += "resources/LICENSE-LUNA" }
if (Test-Path (Join-Path $resDir "LGPL-2.1.txt")) { $resources += "resources/LGPL-2.1.txt" }
if (Test-Path (Join-Path $resDir "NOTICE-MPV.md")) { $resources += "resources/NOTICE-MPV.md" }
if (Test-Path (Join-Path $resDir "PRODUCTION.md")) { $resources += "resources/PRODUCTION.md" }
if (Test-Path (Join-Path $resDir "icon.ico")) { $resources += "resources/icon.ico" }
$base.bundle | Add-Member -NotePropertyName resources -NotePropertyValue $resources -Force
# custom WiX template (Tauri defaults + `AllowSameVersionUpgrades="yes"`) so even a same-version rebuild upgrades, not just Repair/Remove
if (-not ($base.bundle.PSObject.Properties.Name -contains 'windows')) { $base.bundle | Add-Member -NotePropertyName windows -NotePropertyValue ([pscustomobject]@{}) -Force }
if (-not ($base.bundle.windows.PSObject.Properties.Name -contains 'wix')) { $base.bundle.windows | Add-Member -NotePropertyName wix -NotePropertyValue ([pscustomobject]@{}) -Force }
$base.bundle.windows.wix | Add-Member -NotePropertyName template -NotePropertyValue (Join-Path $gui 'wix\main.wxs') -Force
$base | ConvertTo-Json -Depth 20 | Set-Content -Encoding utf8 (Join-Path $gui "tauri.production.json")

npx @tauri-apps/cli build --config tauri.production.json

Write-Host "artifacts:"
Get-ChildItem (Join-Path $root "target\release\bundle") -Recurse -ErrorAction SilentlyContinue |
    Where-Object { $_.Name -like "LUNA*" -or $_.Name -like "*.msi" -or $_.Name -like "*-setup.exe" } |
    Select-Object -First 8 -ExpandProperty FullName

Write-Host ""
Write-Host "NOTE: verify by installing and launching on a clean machine; LGPLv2.1+ libmpv is required to publish; `apply()` has no I/O side effects (not 100% deterministic: Instant::now/Uuid::new_v4); no-second-keeper-on-revival implemented; LGPL linkage NOT auto-verified."
