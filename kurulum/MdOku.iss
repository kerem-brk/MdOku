; MdOku kurulumu. Yönetici izni istemez, yalnızca kurulumu yapan kullanıcıya kurar.
; Derleme:  ISCC.exe /DVersion=1.1.0 kurulum\MdOku.iss
#ifndef Version
  #define Version "1.1.0"
#endif
#ifndef Exe
  #define Exe "..\target\release\MdOku.exe"
#endif

[Setup]
AppId={{7C1B9C5E-3D0F-4B7A-9E57-5A3C6B1F2D84}
AppName=MdOku
AppVersion={#Version}
AppPublisher=MdOku
DefaultDirName={localappdata}\Programs\MdOku
DisableProgramGroupPage=yes
DisableDirPage=yes
PrivilegesRequired=lowest
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
MinVersion=10.0.17763
OutputDir=cikti
OutputBaseFilename=MdOku-{#Version}-kurulum
SetupIconFile=..\simge.ico
UninstallDisplayIcon={app}\MdOku.exe
Compression=lzma2
SolidCompression=yes
WizardStyle=modern
ChangesAssociations=yes
CloseApplications=yes

[Languages]
Name: "tr"; MessagesFile: "compiler:Languages\Turkish.isl"
Name: "en"; MessagesFile: "compiler:Default.isl"

[Files]
Source: "{#Exe}"; DestDir: "{app}"; Flags: ignoreversion
Source: "..\LICENSE"; DestDir: "{app}"; Flags: ignoreversion
Source: "..\THIRD-PARTY.md"; DestDir: "{app}"; Flags: ignoreversion

[Icons]
Name: "{autoprograms}\MdOku"; Filename: "{app}\MdOku.exe"

[Registry]
; "Birlikte aç" listesine ekler. Varsayılan uygulamayı değiştirmez; o seçim kullanıcınındır.
Root: HKCU; Subkey: "Software\Classes\MdOku.Belge"; ValueType: string; ValueData: "Markdown"; Flags: uninsdeletekey
Root: HKCU; Subkey: "Software\Classes\MdOku.Belge\DefaultIcon"; ValueType: string; ValueData: "{app}\MdOku.exe,0"
Root: HKCU; Subkey: "Software\Classes\MdOku.Belge\shell\open\command"; ValueType: string; ValueData: """{app}\MdOku.exe"" ""%1"""
Root: HKCU; Subkey: "Software\Classes\.md\OpenWithProgids"; ValueType: string; ValueName: "MdOku.Belge"; ValueData: ""; Flags: uninsdeletevalue
Root: HKCU; Subkey: "Software\Classes\.markdown\OpenWithProgids"; ValueType: string; ValueName: "MdOku.Belge"; ValueData: ""; Flags: uninsdeletevalue

[Run]
Filename: "{app}\MdOku.exe"; Flags: nowait postinstall skipifsilent; Description: "{cm:LaunchProgram,MdOku}"

[UninstallDelete]
; Ayarlar ve son açılan dosyaların listesi
Type: filesandordirs; Name: "{localappdata}\MdOku"
