# CI smoke test for the Windows build: start water.exe once per settings tab,
# open the settings straight away (WATER_OPEN_SETTINGS) on that tab (WATER_TAB),
# and take a screenshot of the screen each time (dist\win-<tab>.png).
$ErrorActionPreference = "Continue"
New-Item -ItemType Directory -Force dist | Out-Null
Add-Type -AssemblyName System.Windows.Forms, System.Drawing
$exe = "target\release\water.exe"
$failed = $false

foreach ($tab in @("settings", "reminders", "history", "about")) {
    $env:WATER_OPEN_SETTINGS = "1"
    $env:WATER_TAB = $tab
    $app = Start-Process $exe -PassThru
    Start-Sleep 14
    if ($app.HasExited) {
        Write-Host "water.exe exited by itself on tab $tab (code $($app.ExitCode))"
        $failed = $true
        continue
    }
    # A stray system dialog may be in front: dismiss it, then bring our window up.
    [System.Windows.Forms.SendKeys]::SendWait("{ENTER}")
    Start-Sleep 1
    $null = (New-Object -ComObject WScript.Shell).AppActivate($app.Id)
    Start-Sleep 2
    $bounds = [System.Windows.Forms.SystemInformation]::VirtualScreen
    $bmp = New-Object System.Drawing.Bitmap $bounds.Width, $bounds.Height
    [System.Drawing.Graphics]::FromImage($bmp).CopyFromScreen($bounds.Location, [System.Drawing.Point]::Empty, $bounds.Size)
    $bmp.Save("dist\win-$tab.png")
    Stop-Process -Id $app.Id -ErrorAction SilentlyContinue
    Start-Sleep 2
}

$dir = Join-Path $env:APPDATA "water"
Get-ChildItem $dir | Format-Table Name, Length
if (Test-Path "$dir\water.log") { Write-Host "--- water.log"; Get-Content "$dir\water.log" }
if ($failed) { throw "water.exe did not stay running" }
