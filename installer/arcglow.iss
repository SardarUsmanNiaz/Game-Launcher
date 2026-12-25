; Built by tools\package.ps1
#ifndef Version
  #define Version "1.0.0"
#endif
#define Files "..\dist\Arcglow"

[Setup]
AppId={{6E0B7D8A-3C0B-4B5E-9C46-7B1B0F6D9E21}
AppName=Arcglow
AppVersion={#Version}
AppVerName=Arcglow {#Version}
DefaultDirName={autopf}\Arcglow
DefaultGroupName=Arcglow
DisableProgramGroupPage=yes
DisableDirPage=auto
; For this person only, so no administrator question
PrivilegesRequired=lowest
OutputDir=..\dist
OutputBaseFilename=Arcglow-{#Version}-setup
SetupIconFile=..\assets\arcglow.ico
UninstallDisplayIcon={app}\arcglow.exe
Compression=lzma2/max
SolidCompression=yes
WizardStyle=modern dark
WizardImageFile=side-100.bmp,side-150.bmp,side-200.bmp
WizardSmallImageFile=corner-100.bmp,corner-150.bmp,corner-200.bmp
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
MinVersion=10.0.17763
CloseApplications=yes

[Tasks]
Name: desktopicon; Description: "Put a shortcut on the desktop"; Flags: unchecked

[Files]
Source: "{#Files}\*"; DestDir: "{app}"; Excludes: "portable.txt"; Flags: ignoreversion recursesubdirs

[Icons]
Name: "{autoprograms}\Arcglow"; Filename: "{app}\arcglow.exe"
Name: "{autodesktop}\Arcglow"; Filename: "{app}\arcglow.exe"; Tasks: desktopicon

[Run]
Filename: "{app}\arcglow.exe"; Description: "Open Arcglow"; Flags: nowait postinstall skipifsilent

[UninstallRun]
; The helper may be waiting next to the clock.
Filename: "{app}\arcglow-agent.exe"; Parameters: "--quit"; Flags: runhidden waituntilterminated; RunOnceId: "StopHelper"

[Registry]
; Written by the app when someone turns on "Start with Windows". Removed with it.
Root: HKCU; Subkey: "Software\Microsoft\Windows\CurrentVersion\Run"; ValueName: "Arcglow"; Flags: uninsdeletevalue dontcreatekey

; The library in %LOCALAPPDATA%\Arcglow stays, with its play time and save copies.

[Code]
// An update can only replace the helper once it has stopped.
function PrepareToInstall(var NeedsRestart: Boolean): String;
var
  Code: Integer;
  Helper: String;
begin
  Helper := ExpandConstant('{app}\arcglow-agent.exe');
  if FileExists(Helper) then
    Exec(Helper, '--quit', '', SW_HIDE, ewWaitUntilTerminated, Code);
  Result := '';
end;
