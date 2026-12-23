; The installer for Windows. Used by build.ps1.
[Setup]
AppId={{6E0C2F5B-3C0D-4E0F-9B57-6D2B1B0A7C41}
AppName=Lichtpult
AppVersion={#Version}
AppVerName=Lichtpult {#Version}
AppPublisher=Lichtpult
VersionInfoVersion={#Version}
SourceDir=..\..
OutputDir=target\dist
OutputBaseFilename=Lichtpult-{#Version}-windows-x64-setup
DefaultDirName={autopf}\Lichtpult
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
SetupIconFile=assets\Lichtpult.ico
UninstallDisplayIcon={app}\Lichtpult.exe
CloseApplications=yes

[Languages]
Name: "en"; MessagesFile: "compiler:Default.isl"
Name: "de"; MessagesFile: "compiler:Languages\German.isl"

[Tasks]
Name: "desktopicon"; Description: "{cm:CreateDesktopIcon}"; Flags: unchecked

[Files]
Source: "target\stage\Lichtpult\*"; DestDir: "{app}"; Flags: ignoreversion recursesubdirs

[Icons]
Name: "{autoprograms}\Lichtpult"; Filename: "{app}\Lichtpult.exe"
Name: "{autodesktop}\Lichtpult"; Filename: "{app}\Lichtpult.exe"; Tasks: desktopicon

[Run]
Filename: "{app}\Lichtpult.exe"; Description: "{cm:LaunchProgram,Lichtpult}"; Flags: nowait postinstall skipifsilent
