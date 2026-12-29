# Checks Abrakeydabra on this PC and measures what it costs. Read docs/check-windows.md first.
#
#   powershell -ExecutionPolicy Bypass -File scripts\check-windows.ps1              everything
#   powershell -ExecutionPolicy Bypass -File scripts\check-windows.ps1 -Only code   only lint, tests and build
#   powershell -ExecutionPolicy Bypass -File scripts\check-windows.ps1 -Only cost   only the measurements
#   powershell -ExecutionPolicy Bypass -File scripts\check-windows.ps1 -Watch 30    the running app, for 30 minutes
#
# It changes no settings and deletes nothing. The results are in target\windows-check.
# Only plain ASCII in here: the PowerShell that comes with Windows misreads anything else.
param(
    [ValidateSet("all", "code", "cost")][string]$Only = "all",
    [int]$Watch = 0
)
$ErrorActionPreference = "Stop"
Set-Location (Split-Path $PSScriptRoot)
$out = "target\windows-check"
$exe = "target\release\abrakeydabra.exe"
$data = Join-Path $env:APPDATA "abrakeydabra"
$log = Join-Path $data "abra.log"
New-Item -ItemType Directory -Force $out | Out-Null
$report = New-Object System.Collections.Generic.List[string]
$script:bad = 0

function Say($text) { Write-Host $text; $report.Add($text) }

function Row($what, $good, $value, $limit) {
    $word = if ($good) { "ok" } else { $script:bad++; "LOOK" }
    Write-Host ("{0,-6}{1}: {2}" -f $word, $what, $value) -ForegroundColor $(if ($good) { "Green" } else { "Yellow" })
    $report.Add("| $what | $value | $limit | $word |")
}

function Table($title) {
    Write-Host "`n$title" -ForegroundColor Cyan
    foreach ($line in "", "## $title", "", "| What | Result | Expected | |", "| --- | --- | --- | --- |") { $report.Add($line) }
}

function Save-Report($name) {
    # Folder names contain the name of the user, and this file may be sent to someone.
    $text = ($report -join "`r`n").Replace($env:USERPROFILE, "~")
    [IO.File]::WriteAllText((Join-Path (Get-Location) "$out\$name"), $text)
    Write-Host "`nThe results are in $out\$name"
}

# ---- what is measured, and how ----

Add-Type @"
using System;
using System.Diagnostics;
using System.Runtime.InteropServices;
using System.Threading;

public static class Probe {
    // The layout on 64-bit Windows: the kind, then either a key or a mouse event.
    [StructLayout(LayoutKind.Explicit, Size = 40)]
    struct Input {
        [FieldOffset(0)] public uint kind;
        [FieldOffset(8)] public ushort key;
        [FieldOffset(10)] public ushort scan;
        [FieldOffset(12)] public uint keyFlags;
        [FieldOffset(8)] public int dx;
        [FieldOffset(12)] public int dy;
        [FieldOffset(20)] public uint mouseFlags;
    }
    [StructLayout(LayoutKind.Sequential)] struct Rect { public int left, top, right, bottom; }
    [DllImport("user32.dll")] static extern uint SendInput(uint count, ref Input input, int size);
    [DllImport("user32.dll", CharSet = CharSet.Unicode)] static extern IntPtr FindWindow(string kind, string title);
    [DllImport("user32.dll")] static extern bool IsWindowVisible(IntPtr window);

    public static bool PanelIsOpen() {
        IntPtr window = FindWindow(null, "Abrakeydabra");
        return window != IntPtr.Zero && IsWindowVisible(window);
    }

    /// Windows asks every program that watches the keyboard or mouse before SendInput
    /// returns. So the time it takes contains the delay those programs add.
    /// F24 is on no keyboard and does nothing. The pointer moves one pixel to and fro.
    public static double[] Delays(bool mouse, int count) {
        var times = new double[count];
        for (int i = 0; i < count; i++) {
            for (int half = 0; half < 2; half++) {
                var input = new Input();
                if (mouse) { input.dx = half == 0 ? 1 : -1; input.mouseFlags = 1; }
                else { input.kind = 1; input.key = 0x87; input.scan = 0x76; input.keyFlags = half == 0 ? 0u : 2u; }
                long start = Stopwatch.GetTimestamp();
                uint sent = SendInput(1, ref input, Marshal.SizeOf(typeof(Input)));
                double ms = (Stopwatch.GetTimestamp() - start) * 1000.0 / Stopwatch.Frequency;
                if (sent != 1) throw new Exception("Windows refused the input. Is a program that runs as administrator in front?");
                if (half == 0) times[i] = ms;
                Thread.Sleep(3);
            }
        }
        Array.Sort(times);
        return times;
    }
}
"@

