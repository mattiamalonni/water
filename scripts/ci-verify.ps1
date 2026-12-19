# CI verification of the Windows build beyond screenshots: controls through UI
# Automation (and what they write to the config and the registry), dark theme,
# second launch, tray tooltip, a test toast, and the installer (install, run,
# uninstall). Prints PASS/FAIL lines; screenshots go to dist\verify-*.png.
# Run with Windows PowerShell (powershell.exe).
$ErrorActionPreference = "Continue"
New-Item -ItemType Directory -Force dist | Out-Null
Add-Type -AssemblyName System.Windows.Forms, System.Drawing, UIAutomationClient, UIAutomationTypes
$AE = [System.Windows.Automation.AutomationElement]
$TS = [System.Windows.Automation.TreeScope]
$script:results = @()

function Check($name, $ok, $detail = "") {
    $line = "{0}: {1} {2}" -f $(if ($ok) { "PASS" } else { "FAIL" }), $name, $detail
    Write-Host $line
    $script:results += $line
}
function Prop($property, $value) { New-Object System.Windows.Automation.PropertyCondition($property, $value) }
function Find-Window($processId) { $AE::RootElement.FindFirst($TS::Children, (Prop $AE::ProcessIdProperty $processId)) }
function Wait-Window($processId, $seconds) {
    for ($i = 0; $i -lt $seconds; $i++) { $w = Find-Window $processId; if ($w) { return $w }; Start-Sleep 1 }
    return $null
}
function Save-Screen($file) {
    $bounds = [System.Windows.Forms.SystemInformation]::VirtualScreen
    $bmp = New-Object System.Drawing.Bitmap $bounds.Width, $bounds.Height
    [System.Drawing.Graphics]::FromImage($bmp).CopyFromScreen($bounds.Location, [System.Drawing.Point]::Empty, $bounds.Size)
    $bmp.Save($file)
}
function Front($app) {
    [System.Windows.Forms.SendKeys]::SendWait("{ENTER}")
    $null = (New-Object -ComObject WScript.Shell).AppActivate($app.Id)
    Start-Sleep 1
    $w = Find-Window $app.Id
    if ($w) { try { $w.GetCurrentPattern([System.Windows.Automation.TransformPattern]::Pattern).Move(0, 0) } catch {} }
    return $w
}
function Select-Tab($window, $name) {
    $item = $window.FindFirst($TS::Descendants, (Prop $AE::NameProperty $name))
    if ($item) { try { $item.GetCurrentPattern([System.Windows.Automation.SelectionItemPattern]::Pattern).Select(); return $true } catch {} }
    return $false
}
function Start-Water($extraEnv = @{}) {
    $env:WATER_OPEN_SETTINGS = "1"
    foreach ($k in $extraEnv.Keys) { Set-Item "env:$k" $extraEnv[$k] }
    $p = Start-Process "target\release\water.exe" -PassThru
    foreach ($k in $extraEnv.Keys) { Remove-Item "env:$k" -ErrorAction SilentlyContinue }
    Remove-Item env:WATER_OPEN_SETTINGS -ErrorAction SilentlyContinue
    return $p
}
function Stop-Water { Get-Process water -ErrorAction SilentlyContinue | Stop-Process -Force; Start-Sleep 2 }
function Read-Config { Get-Content (Join-Path $env:APPDATA "water\config.json") -Raw | ConvertFrom-Json }

$dir = Join-Path $env:APPDATA "water"
New-Item -ItemType Directory -Force $dir | Out-Null
Set-Content (Join-Path $dir "config.json") '{"interval_secs":1800,"glasses":3,"language":"en","goal":8}' -Encoding ASCII
Remove-Item "$dir\history.sqlite*" -ErrorAction SilentlyContinue

