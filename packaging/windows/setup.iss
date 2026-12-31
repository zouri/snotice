[Setup]
AppId=net.zouri.snotice
AppName=SNotice
AppVersion={#Version}
DefaultDirName={localappdata}\Programs\SNotice
PrivilegesRequired=lowest
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
DisableProgramGroupPage=yes
UninstallDisplayIcon={app}\SNotice.exe
OutputBaseFilename=SNotice-{#Version}-windows-x64-setup
Compression=lzma2
SolidCompression=yes

[Files]
Source: "{#Bundle}\SNotice.exe"; DestDir: "{app}"; Flags: ignoreversion
Source: "{#Bundle}\CREDITS.txt"; DestDir: "{app}"; Flags: ignoreversion

[Icons]
Name: "{userprograms}\SNotice"; Filename: "{app}\SNotice.exe"
