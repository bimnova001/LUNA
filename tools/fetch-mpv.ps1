# ดาวน์โหลด libmpv dev build (shinchiro) สำหรับ development
#
# ใช้เฉพาะช่วงพัฒนา/วัดผล — ก่อนเผยแพร่ต้อง build libmpv แบบ LGPLv2.1+ เอง
# (ตาม docs/superpowers/specs/2026-12-01-wallpaper-engine-design.md §3)
#
# ใช้: pwsh tools/fetch-mpv.ps1
#      pwsh tools/fetch-mpv.ps1 -Tag 20261111

param(
    [string]$Tag = "20261111",
    [string]$Asset = "mpv-dev-x86_64-20261111-git-bcde6b93cc.7z"
)

$ErrorActionPreference = "Stop"
$root = Split-Path -Parent (Split-Path -Parent $PSCommandPath)
$dest = Join-Path $root "vendor\mpv"
$dev  = Join-Path $dest "dev"
New-Item -ItemType Directory -Force $dest | Out-Null

$archive = Join-Path $dest $Asset
$url = "https://github.com/shinchiro/mpv-winbuild-cmake/releases/download/$Tag/$Asset"

if (-not (Test-Path $archive)) {
    Write-Host "downloading $Asset ..."
    Invoke-WebRequest $url -OutFile $archive -UseBasicParsing
}

New-Item -ItemType Directory -Force $dev | Out-Null
Write-Host "extracting to vendor\mpv\dev"
tar -xf $archive -C $dev

$dll = Join-Path $dev "libmpv-2.dll"
if (-not (Test-Path $dll)) { throw "libmpv-2.dll not found after extraction" }

Write-Host "ok: $dll"
Write-Host "GPL dev build - do not ship; rebuild as LGPL before release."
