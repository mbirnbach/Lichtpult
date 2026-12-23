; The installer for Windows. Used by build.ps1.
[Setup]
AppId={{6E0C2F5B-3C0D-4E0F-9B57-6D2B1B0A7C41}
AppName=Lichtwerk
AppVersion={#Version}
AppVerName=Lichtwerk {#Version}
AppPublisher=Lichtwerk
VersionInfoVersion={#Version}
SourceDir=..\..
OutputDir=target\dist
OutputBaseFilename=Lichtwerk-{#Version}-windows-x64-setup
DefaultDirName={autopf}\Lichtwerk
DisableProgramGroupPage=yes
DisableDirPage=auto
; For this person only, without an administrator. The installer offers "for all users" too.
PrivilegesRequired=lowest
PrivilegesRequiredOverridesAllowed=dialog commandline
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
MinVersion=10.0
Compression=lzma2/max
SolidCompression=yes
WizardStyle=modern dynamic
WizardSmallImageFile=packaging\windows\wizard.bmp
SetupIconFile=assets\Lichtwerk.ico
UninstallDisplayIcon={app}\Lichtwerk.exe
CloseApplications=yes

[Languages]
Name: "en"; MessagesFile: "compiler:Default.isl"
Name: "de"; MessagesFile: "compiler:Languages\German.isl"

[Tasks]
Name: "desktopicon"; Description: "{cm:CreateDesktopIcon}"; Flags: unchecked

[Files]
Source: "target\stage\Lichtwerk\*"; DestDir: "{app}"; Flags: ignoreversion recursesubdirs

[Icons]
Name: "{autoprograms}\Lichtwerk"; Filename: "{app}\Lichtwerk.exe"
Name: "{autodesktop}\Lichtwerk"; Filename: "{app}\Lichtwerk.exe"; Tasks: desktopicon

[Run]
Filename: "{app}\Lichtwerk.exe"; Description: "{cm:LaunchProgram,Lichtwerk}"; Flags: nowait postinstall skipifsilent
