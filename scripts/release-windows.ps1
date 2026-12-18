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

$iscc = "${env:ProgramFiles(x86)}\Inno Setup 6\ISCC.exe"
if (Test-Path $iscc) {
    & $iscc "scripts\installer.iss"
    if ($LASTEXITCODE -ne 0) { throw "Inno Setup failed" }
} else {
    Write-Warning "Inno Setup not found: skipping the installer"
}

$zip = "dist\Water-$version-windows-x64.zip"
if (Test-Path $zip) { Remove-Item $zip }
Compress-Archive -Path target\release\water.exe, LICENSE -DestinationPath $zip
Write-Host "Built dist\ for Water $version"
