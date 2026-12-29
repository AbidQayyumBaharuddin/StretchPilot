[Setup]
AppId=StretchPilotPreview
AppName=StretchPilot
AppVerName=StretchPilot 1.0 RC 1
AppVersion=1.0.0-rc.1
DefaultDirName={autopf}\StretchPilot
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
PrivilegesRequired=admin
DisableProgramGroupPage=yes
DisableDirPage=yes
OutputDir=.
OutputBaseFilename=StretchPilot-Setup
SetupIconFile=Pilot.ico
UninstallDisplayIcon={app}\StretchPilot.exe
AppMutex=Local\StretchPilotDashboard,Local\ValorantStretchV2
CloseApplications=no
WizardStyle=modern
[Files]
Source: "DisplayBridge.dll"; DestDir: "{app}"; Flags: ignoreversion
Source: "StretchPilot.exe"; DestDir: "{app}"; Flags: ignoreversion
Source: "Pilot.ico"; DestDir: "{app}"; Flags: ignoreversion
Source: "Dashboard.ps1"; DestDir: "{app}"; Flags: ignoreversion
Source: "Engine.ps1"; DestDir: "{app}"; Flags: ignoreversion
Source: "View.xaml"; DestDir: "{app}"; Flags: ignoreversion
Source: "StretchPilot.cmd"; DestDir: "{app}"; Flags: ignoreversion
Source: "README.md"; DestDir: "{app}"; Flags: ignoreversion
Source: "LICENSE"; DestDir: "{app}"; Flags: ignoreversion
Source: "RELEASE.md"; DestDir: "{app}"; Flags: ignoreversion
[Icons]
Name: "{commonprograms}\StretchPilot"; Filename: "{app}\StretchPilot.exe"; IconFilename: "{app}\Pilot.ico"; AppUserModelID: "StretchPilot.Desktop"

[Messages]
FinishedHeadingLabel=StretchPilot is ready
FinishedLabel=Choose a game and check your display profile before playing.%n%nFor automatic startup, open Settings and enable Start StretchPilot when I sign in.
FinishedLabelNoIcons=Choose a game and check your display profile before playing.%n%nYou can enable automatic startup in Settings.

[Run]
Filename: "{app}\StretchPilot.exe"; Description: "Run StretchPilot now"; WorkingDir: "{app}"; Flags: nowait postinstall skipifsilent runasoriginaluser

[Code]
procedure CurUninstallStepChanged(CurUninstallStep: TUninstallStep);
var
  Service, RootFolder, Tasks, Entry, Def, Act: Variant;
  I: Integer;
  TaskName, Target: String;
begin
  if CurUninstallStep <> usUninstall then Exit;
  try
    Service := CreateOleObject('Schedule.Service');
    Service.Connect();
    RootFolder := Service.GetFolder('\');
    Tasks := RootFolder.GetTasks(0);
    Target := ExpandConstant('{app}\StretchPilot.exe');
    for I := Tasks.Count downto 1 do begin
      Entry := Tasks.Item(I);
      TaskName := Entry.Name;
      if Pos('StretchPilot-Login-S-1-', TaskName) = 1 then begin
        Def := Entry.Definition;
        if (Def.RegistrationInfo.Description = 'StretchPilot interactive sign-in v1') and (Def.Actions.Count = 1) then begin
          Act := Def.Actions.Item(1);
          if (CompareText(Act.Path, Target) = 0) and (Act.Arguments = '--login') then
            RootFolder.DeleteTask(TaskName, 0);
        end;
      end;
    end;
  except
    Log('Could not check startup tasks. Review StretchPilot entries in Task Scheduler.');
  end;
end;
