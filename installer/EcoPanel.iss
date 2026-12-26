; Instalador de EcoPanel. Se compila con compilar.ps1
#define Version "1.2.1"
#ifndef Exe
  #define Exe "..\target\release\ecopanel.exe"
#endif

[Setup]
AppId={{6C1F6B0E-7C0B-4B52-9C55-2E5A3F0D9A71}
AppName=EcoPanel
AppVersion={#Version}
AppVerName=EcoPanel {#Version}
VersionInfoVersion={#Version}
AppPublisher=Omar Ernesto Rivera Hernández
AppCopyright=© 2026 Omar Ernesto Rivera Hernández
DefaultDirName={autopf}\EcoPanel
DisableProgramGroupPage=yes
DisableDirPage=yes
DisableWelcomePage=no
; Por usuario: los planes y el boton de Acciones rapidas no necesitan administrador.
PrivilegesRequired=lowest
MinVersion=10.0.22000
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
WizardStyle=modern dynamic windows11
WizardImageFile=..\assets\instalador-claro.png
WizardImageFileDynamicDark=..\assets\instalador-oscuro.png
WizardSmallImageFile=..\assets\ecopanel-saver-256.png
WizardSmallImageFileDynamicDark=..\assets\ecopanel-saver-256.png
SetupIconFile=..\assets\ecopanel-saver.ico
UninstallDisplayIcon={app}\EcoPanel.exe
OutputDir=..\dist
OutputBaseFilename=EcoPanel-Instalador
Compression=lzma2/max
SolidCompression=yes
CloseApplications=no

[Languages]
Name: "es"; MessagesFile: "compiler:Languages\Spanish.isl"

[Messages]
WelcomeLabel1=Te damos la bienvenida a EcoPanel
WelcomeLabel2=Cambia entre Economizador y Equilibrado con un clic y ajusta cuánto ahorra tu portátil.%n%nSe instalará EcoPanel {#Version} solo para tu usuario.
FinishedLabel=EcoPanel está instalado. Lo encontrarás en la bandeja, junto al reloj, y con Ctrl+Alt+B.%n%nSi activaste el botón de Acciones rápidas (Win+A), está junto a la tuerca. La primera vez puede tardar unos segundos en aparecer.

[Tasks]
Name: "boton"; Description: "Añadir EcoPanel junto a la tuerca de Acciones rápidas (Win+A)"; GroupDescription: "Integración con Windows 11:"
Name: "inicio"; Description: "Iniciar EcoPanel con Windows, antes que los demás programas"; GroupDescription: "Integración con Windows 11:"

[Files]
Source: "{#Exe}"; DestDir: "{app}"; DestName: "EcoPanel.exe"; Flags: ignoreversion

[Icons]
; AppUserModelID debe coincidir con APP_ID en src\integration.rs
Name: "{autoprograms}\EcoPanel"; Filename: "{app}\EcoPanel.exe"; AppUserModelID: "EcoPanel.App"

[Run]
Filename: "{app}\EcoPanel.exe"; Parameters: "--register-button"; StatusMsg: "Añadiendo el botón a Acciones rápidas..."; Tasks: boton; Flags: runhidden
Filename: "{app}\EcoPanel.exe"; Parameters: "--autostart"; Tasks: inicio; Flags: runhidden
Filename: "{app}\EcoPanel.exe"; Description: "Abrir EcoPanel"; Flags: nowait postinstall skipifsilent

[UninstallRun]
Filename: "{app}\EcoPanel.exe"; Parameters: "--quit"; RunOnceId: "Cerrar"; Flags: runhidden
Filename: "{app}\EcoPanel.exe"; Parameters: "--restore"; RunOnceId: "Restaurar"; Flags: runhidden

[UninstallDelete]
Type: files; Name: "{userappdata}\EcoPanel\config.json"
Type: dirifempty; Name: "{userappdata}\EcoPanel"

[Code]
procedure CurUninstallStepChanged(CurUninstallStep: TUninstallStep);
begin
  if CurUninstallStep = usPostUninstall then
    if FileExists(ExpandConstant('{userappdata}\EcoPanel\bateria.json')) then
      if SuppressibleMsgBox('¿Borrar también el historial de batería?' + #13#10#13#10 +
         'Si lo conservas, EcoPanel recordará lo aprendido al reinstalarlo.', mbConfirmation, MB_YESNO or MB_DEFBUTTON2, IDNO) = IDYES then
      begin
        DeleteFile(ExpandConstant('{userappdata}\EcoPanel\bateria.json'));
        RemoveDir(ExpandConstant('{userappdata}\EcoPanel'));
      end;
end;

function PrepareToInstall(var NeedsRestart: Boolean): String;
var
  Code: Integer;
begin
  Result := '';
  if FileExists(ExpandConstant('{app}\EcoPanel.exe')) then
    if Exec(ExpandConstant('{app}\EcoPanel.exe'), '--quit', '', SW_HIDE, ewWaitUntilTerminated, Code) and (Code <> 0) then
      Result := 'EcoPanel sigue abierto. Ciérralo desde la bandeja y vuelve a intentarlo.';
end;