function Find-App { Get-Process abrakeydabra -ErrorAction SilentlyContinue | Select-Object -First 1 }

function Wait-Until($check, $seconds) {
    $end = (Get-Date).AddSeconds($seconds)
    while ((Get-Date) -lt $end) { if (& $check) { return $true }; Start-Sleep -Milliseconds 100 }
    $false
}

# The memory only this app uses, including the processes that show its window.
function Measure-Memory($id) {
    $all = Get-CimInstance Win32_Process -Property ProcessId, ParentProcessId
    $ids = @($id)
    do {
        $before = $ids.Count
        $ids += @($all | Where-Object { $_.ParentProcessId -in $ids -and $_.ProcessId -notin $ids } | ForEach-Object { $_.ProcessId })
    } while ($ids.Count -gt $before)
    $sum = Get-Process -Id $ids -ErrorAction SilentlyContinue | Measure-Object PrivateMemorySize64 -Sum
    @{ mb = $sum.Sum / 1MB; count = $sum.Count }
}

# How often its threads woke up since they began.
function Measure-Wakeups($id) {
    (Get-CimInstance Win32_PerfRawData_PerfProc_Thread -Filter "IDProcess = $id" -Property ContextSwitchesPersec |
        Measure-Object ContextSwitchesPersec -Sum).Sum
}

function Folder-Size($path) {
    if (-not (Test-Path $path)) { return 0 }
    [double](Get-ChildItem $path -Recurse -File -Force -ErrorAction SilentlyContinue | Measure-Object Length -Sum).Sum / 1MB
}

# ---- watching the running app ----

if ($Watch -gt 0) {
    $app = Find-App
    if (-not $app) { throw "Start Abrakeydabra first." }
    Say "# Abrakeydabra, watched for $Watch minutes"
    Say ""
    Say "| Minute | Memory (MB) | Processes | Processor (% of one core) | Handles |"
    Say "| --- | --- | --- | --- | --- |"
    try {
        $cpu = $app.TotalProcessorTime.TotalSeconds
        $clock = [Diagnostics.Stopwatch]::StartNew()
        for ($i = 1; $i -le $Watch; $i++) {
            Start-Sleep 60
            $app.Refresh()
            if ($app.HasExited) { Say ""; Say "**The app ended in minute $i.**"; break }
            $now = $app.TotalProcessorTime.TotalSeconds
            $memory = Measure-Memory $app.Id
            Say ("| {0} | {1:n1} | {2} | {3:n2} | {4} |" -f $i, $memory.mb, $memory.count, (100 * ($now - $cpu) / $clock.Elapsed.TotalSeconds), $app.HandleCount)
            $cpu = $now
            $clock.Restart()
        }
    } finally { Save-Report "watch.md" }
    exit
}

# ---- before it starts ----

$me = New-Object Security.Principal.WindowsPrincipal([Security.Principal.WindowsIdentity]::GetCurrent())
if ($me.IsInRole([Security.Principal.WindowsBuiltInRole]::Administrator) -and -not $env:CI) {
    throw "Use a normal terminal, not one that runs as administrator. The app would behave differently."
}
if (Find-App) { throw "Abrakeydabra is running. Quit it first: right-click its icon next to the clock." }
if ($Only -ne "cost" -and -not (Get-Command cargo -ErrorAction SilentlyContinue)) { throw "Rust is missing. See docs/check-windows.md." }
if ($Only -eq "cost" -and -not (Test-Path $exe)) { throw "There is no $exe yet. Run this without -Only cost." }

