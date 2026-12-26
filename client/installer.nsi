Unicode true
!include "MUI2.nsh"
!define APP "TgtDock Client"
!define HOME "$LOCALAPPDATA\Programs\${APP}"
!define REGKEY "Software\Microsoft\Windows\CurrentVersion\Uninstall\TgtDockClient"
Name "${APP}"
OutFile "..\dist\TgtDock-Client-Setup-x64.exe"
InstallDir "${HOME}"
RequestExecutionLevel user
SetCompressor /SOLID lzma
ShowInstDetails show
!insertmacro MUI_PAGE_WELCOME
!insertmacro MUI_PAGE_INSTFILES
!insertmacro MUI_PAGE_FINISH
!insertmacro MUI_UNPAGE_CONFIRM
!insertmacro MUI_UNPAGE_INSTFILES
!insertmacro MUI_LANGUAGE "English"
!insertmacro MUI_LANGUAGE "Korean"

Section "${APP}"
    SetShellVarContext current
    StrCpy $INSTDIR "${HOME}"
    SetOutPath "$INSTDIR"
    SetOverwrite on
    ClearErrors
    File /oname=TgtDock-Client.exe "..\dist\TgtDock-Client-Portable-x64.exe"
    File "..\dist\TgtDock-Client-Notices.txt"
    IfErrors failed
    WriteUninstaller "$INSTDIR\Uninstall.exe"
    IfErrors failed
    CreateShortcut "$SMPROGRAMS\${APP}.lnk" "$INSTDIR\TgtDock-Client.exe"
    WriteRegStr HKCU "${REGKEY}" "DisplayName" "${APP}"
    WriteRegStr HKCU "${REGKEY}" "DisplayIcon" "$INSTDIR\TgtDock-Client.exe"
    WriteRegStr HKCU "${REGKEY}" "UninstallString" '"$INSTDIR\Uninstall.exe"'
    WriteRegDWORD HKCU "${REGKEY}" "NoModify" 1
    WriteRegDWORD HKCU "${REGKEY}" "NoRepair" 1
    IfErrors failed done
    failed:
        Abort
    done:
SectionEnd

Section "Uninstall"
    SetShellVarContext current
    StrCmp $INSTDIR "${HOME}" 0 failed
    ClearErrors
    Delete "$INSTDIR\TgtDock-Client.exe"
    IfErrors failed
    Delete "$INSTDIR\TgtDock-Client-Notices.txt"
    Delete "$SMPROGRAMS\${APP}.lnk"
    DeleteRegKey HKCU "${REGKEY}"
    Delete "$INSTDIR\Uninstall.exe"
    RMDir "$INSTDIR"
    Goto done
    failed:
        Abort
    done:
SectionEnd
