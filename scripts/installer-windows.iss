; Inno Setup script for the Windows installer. Built by scripts/release-windows.ps1
; (which sets WATER_VERSION); needs `cargo build --release` to have run first.
#define AppVersion GetEnv("WATER_VERSION")
#if AppVersion == ""
  #define AppVersion "0.0.0"
#endif

[Setup]
AppId={{B3F0C6A2-5D7E-4A40-9E0B-6E6D0C8B7A11}
AppName=Water
AppVersion={#AppVersion}
AppPublisher=mattiamalonni
AppPublisherURL=https://github.com/mattiamalonni/water
DefaultDirName={autopf}\Water
DefaultGroupName=Water
DisableProgramGroupPage=yes
; Per-user install: no administrator prompt.
PrivilegesRequired=lowest
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
OutputDir=..\dist
OutputBaseFilename=Water-{#AppVersion}-windows-x64
SetupIconFile=..\assets\icon-windows.ico
UninstallDisplayIcon={app}\water.exe
LicenseFile=..\LICENSE
Compression=lzma2
SolidCompression=yes
WizardStyle=modern
CloseApplications=yes

[Files]
Source: "..\dist\stage\*"; DestDir: "{app}"; Flags: ignoreversion recursesubdirs createallsubdirs

[Icons]
Name: "{autoprograms}\Water"; Filename: "{app}\water.exe"

[Registry]
; Written by the app itself; only listed here so that uninstalling removes them.
Root: HKCU; Subkey: "Software\Microsoft\Windows\CurrentVersion\Run"; ValueType: none; ValueName: "Water"; Flags: uninsdeletevalue dontcreatekey
Root: HKCU; Subkey: "Software\Classes\AppUserModelId\com.mattiamalonni.water"; Flags: uninsdeletekey dontcreatekey

[UninstallRun]
; The tray app has no window to ask politely, and its files are locked while it runs.
Filename: "{sys}\taskkill.exe"; Parameters: "/IM water.exe /F"; Flags: runhidden; RunOnceId: "StopWater"

[Run]
Filename: "{app}\water.exe"; Description: "Start Water"; Flags: nowait postinstall skipifsilent
