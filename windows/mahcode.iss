; mahcode-<version>-x86_64-pc-windows-msvc-setup.exe, built by
; scripts/build-windows-setup.ps1 with Inno Setup 6. For the current user only,
; into the folder that scripts/install.ps1 uses, so either upgrades the other.

#ifndef AppVersion
  #error AppVersion is not set
#endif

[Setup]
; Never change: Windows knows an installation by it (install.ps1 too).
AppId={{8C1F4E52-7B0A-4E2B-9B5D-2F6A1D9C4E71}
AppName=mahcode
AppVersion={#AppVersion}
AppPublisher=mahcode
AppPublisherURL=https://github.com/mahcodeorg/mahcode
VersionInfoVersion={#AppVersion}
DefaultDirName={localappdata}\Programs\mahcode
PrivilegesRequired=lowest
ArchitecturesAllowed=x64os
ArchitecturesInstallIn64BitMode=x64os
MinVersion=10.0
DisableDirPage=yes
DisableProgramGroupPage=yes
DisableReadyPage=no
WizardStyle=modern
SetupIconFile=mahcode.ico
UninstallDisplayIcon={app}\mahcode-launcher.exe
UninstallDisplayName=mahcode
; A running mahcode is stopped cleanly by the code below, never by Windows.
CloseApplications=no
ChangesEnvironment=yes
Compression=lzma2/max
SolidCompression=yes
SetupMutex=mahcode-setup

[Tasks]
Name: "desktopicon"; Description: "Create a desktop icon"; Flags: unchecked

[Files]
Source: "{#BinDir}\mahcode.exe"; DestDir: "{app}"; Flags: ignoreversion
Source: "{#LauncherDir}\mahcode-launcher.exe"; DestDir: "{app}"; Flags: ignoreversion

[Icons]
Name: "{autoprograms}\mahcode"; Filename: "{app}\mahcode-launcher.exe"; Comment: "Open mahcode"
Name: "{autoprograms}\Stop mahcode"; Filename: "{app}\mahcode-launcher.exe"; Parameters: "--stop"; Comment: "Stop the mahcode server"
Name: "{autodesktop}\mahcode"; Filename: "{app}\mahcode-launcher.exe"; Tasks: desktopicon

[UninstallDelete]
; Setup removes only a folder it created itself; install.ps1 may have made this
; one. Nothing but an empty folder is removed here.
Type: dirifempty; Name: "{app}"

[Run]
Filename: "{app}\mahcode-launcher.exe"; Description: "Start mahcode"; Flags: nowait postinstall skipifsilent

[Code]
const
  StopQuestion = 'mahcode is running. Stop it now?' + #13#10 + #13#10 +
    'Running chats are interrupted.';

{ Run the launcher and return its exit code, -1 when it could not be run. }
function Launcher(const ExePath, Args: String): Integer;
begin
  if not Exec(ExePath, Args, '', SW_HIDE, ewWaitUntilTerminated, Result) then
    Result := -1;
end;

function IsRunning(const ExePath: String): Boolean;
begin
  Result := Launcher(ExePath, '--running "' + ExpandConstant('{app}') + '"') = 10;
end;

{ Close mahcode's window, which keeps the launcher's file open, and stop the
  server cleanly. Empty on success, else why nothing may be changed. }
function StopMahcode(const ExePath: String; Silent: Boolean): String;
var
  Running: Boolean;
begin
  Result := '';
  Running := IsRunning(ExePath);
  if Running then
  begin
    if Silent then
    begin
      Result := 'mahcode is running. Stop it first; nothing was changed.';
      exit;
    end;
    if MsgBox(StopQuestion, mbConfirmation, MB_YESNO) <> IDYES then
    begin
      Result := 'mahcode is still running, so nothing was changed.';
      exit;
    end;
  end;
  { Before the server: a window that stays leaves everything as it was. }
  if FileExists(ExePath) and
    (Launcher(ExePath, '--close-window "' + ExpandConstant('{app}') + '" --quiet') <> 0) then
  begin
    Result := 'The mahcode window did not close, so nothing was changed. Close it ' +
      'and try again.';
    exit;
  end;
  if not Running then
    exit;
  Launcher(ExePath, '--stop --quiet --dir "' + ExpandConstant('{app}') + '"');
  if IsRunning(ExePath) then
    Result := 'mahcode could not be stopped, so nothing was changed. Close every ' +
      'window that runs mahcode (or end mahcode.exe in Task Manager) and try again.';
end;

{ The documented switch that lets an older setup replace a newer mahcode. }
function DowngradeAllowed: Boolean;
var
  I: Integer;
begin
  Result := False;
  for I := 1 to ParamCount do
    if CompareText(ParamStr(I), '/ALLOWDOWNGRADE') = 0 then
      Result := True;
end;

{ Version the installed mahcode.exe reports, empty when there is none. Also an
  installation by install.ps1 has one. }
function InstalledVersion: String;
var
  Code: Integer;
  Output: TExecOutput;
  Line: String;
begin
  Result := '';
  if not FileExists(ExpandConstant('{app}\mahcode.exe')) then
    exit;
  try
    if ExecAndCaptureOutput(ExpandConstant('{app}\mahcode.exe'), '--version', '',
      SW_HIDE, ewWaitUntilTerminated, Code, Output) and (Code = 0) and
      (GetArrayLength(Output.StdOut) > 0) then
    begin
      Line := Trim(Output.StdOut[0]);
      if Pos('mahcode ', Line) = 1 then
        Result := Copy(Line, 9, Length(Line));
    end;
  except
    Log(GetExceptionMessage);
  end;
end;

{ Empty when the installation may go on, else why nothing may be changed. }
function CheckDowngrade: String;
var
  Installed: String;
  Old, New: Int64;
begin
  Result := '';
  Installed := InstalledVersion;
  if not StrToVersion(Installed, Old) or not StrToVersion('{#AppVersion}', New) then
    exit;
  if (ComparePackedVersion(Old, New) <= 0) or DowngradeAllowed then
    exit;
  if WizardSilent then
    Result := 'mahcode ' + Installed + ' is installed, which is newer than ' +
      '{#AppVersion}. Nothing was changed. Add /ALLOWDOWNGRADE to replace it anyway.'
  else if MsgBox('mahcode ' + Installed + ' is installed, which is newer than ' +
    '{#AppVersion}.' + #13#10 + #13#10 + 'Replace it with the older version {#AppVersion}?',
    mbConfirmation, MB_YESNO or MB_DEFBUTTON2) <> IDYES then
    Result := 'mahcode ' + Installed + ' was kept; nothing was changed.';
end;

function PrepareToInstall(var NeedsRestart: Boolean): String;
begin
  { The new launcher: an installation made by install.ps1 has none. }
  ExtractTemporaryFile('mahcode-launcher.exe');
  Result := CheckDowngrade;
  if Result = '' then
    Result := StopMahcode(ExpandConstant('{tmp}\mahcode-launcher.exe'), WizardSilent);
  if Result <> '' then
    Log(Result);
end;

procedure CurStepChanged(CurStep: TSetupStep);
begin
  if CurStep = ssPostInstall then
    if Launcher(ExpandConstant('{app}\mahcode-launcher.exe'),
      '--quiet --path-add "' + ExpandConstant('{app}') + '"') <> 0 then
      SuppressibleMsgBox('The mahcode folder could not be added to your PATH.',
        mbInformation, MB_OK, IDOK);
end;

procedure CurUninstallStepChanged(CurUninstallStep: TUninstallStep);
var
  Why: String;
begin
  { The first step after "Are you sure?" was answered with Yes, with nothing
    removed yet; InitializeUninstall runs before that question. }
  if CurUninstallStep = usAppMutexCheck then
  begin
    Why := StopMahcode(ExpandConstant('{app}\mahcode-launcher.exe'), UninstallSilent);
    if Why <> '' then
    begin
      Log(Why);
      if not UninstallSilent then
        MsgBox(Why, mbError, MB_OK);
      Abort;
    end;
  end;
  if CurUninstallStep = usUninstall then
    Launcher(ExpandConstant('{app}\mahcode-launcher.exe'),
      '--quiet --path-remove "' + ExpandConstant('{app}') + '"');
  if (CurUninstallStep = usPostUninstall) and not UninstallSilent then
    MsgBox('mahcode was removed. Your chats, settings and projects were kept:' + #13#10 + #13#10 +
      ExpandConstant('{localappdata}\mahcode') + #13#10 +
      ExpandConstant('{userappdata}\mahcode') + #13#10 + #13#10 +
      'Your project folders were not touched.', mbInformation, MB_OK);
end;
