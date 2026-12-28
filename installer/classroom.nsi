; The Windows installer. Build it with scripts/publish.sh, or:
;   makensis -DVERSION=1.0.0 -DFILES=<folder with both .exe files> -DOUT=<setup.exe> -DICON=<app.ico> -DSIDE=<side.bmp>
;     -DLICENSES=<LICENSES.txt> installer/classroom.nsi
; It installs for the current user only, so Windows asks for no administrator. The one exception is the firewall, a choice
; of its own that opens one such question.
Unicode true
Target amd64-unicode
SetCompressor /SOLID lzma
!include MUI2.nsh
!include LogicLib.nsh
!include Sections.nsh
!include FileFunc.nsh
!include WinVer.nsh

!define APP "Claude Classroom"
!define EXE "ClaudeClassroom.exe"
!define REPORTER "claude-reporter.exe"
!define UNINSTALL "Software\Microsoft\Windows\CurrentVersion\Uninstall\ClaudeClassroom"
!define RUN "Software\Microsoft\Windows\CurrentVersion\Run"

Name "${APP}"
OutFile "${OUT}"
InstallDir "$LOCALAPPDATA\Programs\ClaudeClassroom"
InstallDirRegKey HKCU "Software\ClaudeClassroom" "Folder"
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
!define MUI_UNWELCOMEFINISHPAGE_BITMAP "${SIDE}"
!define MUI_ABORTWARNING
!define MUI_WELCOMEPAGE_TEXT "This installs ${APP} ${VERSION} for you. Windows asks for an administrator only if you let other computers connect.$\r$\n$\r$\nIf an older version is open, it will be closed. Your settings and connected computers stay as they are.$\r$\n$\r$\nClick Next to continue."
!define MUI_COMPONENTSPAGE_SMALLDESC
!define MUI_FINISHPAGE_RUN "$INSTDIR\${EXE}"
!define MUI_FINISHPAGE_RUN_TEXT "Start ${APP}"
!define MUI_FINISHPAGE_TEXT "${APP} is in your Start menu.$\r$\n$\r$\nIn the app, click Connect, then Connect this computer. New sessions then appear by themselves."
!insertmacro MUI_PAGE_WELCOME
!insertmacro MUI_PAGE_COMPONENTS
!insertmacro MUI_PAGE_DIRECTORY
!insertmacro MUI_PAGE_INSTFILES
!insertmacro MUI_PAGE_FINISH
!insertmacro MUI_UNPAGE_CONFIRM
!insertmacro MUI_UNPAGE_INSTFILES
!insertmacro MUI_LANGUAGE "English"

; Asks the app to close, as a click on its × would, so that it saves everything. Files in use cannot be replaced.
!macro CLOSE_APP un
Function ${un}CloseApp
  StrCpy $R1 0
  ${Do}
    ; Nothing there, or nobody uses it
    ${IfNot} ${FileExists} "$INSTDIR\${EXE}"
      Return
    ${EndIf}
    ClearErrors
    FileOpen $R0 "$INSTDIR\${EXE}" a
    ${IfNot} ${Errors}
      FileClose $R0
      Return
    ${EndIf}
    IntOp $R0 $R1 % 10
    ${If} $R0 = 0
      ; By its kind first: a note on the screen can have the same title.
      FindWindow $R0 "ClaudeClassroomWindow"
      ${If} $R0 = 0
        FindWindow $R0 "" "${APP}"
      ${EndIf}
      ${If} $R0 <> 0
        System::Call "user32::PostMessageW(p R0, i 0x10, p 0, p 0)"
      ${EndIf}
    ${EndIf}
    ${If} $R1 >= 40
      MessageBox MB_RETRYCANCEL|MB_ICONEXCLAMATION "${APP} is still open. Close it, then click Retry." /SD IDCANCEL IDRETRY again
      Abort "${APP} is still open."
      again:
      StrCpy $R1 0
    ${EndIf}
    Sleep 250
    IntOp $R1 $R1 + 1
  ${Loop}
FunctionEnd
!macroend
!insertmacro CLOSE_APP ""
!insertmacro CLOSE_APP "un."

