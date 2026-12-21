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

[Run]
Filename: "{app}\water.exe"; Description: "Start Water"; Flags: nowait postinstall skipifsilent
