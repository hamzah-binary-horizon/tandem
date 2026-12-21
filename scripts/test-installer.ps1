<#
.SYNOPSIS
    Tests the installer the way a new user meets it: install, start, uninstall.

.DESCRIPTION
    Meant for a throwaway machine (CI runs it on a fresh GitHub Actions VM). It installs
    Tandem for the current user, so on your own PC it would replace your copy and then
    uninstall it: it refuses to run outside CI unless you pass -Force.

    Checks:
      1. No program needs a DLL a fresh Windows lacks (the Visual C++ runtime).
      2. A silent install puts the programs, the Start entry and the uninstall entry in place,
         with no admin rights.
      3. The installed programs start: the CLI, the shortcut helper, and the tray app
         (its settings page appears, in a test copy with made-up accounts).
      4. The tray app puts `claude.exe` (the shim) in Tandem's bin folder, first on the user PATH.
      5. Uninstalling removes the programs and takes the shim off PATH, but keeps your accounts
         and settings. The user PATH is saved first and restored exactly at the end.

.EXAMPLE
    ./scripts/build-installer.ps1; ./scripts/test-installer.ps1
#>
param(
    [string]$Installer = (Get-ChildItem "$PSScriptRoot\..\dist\Tandem-*-setup.exe" -ErrorAction SilentlyContinue | Select-Object -First 1 -ExpandProperty FullName),
    [switch]$Force
)
$ErrorActionPreference = 'Stop'
trap { if ($script:envKey) { Restore-UserPath }; throw $_ }

if (-not $env:CI -and -not $Force) {
    throw "This installs and then uninstalls Tandem for your user. Run it on a throwaway machine (CI does), or pass -Force."
}
if (-not $Installer -or -not (Test-Path $Installer)) { throw "No installer found. Run ./scripts/build-installer.ps1 first." }

$failed = 0
function Check([string]$what, [bool]$ok, [string]$detail = '') {
    if ($ok) { Write-Host "  ✓ $what" -ForegroundColor Green }
    else { Write-Host "  ✗ $what $detail" -ForegroundColor Red; $script:failed++ }
}

$dir = Join-Path $env:LOCALAPPDATA 'Tandem'
$exes = 'tandem-tray.exe', 'tandem.exe', 'tandem-open.exe', 'tandem-claude.exe'
$uninstallKey = 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Uninstall\Tandem'
$startLink = Join-Path ([Environment]::GetFolderPath('Programs')) 'Tandem.lnk'

$binDir = Join-Path $dir 'bin'
$shimExe = Join-Path $binDir 'claude.exe'
# The user PATH exactly as stored (not expanded), and its type, so we can put it back byte for byte.
$envKey = [Microsoft.Win32.Registry]::CurrentUser.OpenSubKey('Environment', $true)
$savedPath = $envKey.GetValue('Path', $null, [Microsoft.Win32.RegistryValueOptions]::DoNotExpandEnvironmentNames)
$savedPathKind = if ($null -ne $savedPath) { $envKey.GetValueKind('Path') } else { $null }
function Restore-UserPath {
    if ($null -eq $savedPath) { $envKey.DeleteValue('Path', $false) } else { $envKey.SetValue('Path', $savedPath, $savedPathKind) }
}
function Get-UserPath { $envKey.GetValue('Path', '', [Microsoft.Win32.RegistryValueOptions]::DoNotExpandEnvironmentNames) }

Write-Host "Installer: $Installer"

# ------------------------------------------------------------------ 1. install
Write-Host "`nInstalling (silently, for this user)…"
$p = Start-Process $Installer -ArgumentList '/S' -PassThru -Wait
Check 'installer finished' ($p.ExitCode -eq 0) "(exit $($p.ExitCode))"
foreach ($e in $exes + 'uninstall.exe') { Check "installed $e" (Test-Path (Join-Path $dir $e)) }
Check 'Start menu entry' (Test-Path $startLink)
Check 'uninstall entry in Settings > Apps' (Test-Path $uninstallKey)

# ------------------------------------------------------------------ 2. DLLs a fresh Windows lacks
$vswhere = "${env:ProgramFiles(x86)}\Microsoft Visual Studio\Installer\vswhere.exe"
$dumpbin = if (Test-Path $vswhere) {
    $vs = & $vswhere -latest -products * -property installationPath
    Get-ChildItem "$vs\VC\Tools\MSVC" -Recurse -Filter dumpbin.exe -ErrorAction SilentlyContinue |
        Where-Object FullName -match 'Hostx64\\x64' | Select-Object -First 1 -ExpandProperty FullName
}
if ($dumpbin) {
    foreach ($e in $exes) {
        $needs = & $dumpbin /dependents (Join-Path $dir $e) | Select-String -Pattern '(vcruntime|msvcp)\S*\.dll' | ForEach-Object { $_.Matches[0].Value }
        Check "$e needs no Visual C++ runtime" (-not $needs) "(needs $($needs -join ', '))"
    }
} else {
    Write-Host "  - skipped the DLL check (no dumpbin here)" -ForegroundColor Yellow
}

# ------------------------------------------------------------------ 3. the programs start
$v = & (Join-Path $dir 'tandem.exe') --version 2>&1
Check 'tandem --version runs' ($LASTEXITCODE -eq 0) "($v)"

# The helper has no console; asked about an account that doesn't exist, it must exit cleanly.
# A missing DLL would show as 0xC0000135 instead.
$h = Start-Process (Join-Path $dir 'tandem-open.exe') -ArgumentList '--pin', 'no-such-account' -PassThru -Wait
Check 'tandem-open starts' ($h.ExitCode -eq 1) "(exit $($h.ExitCode))"

