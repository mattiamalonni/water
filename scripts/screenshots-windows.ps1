# Regenerate the Windows README pictures (docs\screenshots\windows-*.png) from a
# throw-away demo config, so your own settings and history are never used.
# Run at 100% display scaling, with the screen unlocked. Then run
# scripts\readme-tide.ps1 to rebuild the animation that uses them.
$ErrorActionPreference = 'Stop'
Set-Location (Join-Path $PSScriptRoot '..')

cargo build --release
if ($LASTEXITCODE -ne 0) { throw 'build failed' }
$exe = Resolve-Path 'target\release\water.exe'
$out = Resolve-Path 'docs\screenshots'

Add-Type -AssemblyName System.Drawing, UIAutomationClient, UIAutomationTypes
Add-Type @'
using System;
using System.Runtime.InteropServices;
public static class Shot {
    [StructLayout(LayoutKind.Sequential)] public struct Rect { public int Left, Top, Right, Bottom; }
    [DllImport("user32.dll")] public static extern bool SetProcessDPIAware();
    [DllImport("user32.dll")] public static extern bool GetWindowRect(IntPtr h, out Rect r);
    [DllImport("user32.dll")] public static extern bool PrintWindow(IntPtr h, IntPtr dc, uint flags);
    [DllImport("user32.dll")] public static extern bool SetCursorPos(int x, int y);
    [DllImport("user32.dll")] public static extern void mouse_event(uint flags, int x, int y, uint data, IntPtr extra);
    [DllImport("dwmapi.dll")] public static extern int DwmGetWindowAttribute(IntPtr h, int a, out Rect r, int size);
}
'@
[void][Shot]::SetProcessDPIAware()

function New-DemoData($dir) {
    $today = (Get-Date).Date
    $drank = 8, 9, 8, 10, 8, 6, 5, 9, 8, 7, 4, 8, 10, 9
    $history = @{}; $snoozes = @{}; $dismissals = @{}
    foreach ($i in 1..74) {
        $day = $today.AddDays(-$i).ToString('yyyy-MM-dd')
        $history[$day] = $drank[$i % $drank.Count]
        if ($i -le 4) { $history[$day] = 8 + $i % 3 }  # a fresh streak
        $snoozes[$day] = (0, 1, 2, 1, 0, 3, 1)[$i % 7]
        $dismissals[$day] = (1, 0, 2, 0, 1, 4, 0)[$i % 7]
    }
    $config = @{
        interval_secs = 2700; glasses = 5; day = $today.ToString('yyyy-MM-dd')
        autostart = $false; sound = $true; language = 'en'; goal = 8
        stop_at_goal = $false; skip_when_away = $true; weekly_summary = $true
        quiet_hours = @(@{ start = 1320; end = 420; days = 31 })
        history = $history; snoozes = $snoozes; dismissals = $dismissals
    }
    New-Item -ItemType Directory -Force $dir | Out-Null
    [IO.File]::WriteAllText("$dir\config.json", ($config | ConvertTo-Json -Depth 4))
}

function Find-Element($window, $name) {
    $condition = New-Object Windows.Automation.PropertyCondition ([Windows.Automation.AutomationElement]::NameProperty), $name
    $element = $window.FindFirst([Windows.Automation.TreeScope]::Descendants, $condition)
    if (-not $element) { throw "no element named '$name'" }
    $element
}

# A real mouse click: selecting through UI Automation would leave a focus ring.
function Select-Item($window, $name) {
    $box = (Find-Element $window $name).Current.BoundingRectangle
    [void][Shot]::SetCursorPos([int]($box.X + $box.Width / 2), [int]($box.Y + $box.Height / 2))
    [Shot]::mouse_event(2, 0, 0, 0, [IntPtr]::Zero)  # left button down, up
    [Shot]::mouse_event(4, 0, 0, 0, [IntPtr]::Zero)
    Start-Sleep -Milliseconds 200
    [void][Shot]::SetCursorPos(0, 0)  # no hover effect in the picture
    Start-Sleep -Milliseconds 900
}