# --- 1. controls write what they should -------------------------------------
$app = Start-Water
$w = Wait-Window $app.Id 25
Check "settings window opens" ($null -ne $w)
if ($w) {
    $w = Front $app
    $toggles = @($w.FindAll($TS::Descendants, (Prop $AE::IsTogglePatternAvailableProperty $true)))
    Check "three switches on the Settings tab" ($toggles.Count -ge 3) "(found $($toggles.Count))"
    if ($toggles.Count -ge 3) {
        $runKey = "HKCU:\Software\Microsoft\Windows\CurrentVersion\Run"
        $toggles[0].GetCurrentPattern([System.Windows.Automation.TogglePattern]::Pattern).Toggle()
        Start-Sleep 2
        $on = $null -ne (Get-ItemProperty $runKey -Name Water -ErrorAction SilentlyContinue)
        Check "start at login: switch on writes the Run key" $on
        $toggles[0].GetCurrentPattern([System.Windows.Automation.TogglePattern]::Pattern).Toggle()
        Start-Sleep 2
        $off = $null -eq (Get-ItemProperty $runKey -Name Water -ErrorAction SilentlyContinue)
        Check "start at login: switch off removes it" $off
        $toggles[1].GetCurrentPattern([System.Windows.Automation.TogglePattern]::Pattern).Toggle()
        Start-Sleep 2
        Check "sound switch is saved" ((Read-Config).sound -eq $false)
    }
    $slider = $w.FindFirst($TS::Descendants, (Prop $AE::IsRangeValuePatternAvailableProperty $true))
    if ($slider) {
        try { $slider.GetCurrentPattern([System.Windows.Automation.RangeValuePattern]::Pattern).SetValue(90) } catch { Write-Host "slider: $_" }
        Start-Sleep 2
        Check "interval slider is saved (90 min)" ((Read-Config).interval_secs -eq 5400) "(got $((Read-Config).interval_secs))"
    } else { Check "interval slider found" $false }

    # Reminders tab: goal and a quiet-hours slot.
    if (Select-Tab $w "Reminders") {
        Start-Sleep 2
        $add = $w.FindFirst($TS::Descendants, (Prop $AE::NameProperty "Add time range"))
        if ($add) {
            $add.GetCurrentPattern([System.Windows.Automation.InvokePattern]::Pattern).Invoke()
            Start-Sleep 2
            Check "add a quiet-hours slot" (@((Read-Config).quiet_hours).Count -eq 1)
            $remove = $w.FindFirst($TS::Descendants, (Prop $AE::NameProperty "Remove time range"))
            if ($remove) {
                $remove.GetCurrentPattern([System.Windows.Automation.InvokePattern]::Pattern).Invoke()
                Start-Sleep 2
                Check "remove the slot" (@((Read-Config).quiet_hours).Count -eq 0)
            } else { Check "remove button found" $false }
        } else { Check "add time range button found" $false }
    }

    # Settings tab: test notification.
    $null = Select-Tab $w "Settings"
    Start-Sleep 2
    $send = $w.FindFirst($TS::Descendants, (Prop $AE::NameProperty "Send"))
    if ($send) {
        $send.GetCurrentPattern([System.Windows.Automation.InvokePattern]::Pattern).Invoke()
        Start-Sleep 4
        Save-Screen "dist\verify-toast.png"
        $logPath = Join-Path $dir "water.log"
        $failed = (Test-Path $logPath) -and ((Get-Content $logPath -Raw) -match "notification failed")
        Check "test notification shown without error" (-not $failed)
    } else { Check "Send button found" $false }

    # Tray tooltip, found through the taskbar's accessibility tree.
    $tip = $AE::RootElement.FindFirst($TS::Descendants, (Prop $AE::NameProperty "Glasses today: 3 / 8  ·  next in 90 min"))
    if (-not $tip) {
        $all = $AE::RootElement.FindAll($TS::Descendants, (New-Object System.Windows.Automation.PropertyCondition($AE::ControlTypeProperty, [System.Windows.Automation.ControlType]::Button)))
        $tip = $all | Where-Object { $_.Current.Name -like "Glasses today*" } | Select-Object -First 1
    }
    Check "tray icon is present (tooltip text found)" ($null -ne $tip)

    # 2. Second launch asks the first to show its settings.
    $null = Select-Tab $w "History"
    Start-Sleep 2
    Save-Screen "dist\verify-history.png"
    $null = Select-Tab $w "About"
    Start-Sleep 2
    Save-Screen "dist\verify-about.png"
}
Stop-Water

