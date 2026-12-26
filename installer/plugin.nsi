; The Windows installer of the plugin for T3 Code. scripts/publish.sh builds it. It asks nothing and needs no administrator:
; `claude-reporter plugin install` does the work, and this gives it an entry among the installed apps of Windows.
;   makensis -DVERSION=1.0.0 -DFILES=<folder with claude-reporter.exe> -DOUT=<setup.exe> -DICON=<app.ico> -DSIDE=<side.bmp>
;     -DLICENSES=<LICENSES.txt> installer/plugin.nsi
Unicode true
Target amd64-unicode
SetCompressor /SOLID lzma
!include MUI2.nsh
!include LogicLib.nsh
!include FileFunc.nsh
!include WinVer.nsh

!define APP "Claude Classroom for T3 Code"
!define REPORTER "claude-reporter.exe"
!define UNINSTALL "Software\Microsoft\Windows\CurrentVersion\Uninstall\ClaudeClassroomForT3Code"

Name "${APP}"
OutFile "${OUT}"
InstallDir "$LOCALAPPDATA\Programs\ClaudeClassroomForT3Code"
RequestExecutionLevel user
ManifestDPIAware true
BrandingText "${APP} ${VERSION}"
VIProductVersion "${VERSION}.0"
VIAddVersionKey "ProductName" "${APP}"
VIAddVersionKey "FileDescription" "${APP} Setup"
VIAddVersionKey "FileVersion" "${VERSION}"
VIAddVersionKey "ProductVersion" "${VERSION}"
VIAddVersionKey "LegalCopyright" ""

!define MUI_ICON "${ICON}"
!define MUI_UNICON "${ICON}"
!define MUI_WELCOMEFINISHPAGE_BITMAP "${SIDE}"
!define MUI_FINISHPAGE_TITLE "The classroom is in T3 Code"
!define MUI_FINISHPAGE_TEXT_LARGE
!define MUI_FINISHPAGE_TEXT "Open T3 Code and click the pink Classroom at the top of the list.$\r$\n$\r$\nOnly the first time:$\r$\n1. Open the panel at the top right and click Maximize.$\r$\n2. In Settings, Appearance, choose the theme T3 Code + Classroom. It makes the button bold.$\r$\n$\r$\nNew Claude Code sessions appear by themselves."
!insertmacro MUI_PAGE_INSTFILES
!insertmacro MUI_PAGE_FINISH
!insertmacro MUI_UNPAGE_CONFIRM
!insertmacro MUI_UNPAGE_INSTFILES
!insertmacro MUI_LANGUAGE "English"

Section
  SetOutPath "$INSTDIR"
  ClearErrors
  File "${FILES}/${REPORTER}"
  File "/oname=LICENSES.txt" "${LICENSES}"
  ${If} ${Errors}
    Abort "The files could not be written to $INSTDIR."
  ${EndIf}
  nsExec::ExecToLog '"$INSTDIR\${REPORTER}" plugin install'
  Pop $0
  StrCpy $R9 $0
  ${If} $0 = 2
    MessageBox MB_OK|MB_ICONINFORMATION "Everything is installed, but the classroom has not started yet. If its page stays empty, restart the computer." /SD IDOK
  ${ElseIf} $0 = 3
    SetDetailsView show
    MessageBox MB_OK|MB_ICONEXCLAMATION "The classroom could not be added to T3 Code yet. Install T3 Code or open it once, then run this setup again." /SD IDOK
  ${ElseIf} $0 != 0
    ; It has put back what it changed.
    Delete "$INSTDIR\${REPORTER}"
    Delete "$INSTDIR\LICENSES.txt"
    RMDir "$INSTDIR"
    SetDetailsView show
    MessageBox MB_OK|MB_ICONEXCLAMATION "The classroom could not be set up. The list in this window says why." /SD IDOK
    SetErrorLevel 1
    Abort
  ${EndIf}
  WriteUninstaller "$INSTDIR\uninstall.exe"
  WriteRegStr HKCU "${UNINSTALL}" "DisplayName" "${APP}"
  WriteRegStr HKCU "${UNINSTALL}" "DisplayVersion" "${VERSION}"
  WriteRegStr HKCU "${UNINSTALL}" "DisplayIcon" "$INSTDIR\uninstall.exe"
  WriteRegStr HKCU "${UNINSTALL}" "InstallLocation" "$INSTDIR"
  WriteRegStr HKCU "${UNINSTALL}" "UninstallString" '"$INSTDIR\uninstall.exe"'
  WriteRegStr HKCU "${UNINSTALL}" "QuietUninstallString" '"$INSTDIR\uninstall.exe" /S'
  WriteRegDWORD HKCU "${UNINSTALL}" "NoModify" 1
  WriteRegDWORD HKCU "${UNINSTALL}" "NoRepair" 1
  ${GetSize} "$INSTDIR" "/S=0K" $0 $1 $2
  IntFmt $0 "0x%08X" $0
  WriteRegDWORD HKCU "${UNINSTALL}" "EstimatedSize" $0
  ${If} $R9 = 3
    SetErrorLevel 3
    Quit ; The last page would say that it is in T3 Code.
  ${EndIf}
SectionEnd

Function .onInit
  ${IfNot} ${AtLeastWin10}
    MessageBox MB_OK|MB_ICONSTOP "${APP} needs Windows 10 or 11." /SD IDOK
    Abort
  ${EndIf}
FunctionEnd

Section "Uninstall"
  ${Do}
    nsExec::ExecToLog '"$INSTDIR\${REPORTER}" plugin uninstall'
    Pop $0
    ${If} $0 == 0
      ${ExitDo}
    ${EndIf}
    ; Only T3 Code itself can take the entry out of its list.
    MessageBox MB_RETRYCANCEL|MB_ICONEXCLAMATION "The Classroom entry is still in T3 Code. Open T3 Code, then click Retry." /SD IDCANCEL IDRETRY again
    SetErrorLevel 1
    Abort "Not finished. Open T3 Code, then remove ${APP} again."
    again:
  ${Loop}
  Delete "$INSTDIR\${REPORTER}"
  Delete "$INSTDIR\LICENSES.txt"
  Delete "$INSTDIR\uninstall.exe"
  RMDir "$INSTDIR"
  DeleteRegKey HKCU "${UNINSTALL}"
SectionEnd
