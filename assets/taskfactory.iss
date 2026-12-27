; The setup program for Windows. Run after a release build: iscc assets\taskfactory.iss
[Setup]
AppName=taskfactory
; Windows shows no version for the app: the update button would leave an old one there.
AppVerName=taskfactory
; Where install.ps1, which the update button runs, puts the app. So it is not a choice.
DefaultDirName={localappdata}\Programs\taskfactory
DisableDirPage=yes
AlwaysShowDirOnReadyPage=yes
DisableProgramGroupPage=yes
PrivilegesRequired=lowest
ArchitecturesAllowed=x64compatible
ShowLanguageDialog=no
WizardStyle=modern
SetupIconFile=icon.ico
UninstallDisplayIcon={app}\taskfactory.exe
OutputDir=..\target\release
OutputBaseFilename=taskfactory-windows-x64-setup

[Languages]
Name: en; MessagesFile: compiler:Default.isl
Name: ko; MessagesFile: compiler:Languages\Korean.isl

[Files]
Source: ..\target\release\taskfactory.exe; DestDir: {app}; Flags: ignoreversion

[Icons]
Name: {userprograms}\taskfactory; Filename: {app}\taskfactory.exe

[Run]
Filename: {app}\taskfactory.exe; Description: {cm:LaunchProgram,taskfactory}; Flags: nowait postinstall skipifsilent

[UninstallDelete]
; What an update set aside.
Type: files; Name: {app}\*.old
