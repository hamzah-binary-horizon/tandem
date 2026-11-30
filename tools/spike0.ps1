<#
.SYNOPSIS
    Spike 0 for Tandem: can Claude Desktop run a second, separate account window?

.DESCRIPTION
    Default run:
      * snapshots the browser-extension registry entries Claude writes,
      * test 1: starts Claude through its own alias (claude-desktop.exe) with
        --user-data-dir pointing at a throwaway folder, and CLAUDE_CONFIG_DIR
        pointing at a second throwaway folder (for test 3),
      * test 5: puts an amber badge on the new window's taskbar button,
      * prints what happened.
    -Report   re-checks after you have signed in / used the Code tab.
    -Close    closes only the test window (leaves the folder for you to inspect).
    -Link     sends the claude:// sign-in link on the clipboard to the test window
              (the browser hands it to the main window otherwise). The link is
              never printed, and the clipboard is cleared afterwards.
    -Catch    waits for the browser to open a claude:// sign-in link, takes the link
              from the short-lived Claude process Windows starts for it, and sends it
              to the test window too. The link is never printed.

    -Name     picks which test account to use (default 'data', the first one), so
              several test windows can run side by side.

    Everything lives in %USERPROFILE%\.tandem-spike0. The main account's folder
    is only read, never written.
#>
param([switch]$Report, [switch]$Close, [switch]$Link, [switch]$Catch, [int]$CatchSeconds = 600,
      [ValidatePattern('^[a-z0-9-]+$')][string]$Name = 'data')
$ErrorActionPreference = 'Stop'

