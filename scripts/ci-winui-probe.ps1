# CI experiment: does a WinUI 3 window (windows-reactor) open on this machine?
$ErrorActionPreference = "Continue"
New-Item -ItemType Directory -Force dist | Out-Null
$env:WATER_WINUI_PROBE = "1"
$app = Start-Process "target\release\water.exe" -PassThru
Start-Sleep 15
Write-Host "exited: $($app.HasExited)"
if ($app.HasExited) { Write-Host "exit code: $($app.ExitCode)" }
$dir = Join-Path $env:APPDATA "water"
if (Test-Path "$dir\water.log") { Write-Host "--- water.log"; Get-Content "$dir\water.log" }
Add-Type -AssemblyName System.Windows.Forms, System.Drawing
# A stray system dialog may be in front: dismiss it, then bring our window up.
[System.Windows.Forms.SendKeys]::SendWait("{ENTER}")
Start-Sleep 1
$null = (New-Object -ComObject WScript.Shell).AppActivate($app.Id)
Start-Sleep 2
$bounds = [System.Windows.Forms.SystemInformation]::VirtualScreen
$bmp = New-Object System.Drawing.Bitmap $bounds.Width, $bounds.Height
[System.Drawing.Graphics]::FromImage($bmp).CopyFromScreen($bounds.Location, [System.Drawing.Point]::Empty, $bounds.Size)
$bmp.Save("dist\winui-probe.png")
Stop-Process -Id $app.Id -ErrorAction SilentlyContinue
Write-Host "--- files next to water.exe"
Get-ChildItem target\release -File | Where-Object { $_.Extension -in ".exe", ".dll", ".winmd", ".pri", ".manifest" } |
    Sort-Object Length -Descending | Select-Object -First 15 | Format-Table Name, Length
$total = (Get-ChildItem target\release -File | Where-Object { $_.Extension -in ".exe", ".dll", ".winmd", ".pri" } | Measure-Object Length -Sum).Sum
Write-Host ("runtime + exe total: {0:N1} MB" -f ($total / 1MB))
