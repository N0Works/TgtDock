Unicode true
!include "MUI2.nsh"
!define APP "TgtDock Client"
!define HOME "$LOCALAPPDATA\Programs\${APP}"
!define REGKEY "Software\Microsoft\Windows\CurrentVersion\Uninstall\TgtDockClient"
!define MUI_ICON "src\icon.ico"
!define MUI_UNICON "src\icon.ico"
!define MUI_LANGDLL_REGISTRY_ROOT HKCU
!define MUI_LANGDLL_REGISTRY_KEY "${REGKEY}"
!define MUI_LANGDLL_REGISTRY_VALUENAME "InstallerLanguage"
!define MUI_LANGDLL_ALWAYSSHOW
Name "${APP}"
OutFile "..\dist\TgtDock-Client-Setup-x64.exe"
InstallDir "${HOME}"
RequestExecutionLevel user
SetCompressor /SOLID lzma
ShowInstDetails show
!insertmacro MUI_PAGE_WELCOME
!insertmacro MUI_PAGE_INSTFILES
!define MUI_FINISHPAGE_SHOWREADME
!define MUI_FINISHPAGE_SHOWREADME_TEXT "$(DesktopShortcut)"
!define MUI_FINISHPAGE_SHOWREADME_FUNCTION CreateDesktopShortcut
!insertmacro MUI_PAGE_FINISH
!insertmacro MUI_UNPAGE_CONFIRM
!insertmacro MUI_UNPAGE_INSTFILES
!insertmacro MUI_LANGUAGE "English"
!insertmacro MUI_LANGUAGE "Korean"
LangString DesktopShortcut ${LANG_ENGLISH} "Create a desktop shortcut"
LangString DesktopShortcut ${LANG_KOREAN} "바탕 화면에 바로 가기 만들기"
LangString ShortcutError ${LANG_ENGLISH} "Could not create the desktop shortcut."
LangString ShortcutError ${LANG_KOREAN} "바탕 화면에 바로 가기를 만들지 못했습니다."

Function .onInit
    !insertmacro MUI_LANGDLL_DISPLAY
FunctionEnd

Function un.onInit
    !insertmacro MUI_UNGETLANGUAGE
FunctionEnd

Function CreateDesktopShortcut
    IfFileExists "$DESKTOP\${APP}.lnk" done
    ClearErrors
    CreateShortcut "$DESKTOP\${APP}.lnk" "$INSTDIR\TgtDock-Client.exe"
    IfErrors failed
    WriteRegDWORD HKCU "${REGKEY}" "DesktopShortcut" 1
    Goto done
    failed:
        MessageBox MB_ICONEXCLAMATION|MB_OK "$(ShortcutError)"
    done:
FunctionEnd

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
    ReadRegDWORD $0 HKCU "${REGKEY}" "DesktopShortcut"
    StrCmp $0 1 0 +2
        Delete "$DESKTOP\${APP}.lnk"
    DeleteRegKey HKCU "${REGKEY}"
    Delete "$INSTDIR\Uninstall.exe"
    RMDir "$INSTDIR"
    Goto done
    failed:
        Abort
    done:
SectionEnd
