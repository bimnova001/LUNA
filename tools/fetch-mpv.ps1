# ดาวน์โหลด libmpv dev build สำหรับ development
#
# ค่าเริ่มต้น (GPL): ใช้เฉพาะช่วงพัฒนา/วัดผล — ก่อนเผยแพร่ต้อง build libmpv แบบ LGPLv2.1+
# (ตาม docs/superpowers/specs/2026-12-01-wallpaper-engine-design.md §3)
#
# -Lgpl: ดาวน์โหลด libmpv แบบ LGPLv2.1+ (zhongfly/mpv-winbuild `mpv-dev-lgpl-x86_64-*.7z`;
#        disable LGPL-incompatible packages; ffmpeg statically linked under LGPLv3)
#        แล้ว best-effort marker-scan (NOT a GPL gate; NOT-GPL มาจาก LGPL source + legal review); ส่ง -MpvDir <dir> ให้ tools/build-installer.ps1
#
# ใช้: pwsh tools/fetch-mpv.ps1
#      pwsh tools/fetch-mpv.ps1 -Tag 20261111
#      pwsh tools/fetch-mpv.ps1 -Lgpl                 # LGPLv2.1+ production build
#      pwsh tools/fetch-mpv.ps1 -Lgpl -Tag 2026-12-05-fada47d158
#      pwsh tools/build-installer.ps1 -MpvDir vendor\mpv-lgpl\dev

param(
    [string]$Tag = "",
    [string]$Asset = "",
    [switch]$Lgpl
)

$ErrorActionPreference = "Stop"
$root = Split-Path -Parent (Split-Path -Parent $PSCommandPath)

# เลือก asset แรก (เรียงแล้ว) ที่ตรง pattern; ไม่มี -> $null
function Select-MpvAssetName {
    param([string[]]$Names, [string]$Pattern)
    $Names | Where-Object { $_ -like $Pattern } | Sort-Object | Select-Object -First 1
}

# BEST-EFFORT marker scan ONLY; NOT a GPL gate. mpv itself is LGPLv2.1+ so every mpv build
# contains `GNU Lesser General Public`, and GPL-linked builds add GPL libraries without
# embedding `GNU General Public License`. NOT-GPL is guaranteed only by the LGPL source
# asset (zhongfly mpv-dev-lgpl-*) + legal review; this scan rejects only explicit GNU-GPL markers.
function Test-MpvLgplMarker {
    param([string]$Path)
    if (-not (Test-Path $Path)) { return $false }
    $s = [System.IO.File]::ReadAllText($Path, [System.Text.Encoding]::ASCII)
    if ($s.Contains('GNU General Public License')) { return $false }
    if ($s -match 'GNU GPL') { return $false }
    return ($s.Contains('GNU Lesser General Public') -or $s.Contains('LGPL'))
}

# โหมดตรวจ license แบบเป็นส่วนๆ ได้โดยไม่ต้องรัน main
if ($MyInvocation.InvocationName -ne '.') {

    if ($Lgpl) {
        $repo = "zhongfly/mpv-winbuild"
        $dest = Join-Path $root "vendor\mpv-lgpl"
        $dev  = Join-Path $dest "dev"

        if (-not $Tag) {
            $rel = Invoke-RestMethod "https://api.github.com/repos/$repo/releases/latest"
            $Tag = $rel.tag_name
        }

        if (-not $Asset) {
            $release = Invoke-RestMethod "https://api.github.com/repos/$repo/releases/tags/$Tag"
            $names = @($release.assets | ForEach-Object { $_.name })
            $Asset = Select-MpvAssetName -Names $names -Pattern "mpv-dev-lgpl-x86_64-*.7z"
            if (-not $Asset) { throw "no LGPL libmpv asset (mpv-dev-lgpl-x86_64-*.7z) in $repo release $Tag" }
        }

        $archive = Join-Path $dest $Asset
        $url = "https://github.com/$repo/releases/download/$Tag/$Asset"
    }
    else {
        if (-not $Tag)   { $Tag = "20261111" }
        if (-not $Asset) { $Asset = "mpv-dev-x86_64-20261111-git-bcde6b93cc.7z" }
        $repo = "shinchiro/mpv-winbuild-cmake"
        $dest = Join-Path $root "vendor\mpv"
        $dev  = Join-Path $dest "dev"
        $archive = Join-Path $dest $Asset
        $url = "https://github.com/$repo/releases/download/$Tag/$Asset"
    }

    New-Item -ItemType Directory -Force $dest | Out-Null

    if (-not (Test-Path $archive)) {
        Write-Host "downloading $Asset ..."
        Invoke-WebRequest $url -OutFile $archive -UseBasicParsing
    }

    New-Item -ItemType Directory -Force $dev | Out-Null
    Write-Host "extracting to $dev"
    tar -xf $archive -C $dev

    $dll = Join-Path $dev "libmpv-2.dll"
    if (-not (Test-Path $dll)) { throw "libmpv-2.dll not found after extraction" }

    if ($Lgpl) {
        if (-not (Test-MpvLgplMarker -Path $dll)) {
            throw "LGPL verification failed: $dll missing LGPL marker or contains GNU GPL marker; NOT shipping"
        }
        Write-Host "ok: $dll"
        Write-Host "LGPLv2.1+ libmpv (best-effort verified, not a legal guarantee). Ship with license notice; pass -MpvDir `"$dev`" to tools/build-installer.ps1"
    }
    else {
        Write-Host "ok: $dll"
        Write-Host "GPL dev build - do not ship; rebuild as LGPL before release (or run with -Lgpl)."
    }
}
