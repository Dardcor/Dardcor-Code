[Setup]
AppId=DardcorCodeNative
AppName=Dardcor Code
AppVersion={#ReleaseVersion}
AppPublisher=Dardcor Corporation
DefaultDirName={localappdata}\Programs\Dardcor Code
DefaultGroupName=Dardcor Code
PrivilegesRequired=lowest
ArchitecturesAllowed={#PackageArch}
OutputDir=..\..\release_assets
OutputBaseFilename=Dardcor-Code_{#ReleaseVersion}_{#PackageArch}-setup
SetupIconFile=..\..\crates\dardcor-editor\assets\dardcor-code.ico
UninstallDisplayIcon={app}\dardcor-code.exe
Compression=lzma2
SolidCompression=yes
[Files]
Source: "..\..\target\release\dardcor-code.exe"; DestDir: "{app}"; Flags: ignoreversion
Source: "..\..\LICENSE.txt"; DestDir: "{app}"
Source: "..\..\ThirdPartyNotices.txt"; DestDir: "{app}"
[Icons]
Name: "{group}\Dardcor Code"; Filename: "{app}\dardcor-code.exe"
