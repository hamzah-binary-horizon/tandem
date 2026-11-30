<#
.SYNOPSIS
    Build Tandem's Windows installer and release files into .\dist.
.DESCRIPTION
    1. Builds the command-line tool and the shortcut helper (release).
    2. Puts them next to the tray app as Tauri "sidecars".
    3. Builds the tray app and its per-user NSIS installer with the Tauri CLI (from npm).
    4. Collects into .\dist: Tandem-<version>-setup.exe, Tandem-<version>-portable.zip,
       SHA256SUMS.txt and RELEASE_NOTES.md (this version's section of CHANGELOG.md).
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
    foreach ($b in 'tandem', 'tandem-open') {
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
    Compress-Archive -DestinationPath (Join-Path $dist "Tandem-$version-portable.zip") -Path `
        'target\release\tandem-tray.exe', 'target\release\tandem.exe', 'target\release\tandem-open.exe', 'LICENSE', 'README.md'

    Get-ChildItem $dist -File | ForEach-Object {
        '{0}  {1}' -f (Get-FileHash $_.FullName -Algorithm SHA256).Hash.ToLower(), $_.Name
    } | Set-Content (Join-Path $dist 'SHA256SUMS.txt') -Encoding utf8

    # This version's notes: the CHANGELOG section between "## <version>" and the next "## ".
    $notes = (Get-Content CHANGELOG.md -Raw) -split '(?m)^## ' | Where-Object { $_ -match "^\[?$([regex]::Escape($version))\]?" } | Select-Object -First 1
    if (-not $notes) { $notes = "Tandem $version" } else { $notes = ($notes -split "`n", 2)[1].Trim() }
    # How to install comes first: most people reading release notes just want the download.
    $install = @"
## Install

1. Download **Tandem-$version-setup.exe** below and run it. No admin rights needed.
2. If Windows says "Windows protected your PC", click **More info**, then **Run anyway**. The installer isn't code-signed yet.
3. Tandem works with **Claude Desktop** from the Microsoft Store, so install that first if you haven't.

No installer? Unzip **Tandem-$version-portable.zip** anywhere and run ``tandem-tray.exe``. **SHA256SUMS.txt** lists both files' checksums.

## What's in $version

"@
    Set-Content (Join-Path $dist 'RELEASE_NOTES.md') ($install + $notes) -Encoding utf8

    Write-Host "`nRelease files in ${dist}:"
    Get-ChildItem $dist | ForEach-Object { '  {0,-34} {1,10:N0} bytes' -f $_.Name, $_.Length }
} finally { Pop-Location }
