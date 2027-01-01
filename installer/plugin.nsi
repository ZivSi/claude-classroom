; The Windows installer of the plugin for T3 Code. scripts/publish.sh builds it. It asks one thing and needs no administrator:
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
Var Title
!define MUI_FINISHPAGE_TITLE "$Title"
!define MUI_FINISHPAGE_TEXT_LARGE
Var Steps
!define MUI_FINISHPAGE_TEXT "$Steps$\r$\n$\r$\nNew Claude Code sessions appear by themselves."
!insertmacro MUI_PAGE_INSTFILES
!insertmacro MUI_PAGE_FINISH
!insertmacro MUI_UNPAGE_CONFIRM
!insertmacro MUI_UNPAGE_INSTFILES
!insertmacro MUI_LANGUAGE "English"

Section
  StrCpy $Title "The classroom is in T3 Code"
  StrCpy $R8 0
  ${If} ${FileExists} "$INSTDIR\uninstall.exe"
    StrCpy $R8 1
  ${EndIf}
  SetOutPath "$INSTDIR"
  ClearErrors
  File "${FILES}/${REPORTER}"
  File "/oname=LICENSES.txt" "${LICENSES}"
  ${If} ${Errors}
    Abort "The files could not be written to $INSTDIR."
  ${EndIf}
  InitPluginsDir
  nsExec::ExecToLog '"$INSTDIR\${REPORTER}" plugin install --why-file "$PLUGINSDIR\why.txt"'
  Pop $0
  ; The list in this window cuts long lines off.
  StrCpy $R7 ""
  ClearErrors
  FileOpen $1 "$PLUGINSDIR\why.txt" r
  ${IfNot} ${Errors}
    FileReadUTF16LE $1 $R7
    FileClose $1
  ${EndIf}
  ${If} $R7 == ""
    StrCpy $R7 "The list in this window says why."
    ; It says why itself, unless it could not even start.
    ${If} $0 == "error"
      StrCpy $R7 "Windows did not start $INSTDIR\${REPORTER}. Perhaps a virus scanner blocks it."
      DetailPrint "$R7"
    ${ElseIf} $0 < 0
      StrCpy $R7 "$INSTDIR\${REPORTER} crashed (code $0). This setup is broken: get another one."
      DetailPrint "$R7"
    ${EndIf}
  ${EndIf}
  StrCpy $R9 $0
  ${If} $0 = 2
    StrCpy $Title "Almost done: the classroom has not started yet"
    MessageBox MB_OK|MB_ICONINFORMATION "Everything is installed, but the classroom has not started yet. If its page stays empty, restart the computer." /SD IDOK
  ${ElseIf} $0 = 3
    SetDetailsView show
    MessageBox MB_OK|MB_ICONEXCLAMATION "The classroom is installed, but not in T3 Code yet.$\r$\n$\r$\n$R7" /SD IDOK
  ${ElseIf} $0 = 5
    MessageBox MB_OK|MB_ICONINFORMATION "The classroom is installed, but Windows does not start it with the computer. Then it is missing or empty in T3 Code until Claude Code runs.$\r$\n$\r$\nOpen the Task Manager, click Startup apps (Windows 10: Startup) and enable claude-classroom-start." /SD IDOK
  ${ElseIf} $0 != 0
    ; It has put back what it changed. What was installed before is still there, and its uninstaller needs the program.
    ${If} $R8 = 0
      Delete "$INSTDIR\${REPORTER}"
      Delete "$INSTDIR\LICENSES.txt"
      SetOutPath "$TEMP" ; Windows keeps the folder that a program works in.
      RMDir "$INSTDIR"
    ${EndIf}
    SetDetailsView show
    MessageBox MB_OK|MB_ICONEXCLAMATION "The classroom could not be set up.$\r$\n$\r$\n$R7" /SD IDOK
    SetErrorLevel 1
    Abort
  ${EndIf}
  StrCpy $Steps "1. Open T3 Code.$\r$\n2. Click Classroom at the top of the list. Not there? Let the list show all projects.$\r$\n3. Click Open the classroom. Next time, it is already open."
  ${If} $R9 != 3
    nsExec::ExecToLog '"$INSTDIR\${REPORTER}" plugin look'
    Pop $0
    ${If} $0 = 4 ; It is off.
      ; T3 Code forgets which theme it had, so this needs a yes.
      MessageBox MB_YESNO|MB_ICONQUESTION "Let the classroom fill the window of T3 Code by itself?$\r$\n$\r$\nYes is best for most people. T3 Code looks almost as always, light or dark.$\r$\n$\r$\nClick No if you chose a theme of your own in T3 Code. It would be replaced." /SD IDNO IDNO keep
      nsExec::ExecToLog '"$INSTDIR\${REPORTER}" plugin look on'
      Pop $0
      keep:
    ${EndIf}
    ${If} $0 != 0
      StrCpy $Steps "1. Open T3 Code.$\r$\n2. Click Classroom at the top of the list. Not there? Let the list show all projects.$\r$\n3. Click the panel button at the top right, then Maximize beside it. T3 Code remembers that."
    ${EndIf}
  ${EndIf}
  WriteUninstaller "$INSTDIR\uninstall.exe"
  ; After a crash, Windows sends nothing about these to Microsoft.
  WriteRegDWORD HKCU "Software\Microsoft\Windows\Windows Error Reporting\ExcludedApplications" "claude-reporter.exe" 1
  WriteRegDWORD HKCU "Software\Microsoft\Windows\Windows Error Reporting\ExcludedApplications" "claude-classroom-start.exe" 1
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
  StrCpy $R1 "$INSTDIR\${REPORTER}"
  ${IfNot} ${FileExists} $R1
    CopyFiles /SILENT "$PROFILE\.claude-classroom\bin\${REPORTER}" "$R1" ; What the hooks run. It cannot delete itself, but this copy can delete it.
  ${EndIf}
  StrCpy $R2 ""
  ; Without both, only the files here are left to remove.
  ${DoWhile} ${FileExists} $R1
    nsExec::ExecToLog '"$R1" plugin uninstall$R2'
    Pop $0
    ${If} $0 == 0
      ${ExitDo}
    ${EndIf}
    SetErrorLevel 1
    ${If} $0 == 3
      ; Only T3 Code itself can take the entry out of its list.
      MessageBox MB_ABORTRETRYIGNORE|MB_ICONEXCLAMATION "The Classroom entry is still in T3 Code. Open T3 Code, then click Retry.$\r$\n$\r$\nIf you no longer have T3 Code, click Ignore." /SD IDABORT IDRETRY again IDIGNORE leave
      Abort "Not finished. Open T3 Code, then remove ${APP} again."
      leave:
      StrCpy $R2 " --leave-t3"
    ${Else}
      SetDetailsView show
      MessageBox MB_RETRYCANCEL|MB_ICONEXCLAMATION "${APP} could not be removed. The list in this window says why. Repair that, then click Retry." /SD IDCANCEL IDRETRY again
      Abort "Not finished. Repair that, then remove ${APP} again."
    ${EndIf}
    again:
    SetErrorLevel 0
  ${Loop}
  Delete "$INSTDIR\${REPORTER}"
  Delete "$INSTDIR\LICENSES.txt"
  Delete "$INSTDIR\uninstall.exe"
  RMDir "$INSTDIR"
  DeleteRegValue HKCU "Software\Microsoft\Windows\Windows Error Reporting\ExcludedApplications" "claude-classroom-start.exe"
  DeleteRegKey HKCU "${UNINSTALL}"
SectionEnd
