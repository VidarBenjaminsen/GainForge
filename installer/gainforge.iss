#ifndef AppVersion
  #define AppVersion "0.0.0"
#endif

[Setup]
AppId={{8F3C2A91-6B47-4E1D-9C58-2A7F0D4B91E6}
AppName=GainForge
AppVersion={#AppVersion}
AppPublisher=GainForge
AppPublisherURL=https://github.com/VidarBenjaminsen/GainForge
DefaultDirName={autopf}\GainForge
DefaultGroupName=GainForge
DisableProgramGroupPage=yes
OutputDir=..
OutputBaseFilename=GainForge-Setup-x64
Compression=lzma
SolidCompression=yes
WizardStyle=modern
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
SetupIconFile=..\assets\gainforge.ico
UninstallDisplayIcon={app}\GainForge.exe
PrivilegesRequired=admin
LicenseFile=..\LICENSE
CloseApplications=yes
RestartApplications=yes

[Languages]
Name: "english"; MessagesFile: "compiler:Default.isl"

[Tasks]
Name: "desktopicon"; Description: "Create a desktop shortcut"; GroupDescription: "Additional shortcuts:"; Flags: unchecked

[Dirs]
Name: "{app}\data"; Permissions: users-modify

[Files]
Source: "..\dist\GainForge.exe"; DestDir: "{app}"; Flags: ignoreversion
Source: "..\README.md"; DestDir: "{app}"; Flags: ignoreversion
Source: "..\LICENSE"; DestDir: "{app}"; Flags: ignoreversion

[Icons]
Name: "{group}\GainForge"; Filename: "{app}\GainForge.exe"
Name: "{autodesktop}\GainForge"; Filename: "{app}\GainForge.exe"; Tasks: desktopicon

[Run]
Filename: "{app}\GainForge.exe"; Description: "Launch GainForge"; Flags: nowait postinstall skipifsilent
