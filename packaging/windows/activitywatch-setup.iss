; Inno Setup script for the local Rust+Rune ActivityWatch package.
; Adapted from upstream scripts/package/activitywatch-setup.iss. It intentionally
; uses the upstream AppId for upgrade continuity while user-facing branding is Acta;
; not a side-by-side product. Build locally with AW_VERSION set; no signing or
; publishing is performed by the packaging scripts.

#define MyAppName "Acta"
#define MyAppVersion GetEnv('AW_VERSION')
#define MyAppPublisher "Acta Contributors"
#define MyAppURL "https://activitywatch.net/"
#define MyAppExeName "aw-app.exe"
; package-windows.sh renders this token to an absolute native path before compilation.
#define DistDir "@DIST_DIR@"

[Setup]
; Exact upstream legacy AppId so the replacement upgrades an upstream install
; instead of creating a second Add/Remove Programs entry.
AppId={{F226B8F4-3244-46E6-901D-0CE8035423E4}
AppName={#MyAppName}
AppVersion={#MyAppVersion}
AppPublisher={#MyAppPublisher}
AppPublisherURL={#MyAppURL}
AppSupportURL="https://github.com/ActivityWatch/activitywatch/issues"
AppUpdatesURL="https://github.com/ActivityWatch/activitywatch/releases"
DefaultDirName={autopf}\{#MyAppName}
DisableProgramGroupPage=yes
PrivilegesRequired=lowest
PrivilegesRequiredOverridesAllowed=dialog
OutputDir={#DistDir}
OutputBaseFilename=activitywatch-rune-setup
SetupIconFile="{#DistDir}\activitywatch\assets\activitywatch.ico"
UninstallDisplayName={#MyAppName}
UninstallDisplayIcon={app}\{#MyAppExeName}
Compression=lzma
SolidCompression=yes
WizardStyle=modern

[Languages]
Name: "english"; MessagesFile: "compiler:Default.isl"

[Tasks]
Name: "desktopicon"; Description: "{cm:CreateDesktopIcon}"; GroupDescription: "{cm:AdditionalIcons}"; Flags: unchecked
Name: "StartMenuEntry"; Description: "Start ActivityWatch when Windows starts"; GroupDescription: "Windows Startup"; MinVersion: 4,4;

[Files]
Source: "{#DistDir}\activitywatch\aw-app.exe"; DestDir: "{app}"; Flags: ignoreversion
Source: "{#DistDir}\activitywatch\*"; DestDir: "{app}"; Flags: ignoreversion recursesubdirs createallsubdirs
Source: "{#DistDir}\MicrosoftEdgeWebview2Setup.exe"; DestDir: "{tmp}"; Flags: ignoreversion deleteafterinstall

[Icons]
Name: "{autoprograms}\{#MyAppName}"; Filename: "{app}\{#MyAppExeName}"
Name: "{autodesktop}\{#MyAppName}"; Filename: "{app}\{#MyAppExeName}"; Tasks: desktopicon
Name: "{userstartup}\{#MyAppName}"; Filename: "{app}\{#MyAppExeName}"; Tasks: StartMenuEntry

[Code]
function WebView2VersionPresent(RootKey: Integer; SubKey: String): Boolean;
var
  Version: String;
begin
  Result := RegQueryStringValue(RootKey, SubKey, 'pv', Version)
    and (Version <> '') and (Version <> '0.0.0.0');
end;

function WebView2RuntimeInstalled: Boolean;
begin
  Result := WebView2VersionPresent(HKEY_LOCAL_MACHINE,
      'SOFTWARE\WOW6432Node\Microsoft\EdgeUpdate\Clients\{F3017226-FE2A-4295-8BDF-00C3A9A7E4C5}')
    or WebView2VersionPresent(HKEY_LOCAL_MACHINE,
      'SOFTWARE\Microsoft\EdgeUpdate\Clients\{F3017226-FE2A-4295-8BDF-00C3A9A7E4C5}')
    or WebView2VersionPresent(HKEY_CURRENT_USER,
      'Software\Microsoft\EdgeUpdate\Clients\{F3017226-FE2A-4295-8BDF-00C3A9A7E4C5}');
end;

procedure CurUninstallStepChanged(CurUninstallStep: TUninstallStep);
var
  Command: String;
  InstalledExe: String;
  OwnsEntry: Boolean;
begin
  if CurUninstallStep = usPostUninstall then
  begin
    InstalledExe := Uppercase(ExpandConstant('{app}\aw-app.exe'));
    OwnsEntry := RegQueryStringValue(HKEY_CURRENT_USER,
      'Software\Microsoft\Windows\CurrentVersion\Run', 'aw-tauri', Command);
    if OwnsEntry then
      OwnsEntry := Pos(InstalledExe, Uppercase(Command)) > 0;
    if OwnsEntry then
    begin
      RegDeleteValue(HKEY_CURRENT_USER,
        'Software\Microsoft\Windows\CurrentVersion\Run', 'aw-tauri');
      RegDeleteValue(HKEY_CURRENT_USER,
        'Software\Microsoft\Windows\CurrentVersion\Explorer\StartupApproved\Run', 'aw-tauri');
    end;
  end;
end;

[UninstallDelete]
Type: filesandordirs; Name: "{app}\aw-app.exe.WebView2"

[Run]
Filename: "{tmp}\MicrosoftEdgeWebview2Setup.exe"; Parameters: "/silent /install"; Check: not WebView2RuntimeInstalled; Flags: waituntilterminated runhidden; StatusMsg: "Installing Microsoft Edge WebView2 Runtime..."
Filename: "{app}\{#MyAppExeName}"; Description: "{cm:LaunchProgram,{#StringChange(MyAppName, '&', '&&')}}"; Flags: nowait postinstall skipifsilent
