; The Windows installer of the viewer (Inno Setup 6).
;
; iscc /DBuild=N /DSource=PATH\rexuiz-viewer.exe /DIcon=PATH\rexuiz-viewer.ico
;      /DOutput=FOLDER windows.iss
; makes FOLDER\rexuiz-viewer-windows-x86_64-setup.exe.
;
; It installs for the current user only, in
; %LOCALAPPDATA%\Programs\Rexuiz viewer, without administrator rights:
; the viewer then replaces its own .exe when it updates (src/update.rs).
; Start menu entry, optional desktop icon, uninstaller. The game data and
; settings (%USERPROFILE%\Rexuiz, %USERPROFILE%\.rexuiz) are kept on
; uninstall.

#ifndef Build
  #define Build "0"
#endif

[Setup]
AppId={{6F1C8B52-3E7A-4B7F-9C55-2B5F6E1D7A31}
AppName=Rexuiz viewer
AppVersion=0.{#Build}
AppVerName=Rexuiz viewer build {#Build}
AppPublisher=gustavozamboni
AppPublisherURL=https://github.com/gustavozamboni/rexuiz
DefaultDirName={localappdata}\Programs\Rexuiz viewer
DefaultGroupName=Rexuiz viewer
DisableProgramGroupPage=yes
PrivilegesRequired=lowest
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
OutputDir={#Output}
OutputBaseFilename=rexuiz-viewer-windows-x86_64-setup
SetupIconFile={#Icon}
UninstallDisplayIcon={app}\rexuiz-viewer.exe
Compression=lzma2
SolidCompression=yes
WizardStyle=modern

[Tasks]
Name: "desktopicon"; Description: "{cm:CreateDesktopIcon}"; GroupDescription: "{cm:AdditionalIcons}"; Flags: unchecked

[Files]
Source: "{#Source}"; DestDir: "{app}"; DestName: "rexuiz-viewer.exe"; Flags: ignoreversion
Source: "{#Icon}"; DestDir: "{app}"; DestName: "rexuiz-viewer.ico"; Flags: ignoreversion

[Icons]
Name: "{autoprograms}\Rexuiz viewer"; Filename: "{app}\rexuiz-viewer.exe"; IconFilename: "{app}\rexuiz-viewer.ico"
Name: "{autodesktop}\Rexuiz viewer"; Filename: "{app}\rexuiz-viewer.exe"; IconFilename: "{app}\rexuiz-viewer.ico"; Tasks: desktopicon

[Run]
Filename: "{app}\rexuiz-viewer.exe"; Description: "{cm:LaunchProgram,Rexuiz viewer}"; Flags: nowait postinstall skipifsilent

[UninstallDelete]
; What an update leaves while the viewer runs.
Type: files; Name: "{app}\rexuiz-viewer.exe.old"
Type: files; Name: "{app}\*.update"
