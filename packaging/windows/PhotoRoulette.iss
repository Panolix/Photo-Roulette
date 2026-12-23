#define MyAppName "Photo Roulette"
#ifndef MyAppVersion
  #define MyAppVersion "1.1.0"
#endif
#define MyAppPublisher "Panagiotis Smponias"
#define MyAppURL "https://github.com/Panolix/Photo-Roulette"
#define MyAppSupportURL "https://github.com/Panolix/Photo-Roulette/issues"
#define MyAppUpdatesURL "https://github.com/Panolix/Photo-Roulette/releases"
#define MyAppExeName "photo-roulette.exe"
#define MyAppCopyright "Copyright © 2026 Panagiotis Smponias. Licensed under CC BY-NC-SA 4.0."
#define ProjectRoot "..\.."

[Setup]
AppId={{E595D8A1-252D-44DF-B376-5CD0CB18CA46}
AppName={#MyAppName}
AppVersion={#MyAppVersion}
AppVerName={#MyAppName} {#MyAppVersion}
AppPublisher={#MyAppPublisher}
AppPublisherURL={#MyAppURL}
AppSupportURL={#MyAppSupportURL}
AppUpdatesURL={#MyAppUpdatesURL}
AppCopyright={#MyAppCopyright}
DefaultDirName={localappdata}\Programs\Photo Roulette
DefaultGroupName={#MyAppName}
DisableProgramGroupPage=yes
PrivilegesRequired=lowest
OutputDir={#ProjectRoot}\dist
OutputBaseFilename=Photo-Roulette-{#MyAppVersion}-windows-x64-setup
SetupIconFile={#ProjectRoot}\assets\PhotoRoulette.ico
UninstallDisplayIcon={app}\PhotoRoulette.ico
Compression=lzma2/ultra64
SolidCompression=yes
WizardStyle=modern
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
VersionInfoVersion={#MyAppVersion}.0
VersionInfoCompany={#MyAppPublisher}
VersionInfoDescription={#MyAppName}
VersionInfoCopyright={#MyAppCopyright}
VersionInfoProductName={#MyAppName}
VersionInfoProductVersion={#MyAppVersion}
LicenseFile={#ProjectRoot}\LICENSE
CloseApplications=yes
RestartApplications=no

[Languages]
Name: "english"; MessagesFile: "compiler:Default.isl"

[Tasks]
Name: "desktopicon"; Description: "Create a desktop shortcut"; GroupDescription: "Additional icons:"; Flags: unchecked

[Files]
Source: "{#ProjectRoot}\target\release\{#MyAppExeName}"; DestDir: "{app}"; Flags: ignoreversion
Source: "{#ProjectRoot}\assets\PhotoRoulette.ico"; DestDir: "{app}"; Flags: ignoreversion

; Optional bundled ffmpeg. Put ffmpeg.exe / ffprobe.exe in packaging\windows\ffmpeg.
#if FileExists(AddBackslash(SourcePath) + "ffmpeg\ffmpeg.exe")
Source: "{#ProjectRoot}\packaging\windows\ffmpeg\ffmpeg.exe"; DestDir: "{app}"; Flags: ignoreversion
Source: "{#ProjectRoot}\packaging\windows\ffmpeg\*.dll"; DestDir: "{app}"; Flags: ignoreversion
#endif
#if FileExists(AddBackslash(SourcePath) + "ffmpeg\ffprobe.exe")
Source: "{#ProjectRoot}\packaging\windows\ffmpeg\ffprobe.exe"; DestDir: "{app}"; Flags: ignoreversion
#endif
#if FileExists(AddBackslash(SourcePath) + "ffmpeg\LICENSE.txt")
Source: "{#ProjectRoot}\packaging\windows\ffmpeg\LICENSE.txt"; DestDir: "{app}\licenses"; DestName: "FFMPEG-LICENSE.txt"; Flags: ignoreversion
#endif
#if FileExists(AddBackslash(SourcePath) + "ffmpeg\SOURCE.txt")
Source: "{#ProjectRoot}\packaging\windows\ffmpeg\SOURCE.txt"; DestDir: "{app}\licenses"; DestName: "FFMPEG-SOURCE.txt"; Flags: ignoreversion
#endif

; Documentation and license texts.
Source: "{#ProjectRoot}\README.md"; DestDir: "{app}\licenses"; Flags: ignoreversion
Source: "{#ProjectRoot}\LICENSE"; DestDir: "{app}\licenses"; Flags: ignoreversion
Source: "{#ProjectRoot}\COMMERCIAL.md"; DestDir: "{app}\licenses"; Flags: ignoreversion
Source: "{#ProjectRoot}\NOTICE"; DestDir: "{app}\licenses"; Flags: ignoreversion
Source: "{#ProjectRoot}\CLA.md"; DestDir: "{app}\licenses"; Flags: ignoreversion
Source: "{#ProjectRoot}\THIRD_PARTY_LICENSES.md"; DestDir: "{app}\licenses"; Flags: ignoreversion
Source: "{#ProjectRoot}\assets\fonts\OFL-ArchivoBlack.txt"; DestDir: "{app}\licenses"; Flags: ignoreversion
Source: "{#ProjectRoot}\assets\fonts\OFL-SpaceGrotesk.txt"; DestDir: "{app}\licenses"; Flags: ignoreversion
Source: "{#ProjectRoot}\assets\icons\LICENSE-bootstrap-icons.txt"; DestDir: "{app}\licenses"; Flags: ignoreversion

[InstallDelete]
; Remove legacy <=1.1.1 root copies of documentation now installed under licenses\.
Type: files; Name: "{app}\README.md"
Type: files; Name: "{app}\LICENSE"
Type: files; Name: "{app}\COMMERCIAL.md"
Type: files; Name: "{app}\NOTICE"
Type: files; Name: "{app}\CLA.md"

[Icons]
Name: "{group}\{#MyAppName}"; Filename: "{app}\{#MyAppExeName}"; IconFilename: "{app}\PhotoRoulette.ico"
Name: "{group}\Uninstall {#MyAppName}"; Filename: "{uninstallexe}"
Name: "{autodesktop}\{#MyAppName}"; Filename: "{app}\{#MyAppExeName}"; IconFilename: "{app}\PhotoRoulette.ico"; Tasks: desktopicon

[Run]
Filename: "{app}\{#MyAppExeName}"; Description: "Launch {#MyAppName}"; Flags: nowait postinstall skipifsilent

[UninstallDelete]
Type: filesandordirs; Name: "{app}\licenses"

[Code]
function StopAppProcesses(const AppDir: string): Boolean;
var
  PowerShell, Script, Dir: string;
  ResultCode: Integer;
begin
  Result := True;
  if not DirExists(AppDir) then
    Exit;

  PowerShell := ExpandConstant('{sysnative}\WindowsPowerShell\v1.0\powershell.exe');
  if not FileExists(PowerShell) then
    Exit;

  Dir := AddBackslash(AppDir);
  StringChangeEx(Dir, '''', '''''', True);
  Script :=
    '$dir = ''' + Dir + '''; ' +
    'Get-Process -Name ''photo-roulette'',''ffmpeg'',''ffprobe'' -ErrorAction SilentlyContinue | ' +
    'Where-Object { $_.Path -and $_.Path.StartsWith($dir, [System.StringComparison]::OrdinalIgnoreCase) } | ' +
    'ForEach-Object { Stop-Process -Id $_.Id -Force -ErrorAction SilentlyContinue }; ' +
    'Start-Sleep -Milliseconds 300';
  Exec(PowerShell, '-NoProfile -NonInteractive -ExecutionPolicy Bypass -Command "' + Script + '"', '', SW_HIDE, ewWaitUntilTerminated, ResultCode);
end;

const
  CurrentAppIdKey = 'Software\Microsoft\Windows\CurrentVersion\Uninstall\{E595D8A1-252D-44DF-B376-5CD0CB18CA46}_is1';

function ExtractExePath(const Command: string): string;
var
  Trimmed: string;
  QuotePos: Integer;
begin
  Trimmed := Trim(Command);
  if (Length(Trimmed) > 0) and (Trimmed[1] = '"') then
  begin
    QuotePos := Pos('"', Copy(Trimmed, 2, Length(Trimmed)));
    if QuotePos > 0 then
      Result := Copy(Trimmed, 2, QuotePos - 1)
    else
      Result := '';
  end
  else
  begin
    QuotePos := Pos(' ', Trimmed);
    if QuotePos > 0 then
      Result := Copy(Trimmed, 1, QuotePos - 1)
    else
      Result := Trimmed;
  end;
end;

function RemoveLegacyMachineInstall: string;
var
  UninstallCmd, Uninstaller: string;
  ExitCode, Tries: Integer;
begin
  Result := '';
  if (not RegKeyExists(HKLM64, CurrentAppIdKey)) and (not RegKeyExists(HKLM32, CurrentAppIdKey)) then
    Exit;
  UninstallCmd := '';
  if not RegQueryStringValue(HKLM64, CurrentAppIdKey, 'UninstallString', UninstallCmd) then
    RegQueryStringValue(HKLM32, CurrentAppIdKey, 'UninstallString', UninstallCmd);
  Uninstaller := ExtractExePath(UninstallCmd);
  if (Uninstaller = '') or (not FileExists(Uninstaller)) then
  begin
    Result := 'An old all-users installation of {#MyAppName} was detected. Uninstall it from Settings > Apps, then run this installer again.';
    Exit;
  end;
  if not ShellExec('runas', Uninstaller, '/VERYSILENT /SUPPRESSMSGBOXES /NORESTART', '', SW_HIDE, ewWaitUntilTerminated, ExitCode) or (ExitCode <> 0) then
  begin
    Result := 'The old all-users {#MyAppName} installation could not be removed. Uninstall it from Settings > Apps, then run this installer again.';
    Exit;
  end;
  for Tries := 1 to 30 do
  begin
    if (not RegKeyExists(HKLM64, CurrentAppIdKey)) and (not RegKeyExists(HKLM32, CurrentAppIdKey)) then
      Exit;
    Sleep(500);
  end;
  Result := 'The old all-users {#MyAppName} installation is still registered. Uninstall it from Settings > Apps, then run this installer again.';
end;

function PrepareToInstall(var NeedsRestart: Boolean): String;
begin
  NeedsRestart := False;
  StopAppProcesses(ExpandConstant('{app}'));
  Result := RemoveLegacyMachineInstall;
end;

function InitializeUninstall(): Boolean;
begin
  StopAppProcesses(ExpandConstant('{app}'));
  Result := True;
end;
