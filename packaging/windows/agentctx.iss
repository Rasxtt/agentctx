; Per-user installer: no administrator rights needed.
; Build: ISCC /DAppVersion=x.y.z packaging\windows\agentctx.iss
#ifndef AppVersion
  #error AppVersion must be defined (use /DAppVersion=x.y.z)
#endif

[Setup]
; Never change AppId: it is what lets a new version upgrade the old one.
AppId={{6F0B7C52-3C0E-4B7B-9C39-5B8C9C0C5A11}
AppName=AgentCTX
AppVersion={#AppVersion}
AppPublisher=AgentCTX
DefaultDirName={localappdata}\Programs\AgentCTX
DisableProgramGroupPage=yes
PrivilegesRequired=lowest
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
MinVersion=10.0
ChangesEnvironment=yes
CloseApplications=yes
SetupIconFile=..\..\assets\icon.ico
UninstallDisplayIcon={app}\agentctx-gui.exe
SourceDir=.
OutputDir=..\..\dist
OutputBaseFilename=AgentCTX-Setup-x64
Compression=lzma2
SolidCompression=yes
WizardStyle=modern

[Languages]
Name: "es"; MessagesFile: "compiler:Languages\Spanish.isl"
Name: "en"; MessagesFile: "compiler:Default.isl"

[CustomMessages]
es.AddToPath=Poder usar el comando "agentctx" en la terminal
en.AddToPath=Make the "agentctx" command available in the terminal

[Tasks]
Name: "desktopicon"; Description: "{cm:CreateDesktopIcon}"; GroupDescription: "{cm:AdditionalIcons}"
Name: "addtopath"; Description: "{cm:AddToPath}"

[Files]
Source: "..\..\target\release\agentctx.exe"; DestDir: "{app}"; Flags: ignoreversion
Source: "..\..\target\release\agentctx-gui.exe"; DestDir: "{app}"; Flags: ignoreversion

[Icons]
Name: "{autoprograms}\AgentCTX"; Filename: "{app}\agentctx-gui.exe"; WorkingDir: "{%USERPROFILE}"
Name: "{autodesktop}\AgentCTX"; Filename: "{app}\agentctx-gui.exe"; WorkingDir: "{%USERPROFILE}"; Tasks: desktopicon

[Run]
Filename: "{app}\agentctx-gui.exe"; WorkingDir: "{%USERPROFILE}"; Description: "{cm:LaunchProgram,AgentCTX}"; Flags: nowait postinstall skipifsilent
; The app updates itself by running this installer silently with /RELAUNCH=1.
Filename: "{app}\agentctx-gui.exe"; WorkingDir: "{%USERPROFILE}"; Flags: nowait; Check: RelaunchRequested

[Code]
const
  EnvKey = 'Environment';

function RelaunchRequested: Boolean;
begin
  Result := ExpandConstant('{param:RELAUNCH|0}') = '1';
end;

{ Position of Dir as a whole entry in Path, ignoring case; 0 when absent. }
function PathEntryPos(const Path, Dir: string): Integer;
begin
  Result := Pos(';' + Lowercase(Dir) + ';', ';' + Lowercase(Path) + ';');
end;

procedure AddToUserPath(const Dir: string);
var
  Path: string;
begin
  if not RegQueryStringValue(HKCU, EnvKey, 'Path', Path) then
  begin
    { A value that exists but cannot be read must not be overwritten. }
    if RegValueExists(HKCU, EnvKey, 'Path') then
      Exit;
    Path := '';
  end;
  if PathEntryPos(Path, Dir) > 0 then
    Exit;
  if (Path <> '') and (Path[Length(Path)] <> ';') then
    Path := Path + ';';
  RegWriteExpandStringValue(HKCU, EnvKey, 'Path', Path + Dir);
end;

procedure RemoveFromUserPath(const Dir: string);
var
  Path: string;
  P: Integer;
begin
  if not RegQueryStringValue(HKCU, EnvKey, 'Path', Path) then
    Exit;
  P := PathEntryPos(Path, Dir);
  if P = 0 then
    Exit;
  Delete(Path, P, Length(Dir) + 1);
  { Removing the last entry leaves the separator that preceded it. }
  if (P > Length(Path)) and (Path <> '') and (Path[Length(Path)] = ';') then
    Delete(Path, Length(Path), 1);
  RegWriteExpandStringValue(HKCU, EnvKey, 'Path', Path);
end;

procedure CurStepChanged(CurStep: TSetupStep);
begin
  if (CurStep = ssPostInstall) and WizardIsTaskSelected('addtopath') then
    AddToUserPath(ExpandConstant('{app}'));
end;

procedure CurUninstallStepChanged(CurUninstallStep: TUninstallStep);
begin
  if CurUninstallStep = usPostUninstall then
    RemoveFromUserPath(ExpandConstant('{app}'));
end;
