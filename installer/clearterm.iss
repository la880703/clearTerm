; ClearTerm Inno Setup 6 Installer Script
; License: GNU GPLv3 (GPL-3.0-or-later)

#ifndef AppVersion
  #define AppVersion "0.1.1"
#endif

#ifndef SourceBinary
  #define SourceBinary "..\target\release\clearterm.exe"
#endif

[Setup]
AppId={{8F6A2E31-7B4D-4C92-9A5E-31D8C4F20B17}
AppName=ClearTerm
AppVersion={#AppVersion}
AppVerName=ClearTerm {#AppVersion}
AppPublisher=ClearTerm
AppPublisherURL=https://github.com/la880703/clearTerm
AppSupportURL=https://github.com/la880703/clearTerm/issues
AppUpdatesURL=https://github.com/la880703/clearTerm/releases
DefaultDirName={autopf}\ClearTerm
DefaultGroupName=ClearTerm
DisableProgramGroupPage=auto
LicenseFile=..\LICENSE
PrivilegesRequired=lowest
PrivilegesRequiredOverridesAllowed=dialog
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
SetupIconFile=..\res\clearterm.ico
UninstallDisplayIcon={app}\clearterm.exe
UninstallDisplayName=ClearTerm
OutputDir=..\dist
OutputBaseFilename=ClearTerm-{#AppVersion}-x64-setup
Compression=lzma2/ultra64
SolidCompression=yes
WizardStyle=modern
ShowLanguageDialog=auto
ChangesEnvironment=yes
CloseApplications=yes
RestartApplications=no
VersionInfoVersion={#AppVersion}.0
VersionInfoProductName=ClearTerm
VersionInfoDescription=ClearTerm Setup
VersionInfoCopyright=GNU GPLv3 (GPL-3.0-or-later)

[Languages]
Name: "korean"; MessagesFile: "compiler:Languages\Korean.isl"
Name: "english"; MessagesFile: "compiler:Default.isl"

[CustomMessages]
korean.AddToPathTask=시스템/사용자 PATH 환경 변수에 ClearTerm 추가 (명령 프롬프트·실행 창에서 clearterm 실행)
english.AddToPathTask=Add ClearTerm to PATH (launch clearterm from Win+R, cmd, or PowerShell)
korean.LaunchProgram=설치 완료 후 ClearTerm 실행
english.LaunchProgram=Launch ClearTerm after installation

[Tasks]
Name: "desktopicon"; Description: "{cm:CreateDesktopIcon}"; GroupDescription: "{cm:AdditionalIcons}"; Flags: unchecked
Name: "addtopath"; Description: "{cm:AddToPathTask}"; GroupDescription: "{cm:AdditionalIcons}"

[Files]
Source: "{#SourceBinary}"; DestDir: "{app}"; Flags: ignoreversion
Source: "..\LICENSE"; DestDir: "{app}"; Flags: ignoreversion
Source: "..\THIRD_PARTY_LICENSES.md"; DestDir: "{app}"; Flags: ignoreversion
Source: "..\README.md"; DestDir: "{app}"; Flags: ignoreversion
Source: "..\CHANGELOG.md"; DestDir: "{app}"; Flags: ignoreversion

[Icons]
Name: "{autoprograms}\ClearTerm"; Filename: "{app}\clearterm.exe"
Name: "{autodesktop}\ClearTerm"; Filename: "{app}\clearterm.exe"; Tasks: desktopicon

[Run]
Filename: "{app}\clearterm.exe"; Description: "{cm:LaunchProgram}"; Flags: nowait postinstall skipifsilent

[Code]
function EnvRootKey: Integer;
begin
  if IsAdminInstallMode then
    Result := HKEY_LOCAL_MACHINE
  else
    Result := HKEY_CURRENT_USER;
end;

function EnvSubKey: string;
begin
  if IsAdminInstallMode then
    Result := 'SYSTEM\CurrentControlSet\Control\Session Manager\Environment'
  else
    Result := 'Environment';
end;

function PathContainsDir(const PathValue, Dir: string): Boolean;
var
  NormPath, NormDir: string;
begin
  NormPath := ';' + Uppercase(PathValue) + ';';
  NormDir := ';' + Uppercase(RemoveBackslashUnlessRoot(Dir)) + ';';
  Result := (Pos(NormDir, NormPath) > 0) or
            (Pos(';' + Uppercase(AddBackslash(Dir)) + ';', NormPath) > 0);
end;

procedure AddDirToPath(const Dir: string);
var
  Paths, CleanDir: string;
begin
  CleanDir := RemoveBackslashUnlessRoot(Dir);
  if not RegQueryStringValue(EnvRootKey, EnvSubKey, 'Path', Paths) then
    Paths := '';
  if PathContainsDir(Paths, CleanDir) then
    Exit;
  if (Length(Paths) > 0) and (Paths[Length(Paths)] <> ';') then
    Paths := Paths + ';';
  Paths := Paths + CleanDir;
  RegWriteExpandStringValue(EnvRootKey, EnvSubKey, 'Path', Paths);
end;

procedure RemoveDirFromPath(const Dir: string);
var
  Paths, CleanDir, Part, NewPaths: string;
  P: Integer;
begin
  if not RegQueryStringValue(EnvRootKey, EnvSubKey, 'Path', Paths) then
    Exit;
  CleanDir := Uppercase(RemoveBackslashUnlessRoot(Dir));
  NewPaths := '';
  while Length(Paths) > 0 do
  begin
    P := Pos(';', Paths);
    if P > 0 then
    begin
      Part := Copy(Paths, 1, P - 1);
      Delete(Paths, 1, P);
    end
    else
    begin
      Part := Paths;
      Paths := '';
    end;
    if (Length(Trim(Part)) > 0) and
       (Uppercase(RemoveBackslashUnlessRoot(Trim(Part))) <> CleanDir) then
    begin
      if Length(NewPaths) > 0 then
        NewPaths := NewPaths + ';';
      NewPaths := NewPaths + Part;
    end;
  end;
  RegWriteExpandStringValue(EnvRootKey, EnvSubKey, 'Path', NewPaths);
end;

procedure CurStepChanged(CurStep: TSetupStep);
begin
  if (CurStep = ssPostInstall) and WizardIsTaskSelected('addtopath') then
    AddDirToPath(ExpandConstant('{app}'));
end;

procedure CurUninstallStepChanged(CurUninstallStep: TUninstallStep);
begin
  if CurUninstallStep = usPostUninstall then
    RemoveDirFromPath(ExpandConstant('{app}'));
end;