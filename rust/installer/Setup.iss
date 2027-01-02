; Built by rust-alpha.yml with Inno Setup 6: ISCC "/DAppVersion=2.0.0" Setup.iss
; AppId, folder, program and file name are those of 1.3.0. Its updater looks for
; exactly these, so 1.3.0 can update itself to 2.0. See UPDATES.md.
#ifndef AppVersion
  #error Build with /DAppVersion=<version from Cargo.toml>
#endif

[Setup]
AppId=StretchPilotPreview
AppName=StretchPilot
AppVersion={#AppVersion}
AppVerName=StretchPilot {#AppVersion}
AppPublisher=Abid Qayyum
AppPublisherURL=https://github.com/AbidQayyumBaharuddin/StretchPilot
VersionInfoVersion={#Copy(AppVersion, 1, Pos('-', AppVersion + '-') - 1)}
VersionInfoTextVersion={#AppVersion}
DefaultDirName={autopf}\StretchPilot
UsePreviousAppDir=no
DisableDirPage=yes
DisableProgramGroupPage=yes
DisableWelcomePage=no
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
MinVersion=10.0
PrivilegesRequired=admin
; A running copy may be restoring the display. Setup refuses instead of closing it.
CloseApplications=no
RestartApplications=no
OutputDir=..
OutputBaseFilename=StretchPilot-Setup
SetupIconFile=..\..\Pilot.ico
UninstallDisplayIcon={app}\StretchPilot.exe
WizardStyle=modern

[Languages]
Name: "english"; MessagesFile: "compiler:Default.isl"

[Files]
; The program first. If it cannot be replaced, nothing else has changed yet.
Source: "stage\StretchPilot.exe"; DestDir: "{app}"; Flags: ignoreversion
Source: "stage\README.md"; DestDir: "{app}"; Flags: ignoreversion
Source: "stage\LICENSE"; DestDir: "{app}"; Flags: ignoreversion

[Icons]
Name: "{commonprograms}\StretchPilot"; Filename: "{app}\StretchPilot.exe"; WorkingDir: "{app}"; AppUserModelID: "StretchPilot.Desktop"

[Run]
; After an update from inside the app, open the new version again.
Filename: "{app}\StretchPilot.exe"; WorkingDir: "{app}"; Flags: nowait; Check: Updating
Filename: "{app}\StretchPilot.exe"; Description: "Run StretchPilot now"; WorkingDir: "{app}"; Flags: nowait postinstall skipifsilent runasoriginaluser

[Messages]
WelcomeLabel1=Install StretchPilot {#AppVersion}
WelcomeLabel2=StretchPilot applies a stretched resolution while you play VALORANT on a laptop, and restores your display afterwards.%n%nThis installer is not signed and needs administrator permission for Program Files. It does not change your display or your Windows settings.%n%nAn earlier version is replaced. Your settings, recovery data and AMD backups are kept.
FinishedHeadingLabel=StretchPilot is ready
FinishedLabel=Check your profile before you play.%n%nTo start StretchPilot when you sign in to Windows, turn that on in Settings.
FinishedLabelNoIcons=Check your profile before you play.%n%nTo start StretchPilot when you sign in to Windows, turn that on in Settings.
ConfirmUninstall=Remove %1?%n%nYour settings, recovery data and AMD backups are kept. Resolutions added to the AMD driver stay until you undo them in StretchPilot, so do that first if you no longer want them.

[Code]
const
  Mutexes = 'Local\StretchPilotAlpha3Dashboard,Local\StretchPilotDashboard,Local\ValorantStretchV2';
  RunKey = 'Software\Microsoft\Windows\CurrentVersion\Run';
  RunName = 'StretchPilotRustAlpha3';

var
  Kept, Finished: Boolean;

function OpenProcess(Access: DWORD; Inherit: BOOL; Pid: DWORD): THandle;
  external 'OpenProcess@kernel32.dll stdcall';
function WaitForSingleObject(Handle: THandle; Timeout: DWORD): DWORD;
  external 'WaitForSingleObject@kernel32.dll stdcall';
function CloseHandle(Handle: THandle): BOOL;
  external 'CloseHandle@kernel32.dll stdcall';

// The app passes its process ID when it starts the setup for an update.
function UpdateFrom(): Integer;
begin
  Result := StrToIntDef(ExpandConstant('{param:UPDATE|0}'), 0);
end;

function Updating(): Boolean;
begin
  Result := UpdateFrom() > 0;
end;

// Up to 30 seconds. If the app is still open then, its mutex is found below.
procedure WaitForApp();
var
  App: THandle;
begin
  // $100000 only allows waiting. It fails if the app has already closed.
  App := OpenProcess($100000, False, UpdateFrom());
  if App <> 0 then begin
    WaitForSingleObject(App, 30000);
    CloseHandle(App);
  end;
end;

// An installed copy is needed to finish a recovery. Without one, for example after
// its file was deleted, installing it again is the way out.
function RecoveryNeedsApp(): Boolean;
begin
  Result := FileExists(ExpandConstant('{app}\StretchPilot.exe')) and
    FileExists(ExpandConstant('{localappdata}\StretchPilot\recovery.json'));
end;

function GameRunning(): Boolean;
var
  Locator, Service, Found: Variant;
begin
  Locator := CreateOleObject('WbemScripting.SWbemLocator');
  Service := Locator.ConnectServer('', 'root\CIMV2', '', '');
  Found := Service.ExecQuery('SELECT Name FROM Win32_Process WHERE Name = ''VALORANT.exe'' OR Name = ''VALORANT-Win64-Shipping.exe''');
  Result := Found.Count > 0;
end;

function Problem(): String;
begin
  Result := '';
  if CompareText(ExpandConstant('{app}'), ExpandConstant('{autopf}\StretchPilot')) <> 0 then
    Result := 'StretchPilot can only be installed in its own folder in Program Files.'
  else if CheckForMutexes(Mutexes) then
    Result := 'StretchPilot is still open. Quit it from the tray icon and try again.'
  else if RecoveryNeedsApp() then
    Result := 'Your display still has to be restored. Open StretchPilot and finish the recovery, then try again.'
  else begin
    try
      if GameRunning() then
        Result := 'Close VALORANT and try again.';
    except
      Result := 'Cannot check whether VALORANT is closed. Restart Windows and try again.';
    end;
  end;
end;

// Runs the program's own check. It does not touch the display or any settings.
function Works(Exe: String): Boolean;
var
  Code: Integer;
begin
  Result := Exec(Exe, '--self-test', ExtractFileDir(Exe), SW_HIDE, ewWaitUntilTerminated, Code);
  if Result then
    Result := Code = 0;
end;

// The last stop before anything is replaced.
function PrepareToInstall(var NeedsRestart: Boolean): String;
begin
  if Updating() then
    WaitForApp();
  Result := Problem();
  if Result = '' then begin
    try
      ExtractTemporaryFile('StretchPilot.exe');
      if not Works(ExpandConstant('{tmp}\StretchPilot.exe')) then
        Result := 'The new version does not run on this PC.'
      else
        // Something may have been opened during that check.
        Result := Problem();
    except
      Result := 'The new version could not be checked.';
    end;
  end;
  if Result <> '' then begin
    Result := Result + ' Nothing was changed.';
    if Updating() then
      SuppressibleMsgBox(Result, mbError, MB_OK, IDOK);
  end;
end;

// Tries the new program in its own folder, before anything else is replaced, and keeps the
// earlier one at hand. This is the last place where an error still stops everything: Inno
// swallows errors of BeforeInstall and AfterInstall, and [Run] comes before ssPostInstall.
procedure CheckInPlace();
var
  Folder, Exe, Reason: String;
  Made, Ready: Boolean;
  I: Integer;
begin
  Folder := ExpandConstant('{app}');
  Exe := Folder + '\StretchPilot.exe';
  Made := not DirExists(Folder);
  if FileExists(Exe) then begin
    Kept := CopyFile(Exe, ExpandConstant('{tmp}\earlier.exe'), False);
    if not Kept then begin
      SuppressibleMsgBox('The earlier version could not be saved. Nothing was changed.', mbError, MB_OK, IDOK);
      Abort;
    end;
  end;
  // Saving the earlier program can take time. Check again before replacing it.
  Reason := Problem();
  if Reason <> '' then begin
    Kept := False;
    SuppressibleMsgBox(Reason + ' Nothing was changed.', mbError, MB_OK, IDOK);
    Abort;
  end;
  Ready := ForceDirectories(Folder);
  if Ready then
    Ready := CopyFile(ExpandConstant('{tmp}\StretchPilot.exe'), Exe, False);
  if Ready then
    Ready := Works(Exe);
  // Without an earlier version the folder has to be new for Inno, or removing StretchPilot would leave it.
  if not Kept then begin
    for I := 1 to 20 do
      if not DeleteFile(Exe) and FileExists(Exe) then
        Sleep(250);
    if Made then
      RemoveDir(Folder);
  end;
  if Ready then Exit;
  if Kept then
    SuppressibleMsgBox('The new version does not run in its folder. Setup puts the earlier version back.', mbError, MB_OK, IDOK)
  else
    SuppressibleMsgBox('StretchPilot does not run in its folder. It was not installed.', mbError, MB_OK, IDOK);
  Abort;
end;

// An intact program is not written again. With a full disk that could destroy it.
function Same(First, Second: String): Boolean;
begin
  try
    Result := GetSHA256OfFile(First) = GetSHA256OfFile(Second);
  except
    Result := False;
  end;
end;

// Puts the earlier program back, also after any other error or a cancelled installation.
// Windows or a virus scanner can hold the file for a moment.
procedure DeinitializeSetup();
var
  I: Integer;
  Earlier, Exe: String;
begin
  if Finished or not Kept then Exit;
  Earlier := ExpandConstant('{tmp}\earlier.exe');
  Exe := ExpandConstant('{app}\StretchPilot.exe');
  for I := 1 to 20 do begin
    if Same(Earlier, Exe) then Exit;
    CopyFile(Earlier, Exe, False);
    if I > 1 then Sleep(500);
  end;
  if Same(Earlier, Exe) then Exit;
  SuppressibleMsgBox('The earlier version could not be put back. Run this installer again.', mbError, MB_OK, IDOK);
end;

// The sign-in tasks of this program, and nothing else. 1.3.0 uses the same ones, so an
// update leaves them alone.
procedure RemoveTasks();
var
  Service, Folder, Tasks, Entry, Def, Act: Variant;
  I: Integer;
  TaskName: String;
begin
  try
    Service := CreateOleObject('Schedule.Service');
    Service.Connect();
    Folder := Service.GetFolder('\');
    Tasks := Folder.GetTasks(0);
    for I := Tasks.Count downto 1 do begin
      Entry := Tasks.Item(I);
      TaskName := Entry.Name;
      if Pos('StretchPilot-Login-S-1-', TaskName) = 1 then begin
        Def := Entry.Definition;
        if (Def.RegistrationInfo.Description = 'StretchPilot interactive sign-in v1') and (Def.Actions.Count = 1) then begin
          Act := Def.Actions.Item(1);
          if (CompareText(Act.Path, ExpandConstant('{app}\StretchPilot.exe')) = 0) and (Act.Arguments = '--login') then
            Folder.DeleteTask(TaskName, 0);
        end;
      end;
    end;
  except
    Log('Could not check startup tasks. Review StretchPilot entries in Task Scheduler.');
  end;
end;

procedure RemoveOldFiles();
begin
  DeleteFile(ExpandConstant('{app}\Dashboard.ps1'));
  DeleteFile(ExpandConstant('{app}\Engine.ps1'));
  DeleteFile(ExpandConstant('{app}\View.xaml'));
  DeleteFile(ExpandConstant('{app}\DisplayBridge.dll'));
  DeleteFile(ExpandConstant('{app}\StretchPilot.cmd'));
  DeleteFile(ExpandConstant('{app}\Pilot.ico'));
  DeleteFile(ExpandConstant('{app}\RELEASE.md'));
end;

// What belonged to 1.3.0 goes only after the new program works in its place.
procedure CurStepChanged(CurStep: TSetupStep);
begin
  if CurStep = ssInstall then
    CheckInPlace();
  if CurStep <> ssPostInstall then Exit;
  Finished := True;
  RemoveOldFiles();
end;

// update-, then 16 or 32 of 0-9a-f, then .exe. The same rule as in updater.rs: 16 is what
// this app writes, 32 what 1.3.0 wrote. Every other name belongs to somebody else.
function UsedSetup(Name: String): Boolean;
var
  I: Integer;
begin
  Result := ((Length(Name) = 27) or (Length(Name) = 43)) and (Copy(Name, 1, 7) = 'update-') and
    (Copy(Name, Length(Name) - 3, 4) = '.exe');
  for I := 8 to Length(Name) - 4 do
    if Pos(Copy(Name, I, 1), '0123456789abcdef') = 0 then
      Result := False;
end;

// Regular files only, no folders ($10) and no links ($400).
procedure RemoveUsedSetups();
var
  Found: TFindRec;
begin
  if not FindFirst(ExpandConstant('{app}\update-*.exe'), Found) then Exit;
  try
    repeat
      if UsedSetup(Found.Name) and (Found.Attributes and $410 = 0) then
        DeleteFile(ExpandConstant('{app}\') + Found.Name);
    until not FindNext(Found);
  finally
    FindClose(Found);
  end;
end;

function CanRemove(): Boolean;
var
  Reason: String;
begin
  Reason := '';
  if CheckForMutexes(Mutexes) then
    Reason := 'StretchPilot is still open. Quit it from the tray icon first.'
  else if RecoveryNeedsApp() then
    Reason := 'Your display still has to be restored. Open StretchPilot and finish the recovery before you remove it.';
  Result := Reason = '';
  if not Result then
    SuppressibleMsgBox(Reason, mbError, MB_OK, IDOK);
end;

function InitializeUninstall(): Boolean;
begin
  Result := CanRemove();
end;

procedure CurUninstallStepChanged(CurUninstallStep: TUninstallStep);
var
  Command: String;
begin
  // The question before this can stay open for long, and a session may have started meanwhile.
  // Nothing has been removed yet, and here an error still stops everything.
  if CurUninstallStep = usAppMutexCheck then
    if not CanRemove() then
      Abort;
  if CurUninstallStep <> usUninstall then Exit;
  RemoveTasks();
  RemoveUsedSetups();
  // Earlier betas used this entry. Another copy may have its own.
  if RegQueryStringValue(HKCU, RunKey, RunName, Command) then
    if CompareText(Command, '"' + ExpandConstant('{app}\StretchPilot.exe') + '" --login') = 0 then
      RegDeleteValue(HKCU, RunKey, RunName);
end;