# The tray app, as a test copy: throwaway home, its own WebView2 data, a DevTools port to look in.
$tmp = Join-Path ([IO.Path]::GetTempPath()) "tandem-installer-test-$PID"
New-Item -ItemType Directory -Force $tmp | Out-Null
$port = 9345
$env:TANDEM_HOME = Join-Path $tmp 'home'
$env:TANDEM_TEST_INSTANCE = '1'
$env:WEBVIEW2_USER_DATA_FOLDER = Join-Path $tmp 'webview'
$env:TANDEM_DEVTOOLS_PORT = "$port"
$tray = Start-Process (Join-Path $dir 'tandem-tray.exe') -PassThru
$page = $null
foreach ($i in 1..60) {
    if ($tray.HasExited) { break }
    try { $page = (Invoke-RestMethod "http://127.0.0.1:$port/json" -TimeoutSec 2) | Where-Object url -match 'settings\.html' } catch { }
    if ($page) { break }
    Start-Sleep -Milliseconds 500
}
Check 'the installed app starts and shows its settings window' ([bool]$page) $(if ($tray.HasExited) { "(it quit, exit $($tray.ExitCode))" } else { '(no page after 30 s)' })
if (-not $tray.HasExited) { Stop-Process -Id $tray.Id -Force }
'TANDEM_HOME', 'TANDEM_TEST_INSTANCE', 'WEBVIEW2_USER_DATA_FOLDER', 'TANDEM_DEVTOOLS_PORT' |
    ForEach-Object { Remove-Item "env:$_" -ErrorAction SilentlyContinue }
Start-Sleep -Seconds 1

# ------------------------------------------------------------------ 4. the shim
# A tray app with no test home installs the shim (a test home skips it, so tests never touch
# your PATH). Start one that way, only to see the shim appear, then stop it.
Remove-Item $shimExe -ErrorAction SilentlyContinue
$env:TANDEM_TEST_INSTANCE = '1'
$env:WEBVIEW2_USER_DATA_FOLDER = Join-Path $tmp 'webview2'
$shimTray = Start-Process (Join-Path $dir 'tandem-tray.exe') -PassThru
foreach ($i in 1..60) { if ((Test-Path $shimExe) -or $shimTray.HasExited) { break }; Start-Sleep -Milliseconds 500 }
Start-Sleep -Seconds 1
if (-not $shimTray.HasExited) { Stop-Process -Id $shimTray.Id -Force }
'TANDEM_TEST_INSTANCE', 'WEBVIEW2_USER_DATA_FOLDER' | ForEach-Object { Remove-Item "env:$_" -ErrorAction SilentlyContinue }
Check 'the tray app puts claude.exe in Tandem''s bin folder' (Test-Path $shimExe)
$entries = (Get-UserPath) -split ';' | Where-Object { $_ }
Check 'Tandem''s bin folder is first on the user PATH' ($entries.Count -gt 0 -and $entries[0].TrimEnd('\') -ieq $binDir.TrimEnd('\')) "(first is $($entries[0]))"
$s = & (Join-Path $dir 'tandem.exe') claude-shim --status 2>&1
Check 'tandem claude-shim --status says on' ("$s" -match '^on') "($s)"
Start-Sleep -Seconds 1

# ------------------------------------------------------------------ 5. uninstall keeps accounts
# Accounts live where Tandem is installed. Make stand-ins only where there are none (never
# overwrite real ones), and note what is there so we can tell it all survived.
$conf = Join-Path $dir 'tandem.toml'
$profileFile = Join-Path $dir 'profiles\installer-test\data\Local State'
if (-not (Test-Path $conf)) { Set-Content $conf "version = 1`n" }
if (-not (Test-Path $profileFile)) {
    New-Item -ItemType Directory -Force (Split-Path $profileFile) | Out-Null
    Set-Content $profileFile '{}'
}
$confHash = (Get-FileHash $conf).Hash
$keptFiles = (Get-ChildItem (Join-Path $dir 'profiles') -Recurse -File).Count

Write-Host "`nUninstalling (silently)…"
$u = Start-Process (Join-Path $dir 'uninstall.exe') -ArgumentList '/S' -PassThru -Wait
# The uninstaller copies itself to a temp folder and carries on from there; give it a moment.
foreach ($i in 1..40) { if (-not (Test-Path (Join-Path $dir 'tandem-tray.exe'))) { break }; Start-Sleep -Milliseconds 500 }
foreach ($e in $exes) { Check "removed $e" (-not (Test-Path (Join-Path $dir $e))) }
Check 'removed the shim (claude.exe)' (-not (Test-Path $shimExe))
Check 'Tandem''s bin folder is off the user PATH' (-not (((Get-UserPath) -split ';') | Where-Object { $_.TrimEnd('\') -ieq $binDir.TrimEnd('\') }))
Check 'removed the Start menu entry' (-not (Test-Path $startLink))
Check 'removed the uninstall entry' (-not (Test-Path $uninstallKey))
Check 'kept the settings (tandem.toml), unchanged' ((Test-Path $conf) -and (Get-FileHash $conf).Hash -eq $confHash)
Check "kept every file in the accounts' folders" ((Get-ChildItem (Join-Path $dir 'profiles') -Recurse -File -ErrorAction SilentlyContinue).Count -eq $keptFiles)

# Put the user PATH back exactly as it was before this test.
Restore-UserPath
$pathBack = Get-UserPath
Check 'the user PATH is back exactly as it was' ((($null -eq $savedPath) -and -not $pathBack) -or ($pathBack -ceq $savedPath))
$envKey.Close()

Remove-Item $tmp -Recurse -Force -ErrorAction SilentlyContinue
Write-Host ''
if ($failed) { Write-Host "$failed check(s) failed." -ForegroundColor Red; exit 1 }
Write-Host 'Installer checks passed.' -ForegroundColor Green
