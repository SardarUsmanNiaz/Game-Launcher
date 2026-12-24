; Built by tools\package.ps1
#ifndef Version
  #define Version "1.0.0"
#endif
#define Files "..\dist\Marquee"

[Setup]
AppId={{6E0B7D8A-3C0B-4B5E-9C46-7B1B0F6D9E21}
AppName=Marquee
AppVersion={#Version}
AppVerName=Marquee {#Version}
DefaultDirName={autopf}\Marquee
DefaultGroupName=Marquee
DisableProgramGroupPage=yes
DisableDirPage=auto
; For this person only, so no administrator question
PrivilegesRequired=lowest
PrivilegesRequiredOverridesAllowed=dialog
OutputDir=..\dist
OutputBaseFilename=Marquee-{#Version}-setup
SetupIconFile=..\assets\marquee.ico
UninstallDisplayIcon={app}\marquee.exe
Compression=lzma2/max
SolidCompression=yes
WizardStyle=modern dark
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
MinVersion=10.0.17763
CloseApplications=yes

[Tasks]
Name: desktopicon; Description: "Put a shortcut on the desktop"; Flags: unchecked

[Files]
Source: "{#Files}\*"; DestDir: "{app}"; Excludes: "portable.txt"; Flags: ignoreversion recursesubdirs

[Icons]
Name: "{autoprograms}\Marquee"; Filename: "{app}\marquee.exe"
Name: "{autodesktop}\Marquee"; Filename: "{app}\marquee.exe"; Tasks: desktopicon

[Run]
Filename: "{app}\marquee.exe"; Description: "Open Marquee"; Flags: nowait postinstall skipifsilent

[UninstallRun]
; The helper may be waiting next to the clock.
Filename: "{app}\marquee-agent.exe"; Parameters: "--quit"; Flags: runhidden waituntilterminated; RunOnceId: "StopHelper"

[Registry]
; Written by the app when someone turns on "Start with Windows". Removed with it.
Root: HKCU; Subkey: "Software\Microsoft\Windows\CurrentVersion\Run"; ValueName: "Marquee"; Flags: uninsdeletevalue dontcreatekey

; The library in %LOCALAPPDATA%\Marquee stays, with its play time and save copies.

[Code]
// An update can only replace the helper once it has stopped.
function PrepareToInstall(var NeedsRestart: Boolean): String;
var
  Code: Integer;
  Helper: String;
begin
  Helper := ExpandConstant('{app}\marquee-agent.exe');
  if FileExists(Helper) then
    Exec(Helper, '--quit', '', SW_HIDE, ewWaitUntilTerminated, Code);
  Result := '';
end;
