; Built with: iscc /DVersion=1.2.3 installer\undertone.iss
; Takes the files from dist\Undertone and writes dist\Undertone-Setup-<version>.exe
#ifndef Version
  #error Pass /DVersion=
#endif

[Setup]
; Never change the id: it is how an update finds the installed version.
AppId={{8E0B6A52-6C0F-4B53-9C6B-2D1F6E0A7B11}
AppName=Undertone
AppVersion={#Version}
AppPublisherURL=https://github.com/adamgdoura6/undertone
AppSupportURL=https://github.com/adamgdoura6/undertone/issues
VersionInfoVersion={#Version}
WizardStyle=modern
; Relative to SourceDir below.
SetupIconFile=..\..\installer\undertone.ico
UninstallDisplayIcon={app}\Undertone.exe
; For this user only, so Windows asks for no administrator.
PrivilegesRequired=lowest
DefaultDirName={localappdata}\Programs\Undertone
DisableProgramGroupPage=yes
DisableDirPage=yes
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
MinVersion=10.0
; Updating: close the running copy without asking.
CloseApplications=force
RestartApplications=no
SourceDir=..\dist\Undertone
OutputDir=..
OutputBaseFilename=Undertone-Setup-{#Version}
Compression=lzma2/max
SolidCompression=yes

[Tasks]
; Ticked the first time only, so an update keeps what was chosen in the tray menu.
Name: startup; Description: "Start Undertone with Windows"; Flags: checkedonce

[Files]
Source: "*"; DestDir: "{app}"; Flags: recursesubdirs ignoreversion

[Icons]
Name: "{autoprograms}\Undertone"; Filename: "{app}\Undertone.exe"

[Registry]
; The same entry the tray menu switches on and off.
Root: HKCU; Subkey: "Software\Microsoft\Windows\CurrentVersion\Run"; ValueType: string; ValueName: "Undertone"; \
  ValueData: """{app}\Undertone.exe"""; Tasks: startup
Root: HKCU; Subkey: "Software\Microsoft\Windows\CurrentVersion\Run"; ValueType: none; ValueName: "Undertone"; \
  Flags: uninsdeletevalue

[Run]
Filename: "{app}\Undertone.exe"; Description: "Start Undertone"; Flags: nowait postinstall skipifsilent

[UninstallRun]
Filename: "{sys}\taskkill.exe"; Parameters: "/f /im Undertone.exe"; Flags: runhidden; RunOnceId: "Close"