Section "${APP}" SecApp
  SectionIn RO
  Call CloseApp
  SetOutPath "$INSTDIR"
  ClearErrors
  File "${FILES}/${EXE}"
  File "${FILES}/${REPORTER}"
  File "/oname=LICENSES.txt" "${LICENSES}"
  ${If} ${Errors}
    Abort "The files could not be written to $INSTDIR."
  ${EndIf}
  ; Claude Code runs a copy of the reporter, if this computer is connected. It gets the new version, too.
  nsExec::Exec '"$INSTDIR\${REPORTER}" update'
  Pop $0
  ${If} $0 != 0
    DetailPrint "The reporter could not be updated. In the app, click Connect, then Connect this computer."
  ${EndIf}
  WriteUninstaller "$INSTDIR\uninstall.exe"
  CreateShortCut "$SMPROGRAMS\${APP}.lnk" "$INSTDIR\${EXE}"
  WriteRegStr HKCU "Software\ClaudeClassroom" "Folder" "$INSTDIR"
  ; After a crash, Windows sends nothing about these to Microsoft.
  WriteRegDWORD HKCU "Software\Microsoft\Windows\Windows Error Reporting\ExcludedApplications" "${EXE}" 1
  WriteRegDWORD HKCU "Software\Microsoft\Windows\Windows Error Reporting\ExcludedApplications" "${REPORTER}" 1
  WriteRegStr HKCU "${UNINSTALL}" "DisplayName" "${APP}"
  WriteRegStr HKCU "${UNINSTALL}" "DisplayVersion" "${VERSION}"
  WriteRegStr HKCU "${UNINSTALL}" "DisplayIcon" "$INSTDIR\${EXE}"
  WriteRegStr HKCU "${UNINSTALL}" "InstallLocation" "$INSTDIR"
  WriteRegStr HKCU "${UNINSTALL}" "UninstallString" '"$INSTDIR\uninstall.exe"'
  WriteRegStr HKCU "${UNINSTALL}" "QuietUninstallString" '"$INSTDIR\uninstall.exe" /S'
  WriteRegDWORD HKCU "${UNINSTALL}" "NoModify" 1
  WriteRegDWORD HKCU "${UNINSTALL}" "NoRepair" 1
  ${GetSize} "$INSTDIR" "/S=0K" $0 $1 $2
  IntFmt $0 "0x%08X" $0
  WriteRegDWORD HKCU "${UNINSTALL}" "EstimatedSize" $0
SectionEnd

Section "Shortcut on the desktop" SecDesktop
  CreateShortCut "$DESKTOP\${APP}.lnk" "$INSTDIR\${EXE}"
SectionEnd

Section /o "Start with Windows" SecStart
  WriteRegStr HKCU "${RUN}" "ClaudeClassroom" '"$INSTDIR\${EXE}"'
SectionEnd

Section "Let other computers connect (firewall)" SecFirewall
  ReadRegStr $0 HKCU "Software\ClaudeClassroom" "Firewall"
  ReadRegStr $1 HKCU "Software\ClaudeClassroom" "FirewallRule"
  ${If} "$0|$1" != "$INSTDIR|localsubnet"
  ${AndIfNot} ${Silent}
    DetailPrint "Allowing connections from private networks..."
    ; First the rules that Windows itself made for this program, because one that blocks would win.
    ClearErrors
    ExecShellWait "runas" "$SYSDIR\cmd.exe" '/c "netsh advfirewall firewall delete rule name=all program="$INSTDIR\${EXE}" & netsh advfirewall firewall add rule name="${APP}" dir=in action=allow program="$INSTDIR\${EXE}" protocol=TCP profile=private remoteip=localsubnet"' SW_HIDE
    ${If} ${Errors}
      DetailPrint "Not allowed. Windows will ask when the app starts."
    ${Else}
      WriteRegStr HKCU "Software\ClaudeClassroom" "Firewall" "$INSTDIR"
      WriteRegStr HKCU "Software\ClaudeClassroom" "FirewallRule" "localsubnet"
    ${EndIf}
  ${EndIf}
SectionEnd