function New-RoundedPath($x, $y, $w, $h, $r) {
    $path = New-Object Drawing.Drawing2D.GraphicsPath
    $d = 2 * $r
    $path.AddArc($x, $y, $d, $d, 180, 90)
    $path.AddArc($x + $w - $d, $y, $d, $d, 270, 90)
    $path.AddArc($x + $w - $d, $y + $h - $d, $d, $d, 0, 90)
    $path.AddArc($x, $y + $h - $d, $d, $d, 90, 90)
    $path.CloseFigure()
    $path
}

# The window alone, rounded and with a soft shadow, like the macOS pictures.
function Save-Window($handle, $file) {
    $outer = New-Object Shot+Rect; $frame = New-Object Shot+Rect
    [void][Shot]::GetWindowRect($handle, [ref]$outer)
    [void][Shot]::DwmGetWindowAttribute($handle, 9, [ref]$frame, 16)  # visible bounds
    $full = New-Object Drawing.Bitmap ($outer.Right - $outer.Left), ($outer.Bottom - $outer.Top)
    $g = [Drawing.Graphics]::FromImage($full)
    $dc = $g.GetHdc()
    [void][Shot]::PrintWindow($handle, $dc, 2)  # PW_RENDERFULLCONTENT
    $g.ReleaseHdc($dc); $g.Dispose()

    $w = $frame.Right - $frame.Left; $h = $frame.Bottom - $frame.Top; $m = 28
    $picture = New-Object Drawing.Bitmap ($w + 2 * $m), ($h + 2 * $m)
    $g = [Drawing.Graphics]::FromImage($picture)
    $g.SmoothingMode = 'AntiAlias'
    foreach ($spread in 22..1) {
        $brush = New-Object Drawing.SolidBrush ([Drawing.Color]::FromArgb(3, 0, 0, 0))
        $g.FillPath($brush, (New-RoundedPath ($m - $spread) ($m - $spread + 8) ($w + 2 * $spread) ($h + 2 * $spread) (8 + $spread)))
        $brush.Dispose()
    }
    $window = $full.Clone((New-Object Drawing.Rectangle ($frame.Left - $outer.Left), ($frame.Top - $outer.Top), $w, $h), $full.PixelFormat)
    $texture = New-Object Drawing.TextureBrush $window
    $texture.TranslateTransform($m, $m)
    $g.FillPath($texture, (New-RoundedPath $m $m $w $h 8))
    $g.Dispose()
    $picture.Save($file, [Drawing.Imaging.ImageFormat]::Png)
    $picture.Dispose(); $window.Dispose(); $full.Dispose()
}

$demo = Join-Path $env:TEMP "water-screenshots-$PID"
$env:WATER_DATA_DIR = $demo
$env:WATER_FORCE_SEASON = '0'
try {
    foreach ($theme in 'light', 'dark') {
        New-DemoData $demo
        $env:WATER_THEME = $theme
        $app = Start-Process $exe -ArgumentList '--settings' -PassThru
        try {
            $deadline = (Get-Date).AddSeconds(20)
            do { Start-Sleep -Milliseconds 250; $app.Refresh() } until ($app.MainWindowHandle -ne 0 -or (Get-Date) -gt $deadline)
            if ($app.MainWindowHandle -eq 0) { throw 'the settings window did not open' }
            Start-Sleep -Seconds 3
            $window = [Windows.Automation.AutomationElement]::FromHandle($app.MainWindowHandle)
            foreach ($tab in 'Settings', 'Reminders', 'History') {
                Select-Item $window $tab
                if ($tab -eq 'History') { Select-Item $window 'Month' }
                Save-Window $app.MainWindowHandle "$out\windows-$($tab.ToLower())-$theme.png"
            }
        } finally {
            Stop-Process -Id $app.Id -ErrorAction SilentlyContinue
            $app.WaitForExit()
        }
    }
} finally {
    Remove-Item Env:WATER_DATA_DIR, Env:WATER_FORCE_SEASON, Env:WATER_THEME -ErrorAction SilentlyContinue
    Remove-Item -Recurse -Force $demo -ErrorAction SilentlyContinue
}
Get-ChildItem "$out\windows-*.png" | Format-Table Name, Length
