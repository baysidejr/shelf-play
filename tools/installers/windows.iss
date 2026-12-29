; The one file that people download for Windows. tools/package.sh builds it with Inno Setup.
; media-center-setup does the work, so that an upgrade keeps the version before and a copy of the library.
; This only brings it along, and adds the entry in the list of installed apps.

#define Name "Media Center"

[Setup]
AppId={{5B0E0C1E-6A0C-4E0B-9C5B-3F1E7E5D9A42}
AppName={#Name}
AppVersion={#Version}
AppPublisher=We Own The Shelf
AppPublisherURL=https://github.com/baysidejr/shelf-play
; The same folder that media-center-setup uses without arguments.
DefaultDirName={localappdata}\Programs\Media Center
DisableDirPage=yes
DisableProgramGroupPage=yes
DisableReadyPage=yes
PrivilegesRequired=lowest
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
; Media Center closes itself, through its own service.
CloseApplications=no
LicenseFile={#Folder}\LICENSE
OutputDir={#Output}
OutputBaseFilename=media-center-windows
Compression=lzma2
SolidCompression=yes
WizardStyle=modern
SetupIconFile={#Folder}\icons\media-center.ico
UninstallDisplayIcon={app}\media-center.ico

[Files]
Source: "{#Folder}\*"; DestDir: "{tmp}\media-center"; Flags: recursesubdirs createallsubdirs
; Lies outside the versions, so that it can remove all of them.
Source: "{#Folder}\media-center-setup.exe"; DestDir: "{app}"; Flags: ignoreversion
Source: "{#Folder}\icons\media-center.ico"; DestDir: "{app}"; Flags: ignoreversion

[Run]
Filename: "{userprograms}\Media Center.lnk"; Description: "Open Media Center"; Flags: postinstall shellexec nowait skipifsilent; Check: Worked

[UninstallRun]
Filename: "{app}\media-center-setup.exe"; Parameters: "--remove"; Flags: runhidden; RunOnceId: "Remove"

[UninstallDelete]
Type: filesandordirs; Name: "{app}\versions"
Type: dirifempty; Name: "{app}"

[Code]
var
  Problem: String;

function Worked: Boolean;
begin
  Result := Problem = '';
end;

procedure CurStepChanged(CurStep: TSetupStep);
var
  Code, Line: Integer;
  Output: TExecOutput;
begin
  if CurStep <> ssPostInstall then
    Exit;
  WizardForm.StatusLabel.Caption := 'Installing this version next to the one before...';
  if not ExecAndCaptureOutput(ExpandConstant('{tmp}\media-center\media-center-setup.exe'), '--install', '',
    SW_HIDE, ewWaitUntilTerminated, Code, Output) then
    Problem := SysErrorMessage(Code)
  else if Code <> 0 then begin
    Problem := 'media-center-setup ended with ' + IntToStr(Code) + '.' + #13#10;
    for Line := 0 to GetArrayLength(Output.StdErr) - 1 do
      Problem := Problem + Output.StdErr[Line] + #13#10;
  end;
  if not Worked then
    Log(Problem);
end;

procedure CurPageChanged(CurPageID: Integer);
begin
  if (CurPageID = wpFinished) and not Worked then begin
    WizardForm.FinishedHeadingLabel.Caption := 'Media Center was not installed';
    WizardForm.FinishedLabel.Caption := Problem;
  end;
end;

function GetCustomSetupExitCode: Integer;
begin
  Result := 0;
  if not Worked then
    Result := 20;
end;
