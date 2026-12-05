# Pester tests for tools/fetch-mpv.ps1 -Lgpl support (TDD).
# Run: pwsh -NoProfile -Command "Invoke-Pester -Path tools/fetch-mpv.Tests.ps1"
$here = Split-Path -Parent $MyInvocation.MyCommand.Path
. (Join-Path $here 'fetch-mpv.ps1')

Describe 'fetch-mpv.ps1 -Lgpl' {

    It 'exposes a -Lgpl switch parameter' {
        (Get-Command (Join-Path $here 'fetch-mpv.ps1')).Parameters.ContainsKey('Lgpl') | Should Be $true
    }

    It 'keeps existing parameters working (Tag, Asset)' {
        $p = (Get-Command (Join-Path $here 'fetch-mpv.ps1')).Parameters
        $p.ContainsKey('Tag')   | Should Be $true
        $p.ContainsKey('Asset') | Should Be $true
    }
}

Describe 'Select-MpvAssetName' {

    It 'picks the LGPL libmpv dev asset for x86_64' {
        $names = @(
            'mpv-dev-x86_64-20261205-git-fada47d158.7z',
            'mpv-dev-lgpl-x86_64-20261205-git-fada47d158.7z',
            'mpv-dev-lgpl-x86_64-v3-20261205-git-fada47d158.7z',
            'mpv-dev-lgpl-aarch64-20261205-git-fada47d158.7z',
            'mpv-x86_64-20261205-git-fada47d158.7z'
        )
        Select-MpvAssetName -Names $names -Pattern 'mpv-dev-lgpl-x86_64-*.7z' |
            Should Be 'mpv-dev-lgpl-x86_64-20261205-git-fada47d158.7z'
    }

    It 'returns nothing when no asset matches' {
        Select-MpvAssetName -Names @('mpv-x86_64-x.7z') -Pattern 'mpv-dev-lgpl-x86_64-*.7z' | Should BeNullOrEmpty
    }
}

Describe 'Test-MpvLgplMarker' {

    It 'returns $false for a missing file' {
        Test-MpvLgplMarker -Path (Join-Path $TestDrive 'nope.dll') | Should Be $false
    }

    It 'returns $false when the binary is GNU GPL' {
        $f = Join-Path $TestDrive 'gpl.dll'
        [System.IO.File]::WriteAllText($f, 'GNU General Public License version 3')
        Test-MpvLgplMarker -Path $f | Should Be $false
    }

    It 'returns $false when there is no LGPL marker' {
        $f = Join-Path $TestDrive 'plain.dll'
        [System.IO.File]::WriteAllText($f, 'some random binary bytes')
        Test-MpvLgplMarker -Path $f | Should Be $false
    }

    It 'returns $true when LGPL marker present and GPL absent' {
        $f = Join-Path $TestDrive 'lgpl.dll'
        [System.IO.File]::WriteAllText($f, 'GNU Lesser General Public License version 2.1')
        Test-MpvLgplMarker -Path $f | Should Be $true
    }

    It 'is NOT a GPL gate: an mpv DLL carries LGPL text even in GPL builds (documented limitation)' {
        # shinchiro GPL mpv-dev also contains `GNU Lesser General Public` and no `GNU General Public
        # License`, and GPL-linked libs add no GPL full text -> scan cannot prove not-GPL.
        # NOT-GPL relies on LGPL source asset (zhongfly mpv-dev-lgpl-*) + legal review.
        $f = Join-Path $TestDrive 'mpv-like.dll'
        [System.IO.File]::WriteAllText($f, 'mpv GNU Lesser General Public License 2.1; links libx264')
        Test-MpvLgplMarker -Path $f | Should Be $true
        (Get-Command Test-MpvLgplMarker).Name | Should Be 'Test-MpvLgplMarker'
    }
}
