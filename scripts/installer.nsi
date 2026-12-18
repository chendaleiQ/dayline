; Generated manifests bind both install and uninstall to the same payload files.
Unicode true
RequestExecutionLevel user
ManifestDPIAware true
SetCompressor /SOLID zlib
Name "Dayline"
OutFile "${OUTPUT}"
InstallDir "$LOCALAPPDATA\Programs\Dayline"
BrandingText "Dayline ${VERSION}"
ShowInstDetails show
ShowUninstDetails show
VIProductVersion "${VERSION}.0"
VIAddVersionKey /LANG=2052 "ProductName" "Dayline"
VIAddVersionKey /LANG=2052 "FileDescription" "Dayline 安装程序"
VIAddVersionKey /LANG=2052 "FileVersion" "${VERSION}"
VIAddVersionKey /LANG=2052 "ProductVersion" "${VERSION}"
VIAddVersionKey /LANG=2052 "LegalCopyright" "Dayline"

!include "MUI2.nsh"
!include "x64.nsh"
!define ARP "Software\Microsoft\Windows\CurrentVersion\Uninstall\Dayline"
!define MUI_ICON "${ICON}"
!define MUI_UNICON "${ICON}"
!define MUI_WELCOMEPAGE_TITLE "安装 Dayline"
!define MUI_WELCOMEPAGE_TEXT "将为当前用户安装 Dayline ${VERSION}、四个核心和五个插件。游戏文件需自行准备。$\r$\n$\r$\n安装位置$\r$\n$INSTDIR$\r$\n$\r$\n安装前请关闭正在运行的启动器和游戏。"
!define MUI_FINISHPAGE_RUN "$INSTDIR\dayline.exe"
!define MUI_FINISHPAGE_RUN_TEXT "启动 Dayline"
!define MUI_FINISHPAGE_RUN_NOTCHECKED
!insertmacro MUI_PAGE_WELCOME
!insertmacro MUI_PAGE_INSTFILES
!insertmacro MUI_PAGE_FINISH
!define MUI_UNCONFIRMPAGE_TEXT_TOP "卸载将移除程序、随附组件及快捷方式，保留个人设置、存档和自行添加的文件。请先退出启动器和游戏。"
!insertmacro MUI_UNPAGE_CONFIRM
!insertmacro MUI_UNPAGE_INSTFILES
!insertmacro MUI_LANGUAGE "SimpChinese"

Function .onInit
    ${IfNot} ${RunningX64}
        MessageBox MB_ICONSTOP "Dayline 需要 64 位 Windows。" /SD IDOK
        Abort
    ${EndIf}
    SetShellVarContext current
    SetRegView 64
    StrCpy $INSTDIR "$LOCALAPPDATA\Programs\Dayline"
FunctionEnd

Function un.onInit
    SetShellVarContext current
    SetRegView 64
    StrCmp $INSTDIR "$LOCALAPPDATA\Programs\Dayline" +3
    MessageBox MB_ICONSTOP "卸载路径与当前用户的安装目录不符，已停止卸载。" /SD IDOK
    Abort
FunctionEnd

; Refuse to follow a junction or symlink into another directory.
!macro CheckDir Directory
    System::Call 'kernel32::GetFileAttributesW(w "${Directory}") i .r0'
    ${If} $0 != -1
        IntOp $0 $0 & 0x400
        ${If} $0 != 0
            MessageBox MB_ICONSTOP "目录包含链接，已停止操作。$\r$\n${Directory}" /SD IDOK
            Abort
        ${EndIf}
    ${EndIf}
!macroend

; Check existing files before writing, including the uninstaller. Enumerate
; each managed directory once to keep NSIS headers small.
!macro CheckTree Directory
    !insertmacro CheckDir "${Directory}"
    FindFirst $R1 $R2 "${Directory}\*"
    ${While} $R2 != ""
        !insertmacro CheckDir "${Directory}\$R2"
        FindNext $R1 $R2
    ${EndWhile}
    FindClose $R1
!macroend

Function .onInstFailed
    SetErrorLevel 1
FunctionEnd

Section "Dayline"
    !include "${GUARDS}"
    SetOverwrite on
    ClearErrors
    !include "${INSTALL_FILES}"
    IfErrors 0 +2
    Abort
    SetOutPath "$INSTDIR"
    WriteUninstaller "$INSTDIR\Uninstall.exe"
    IfErrors 0 +2
    Abort
    CreateShortcut "$DESKTOP\Dayline.lnk" "$INSTDIR\dayline.exe"
    CreateDirectory "$SMPROGRAMS\Dayline"
    CreateShortcut "$SMPROGRAMS\Dayline\Dayline.lnk" "$INSTDIR\dayline.exe"
    CreateShortcut "$SMPROGRAMS\Dayline\卸载 Dayline.lnk" "$INSTDIR\Uninstall.exe"
    WriteRegStr HKCU "${ARP}" "DisplayName" "Dayline"
    WriteRegStr HKCU "${ARP}" "DisplayVersion" "${VERSION}"
    WriteRegStr HKCU "${ARP}" "InstallLocation" "$INSTDIR"
    WriteRegStr HKCU "${ARP}" "DisplayIcon" "$INSTDIR\dayline.exe"
    WriteRegStr HKCU "${ARP}" "UninstallString" '"$INSTDIR\Uninstall.exe"'
    WriteRegStr HKCU "${ARP}" "QuietUninstallString" '"$INSTDIR\Uninstall.exe" /S'
    WriteRegDWORD HKCU "${ARP}" "EstimatedSize" ${SIZE_KB}
    WriteRegDWORD HKCU "${ARP}" "NoModify" 1
    WriteRegDWORD HKCU "${ARP}" "NoRepair" 1
SectionEnd

Section "Uninstall"
    !include "${GUARDS}"
    SetOutPath "$TEMP"
    ClearErrors
    !include "${REMOVE_FILES}"
    IfErrors 0 +3
    MessageBox MB_ICONSTOP "部分文件正被使用，请退出启动器和游戏后重试。" /SD IDOK
    Abort
    Delete "$DESKTOP\Dayline.lnk"
    Delete "$SMPROGRAMS\Dayline\Dayline.lnk"
    Delete "$SMPROGRAMS\Dayline\卸载 Dayline.lnk"
    RMDir "$SMPROGRAMS\Dayline"
    DeleteRegKey HKCU "${ARP}"
    Delete "$INSTDIR\Uninstall.exe"
    !include "${REMOVE_DIRS}"
SectionEnd