$root  = Join-Path $env:USERPROFILE '.tandem-spike0'
$data  = Join-Path $root $Name
$cfg   = Join-Path $root $(if ($Name -eq 'data') { 'claude-config' } else { "$Name-config" })
$alias = Join-Path $env:LOCALAPPDATA 'Microsoft\WindowsApps\claude-desktop.exe'
$pkg   = Get-AppxPackage -Name Claude | Sort-Object Version -Descending | Select-Object -First 1
$mainData = Join-Path $env:LOCALAPPDATA ("Claude-Data\" + $pkg.PackageFamilyName.ToLower())

function Get-ClaudeProcs {
    Get-CimInstance Win32_Process -Filter "Name='Claude.exe'" |
        Select-Object ProcessId, ParentProcessId, CommandLine
}
$dataArg = '--user-data-dir="?' + [regex]::Escape($data) + '("|\s|$)'
function Get-TestProcs { Get-ClaudeProcs | Where-Object { $_.CommandLine -and $_.CommandLine -match $dataArg } }

function Show-Front([IntPtr]$hwnd) {
    if (-not ('Tandem.Win' -as [type])) {
        Add-Type -Namespace Tandem -Name Win -MemberDefinition @'
[DllImport("user32.dll")] public static extern IntPtr GetForegroundWindow();
[DllImport("user32.dll")] public static extern bool SetForegroundWindow(IntPtr h);
[DllImport("user32.dll")] public static extern bool ShowWindow(IntPtr h, int c);
[DllImport("user32.dll")] public static extern bool IsIconic(IntPtr h);
[DllImport("user32.dll")] public static extern void keybd_event(byte k, byte s, uint f, UIntPtr e);
'@
    }
    if ([Tandem.Win]::GetForegroundWindow() -eq $hwnd) { return }
    if ([Tandem.Win]::IsIconic($hwnd)) { [void][Tandem.Win]::ShowWindow($hwnd, 9) }
    # A tap of Alt lets a background process move another window to the front.
    [Tandem.Win]::keybd_event(0x12, 0, 0, [UIntPtr]::Zero); [Tandem.Win]::keybd_event(0x12, 0, 2, [UIntPtr]::Zero)
    [void][Tandem.Win]::SetForegroundWindow($hwnd)
}
function Get-TestMain  { Get-TestProcs | Where-Object { $_.CommandLine -notmatch '--type=' } | Select-Object -First 1 }

function Get-ExtRegistry {
    # The browsers Claude's package manifest registers its native-messaging host for.
    $browsers = 'Google\Chrome', 'BraveSoftware\Brave-Browser', 'Microsoft\Edge', 'Palo Alto Networks\PrismaAccessBrowser',
                'Island\Island', 'Chromium', 'ArcBrowser\Arc', 'Vivaldi', 'Opera Software\Opera Stable'
    $out = [ordered]@{}
    foreach ($b in $browsers) {
        $k = "HKCU:\Software\$b\NativeMessagingHosts\com.anthropic.claude_browser_extension"
        if (Test-Path $k) { $out[$k] = (Get-ItemProperty -Path $k).'(default)' }
    }
    $out
}

function Show-Files([string]$dir) {
    if (-not (Test-Path $dir)) { return 0 }
    @(Get-ChildItem $dir -Recurse -File -Force -ErrorAction SilentlyContinue).Count
}

function Set-TaskbarBadge([IntPtr]$hwnd) {
    if (-not ('TandemBadge' -as [type])) {
        Add-Type -TypeDefinition @'
using System;
using System.Runtime.InteropServices;
using System.Threading;
[ComImport, Guid("ea1afb91-9e28-4b86-90e9-9e9f8a5eefaf"), InterfaceType(ComInterfaceType.InterfaceIsIUnknown)]
interface ITaskbarList3 {
    void HrInit(); void AddTab(IntPtr h); void DeleteTab(IntPtr h); void ActivateTab(IntPtr h); void SetActiveAlt(IntPtr h);
    void MarkFullscreenWindow(IntPtr h, [MarshalAs(UnmanagedType.Bool)] bool f);
    void SetProgressValue(IntPtr h, ulong c, ulong t); void SetProgressState(IntPtr h, int f);
    void RegisterTab(IntPtr t, IntPtr m); void UnregisterTab(IntPtr t); void SetTabOrder(IntPtr t, IntPtr i);
    void SetTabActive(IntPtr t, IntPtr m, uint r); void ThumbBarAddButtons(IntPtr h, uint c, IntPtr b);
    void ThumbBarUpdateButtons(IntPtr h, uint c, IntPtr b); void ThumbBarSetImageList(IntPtr h, IntPtr l);
    void SetOverlayIcon(IntPtr h, IntPtr icon, [MarshalAs(UnmanagedType.LPWStr)] string d);
}
[ComImport, Guid("56fdf344-fd6d-11d0-958a-006097c9a090")] class TaskbarListCls {}
public static class TandemBadge {
    public static string Set(IntPtr hwnd, IntPtr icon, string desc) {
        string err = null;
        var t = new Thread(() => {
            try { var tb = (ITaskbarList3)new TaskbarListCls(); tb.HrInit(); tb.SetOverlayIcon(hwnd, icon, desc); }
            catch (Exception e) { err = e.Message; }
        });
        t.SetApartmentState(ApartmentState.STA); t.Start(); t.Join();
        return err;
    }
}
'@
    }
    Add-Type -AssemblyName System.Drawing
    $bmp = New-Object System.Drawing.Bitmap 32, 32
    $g = [System.Drawing.Graphics]::FromImage($bmp)
    $g.SmoothingMode = 'AntiAlias'
    $g.Clear([System.Drawing.Color]::Transparent)
    $g.FillEllipse((New-Object System.Drawing.SolidBrush ([System.Drawing.Color]::FromArgb(255, 245, 158, 11))), 2, 2, 28, 28)
    $g.Dispose()
    [TandemBadge]::Set($hwnd, $bmp.GetHicon(), 'Tandem test account')
}

function Write-Result([string]$name, [string]$verdict, [string]$detail) {
    $color = switch ($verdict) { 'PASS' { 'Green' } 'FAIL' { 'Red' } default { 'Yellow' } }
    Write-Host ("{0,-34} " -f $name) -NoNewline
    Write-Host ("{0,-8}" -f $verdict) -ForegroundColor $color -NoNewline
    Write-Host $detail
}

# ---------------------------------------------------------------- close
if ($Close) {
    $m = Get-TestMain
    if (-not $m) { Write-Host 'No test window is running.'; return }
    $p = Get-Process -Id $m.ProcessId -ErrorAction SilentlyContinue
    if ($p) { [void]$p.CloseMainWindow(); Start-Sleep -Seconds 5 }
    foreach ($t in Get-TestProcs) { Stop-Process -Id $t.ProcessId -Force -ErrorAction SilentlyContinue }
    Write-Host "Closed the test window. Its folder is still at $root."
    return
}

# ---------------------------------------------------------------- sign-in link helpers
function Send-LinkToTest([string]$url) {
    # Describe the link without its secrets: host and short path segments only.
    $u = [Uri]$url
    $path = ($u.AbsolutePath.Trim('/') -split '/' | ForEach-Object { if ($_.Length -gt 24) { '...' } else { $_ } }) -join '/'
    $log = Join-Path $data 'logs\main.log'
    $before = (Get-Item $log).Length
    $psi = [System.Diagnostics.ProcessStartInfo]::new($alias)
    $psi.ArgumentList.Add("--user-data-dir=$data")
    $psi.ArgumentList.Add('--')
    $psi.ArgumentList.Add($url)
    $psi.UseShellExecute = $false
    [void][System.Diagnostics.Process]::Start($psi)
    Write-Host "Sent a claude://$($u.Host)/$path link to the test window."
    Start-Sleep -Seconds 10
    Write-Host 'New sign-in lines in the test window log:'
    $fs = [IO.File]::Open($log, 'Open', 'Read', 'ReadWrite')
    try { [void]$fs.Seek($before, 'Begin'); $text = (New-Object IO.StreamReader $fs).ReadToEnd() } finally { $fs.Dispose() }
    $text -split "`r?`n" | Where-Object { $_ -match 'deep|claude://|oauth|login|sign.?in|auth|second.?instance|account' } |
        ForEach-Object { $l = $_ -replace '(code|token|state|nonce|verifier|key)([=:"\s]+)[A-Za-z0-9_\-\.%~]{8,}', '$1$2REDACTED' -replace '[\w\.\-]+@[\w\-]+\.[\w\.]+', '<email>'
                         '  ' + $(if ($l.Length -gt 200) { $l.Substring(0, 200) + '...' } else { $l }) }
}

function Wait-LinkLaunch([int]$seconds) {
    # When the browser opens a claude:// link, Windows starts a short-lived Claude.exe with the
    # link on its command line; it hands the link to the main window and exits. Catch it first.
    $known = @{}
    Get-Process -Name Claude, claude-desktop -ErrorAction SilentlyContinue | ForEach-Object { $known[$_.Id] = $true }
    [void](Get-CimInstance Win32_Process -Filter "ProcessId=$PID")   # warm up WMI
    $deadline = (Get-Date).AddSeconds($seconds)
    while ((Get-Date) -lt $deadline) {
        foreach ($p in Get-Process -Name Claude, claude-desktop -ErrorAction SilentlyContinue) {
            if ($known.ContainsKey($p.Id)) { continue }
            $known[$p.Id] = $true
            $cl = (Get-CimInstance Win32_Process -Filter "ProcessId=$($p.Id)" -ErrorAction SilentlyContinue).CommandLine
            # Windows' own launch has no --user-data-dir; ours (forwarding, test windows) always do.
            if ($cl -and $cl -notmatch '--user-data-dir' -and $cl -match '(claude://[^"\s]+)') { return $Matches[1] }
        }
        Start-Sleep -Milliseconds 25
    }
    $null
}

if ($Link -or $Catch) {
    if (-not (Get-TestMain)) { throw 'No test window is running.' }
    if ($Link) {
        $url = Get-Clipboard -Raw
        if ($url) { $url = $url.Trim() }
        if (-not $url -or $url -notmatch '^claude://\S+$') { throw 'The clipboard does not hold a single claude:// link. Copy the link again.' }
        try { Set-Clipboard -Value $null } catch { }
    } else {
        Write-Host "Waiting up to $CatchSeconds seconds for Claude's sign-in link..."
        $url = Wait-LinkLaunch $CatchSeconds
        if (-not $url) { Write-Host 'No sign-in link seen. Nothing was sent.'; return }
    }
    Send-LinkToTest $url
    $url = $null
    return
}

# ---------------------------------------------------------------- launch (default run)
if (-not $Report) {
    if (Get-TestMain) { throw "A test window is already running. Use -Report or -Close." }
    if (Test-Path $data) { throw "$data already exists from an earlier run. Pick another -Name." }
    if (-not (Test-Path $alias)) { throw "Claude's launch alias isn't at $alias." }
    $fresh = -not (Test-Path $root)
    New-Item -ItemType Directory -Force -Path $data, $cfg | Out-Null
    if ($fresh) {
        Set-Content -Path (Join-Path $root '.tandem-spike0') -Value 'Throwaway folder made by spike0.ps1' -Encoding utf8
        Get-ExtRegistry | ConvertTo-Json | Set-Content (Join-Path $root 'registry-before.json') -Encoding utf8
    }

    $before = @(Get-ClaudeProcs).Count
    $psi = [System.Diagnostics.ProcessStartInfo]::new($alias)
    $psi.ArgumentList.Add("--user-data-dir=$data")
    $psi.UseShellExecute = $false
    $psi.Environment['CLAUDE_CONFIG_DIR'] = $cfg
    [void][System.Diagnostics.Process]::Start($psi)
    Write-Host "Started Claude $($pkg.Version) through the alias with its own folder. Waiting for a window..."

    $win = $null
    for ($i = 0; $i -lt 45 -and -not $win; $i++) {
        Start-Sleep -Seconds 1
        $m = Get-TestMain
        if ($m) {
            $p = Get-Process -Id $m.ProcessId -ErrorAction SilentlyContinue
            if ($p -and $p.MainWindowHandle -ne [IntPtr]::Zero) { $win = $p }
        }
    }
    Start-Sleep -Seconds 3
    Write-Host ''
    Write-Host "Claude processes before: $before, after: $(@(Get-ClaudeProcs).Count), of which test: $(@(Get-TestProcs).Count)"
    $n = Show-Files $data
    if ($win -and $n -gt 0) {
        Write-Result 'Test 1  separate folder' 'PASS' "window '$($win.MainWindowTitle)' (pid $($win.Id)); $n files in the test folder"
    } elseif ($n -gt 0) {
        Write-Result 'Test 1  separate folder' 'PARTIAL' "$n files in the test folder, but no visible window found"
    } else {
        Write-Result 'Test 1  separate folder' 'FAIL' 'no separate instance: the flag looks ignored or the launch was handed to the main window'
    }

    if ($win) {
        Show-Front $win.MainWindowHandle
        $err = Set-TaskbarBadge $win.MainWindowHandle
        if ($err) { Write-Result 'Test 5  taskbar badge' 'FAIL' $err }
        else { Write-Result 'Test 5  taskbar badge' 'CHECK' 'set an amber dot on its taskbar button: look at the taskbar to confirm' }
    } else {
        Write-Result 'Test 5  taskbar badge' 'SKIPPED' 'no test window'
    }
}

# ---------------------------------------------------------------- checks (both runs)
$m = Get-TestMain
Write-Result 'Test window running' ($(if ($m) { 'YES' } else { 'NO' })) ''
Write-Result 'Test 3  Claude Code folder' ($(if ((Show-Files $cfg) -gt 0) { 'PASS' } else { 'WAITING' })) "$(Show-Files $cfg) files in $cfg (sign in and open the Code tab, then re-run with -Report)"

$beforeReg = @{}
$f = Join-Path $root 'registry-before.json'
if (Test-Path $f) { (Get-Content -Raw $f | ConvertFrom-Json).PSObject.Properties | ForEach-Object { $beforeReg[$_.Name] = $_.Value } }
$now = Get-ExtRegistry
$changed = @($now.Keys | Where-Object { $beforeReg[$_] -ne $now[$_] }) + @($beforeReg.Keys | Where-Object { -not $now.Contains($_) })
if ($changed.Count) {
    Write-Result 'Browser-extension registry' 'CHANGED' ($changed -join '; ')
    foreach ($k in $changed) { Write-Host "    before: $($beforeReg[$k])"; Write-Host "    now:    $($now[$k])" }
} else {
    Write-Result 'Browser-extension registry' 'SAME' "$($now.Count) entries unchanged"
}
Write-Host ''
Write-Host "Main account folder (read only): $mainData"
