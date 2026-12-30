; Built with: iscc /DVersion=1.2.3 installer\holdthealt.iss
; Takes the files from dist\HoldTheAlt and writes dist\HoldTheAlt-Setup.exe
#ifndef Version
  #error Pass /DVersion=
#endif

[Setup]
; Never change the id: it is how an update finds the installed version.
AppId={{8E0B6A52-6C0F-4B53-9C6B-2D1F6E0A7B11}
AppName=HoldTheAlt
AppVersion={#Version}
AppPublisherURL=https://github.com/adamgdoura6/holdthealt
AppSupportURL=https://github.com/adamgdoura6/holdthealt/issues
VersionInfoVersion={#Version}
WizardStyle=modern
; Relative to SourceDir below.
SetupIconFile=..\..\installer\holdthealt.ico
UninstallDisplayIcon={app}\HoldTheAlt.exe
; For this user only, so Windows asks for no administrator.
PrivilegesRequired=lowest
DefaultDirName={localappdata}\Programs\HoldTheAlt
DisableProgramGroupPage=yes
DisableDirPage=yes
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
MinVersion=10.0
; Updating: close the running copy without asking.
CloseApplications=force
RestartApplications=no
SourceDir=..\dist\HoldTheAlt
OutputDir=..
; Without the version, so that the website's link to the latest release always works.
OutputBaseFilename=HoldTheAlt-Setup
Compression=lzma2/max
SolidCompression=yes

[Tasks]
; Ticked the first time only, so an update keeps what was chosen in the tray menu.
Name: startup; Description: "Start HoldTheAlt with Windows"; Flags: checkedonce

[Files]
Source: "*"; DestDir: "{app}"; Flags: recursesubdirs ignoreversion

[Icons]
Name: "{autoprograms}\HoldTheAlt"; Filename: "{app}\HoldTheAlt.exe"

[Registry]
; The same entry the tray menu switches on and off.
Root: HKCU; Subkey: "Software\Microsoft\Windows\CurrentVersion\Run"; ValueType: string; ValueName: "HoldTheAlt"; \
  ValueData: """{app}\HoldTheAlt.exe"" --background"; Tasks: startup
Root: HKCU; Subkey: "Software\Microsoft\Windows\CurrentVersion\Run"; ValueType: none; ValueName: "HoldTheAlt"; \
  Flags: uninsdeletevalue

[Run]
Filename: "{app}\HoldTheAlt.exe"; Description: "Start HoldTheAlt"; Flags: nowait postinstall skipifsilent

[UninstallDelete]
; Downloaded languages. Settings and vocabulary, in the roaming folder, stay.
Type: filesandordirs; Name: "{localappdata}\HoldTheAlt\models"
Type: filesandordirs; Name: "{localappdata}\HoldTheAlt\webview"

[UninstallRun]
Filename: "{sys}\taskkill.exe"; Parameters: "/f /im HoldTheAlt.exe"; Flags: runhidden; RunOnceId: "Close"
