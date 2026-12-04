; Installer di KnowledgeBaseAssistant per Windows (Inno Setup 6).
; Compilazione: iscc /DAppVersion=1.2.3 installer\windows\kba.iss
; L'app si installa per l'utente corrente (niente permessi di amministratore),
; così gli aggiornamenti dall'app non chiedono conferme. I dati dell'utente
; stanno in %APPDATA% e non vengono mai toccati né dall'installazione né
; dalla disinstallazione.

#ifndef AppVersion
  #define AppVersion "0.0.0"
#endif
#define AppName "KnowledgeBaseAssistant"
#define AppExe "KnowledgeBaseAssistant.exe"

[Setup]
; Identificativo fisso: non cambiarlo, serve a riconoscere le installazioni
; precedenti negli aggiornamenti.
AppId={{3189B59B-053E-4729-98DB-409B82A6FDBD}
AppName={#AppName}
AppVersion={#AppVersion}
AppVerName={#AppName} {#AppVersion}
AppPublisher=Lotho33
AppPublisherURL=https://github.com/Lotho33/KnowledgeBaseAssistant
AppUpdatesURL=https://github.com/Lotho33/KnowledgeBaseAssistant/releases
DefaultDirName={localappdata}\Programs\{#AppName}
DisableDirPage=yes
DisableProgramGroupPage=yes
PrivilegesRequired=lowest
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
OutputDir=..\..\dist
OutputBaseFilename={#AppName}-Setup-{#AppVersion}
SetupIconFile=..\..\windows\runner\resources\app_icon.ico
UninstallDisplayIcon={app}\{#AppExe}
Compression=lzma2/max
SolidCompression=yes
WizardStyle=modern
CloseApplications=yes
RestartApplications=no

[Languages]
Name: "italian"; MessagesFile: "compiler:Languages\Italian.isl"

[Tasks]
Name: "desktopicon"; Description: "{cm:CreateDesktopIcon}"; GroupDescription: "{cm:AdditionalIcons}"

[InstallDelete]
; File della versione precedente che potrebbero non esistere più.
Type: filesandordirs; Name: "{app}\data"

[Files]
Source: "..\..\build\windows\x64\runner\Release\*"; DestDir: "{app}"; Flags: ignoreversion recursesubdirs createallsubdirs

[Icons]
Name: "{autoprograms}\{#AppName}"; Filename: "{app}\{#AppExe}"
Name: "{autodesktop}\{#AppName}"; Filename: "{app}\{#AppExe}"; Tasks: desktopicon

[Run]
; Anche nell'installazione silenziosa (aggiornamento dall'app) l'app si riapre.
Filename: "{app}\{#AppExe}"; Description: "{cm:LaunchProgram,{#AppName}}"; Flags: nowait postinstall
