; Inno Setup script for the ZeeZou installer.
;
; The release workflow compiles it with:
;   ISCC /DAppVersion=0.0.1 /DSourceDir=<folder with zez.exe, zeezou.exe, packages, README.md, LICENSE> /DOutputDir=<folder> installer\zeezou.iss
;
; The installer is for one user and asks for no admin rights. ZeeZou keeps its sites, databases,
; and downloaded programs next to zez.exe, so it must live in a folder the user can write to.
; Uninstalling removes only the files that the installer put there, never the user's data.

#ifndef AppVersion
  #error AppVersion is not set. Compile with /DAppVersion=0.0.1
#endif
#ifndef SourceDir
  #error SourceDir is not set. Compile with /DSourceDir=<folder with the files to install>
#endif
#ifndef OutputDir
  #define OutputDir "."
#endif

[Setup]
; Never change this id. Windows uses it to know that a new setup is an update of the old one.
AppId={{6791F83E-A93F-42D6-92C4-B2DED926D20B}
AppName=ZeeZou
AppVersion={#AppVersion}
AppVerName=ZeeZou {#AppVersion}
AppPublisher=ZeeZou
AppPublisherURL=https://github.com/guru-dadan/zeezou
AppSupportURL=https://github.com/guru-dadan/zeezou/issues
AppUpdatesURL=https://github.com/guru-dadan/zeezou/releases
; With "lowest" the {autopf} folder is %LOCALAPPDATA%\Programs, which the user can write to.
DefaultDirName={autopf}\zeezou
DefaultGroupName=ZeeZou
DisableProgramGroupPage=yes
PrivilegesRequired=lowest
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
OutputDir={#OutputDir}
OutputBaseFilename=zez-{#AppVersion}-windows-x86_64-setup
Compression=lzma2
SolidCompression=yes
WizardStyle=modern
UninstallDisplayIcon={app}\zeezou.exe
ChangesEnvironment=yes
; Ending zez by force would end MySQL without a clean shutdown, so the script runs "zez stop" itself.
CloseApplications=no
RestartApplications=no

[Languages]
Name: "english"; MessagesFile: "compiler:Default.isl"

[Tasks]
Name: "addtopath"; Description: "Add zez to the PATH, so that you can type zez in any terminal"; GroupDescription: "Terminal:"

[Files]
Source: "{#SourceDir}\zez.exe"; DestDir: "{app}"; Flags: ignoreversion
Source: "{#SourceDir}\zeezou.exe"; DestDir: "{app}"; Flags: ignoreversion
Source: "{#SourceDir}\packages\*"; DestDir: "{app}\packages"; Flags: ignoreversion recursesubdirs createallsubdirs
Source: "{#SourceDir}\README.md"; DestDir: "{app}"; Flags: ignoreversion
Source: "{#SourceDir}\LICENSE"; DestDir: "{app}"; Flags: ignoreversion

[Icons]
Name: "{group}\ZeeZou"; Filename: "{app}\zeezou.exe"
Name: "{group}\ZeeZou folder"; Filename: "{app}"

[Run]
; For a silent update by hand: with /RELAUNCH=1 the app is opened again afterwards. The app itself updates with update.zip and does not use this.
Filename: "{app}\zeezou.exe"; Flags: nowait; Check: RelaunchRequested
Filename: "{app}\zeezou.exe"; Description: "Open ZeeZou"; Flags: nowait postinstall skipifsilent

[UninstallRun]
Filename: "{app}\zez.exe"; Parameters: "stop"; Flags: runhidden skipifdoesntexist; RunOnceId: "StopZeezou"

[Code]
const
  EnvironmentKey = 'Environment';
  // These would break the generated Nginx or PATH text.
  BadFolderChars = '$";{}';

function SameFolder(const A, B: string): Boolean;
begin
  Result := CompareText(RemoveBackslash(Trim(A)), RemoveBackslash(Trim(B))) = 0;
end;

// Takes the first entry off a semicolon-separated list.
function TakeEntry(var List: string): string;
var
  P: Integer;
begin
  P := Pos(';', List);
  if P = 0 then
  begin
    Result := List;
    List := '';
  end
  else
  begin
    Result := Copy(List, 1, P - 1);
    List := Copy(List, P + 1, Length(List));
  end;
end;

function PathHasFolder(const Paths, Folder: string): Boolean;
var
  Rest: string;
begin
  Result := False;
  Rest := Paths;
  while Rest <> '' do
    if SameFolder(TakeEntry(Rest), Folder) then
    begin
      Result := True;
      Exit;
    end;
end;

// Every other entry stays exactly as it was, including empty ones, so that the text is restored as it was.
function PathWithoutFolder(const Paths, Folder: string): string;
var
  Rest, Entry: string;
  First, More: Boolean;
begin
  Result := '';
  First := True;
  Rest := Paths;
  More := Paths <> '';
  while More do
  begin
    More := Pos(';', Rest) > 0;
    Entry := TakeEntry(Rest);
    if not SameFolder(Entry, Folder) then
    begin
      if not First then
        Result := Result + ';';
      Result := Result + Entry;
      First := False;
    end;
  end;
end;

procedure AddToPath(const Folder: string);
var
  Paths: string;
begin
  if not RegQueryStringValue(HKCU, EnvironmentKey, 'Path', Paths) then
    Paths := '';
  if PathHasFolder(Paths, Folder) then
    Exit;
  // The folder goes last. A semicolon at the end stays at the end, so that RemoveFromPath can restore the old text.
  if Paths = '' then
    Paths := Folder
  else if Paths[Length(Paths)] = ';' then
    Paths := Paths + Folder + ';'
  else
    Paths := Paths + ';' + Folder;
  // The user's own PATH may use %VARIABLES%, so it stays an expandable string.
  RegWriteExpandStringValue(HKCU, EnvironmentKey, 'Path', Paths);
end;

procedure RemoveFromPath(const Folder: string);
var
  Paths: string;
begin
  if RegQueryStringValue(HKCU, EnvironmentKey, 'Path', Paths) and PathHasFolder(Paths, Folder) then
    RegWriteExpandStringValue(HKCU, EnvironmentKey, 'Path', PathWithoutFolder(Paths, Folder));
end;

function NextButtonClick(CurPageID: Integer): Boolean;
var
  Folder: string;
  I: Integer;
begin
  Result := True;
  if CurPageID = wpSelectDir then
  begin
    Folder := WizardDirValue;
    for I := 1 to Length(Folder) do
      if Pos(Copy(Folder, I, 1), BadFolderChars) > 0 then
      begin
        MsgBox('The folder cannot contain any of these characters: ' + BadFolderChars, mbError, MB_OK);
        Result := False;
        Exit;
      end;
  end;
end;

// True with /RELAUNCH=1 on the command line.
function RelaunchRequested: Boolean;
begin
  Result := ExpandConstant('{param:RELAUNCH|0}') = '1';
end;

// Ends the app of this folder, so that its file can be replaced or removed. It keeps nothing to save.
// Only the program in this folder is ended. ZeeZou in another folder is left alone.
procedure CloseApp;
var
  Exe, Command: string;
  ResultCode: Integer;
begin
  Exe := ExpandConstant('{app}\zeezou.exe');
  StringChangeEx(Exe, '''', '''''', True);
  Command := '-NoProfile -ExecutionPolicy Bypass -Command "Get-Process zeezou -ErrorAction SilentlyContinue | ' +
    'Where-Object { $_.Path -eq ''' + Exe + ''' } | Stop-Process -Force"';
  Exec(ExpandConstant('{sys}\WindowsPowerShell\v1.0\powershell.exe'), Command, '', SW_HIDE, ewWaitUntilTerminated, ResultCode);
end;

// An update must not replace zez.exe while services are running.
function PrepareToInstall(var NeedsRestart: Boolean): string;
var
  Exe: string;
  ResultCode: Integer;
begin
  Result := '';
  Exe := ExpandConstant('{app}\zez.exe');
  if FileExists(Exe) then
    Exec(Exe, 'stop', ExpandConstant('{app}'), SW_HIDE, ewWaitUntilTerminated, ResultCode);
  CloseApp;
end;

procedure CurStepChanged(CurStep: TSetupStep);
begin
  if (CurStep = ssPostInstall) and WizardIsTaskSelected('addtopath') then
    AddToPath(ExpandConstant('{app}'));
end;

procedure CurUninstallStepChanged(CurUninstallStep: TUninstallStep);
begin
  if CurUninstallStep = usUninstall then
    CloseApp;
  if CurUninstallStep = usPostUninstall then
  begin
    RemoveFromPath(ExpandConstant('{app}'));
    if DirExists(ExpandConstant('{app}')) then
      SuppressibleMsgBox(
        'Your sites, databases, and downloaded programs were not removed. They are in:' + #13#10 +
        ExpandConstant('{app}') + #13#10#13#10 + 'Delete that folder if you do not need them.',
        mbInformation, MB_OK, IDOK);
  end;
end;
