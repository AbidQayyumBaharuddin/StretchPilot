[Setup]
AppId=StretchPilotPreview
AppName=StretchPilot Preview
AppVersion=0.1.0-alpha.8.2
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
Name: "{commonprograms}\StretchPilot"; Filename: "{app}\StretchPilot.exe"
