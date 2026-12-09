; Inno Setup script for DisplayWizard. Requires Inno Setup 6.3 or newer.
;
; Run installer/package-release.ps1 to build the binaries and stage the release files.

#define AppName "DisplayWizard"
#define AppPublisher "DV Corporation"

#ifndef AppVersion
  #error AppVersion must be supplied by package-release.ps1.
#endif
#ifndef Payload
  #error Payload must be supplied by package-release.ps1.
#endif

[Setup]
; Never change AppId: it is how Windows recognises an existing install and offers an upgrade.
AppId={{7C6F1E4A-9C2D-4E6B-9A4F-3A2B5D8E1F07}
AppName={#AppName}
AppVersion={#AppVersion}
AppVerName={#AppName} {#AppVersion}
AppPublisher={#AppPublisher}
#ifdef AppUrl
AppPublisherURL={#AppUrl}
AppSupportURL={#AppUrl}/issues
AppUpdatesURL={#AppUrl}/releases
#endif
VersionInfoVersion={#AppVersion}

; A tray utility has no business asking for administrator rights, so install per user by
; default. `/ALLUSERS` on the command line still installs machine-wide for anyone who wants it.
PrivilegesRequired=lowest
PrivilegesRequiredOverridesAllowed=commandline
DefaultDirName={autopf}\{#AppName}
DefaultGroupName={#AppName}
DisableProgramGroupPage=yes
UninstallDisplayName={#AppName}
UninstallDisplayIcon={app}\DisplayWizard.exe

ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible

OutputDir={#OutputDir}
OutputBaseFilename={#AppName}-{#AppVersion}-setup
SetupIconFile={#Payload}\tools\DisplayWizard.ico
WizardStyle=modern
Compression=lzma2/ultra64
SolidCompression=yes
; Let Restart Manager offer to close a running app instead of demanding a reboot.
CloseApplications=yes
RestartApplications=no

[Languages]
Name: "ru"; MessagesFile: "compiler:Languages\Russian.isl"
Name: "en"; MessagesFile: "compiler:Default.isl"
Name: "it"; MessagesFile: "compiler:Languages\Italian.isl"

[Tasks]
Name: "startup"; Description: "{cm:AutoStartProgram,{#AppName}}"; GroupDescription: "{cm:AdditionalIcons}"
Name: "desktopicon"; Description: "{cm:CreateDesktopIcon}"; GroupDescription: "{cm:AdditionalIcons}"; Flags: unchecked

[Files]
Source: "{#Payload}\*"; DestDir: "{app}"; Flags: ignoreversion recursesubdirs createallsubdirs

[Icons]
Name: "{group}\{#AppName}"; Filename: "{app}\DisplayWizard.exe"
Name: "{autodesktop}\{#AppName}"; Filename: "{app}\DisplayWizard.exe"; Tasks: desktopicon

[Registry]
; Use the existing registry value shared with the in-app autostart setting.
Root: HKCU; Subkey: "Software\Microsoft\Windows\CurrentVersion\Run"; ValueType: string; \
    ValueName: "DisplayWizard"; ValueData: """{app}\DisplayWizard.exe"" --tray"; \
    Tasks: startup; Flags: uninsdeletevalue; Check: not IsAutomaticUpdate

[Run]
Filename: "{app}\DisplayWizard.exe"; Description: "{cm:LaunchProgram,{#AppName}}"; \
    Flags: nowait postinstall skipifsilent

[UninstallRun]
Filename: "{sys}\taskkill.exe"; Parameters: "/f /im DisplayWizard.exe"; Flags: runhidden skipifdoesntexist; RunOnceId: "StopDisplayWizard"

[Code]
function IsAutomaticUpdate: Boolean;
var
  I: Integer;
begin
  Result := False;
  for I := 1 to ParamCount do
    if CompareText(ParamStr(I), '/DWUPDATE') = 0 then
    begin
      Result := True;
      Exit;
    end;
end;

// Profiles are user data, so removing them is a question, not a side effect of uninstalling.
procedure CurUninstallStepChanged(CurUninstallStep: TUninstallStep);
var
  ConfigDir: String;
begin
  // A silent uninstall must not stop on a dialog, and keeping the profiles is the safe answer.
  if (CurUninstallStep = usPostUninstall) and not UninstallSilent then
  begin
    ConfigDir := ExpandConstant('{userappdata}\DisplayWizard');
    if DirExists(ConfigDir) then
    begin
      if MsgBox('Also delete your saved monitor profiles?' + #13#10 + ConfigDir,
                mbConfirmation, MB_YESNO or MB_DEFBUTTON2) = IDYES then
        DelTree(ConfigDir, True, True, True);
    end;
  end;
end;