# --- 2. second launch ---------------------------------------------------------
Remove-Item env:WATER_OPEN_SETTINGS -ErrorAction SilentlyContinue
$first = Start-Process "target\release\water.exe" -PassThru
Start-Sleep 10
Check "no window when started quietly" ($null -eq (Find-Window $first.Id))
$second = Start-Process "target\release\water.exe" -PassThru
$w = Wait-Window $first.Id 15
Check "second launch opens the settings of the first" ($null -ne $w)
Start-Sleep 2
Check "second launch exits by itself" ($second.HasExited)
Stop-Water

# --- 3. dark theme ------------------------------------------------------------
$theme = "HKCU:\Software\Microsoft\Windows\CurrentVersion\Themes\Personalize"
$previous = (Get-ItemProperty $theme -ErrorAction SilentlyContinue).AppsUseLightTheme
Set-ItemProperty $theme -Name AppsUseLightTheme -Value 0 -Type DWord -ErrorAction SilentlyContinue
foreach ($tab in @("Settings", "History", "About")) {
    $app = Start-Water
    $w = Wait-Window $app.Id 25
    if ($w) {
        $w = Front $app
        $null = Select-Tab $w $tab
        Start-Sleep 3
        Save-Screen "dist\verify-dark-$($tab.ToLower()).png"
    }
    Stop-Water
}
if ($null -ne $previous) { Set-ItemProperty $theme -Name AppsUseLightTheme -Value $previous -Type DWord }

# --- 4. the installer -----------------------------------------------------------
$installer = Get-ChildItem dist -Filter "Water-*-windows-x64.exe" | Select-Object -First 1
if ($installer) {
    $target = Join-Path $env:RUNNER_TEMP "WaterInstall"
    $p = Start-Process $installer.FullName -ArgumentList "/VERYSILENT", "/SUPPRESSMSGBOXES", "/NORESTART", "/DIR=$target" -PassThru -Wait
    Check "installer exits cleanly" ($p.ExitCode -eq 0) "(code $($p.ExitCode))"
    Check "installed water.exe" (Test-Path "$target\water.exe")
    Check "installed the runtime" (Test-Path "$target\Microsoft.UI.Xaml.dll")
    if (Test-Path "$target\water.exe") {
        $env:WATER_OPEN_SETTINGS = "1"
        $run = Start-Process "$target\water.exe" -PassThru
        Remove-Item env:WATER_OPEN_SETTINGS -ErrorAction SilentlyContinue
        $w = Wait-Window $run.Id 25
        Check "installed copy opens its settings" ($null -ne $w)
        if ($w) { $null = Front $run; Start-Sleep 2; Save-Screen "dist\verify-installed.png" }
        Stop-Water
        $uninstall = Get-ChildItem $target -Filter "unins*.exe" | Select-Object -First 1
        if ($uninstall) {
            $u = Start-Process $uninstall.FullName -ArgumentList "/VERYSILENT", "/SUPPRESSMSGBOXES", "/NORESTART" -PassThru -Wait
            Start-Sleep 3
            Check "uninstall removes the program" (-not (Test-Path "$target\water.exe"))
        } else { Check "uninstaller present" $false }
    }
} else { Check "installer found in dist" $false }

$logPath = Join-Path $dir "water.log"
if (Test-Path $logPath) { Write-Host "--- water.log"; Get-Content $logPath }
Write-Host "=== summary"
$script:results
if (($script:results | Where-Object { $_ -like "FAIL*" }).Count -gt 0) { exit 1 }
