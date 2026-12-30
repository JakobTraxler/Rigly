Unicode true
!include MUI2.nsh
!include x64.nsh
!include FileFunc.nsh
!include LogicLib.nsh
Name "Rigly"
OutFile "..\Rigly-Setup.exe"
InstallDir "$PROGRAMFILES64\Rigly"
RequestExecutionLevel admin
SetCompressor /SOLID lzma
!define MUI_ICON "..\assets\rigly.ico"
!define MUI_UNICON "..\assets\rigly.ico"
!define MUI_ABORTWARNING
!define MUI_FINISHPAGE_RUN "$INSTDIR\Rigly.exe"
!define MUI_FINISHPAGE_RUN_TEXT "Rigly jetzt starten"
!insertmacro MUI_PAGE_WELCOME
!insertmacro MUI_PAGE_INSTFILES
!insertmacro MUI_PAGE_FINISH
!insertmacro MUI_UNPAGE_CONFIRM
!insertmacro MUI_UNPAGE_INSTFILES
!insertmacro MUI_LANGUAGE "German"
VIProductVersion "${V}.0"
VIAddVersionKey /LANG=1031 "ProductName" "Rigly"
VIAddVersionKey /LANG=1031 "FileDescription" "Rigly Setup"
VIAddVersionKey /LANG=1031 "FileVersion" "${V}"
VIAddVersionKey /LANG=1031 "LegalCopyright" "Jakob Traxler"
!define U "Software\Microsoft\Windows\CurrentVersion\Uninstall\Rigly"

!macro FREI un
Function ${un}Frei
  ; läuft Rigly noch, ist die Datei gesperrt
  StrCpy $1 0
  nochmal:
  ClearErrors
  IfFileExists "$INSTDIR\Rigly.exe" 0 gut
  FileOpen $0 "$INSTDIR\Rigly.exe" a
  IfErrors besetzt
  FileClose $0
  IfFileExists "$INSTDIR\Sensoren\RiglySensoren.exe" 0 gut
  FileOpen $0 "$INSTDIR\Sensoren\RiglySensoren.exe" a
  IfErrors 0 zu
  besetzt:
  ; kurz warten: nach dem Schließen braucht Windows einen Moment, beim Update sowieso
  IntOp $1 $1 + 1
  IntCmp $1 40 0 warte 0
  StrCpy $1 0
  MessageBox MB_RETRYCANCEL|MB_ICONEXCLAMATION "Rigly läuft noch. Bitte schließen und dann auf „Wiederholen“ klicken." /SD IDCANCEL IDRETRY nochmal
  SetErrorLevel 5
  Abort
  warte:
  Sleep 500
  Goto nochmal
  zu:
  FileClose $0
  gut:
FunctionEnd
!macroend
!insertmacro FREI ""
!insertmacro FREI "un."

Function .onInit
  ${IfNot} ${RunningX64}
    MessageBox MB_ICONSTOP "Rigly braucht ein 64-Bit-Windows ab Version 10."
    Abort
  ${EndIf}
  SetRegView 64
FunctionEnd
Function un.onInit
  SetRegView 64
FunctionEnd

Section
  Call Frei
  SetShellVarContext all
  SetOutPath "$INSTDIR\Sensoren"
  File "..\dist\Sensoren\*.*"
  SetOutPath "$INSTDIR"
  File "..\dist\Rigly.exe"
  WriteUninstaller "$INSTDIR\Deinstallieren.exe"
  ; „Ohne Nachfrage starten“ bleibt über Updates hinweg eingeschaltet
  nsExec::Exec '"$SYSDIR\schtasks.exe" /query /tn "Rigly ohne Nachfrage"'
  Pop $4
  ${If} $4 == 0
    CreateShortcut "$SMPROGRAMS\Rigly.lnk" "$WINDIR\System32\schtasks.exe" '/run /tn "Rigly ohne Nachfrage"' "$INSTDIR\Rigly.exe" 0 SW_SHOWMINIMIZED
    CreateShortcut "$DESKTOP\Rigly.lnk" "$WINDIR\System32\schtasks.exe" '/run /tn "Rigly ohne Nachfrage"' "$INSTDIR\Rigly.exe" 0 SW_SHOWMINIMIZED
  ${Else}
    CreateShortcut "$SMPROGRAMS\Rigly.lnk" "$INSTDIR\Rigly.exe"
    CreateShortcut "$DESKTOP\Rigly.lnk" "$INSTDIR\Rigly.exe"
  ${EndIf}
  WriteRegStr HKLM "${U}" "DisplayName" "Rigly"
  WriteRegStr HKLM "${U}" "DisplayVersion" "${V}"
  WriteRegStr HKLM "${U}" "Publisher" "Jakob Traxler"
  WriteRegStr HKLM "${U}" "DisplayIcon" "$INSTDIR\Rigly.exe"
  WriteRegStr HKLM "${U}" "InstallLocation" "$INSTDIR"
  WriteRegStr HKLM "${U}" "UninstallString" '"$INSTDIR\Deinstallieren.exe"'
  WriteRegDWORD HKLM "${U}" "NoModify" 1
  WriteRegDWORD HKLM "${U}" "NoRepair" 1
  SectionGetSize 0 $0
  WriteRegDWORD HKLM "${U}" "EstimatedSize" $0
  ; nach einem Update gleich wieder öffnen
  ${GetParameters} $2
  ClearErrors
  ${GetOptions} $2 "/UPDATE" $3
  ${IfNot} ${Errors}
    Exec '"$INSTDIR\Rigly.exe"'
  ${EndIf}
SectionEnd

Section Uninstall
  Call un.Frei
  SetShellVarContext all
  Delete "$SMPROGRAMS\Rigly.lnk"
  Delete "$DESKTOP\Rigly.lnk"
  Delete "$INSTDIR\Sensoren\*.dll"
  Delete "$INSTDIR\Sensoren\RiglySensoren.exe"
  Delete "$INSTDIR\Sensoren\RiglySensoren.exe.config"
  Delete "$INSTDIR\Sensoren\LICENSE"
  RMDir "$INSTDIR\Sensoren"
  Delete "$INSTDIR\Update\Rigly-Setup.exe"
  RMDir "$INSTDIR\Update"
  Delete "$INSTDIR\Rigly.exe"
  Delete "$INSTDIR\Deinstallieren.exe"
  RMDir "$INSTDIR"
  nsExec::Exec '"$SYSDIR\schtasks.exe" /delete /tn "Rigly ohne Nachfrage" /f'
  Pop $4
  DeleteRegKey HKLM "${U}"
SectionEnd
