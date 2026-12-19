# CI smoke test for the Windows build: open the settings (WATER_OPEN_SETTINGS),
# click through the four tabs with UI Automation (so the callbacks are exercised
# for real) and take a screenshot of the screen on each (dist\win-<tab>.png).
# Run with Windows PowerShell (powershell.exe): it has the UI Automation assemblies.
$ErrorActionPreference = "Continue"
New-Item -ItemType Directory -Force dist | Out-Null
Add-Type -AssemblyName System.Windows.Forms, System.Drawing, UIAutomationClient, UIAutomationTypes

function Find-Window($processId) {
    $root = [System.Windows.Automation.AutomationElement]::RootElement
    $cond = New-Object System.Windows.Automation.PropertyCondition([System.Windows.Automation.AutomationElement]::ProcessIdProperty, $processId)
    return $root.FindFirst([System.Windows.Automation.TreeScope]::Children, $cond)
}

function Select-Tab($window, $name) {
    $cond = New-Object System.Windows.Automation.PropertyCondition([System.Windows.Automation.AutomationElement]::NameProperty, $name)
    $item = $window.FindFirst([System.Windows.Automation.TreeScope]::Descendants, $cond)
    if ($null -eq $item) { Write-Host "tab '$name' not found"; return $false }
    try {
        $item.GetCurrentPattern([System.Windows.Automation.SelectionItemPattern]::Pattern).Select()
    } catch {
        try { $item.GetCurrentPattern([System.Windows.Automation.InvokePattern]::Pattern).Invoke() }
        catch { Write-Host "could not select '$name': $_"; return $false }
    }
    return $true
}

function Save-Screen($file) {
    $bounds = [System.Windows.Forms.SystemInformation]::VirtualScreen
    $bmp = New-Object System.Drawing.Bitmap $bounds.Width, $bounds.Height
    [System.Drawing.Graphics]::FromImage($bmp).CopyFromScreen($bounds.Location, [System.Drawing.Point]::Empty, $bounds.Size)
    $bmp.Save($file)
}

# Demo data: two months of history, so the chart has something to show.
$configDir = Join-Path $env:APPDATA "water"
New-Item -ItemType Directory -Force $configDir | Out-Null
$pattern = 8, 9, 8, 10, 8, 6, 5, 9, 8, 7, 4, 8, 10, 9
$history = [ordered]@{}; $snoozes = [ordered]@{}; $dismissals = [ordered]@{}
for ($i = 1; $i -le 60; $i++) {
    $day = (Get-Date).AddDays(-$i).ToString("yyyy-MM-dd")
    $history[$day] = $pattern[$i % $pattern.Count]
    $snoozes[$day] = $i % 3
    $dismissals[$day] = $i % 4
}
$demo = @{
    interval_secs = 2700; glasses = 5; day = (Get-Date).ToString("yyyy-MM-dd"); language = "en"; goal = 8
    quiet_hours = @(@{ start = 1320; end = 420; days = 31 })
    history = $history; snoozes = $snoozes; dismissals = $dismissals
}
$demo | ConvertTo-Json -Depth 5 | Set-Content (Join-Path $configDir "config.json") -Encoding ASCII
Remove-Item (Join-Path $configDir "history.sqlite*") -ErrorAction SilentlyContinue

$env:WATER_OPEN_SETTINGS = "1"
$app = Start-Process "target\release\water.exe" -PassThru
Start-Sleep 14
if ($app.HasExited) { throw "water.exe exited by itself (code $($app.ExitCode))" }

# A stray system dialog may be in front: dismiss it, then bring our window up.
[System.Windows.Forms.SendKeys]::SendWait("{ENTER}")
Start-Sleep 1
$null = (New-Object -ComObject WScript.Shell).AppActivate($app.Id)
Start-Sleep 2
$window = Find-Window $app.Id
if ($null -eq $window) { Write-Host "no window found for the process" }

