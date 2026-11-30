<#
.SYNOPSIS
    Before adding an app to Tandem: can it run as two accounts side by side?

.DESCRIPTION
    Starts the app twice, each with its own throwaway folder (--user-data-dir, as Tandem does),
    and reports:
      1. Whether each copy opens its own window, instead of handing over to the first.
      2. Whether each copy keeps its data in its own folder.
      3. Which links (scheme://) the app is registered for, which is how sign-ins come back.
    It then closes those two copies and deletes their folders. Your normal copy of the app, and
    its folders, are left alone. Sign in by hand afterwards if you want to try the rest.

.EXAMPLE
    .\tools\check-app.ps1 -Program "$env:LOCALAPPDATA\Programs\SomeApp\SomeApp.exe"
#>
param(
    [Parameter(Mandatory)] [string]$Program,
    [int]$WaitSeconds = 25
)
$ErrorActionPreference = 'Stop'
if (-not (Test-Path $Program)) { throw "No program at $Program" }
$exeName = Split-Path $Program -Leaf

function Say([string]$what, [string]$result, [string]$detail = '') {
    $color = @{ yes = 'Green'; no = 'Red'; maybe = 'Yellow' }[$result]
    $mark = @{ yes = '✓'; no = '✗'; maybe = '?' }[$result]
    Write-Host "  $mark $what" -ForegroundColor $color -NoNewline
    if ($detail) { Write-Host "  ($detail)" } else { Write-Host '' }
}

# The copies started for one folder, and whether any of them has a visible window.
function Copies([string]$folder) {
    Get-CimInstance Win32_Process -Filter "Name='$exeName'" -ErrorAction SilentlyContinue |
        Where-Object { $_.CommandLine -and $_.CommandLine.Contains($folder) }
}
function HasWindow($procs) {
    foreach ($p in $procs) {
        $gp = Get-Process -Id $p.ProcessId -ErrorAction SilentlyContinue
        if ($gp -and $gp.MainWindowHandle -ne 0) { return $true }
    }
    return $false
}

$root = Join-Path ([IO.Path]::GetTempPath()) "tandem-check-$PID"
$folders = @((Join-Path $root 'A'), (Join-Path $root 'B'))
$folders | ForEach-Object { New-Item -ItemType Directory -Force $_ | Out-Null }

Write-Host "Checking $exeName with two throwaway folders…`n"
try {
    foreach ($f in $folders) {
        Start-Process $Program -ArgumentList "--user-data-dir=`"$f`""
        Start-Sleep -Milliseconds 500
    }
    $deadline = (Get-Date).AddSeconds($WaitSeconds)
    do {
        Start-Sleep -Seconds 1
        $state = $folders | ForEach-Object { HasWindow (Copies $_) }
    } while ((Get-Date) -lt $deadline -and ($state -contains $false))

    $a, $b = $state
    if ($a -and $b) {
        Say 'Two copies run side by side, each with its own window' yes
    } elseif ($a -and -not (Copies $folders[1])) {
        Say 'Two copies run side by side' no 'the second one handed over to the first and closed: it allows only one copy'
    } else {
        Say 'Two copies run side by side' maybe "windows: first $a, second $b (it may need longer: -WaitSeconds 60)"
    }

    foreach ($f in $folders) {
        $n = (Get-ChildItem $f -Recurse -File -ErrorAction SilentlyContinue | Measure-Object).Count
        if ($n -gt 0) { Say "Copy $(Split-Path $f -Leaf) keeps its data in its own folder" yes "$n files" }
        else { Say "Copy $(Split-Path $f -Leaf) keeps its data in its own folder" no 'nothing was written there: it ignores --user-data-dir, so accounts would be shared' }
    }

    # Links it is registered for (installed per user or per machine; packaged apps keep theirs in
    # their manifest, so none may show here).
    $schemes = foreach ($hive in 'HKCU:\Software\Classes', 'HKLM:\Software\Classes') {
        Get-ChildItem $hive -ErrorAction SilentlyContinue | Where-Object {
            $_.PSChildName -notmatch '^\.' -and $null -ne $_.GetValue('URL Protocol')
        } | Where-Object {
            $cmd = (Get-ItemProperty -Path (Join-Path $_.PSPath 'shell\open\command') -ErrorAction SilentlyContinue).'(default)'
            $cmd -and $cmd -match [regex]::Escape($exeName)
        } | ForEach-Object { $_.PSChildName }
    }
    $schemes = $schemes | Sort-Object -Unique
    if ($schemes) { Say 'Links it receives' yes (($schemes | ForEach-Object { "${_}://" }) -join ', ') }
    else { Say 'Links it receives' maybe 'none registered in the usual places; if it signs in in a browser, find out how the browser hands back to it' }
} finally {
    foreach ($f in $folders) { Copies $f | ForEach-Object { Stop-Process -Id $_.ProcessId -Force -ErrorAction SilentlyContinue } }
    Start-Sleep -Seconds 1
    Remove-Item $root -Recurse -Force -ErrorAction SilentlyContinue
}

Write-Host "`nNext, by hand: sign in to a copy started with its own folder, close it, start it again, and check it's still signed in."
Write-Host 'Then see "Adding an app" in CONTRIBUTING.md.'