LangString DescApp ${LANG_ENGLISH} "The app, and the reporter that connects computers to it."
LangString DescDesktop ${LANG_ENGLISH} "Puts an icon on your desktop."
LangString DescStart ${LANG_ENGLISH} "Opens the classroom when you sign in."
LangString DescFirewall ${LANG_ENGLISH} "Only from your own private network. Windows asks for an administrator once. Without this, Windows asks when the app starts."
!insertmacro MUI_FUNCTION_DESCRIPTION_BEGIN
  !insertmacro MUI_DESCRIPTION_TEXT ${SecApp} $(DescApp)
  !insertmacro MUI_DESCRIPTION_TEXT ${SecDesktop} $(DescDesktop)
  !insertmacro MUI_DESCRIPTION_TEXT ${SecStart} $(DescStart)
  !insertmacro MUI_DESCRIPTION_TEXT ${SecFirewall} $(DescFirewall)
!insertmacro MUI_FUNCTION_DESCRIPTION_END

Function .onInit
  ${IfNot} ${AtLeastWin10}
    MessageBox MB_OK|MB_ICONSTOP "${APP} needs Windows 10 or 11." /SD IDOK
    Abort
  ${EndIf}
  ; An update keeps the earlier choices.
  ReadRegStr $0 HKCU "${UNINSTALL}" "UninstallString"
  ${If} $0 != ""
    ${IfNot} ${FileExists} "$DESKTOP\${APP}.lnk"
      !insertmacro UnselectSection ${SecDesktop}
    ${EndIf}
    ReadRegStr $0 HKCU "${RUN}" "ClaudeClassroom"
    ${If} $0 != ""
      !insertmacro SelectSection ${SecStart}
    ${EndIf}
  ${EndIf}
FunctionEnd

; Someone who removed a tick during an update wants it gone.
Function .onInstSuccess
  ${IfNot} ${SectionIsSelected} ${SecDesktop}
    Delete "$DESKTOP\${APP}.lnk"
  ${EndIf}
  ${IfNot} ${SectionIsSelected} ${SecStart}
    DeleteRegValue HKCU "${RUN}" "ClaudeClassroom"
  ${EndIf}
FunctionEnd

Section "Uninstall"
  Call un.CloseApp
  ${If} ${FileExists} "$PROFILE\.claude\claude-classroom.json"
    MessageBox MB_YESNO|MB_ICONQUESTION "Claude Code on this computer reports to a classroom. Disconnect it, too?$\r$\n$\r$\nChoose No if it reports to the app on another computer." /SD IDNO IDNO keepReporter
    nsExec::ExecToLog '"$INSTDIR\${REPORTER}" uninstall'
    Pop $0
    keepReporter:
  ${EndIf}
  ReadRegStr $0 HKCU "Software\ClaudeClassroom" "Firewall"
  ${If} $0 != ""
  ${AndIfNot} ${Silent}
    ExecShellWait "runas" "$SYSDIR\cmd.exe" '/c "netsh advfirewall firewall delete rule name="${APP}" program="$0\${EXE}""' SW_HIDE
  ${EndIf}
  ; Only our own files: the folder was the person's choice.
  Delete "$INSTDIR\${EXE}"
  Delete "$INSTDIR\${REPORTER}"
  Delete "$INSTDIR\LICENSES.txt"
  Delete "$INSTDIR\uninstall.exe"
  RMDir "$INSTDIR"
  Delete "$SMPROGRAMS\${APP}.lnk"
  Delete "$DESKTOP\${APP}.lnk"
  DeleteRegValue HKCU "${RUN}" "ClaudeClassroom"
  DeleteRegValue HKCU "Software\Microsoft\Windows\Windows Error Reporting\ExcludedApplications" "${EXE}"
  DeleteRegKey HKCU "${UNINSTALL}"
  DeleteRegKey HKCU "Software\ClaudeClassroom"
  ${If} ${FileExists} "$APPDATA\ClaudeClassroom\settings.json"
    MessageBox MB_YESNO|MB_ICONQUESTION|MB_DEFBUTTON2 "Also delete your settings and the pairing key?$\r$\n$\r$\nChoose No if you want to install ${APP} again: connected computers will then still work." /SD IDNO IDNO keepSettings
    Delete "$APPDATA\ClaudeClassroom\*.json"
    Delete "$APPDATA\ClaudeClassroom\*.damaged"
    Delete "$APPDATA\ClaudeClassroom\*.before"
    Delete "$APPDATA\ClaudeClassroom\*.tmp"
    RMDir "$APPDATA\ClaudeClassroom"
    keepSettings:
  ${EndIf}
SectionEnd
