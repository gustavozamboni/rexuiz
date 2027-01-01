; The Windows installer of the viewer (Inno Setup 6).
;
; iscc /DBuild=N /DArch=x86_64|aarch64 /DSource=PATH\rexuiz-viewer.exe
;      /DLicenses=FOLDER made by licenses.py /DOutput=FOLDER windows.iss
; makes FOLDER\rexuiz-viewer-windows-ARCH-setup.exe, for x64 or Arm64
; Windows (Inno Setup 6.3 or later for Arm64). The icon is
; rexuiz-viewer.ico, next to this script.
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
#ifndef Arch
  #define Arch "x86_64"
#endif
#if Arch == "aarch64"
  #define Allowed "arm64"
#else
  #define Allowed "x64compatible"
#endif
#define Icon AddBackslash(SourcePath) + "rexuiz-viewer.ico"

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
ArchitecturesAllowed={#Allowed}
ArchitecturesInstallIn64BitMode={#Allowed}
OutputDir={#Output}
OutputBaseFilename=rexuiz-viewer-windows-{#Arch}-setup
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
Source: "{#Licenses}\*"; DestDir: "{app}\licenses"; Flags: ignoreversion

[Icons]
Name: "{autoprograms}\Rexuiz viewer"; Filename: "{app}\rexuiz-viewer.exe"; IconFilename: "{app}\rexuiz-viewer.ico"
Name: "{autodesktop}\Rexuiz viewer"; Filename: "{app}\rexuiz-viewer.exe"; IconFilename: "{app}\rexuiz-viewer.ico"; Tasks: desktopicon

[Run]
Filename: "{app}\rexuiz-viewer.exe"; Description: "{cm:LaunchProgram,Rexuiz viewer}"; Flags: nowait postinstall skipifsilent

[UninstallDelete]
; What an update leaves while the viewer runs.
Type: files; Name: "{app}\rexuiz-viewer.exe.old"
Type: files; Name: "{app}\*.update"