# The runner's screen is small: put the window in the top-left corner.
try { $window.GetCurrentPattern([System.Windows.Automation.TransformPattern]::Pattern).Move(0, 0) } catch { Write-Host "could not move the window: $_" }
Start-Sleep 1

function Scroll-To($window, $percent) {
    $cond = New-Object System.Windows.Automation.PropertyCondition([System.Windows.Automation.AutomationElement]::IsScrollPatternAvailableProperty, $true)
    foreach ($scroller in $window.FindAll([System.Windows.Automation.TreeScope]::Descendants, $cond)) {
        $pattern = $scroller.GetCurrentPattern([System.Windows.Automation.ScrollPattern]::Pattern)
        if ($pattern.Current.VerticallyScrollable) {
            try { $pattern.SetScrollPercent(-1, $percent) } catch { Write-Host "could not scroll: $_" }
            return
        }
    }
    Write-Host "nothing scrolls on this tab"
}

Save-Screen "dist\win-start.png"
foreach ($tab in @("Settings", "Reminders", "History", "About")) {
    if ($window -and (Select-Tab $window $tab)) {
        Start-Sleep 3
        Scroll-To $window 0
        Start-Sleep 1
        Save-Screen "dist\win-$($tab.ToLower()).png"
        Scroll-To $window 100
        Start-Sleep 1
        Save-Screen "dist\win-$($tab.ToLower())-bottom.png"
    }
}
Stop-Process -Id $app.Id -ErrorAction SilentlyContinue
Start-Sleep 2

# The seasonal banners and the secret show (forced through environment variables).
$cases = @(
    @{ name = "christmas"; env = @{ WATER_FORCE_SEASON = "christmas" } },
    @{ name = "newyear"; env = @{ WATER_FORCE_SEASON = "newyear" } },
    @{ name = "valentine"; env = @{ WATER_FORCE_SEASON = "valentine" } },
    @{ name = "stpatrick"; env = @{ WATER_FORCE_SEASON = "stpatrick" } },
    @{ name = "waterday"; env = @{ WATER_FORCE_SEASON = "waterday" } },
    @{ name = "easter"; env = @{ WATER_FORCE_SEASON = "easter" } },
    @{ name = "halloween"; env = @{ WATER_FORCE_SEASON = "halloween" } },
    @{ name = "cool"; env = @{ WATER_FORCE_SEASON = "0"; WATER_FORCE_COOL = "1" } },
    @{ name = "jelly"; env = @{ WATER_FORCE_SEASON = "0"; WATER_FORCE_JELLY = "1" }; tab = "About" }
)
foreach ($case in $cases) {
    foreach ($key in $case.env.Keys) { Set-Item "env:$key" $case.env[$key] }
    $run = Start-Process "target\release\water.exe" -PassThru
    Start-Sleep 14
    if (-not $run.HasExited) {
        [System.Windows.Forms.SendKeys]::SendWait("{ENTER}")
        $null = (New-Object -ComObject WScript.Shell).AppActivate($run.Id)
        Start-Sleep 2
        $w = Find-Window $run.Id
        if ($w) {
            try { $w.GetCurrentPattern([System.Windows.Automation.TransformPattern]::Pattern).Move(0, 0) } catch {}
            if ($case.tab) { $null = Select-Tab $w $case.tab; Start-Sleep 3 }
        }
        Start-Sleep 1
        Save-Screen "dist\win-$($case.name).png"
        Stop-Process -Id $run.Id -ErrorAction SilentlyContinue
        Start-Sleep 2
    } else { Write-Host "case $($case.name): water.exe exited (code $($run.ExitCode))" }
    foreach ($key in $case.env.Keys) { Remove-Item "env:$key" -ErrorAction SilentlyContinue }
}

$dir = Join-Path $env:APPDATA "water"
Get-ChildItem $dir | Format-Table Name, Length
if (Test-Path "$dir\water.log") { Write-Host "--- water.log"; Get-Content "$dir\water.log" }
