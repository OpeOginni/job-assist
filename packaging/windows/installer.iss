; Per-user installer for J*b Assist: no admin prompt, no choices to make.
; Built by packaging/windows/build-installer.ps1, which passes AppVersion, AppExe, Sidecars and OutputDir.

#define AppName "J*b Assist"
; Filesystem-safe name for folders, the Start menu shortcut and the installer file (`*` is illegal in Windows paths).
#define SafeName "Jb Assist"
#define ExeName "job-search-assistant.exe"

[Setup]
; Keep this id forever: it is how Windows knows a new installer upgrades the old install.
AppId={{CEAC7A5A-00FA-4426-ADC7-73F81FE21B9D}
AppName={#AppName}
AppVersion={#AppVersion}
AppPublisher={#AppName}
PrivilegesRequired=lowest
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
MinVersion=10.0
DefaultDirName={localappdata}\Programs\{#SafeName}
DisableDirPage=yes
DisableProgramGroupPage=yes
DisableReadyPage=yes
DisableWelcomePage=yes
SetupIconFile=..\..\assets\icon.ico
UninstallDisplayIcon={app}\{#ExeName}
UninstallDisplayName={#AppName}
WizardStyle=modern
Compression=lzma2/max
SolidCompression=yes
CloseApplications=yes
OutputDir={#OutputDir}
OutputBaseFilename={#SafeName} Setup {#AppVersion} windows-x64

[Files]
Source: "{#AppExe}"; DestDir: "{app}"; DestName: "{#ExeName}"; Flags: ignoreversion
Source: "{#Sidecars}\opencode.exe"; DestDir: "{app}"; Flags: ignoreversion
Source: "{#Sidecars}\browse.exe"; DestDir: "{app}"; Flags: ignoreversion
Source: "..\..\LICENSE"; DestDir: "{app}"; DestName: "LICENSE.txt"; Flags: ignoreversion
Source: "..\..\THIRD_PARTY_NOTICES.md"; DestDir: "{app}"; Flags: ignoreversion

[Icons]
Name: "{userprograms}\{#SafeName}"; Filename: "{app}\{#ExeName}"

[Run]
Filename: "{app}\{#ExeName}"; Description: "Open {#AppName}"; Flags: postinstall nowait skipifsilent

[UninstallDelete]
; Only the program folder. The person's data lives in %APPDATA%\JobSearchAssistant and is kept.
Type: filesandordirs; Name: "{app}"

[Code]
{ Stops the app and its helpers if they run from the install folder, so their files can be replaced. }
procedure StopRunningCopy();
var
  ResultCode: Integer;
  Dir: String;
begin
  Dir := ExpandConstant('{app}\');
  StringChangeEx(Dir, '''', '''''', True);
  Exec(ExpandConstant('{sys}\WindowsPowerShell\v1.0\powershell.exe'),
    '-NoProfile -NonInteractive -WindowStyle Hidden -Command "Get-Process job-search-assistant,opencode,browse -ErrorAction SilentlyContinue | ' +
    'Where-Object { $_.Path -and $_.Path.StartsWith(''' + Dir + ''', [StringComparison]::OrdinalIgnoreCase) } | ' +
    'Stop-Process -Force -ErrorAction SilentlyContinue; Start-Sleep -Milliseconds 500"',
    '', SW_HIDE, ewWaitUntilTerminated, ResultCode);
end;

function PrepareToInstall(var NeedsRestart: Boolean): String;
begin
  StopRunningCopy();
  Result := '';
end;

function InitializeUninstall(): Boolean;
begin
  StopRunningCopy();
  Result := True;
end;
