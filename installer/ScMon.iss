; SC Monitor installer (Inno Setup 6): SC Monitor (tray gateway) and SC Co-Pilot (dashboard).
; The names people read; files, folders and the registry value keep ScMon and ScCoPilot.
; Build: iscc /DAppVersion=0.1.0 installer\ScMon.iss  (after `cargo build --release -p scmon -p sccopilot`)
; Output: target\installer\ScMon-<version>-setup.exe

#ifndef AppVersion
  #define AppVersion "0.0.0"
#endif

#define AppName "SC Monitor"
#define AppExe "ScMon.exe"
#define CoPilotName "SC Co-Pilot"
#define CoPilotExe "ScCoPilot.exe"

[Setup]
AppId={{6E1A7C52-3B9D-4E8F-9A21-5C0D7B4E2F13}
AppName={#AppName}
AppVersion={#AppVersion}
AppVerName={#AppName} {#AppVersion}
AppPublisher=h0use
AppPublisherURL=https://github.com/h0useRus/ScMon
DefaultDirName={autopf}\ScMon
DefaultGroupName={#AppName}
DisableProgramGroupPage=yes
LicenseFile=..\LICENSE
OutputDir=..\target\installer
OutputBaseFilename=ScMon-{#AppVersion}-setup
SetupIconFile=..\assets\icon\ScMon.ico
UninstallDisplayIcon={app}\{#AppExe}
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
Compression=lzma2
SolidCompression=yes
WizardStyle=modern
; Program Files, no drivers: per-machine install, asks for administrator rights once.
PrivilegesRequired=admin
CloseApplications=yes

[Languages]
Name: "en"; MessagesFile: "compiler:Default.isl"
Name: "ru"; MessagesFile: "compiler:Languages\Russian.isl"

[CustomMessages]
en.DesktopIcon=Create desktop shortcuts
ru.DesktopIcon=Создать ярлыки на рабочем столе
en.Autostart=Start SC Monitor with Windows (in the tray)
ru.Autostart=Запускать SC Monitor вместе с Windows (в трее)

[Tasks]
Name: "desktopicon"; Description: "{cm:DesktopIcon}"; Flags: unchecked
Name: "autostart"; Description: "{cm:Autostart}"

[InstallDelete]
; The shortcuts under the names used before 0.5.
Type: files; Name: "{autoprograms}\ScMon.lnk"
Type: files; Name: "{autoprograms}\ScCoPilot.lnk"
Type: files; Name: "{autodesktop}\ScMon.lnk"
Type: files; Name: "{autodesktop}\ScCoPilot.lnk"

[Files]
Source: "..\target\release\{#AppExe}"; DestDir: "{app}"; Flags: ignoreversion
Source: "..\target\release\{#CoPilotExe}"; DestDir: "{app}"; Flags: ignoreversion
Source: "..\LICENSE"; DestDir: "{app}"; Flags: ignoreversion
Source: "..\NOTICE"; DestDir: "{app}"; Flags: ignoreversion

[Icons]
Name: "{autoprograms}\{#AppName}"; Filename: "{app}\{#AppExe}"
Name: "{autoprograms}\{#CoPilotName}"; Filename: "{app}\{#CoPilotExe}"
Name: "{autodesktop}\{#AppName}"; Filename: "{app}\{#AppExe}"; Tasks: desktopicon
Name: "{autodesktop}\{#CoPilotName}"; Filename: "{app}\{#CoPilotExe}"; Tasks: desktopicon

[Registry]
; The same value ScMon writes itself ("Start with Windows"); removed on uninstall.
Root: HKCU; Subkey: "Software\Microsoft\Windows\CurrentVersion\Run"; ValueType: string; ValueName: "ScMon"; ValueData: """{app}\{#AppExe}"" --minimized"; Tasks: autostart
Root: HKCU; Subkey: "Software\Microsoft\Windows\CurrentVersion\Run"; ValueType: none; ValueName: "ScMon"; Flags: uninsdeletevalue

[Run]
Filename: "{app}\{#AppExe}"; Description: "{cm:LaunchProgram,{#AppName}}"; Flags: nowait postinstall skipifsilent runasoriginaluser
; An update from ScMon (silent, /UPDATE=1) starts it again.
Filename: "{app}\{#AppExe}"; Flags: nowait runasoriginaluser; Check: IsUpdate

[UninstallRun]
Filename: "{sys}\taskkill.exe"; Parameters: "/F /IM {#AppExe}"; Flags: runhidden; RunOnceId: "StopScMon"
Filename: "{sys}\taskkill.exe"; Parameters: "/F /IM {#CoPilotExe}"; Flags: runhidden; RunOnceId: "StopCoPilot"

[Code]
// ScMon's updater runs the setup with /UPDATE=1.
function IsUpdate(): Boolean;
begin
  Result := ExpandConstant('{param:UPDATE|0}') = '1';
end;
