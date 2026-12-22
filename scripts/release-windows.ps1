# Build the Windows release: the installer and a portable zip, in dist\.
#   powershell -File scripts\release-windows.ps1
# Needs Rust (MSVC toolchain) and Inno Setup 6 (preinstalled on GitHub's Windows runners).
$ErrorActionPreference = "Stop"
Set-Location (Join-Path $PSScriptRoot "..")

$version = (Select-String -Path Cargo.toml -Pattern '^version = "(.+)"').Matches[0].Groups[1].Value
$env:WATER_VERSION = $version

cargo build --release
if ($LASTEXITCODE -ne 0) { throw "cargo build failed" }

New-Item -ItemType Directory -Force dist | Out-Null

# What ships: the exe plus the Windows App Runtime that the build staged next to
# it (windows-reactor-setup), so WinUI needs nothing installed.
$stage = "dist\stage"
if (Test-Path $stage) { Remove-Item -Recurse -Force $stage }
New-Item -ItemType Directory -Force $stage | Out-Null
Copy-Item target\release\water.exe $stage
Get-ChildItem target\release -File | Where-Object { $_.Extension -in ".dll", ".pri", ".winmd" } | Copy-Item -Destination $stage
# ... and its folders (Microsoft.UI.Xaml, and one per language for the runtime's
# resources), but none of cargo's own.
$cargoFolders = "build", "deps", "examples", "incremental", ".fingerprint"
Get-ChildItem target\release -Directory | Where-Object { $cargoFolders -notcontains $_.Name } | Copy-Item -Destination $stage -Recurse

# Installed for everyone (GitHub's runners) or just for this user (winget).
$iscc = "${env:ProgramFiles(x86)}\Inno Setup 6\ISCC.exe", "$env:LOCALAPPDATA\Programs\Inno Setup 6\ISCC.exe" |
    Where-Object { Test-Path $_ } | Select-Object -First 1
if ($iscc) {
    & $iscc "scripts\installer-windows.iss"
    if ($LASTEXITCODE -ne 0) { throw "Inno Setup failed" }
} else {
    Write-Warning "Inno Setup not found: skipping the installer"
}

$zip = "dist\Water-$version-windows-x64.zip"
if (Test-Path $zip) { Remove-Item $zip }
Compress-Archive -Path "$stage\*", LICENSE -DestinationPath $zip
Remove-Item -Recurse -Force $stage
Write-Host "Built dist\ for Water $version"
