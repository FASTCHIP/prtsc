; prtsc — retain the AppId for upgrades from 0.1.1.
#define MyAppName "prtsc"
#define MyAppExeName "prtsc.exe"
#define MyAppVersion "0.4.0"
#define MyAppPublisher "FASTCHIP"

[Setup]
AppId={{B7E4D2A0-1234-4C56-9ABC-DEF123456789}
AppName={#MyAppName}
AppVersion={#MyAppVersion}
AppPublisher={#MyAppPublisher}
DefaultDirName={autopf}\{#MyAppName}
UsePreviousGroup=no
DefaultGroupName={#MyAppName}
DisableProgramGroupPage=yes
OutputDir=..\installer
OutputBaseFilename={#MyAppName}-setup-{#MyAppVersion}
VersionInfoProductName={#MyAppName}
VersionInfoVersion={#MyAppVersion}
Compression=lzma2/max
SolidCompression=yes
ArchitecturesInstallIn64BitMode=x64compatible
PrivilegesRequired=lowest
ArchitecturesAllowed=x64compatible
AppMutex=Local\prtsc.SingleInstance,Local\LightshotRS.SingleInstance
WizardStyle=modern
UninstallDisplayIcon={app}\{#MyAppExeName}
SetupIconFile=..\assets\app_icon.ico

[Languages]
Name: "ru"; MessagesFile: "compiler:Languages\Russian.isl"
Name: "en"; MessagesFile: "compiler:Default.isl"

[Tasks]
Name: "desktopicon"; Description: "{cm:CreateDesktopIcon}"; GroupDescription: "{cm:AdditionalIcons}"

[Files]
Source: "..\target\release\{#MyAppExeName}"; DestDir: "{app}"; Flags: ignoreversion

Source: "..\LICENSE"; DestDir: "{app}"; Flags: ignoreversion
Source: "..\THIRD-PARTY-NOTICES.txt"; DestDir: "{app}"; Flags: ignoreversion

[Icons]
Name: "{group}\{#MyAppName}"; Filename: "{app}\{#MyAppExeName}"
Name: "{group}\{cm:UninstallProgram,{#MyAppName}}"; Filename: "{uninstallexe}"
Name: "{autodesktop}\{#MyAppName}"; Filename: "{app}\{#MyAppExeName}"; Tasks: desktopicon

[Run]
Filename: "{app}\{#MyAppExeName}"; Description: "{cm:LaunchProgram,{#MyAppName}}"; Flags: nowait postinstall skipifsilent

[Registry]
Root: HKCU; Subkey: "Software\Microsoft\Windows\CurrentVersion\Run"; ValueName: "prtsc"; Flags: dontcreatekey uninsdeletevalue

[Code]
var
  UpgradeFromPrevious: Boolean;

function PrepareToInstall(var NeedsRestart: Boolean): String;
var
  OldDir, OldIcon: String;
  UninstallKey: String;
begin
  Result := '';
  UninstallKey := 'Software\Microsoft\Windows\CurrentVersion\Uninstall\{B7E4D2A0-1234-4C56-9ABC-DEF123456789}_is1';
  UpgradeFromPrevious := RegQueryStringValue(HKCU, UninstallKey, 'InstallLocation', OldDir) and
    RegQueryStringValue(HKCU, UninstallKey, 'DisplayIcon', OldIcon) and
    (CompareText(AddBackslash(OldDir), AddBackslash(ExpandConstant('{app}'))) = 0) and
    (CompareText(OldIcon, ExpandConstant('{app}\lightshot-rs.exe')) = 0);
end;

procedure CurStepChanged(CurStep: TSetupStep);
var
  PreviousExe, PreviousValue, Key, NewValue: String;
begin
  if (CurStep <> ssPostInstall) or (not UpgradeFromPrevious) then exit;
  PreviousExe := ExpandConstant('{app}\lightshot-rs.exe');
  if not FileExists(PreviousExe) then exit;
  Key := 'Software\Microsoft\Windows\CurrentVersion\Run';
  if RegQueryStringValue(HKCU, Key, 'LightshotRS', PreviousValue) and
     ((CompareText(PreviousValue, '"' + PreviousExe + '"') = 0) or
      (CompareText(PreviousValue, PreviousExe) = 0)) then begin
    NewValue := '"' + ExpandConstant('{app}\{#MyAppExeName}') + '"';
    if not RegWriteStringValue(HKCU, Key, 'prtsc', NewValue) then exit;
    RegDeleteValue(HKCU, Key, 'LightshotRS');
  end;
  DeleteFile(PreviousExe);
  DeleteFile(ExpandConstant('{userdesktop}\Lightshot RS.lnk'));
  DeleteFile(ExpandConstant('{userprograms}\Lightshot RS\Lightshot RS.lnk'));
  DeleteFile(ExpandConstant('{userprograms}\Lightshot RS\{cm:UninstallProgram,Lightshot RS}.lnk'));
  RemoveDir(ExpandConstant('{userprograms}\Lightshot RS'));
end;
