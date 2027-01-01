; Windows installer (Inno Setup 6). Everything it needs is inside, so it installs offline.
; iscc /DAppVersion=1.2.3 packaging\windows\cutlet.iss
; Expects dist\cutlet-windows-x86_64.exe and packaging\ffmpeg\out.

[Setup]
AppId={{F460612E-4674-496D-A8C0-D40AA13927BC}
AppName=Cutlet
AppVersion={#AppVersion}
AppPublisher=Rayiumir
AppPublisherURL=https://github.com/Rayiumir/cutlet
; Installed for the current user: no administrator password, and updates can replace the files.
PrivilegesRequired=lowest
DefaultDirName={autopf}\Cutlet
DisableProgramGroupPage=yes
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
MinVersion=10.0
; The in-app updater renames the running program itself before it starts this installer.
CloseApplications=no
SetupIconFile=cutlet.ico
UninstallDisplayIcon={app}\cutlet.ico
Compression=lzma2
SolidCompression=yes
OutputDir=..\..\dist
OutputBaseFilename=cutlet-windows-x86_64-setup

[Tasks]
Name: desktopicon; Description: "{cm:CreateDesktopIcon}"; Flags: unchecked

[Files]
Source: "..\..\dist\cutlet-windows-x86_64.exe"; DestDir: "{app}"; DestName: "cutlet.exe"; Flags: ignoreversion
Source: "..\ffmpeg\out\*.exe"; DestDir: "{app}\ffmpeg"; Flags: ignoreversion
Source: "..\..\ffmpeg\cutlet-ffmpeg-windows-x86_64.tar.gz"; DestDir: "{app}\ffmpeg"; Flags: ignoreversion
Source: "..\ffmpeg\out\NOTICE.txt"; DestDir: "{app}\ffmpeg\licenses"; Flags: ignoreversion
Source: "..\ffmpeg\out\licenses\*"; DestDir: "{app}\ffmpeg\licenses"; Flags: ignoreversion
Source: "..\..\LICENSE"; DestDir: "{app}"; Flags: ignoreversion
Source: "cutlet.ico"; DestDir: "{app}"; Flags: ignoreversion

[Icons]
Name: "{autoprograms}\Cutlet"; Filename: "{app}\cutlet.exe"; IconFilename: "{app}\cutlet.ico"
Name: "{autodesktop}\Cutlet"; Filename: "{app}\cutlet.exe"; IconFilename: "{app}\cutlet.ico"; Tasks: desktopicon

[Run]
Filename: "{app}\cutlet.exe"; Description: "{cm:LaunchProgram,Cutlet}"; Flags: nowait postinstall skipifsilent

[UninstallDelete]
Type: files; Name: "{app}\cutlet.exe.old"