$os = Get-CimInstance Win32_OperatingSystem
$processor = Get-CimInstance Win32_Processor | Select-Object -First 1
$web = foreach ($root in "HKLM:\SOFTWARE\WOW6432Node", "HKLM:\SOFTWARE", "HKCU:\Software") {
    (Get-ItemProperty "$root\Microsoft\EdgeUpdate\Clients\{F3017226-FE2A-4295-8BDF-00C3A9A7E4C5}" -ErrorAction SilentlyContinue).pv
}
Say "# Abrakeydabra on Windows"
Say ""
Say "- Date: $(Get-Date -Format 'yyyy-MM-dd HH:mm')"
Say "- Version: $(git rev-parse --short HEAD)$(if (git status --porcelain) { ', with local changes' })"
Say "- Windows: $($os.Caption), build $($os.BuildNumber)"
Say "- Processor: $($processor.Name.Trim()), $($processor.NumberOfLogicalProcessors) threads"
Say ("- Memory: {0:n0} GB" -f ($os.TotalVisibleMemorySize / 1MB))
Say "- WebView2: $(if ($web) { @($web)[0] } else { 'not found' })"

try {

# ---- the code ----

if ($Only -ne "cost") {
    Table "Code"
    function Check($what, $file, $command) {
        Write-Host "      $what ..." -ForegroundColor DarkGray
        $clock = [Diagnostics.Stopwatch]::StartNew()
        cmd /c "$command > $out\$file.txt 2>&1"
        $good = $LASTEXITCODE -eq 0
        Row $what $good ("{0} after {1:n0} s" -f $(if ($good) { "passed" } else { "failed" }), $clock.Elapsed.TotalSeconds) "passed"
        if (-not $good) { $script:failed += @($file) }
    }
    $script:failed = @()
    Write-Host "The first time, this takes many minutes."
    Check "Format" "format" "cargo fmt --all -- --check"
    Check "Lint" "lint" "cargo clippy --workspace --all-targets --locked -- -D warnings"
    Check "Tests" "tests" "cargo test --workspace --locked"
    Check "Release build" "build" "cargo build --release --locked"
    # Built before the hands-off part, so that that part is short.
    Check "Build of the desktop tests" "desktop-build" "cargo test -p abrakeydabra --locked --no-run"

    Write-Host "`nNow keep your hands off the keyboard and mouse for about a minute." -ForegroundColor Magenta
    Start-Sleep 5
    Check "Real keys and mouse" "input" "cargo test -p abrakeydabra --lib --locked -- --ignored --nocapture"
    Check "Tray app, with a click on Allow" "tray" "cargo test -p abrakeydabra --test windows_tray --locked -- --ignored --nocapture"
    Check "Note at the top of the screen" "note" "cargo test -p abrakeydabra --bin abrakeydabra --locked -- --ignored --nocapture"
    Write-Host "You can use them again." -ForegroundColor Magenta

    foreach ($file in $script:failed) {
        foreach ($line in "", "### The end of $file.txt", "", '```text') { $report.Add($line) }
        Get-Content "$out\$file.txt" -Tail 40 | ForEach-Object { $report.Add($_) }
        $report.Add('```')
    }
}

# ---- what it costs ----

if ($Only -ne "code" -and (Test-Path $exe)) {
    Table "Cost"
    Row "Size of the program" ((Get-Item $exe).Length -lt 10MB) ("{0:n1} MB" -f ((Get-Item $exe).Length / 1MB)) "under 10 MB"

    Write-Host "Do not type or move the mouse for ten seconds." -ForegroundColor Magenta
    Start-Sleep 2
    $keys = [Probe]::Delays($false, 300)
    $moves = [Probe]::Delays($true, 300)

    # Its log starts a new file now and then, so look for a time and not for a place.
    $lines = { if (Test-Path $log) { @(Select-String -Path $log -Pattern "input capture is on" -SimpleMatch).Count } else { 0 } }
    $before = & $lines
    $clock = [Diagnostics.Stopwatch]::StartNew()
    $app = Start-Process $exe -PassThru
    $null = $app.Handle # keeps its processor time readable
    $started = Wait-Until { (& $lines) -ne $before } 20
    Row "From start to ready" ($started -and $clock.Elapsed.TotalSeconds -lt 3) ("{0:n1} s" -f $clock.Elapsed.TotalSeconds) "under 3 s"

    # It opens its window by itself while it is not connected to any computer.
    if (-not (Wait-Until { [Probe]::PanelIsOpen() } 8)) {
        Write-Host "Click the Abrakeydabra icon next to the clock, and leave its window open." -ForegroundColor Magenta
    }
    if (Wait-Until { [Probe]::PanelIsOpen() } 90) {
        Start-Sleep 6
        $memory = Measure-Memory $app.Id
        Row "Memory, window open" ($memory.mb -lt 130) ("{0:n1} MB in {1} processes" -f $memory.mb, $memory.count) "under 130 MB"
        Write-Host "Now click somewhere else, so that its window closes." -ForegroundColor Magenta
        if (-not (Wait-Until { -not [Probe]::PanelIsOpen() } 90)) { Row "Window closes" $false "it stayed open" "a click elsewhere closes it" }
        Write-Host "      waiting until it lets go of its window ..." -ForegroundColor DarkGray
        Start-Sleep 28
    } else {
        Row "Memory, window open" $false "not measured, the window did not open" "under 130 MB"
    }

    $memory = Measure-Memory $app.Id
    Row "Memory, window closed" ($memory.mb -lt 20) ("{0:n1} MB in {1} processes" -f $memory.mb, $memory.count) "under 20 MB"

    Write-Host "      measuring at rest for 30 s ..." -ForegroundColor DarkGray
    $app.Refresh()
    $cpu = $app.TotalProcessorTime.TotalMilliseconds
    $wakeups = Measure-Wakeups $app.Id
    $clock.Restart()
    Start-Sleep 30
    $app.Refresh()
    $seconds = $clock.Elapsed.TotalSeconds
    $cpu = ($app.TotalProcessorTime.TotalMilliseconds - $cpu) / $seconds / 10
    $wakeups = ((Measure-Wakeups $app.Id) - $wakeups) / $seconds
    Row "Processor at rest" ($cpu -lt 0.5) ("{0:n2} % of one core" -f $cpu) "under 0.5 %"
    Row "Wakeups at rest" ($wakeups -lt 30) ("{0:n0} per second" -f $wakeups) "under 30"
    Row "Handles" ($app.HandleCount -lt 1000) $app.HandleCount "under 1000"

    Write-Host "Do not type or move the mouse for ten seconds." -ForegroundColor Magenta
    Start-Sleep 2
    foreach ($kind in @(@("a key press", $false, $keys), @("a mouse movement", $true, $moves))) {
        $with = [Probe]::Delays($kind[1], 300)
        $added = $with[150] - $kind[2][150]
        Row "Delay added to $($kind[0])" ($added -lt 2 -and $with[285] -lt 10) `
            ("{0:n2} ms (typical {1:n2}, slowest of 20 {2:n2}; without the app {3:n2} and {4:n2})" -f $added, $with[150], $with[285], $kind[2][150], $kind[2][285]) "under 2 ms"
    }

    $disk = Folder-Size $data
    Row "Its folder in AppData" ($disk -lt 60) ("{0:n1} MB, of which the web view {1:n1}" -f $disk, (Folder-Size (Join-Path $data "webview"))) "under 60 MB"
    Row "Still running" (-not $app.HasExited) $(if ($app.HasExited) { "no" } else { "yes" }) "yes"
    $logs = @($log, (Join-Path $data "abra.old.log") | Where-Object { Test-Path $_ }) # the old one comes later
    $crashes = if ($logs) { @(Select-String -Path $logs -Pattern "crashed:" -SimpleMatch).Count } else { 0 }
    Row "Crashes in the log" ($crashes -eq 0) $crashes "0"
    Write-Host "`nThe app stays open for the checks by hand."
}

Say ""
Say $(if ($script:bad) { "**$script:bad to look at.**" } else { "**Everything is as expected.**" })

} catch {
    Say ""
    Say "**The script itself stopped: $_** (line $($_.InvocationInfo.ScriptLineNumber))"
    $script:bad++
}
Save-Report $(if ($Only -eq "all") { "report.md" } else { "report-$Only.md" })
exit [int]($script:bad -gt 0)
