<#
.SYNOPSIS
    Build Tandem's Windows installer and release files into .\dist.
.DESCRIPTION
    1. Builds the command-line tool and the shortcut helper (release).
    2. Puts them next to the tray app as Tauri "sidecars".
    3. Builds the tray app and its per-user NSIS installer with the Tauri CLI (from npm).
    4. Collects into .\dist: Tandem-<version>-setup.exe (the one download) and
       RELEASE_NOTES.md (a few lines: what it is, how to install, a link to the changelog).
    Needs: Rust (MSVC), Visual Studio Build Tools (C++), Node.js 20+.
#>
$ErrorActionPreference = 'Stop'
$root = Split-Path $PSScriptRoot -Parent
Push-Location $root
try {
    $meta = cargo metadata --no-deps --format-version 1 | ConvertFrom-Json
    $version = ($meta.packages | Where-Object name -eq 'tandem').version
    $triple = ((rustc -vV) | Select-String '^host: (.+)$').Matches[0].Groups[1].Value
    Write-Host "Tandem $version for $triple"

    cargo build --release -p tandem --bins
    if ($LASTEXITCODE) { throw 'cargo build failed' }
    New-Item -ItemType Directory -Force -Path tray\binaries | Out-Null
    foreach ($b in 'tandem', 'tandem-open', 'tandem-claude') {
        Copy-Item "target\release\$b.exe" "tray\binaries\$b-$triple.exe" -Force
    }

    Push-Location tray
    try {
        npx --yes '@tauri-apps/cli@^2' build --config tauri.bundle.conf.json
        if ($LASTEXITCODE) { throw 'tauri build failed' }
    } finally { Pop-Location }

    $dist = Join-Path $root 'dist'
    if (Test-Path $dist) { Remove-Item -Recurse -Force $dist }
    New-Item -ItemType Directory -Path $dist | Out-Null
    $setup = Get-ChildItem 'target\release\bundle\nsis\*-setup.exe' | Sort-Object LastWriteTime -Descending | Select-Object -First 1
    if (-not $setup) { throw 'no installer was produced' }
    Copy-Item $setup.FullName (Join-Path $dist "Tandem-$version-setup.exe")

    # Release notes: short, for someone who just wants to install it. (GitHub shows each
    # download's checksum itself; the full list of changes is in the changelog.)
    $repo = ($meta.packages | Where-Object name -eq 'tandem').repository
    @"
**Tandem $version**: run several accounts of a desktop app side by side on Windows. Works with Claude Desktop.

**Download ``Tandem-$version-setup.exe`` below** and run it. No admin needed.
If Windows says "Windows protected your PC", click **More info**, then **Run anyway** (the installer isn't code-signed yet).
For Claude, you need [Claude Desktop](https://claude.ai/download) installed.

[What's new]($repo/blob/v$version/CHANGELOG.md)
"@ | Set-Content (Join-Path $dist 'RELEASE_NOTES.md') -Encoding utf8

    Write-Host "`nRelease files in ${dist}:"
    Get-ChildItem $dist | ForEach-Object { '  {0,-34} {1,10:N0} bytes' -f $_.Name, $_.Length }
} finally { Pop-Location }
