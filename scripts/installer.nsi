; Generated manifests bind both install and uninstall to the same payload files.
Unicode true
RequestExecutionLevel user
ManifestDPIAware true
SetCompressor /SOLID zlib
Name "VODKA Unified"
OutFile "${OUTPUT}"
InstallDir "$LOCALAPPDATA\Programs\VODKA Unified"
BrandingText "VODKA Unified ${VERSION}"
ShowInstDetails show
ShowUninstDetails show
VIProductVersion "${VERSION}.0"
VIAddVersionKey /LANG=2052 "ProductName" "VODKA Unified"
VIAddVersionKey /LANG=2052 "FileDescription" "VODKA Unified 安装程序"
VIAddVersionKey /LANG=2052 "FileVersion" "${VERSION}"
VIAddVersionKey /LANG=2052 "ProductVersion" "${VERSION}"
VIAddVersionKey /LANG=2052 "LegalCopyright" "VODKA Unified"

!include "MUI2.nsh"
!include "x64.nsh"
!define ARP "Software\Microsoft\Windows\CurrentVersion\Uninstall\VODKA Unified"
!define MUI_ICON "${ICON}"
!define MUI_UNICON "${ICON}"
!define MUI_WELCOMEPAGE_TITLE "安装 VODKA Unified"
!define MUI_WELCOMEPAGE_TEXT "将为当前用户安装 VODKA Unified ${VERSION}、四个核心和五个插件。游戏文件需自行准备。$\r$\n$\r$\n安装位置$\r$\n$INSTDIR$\r$\n$\r$\n安装前请关闭正在运行的启动器和游戏。"
!define MUI_FINISHPAGE_RUN "$INSTDIR\vodka-unified.exe"
!define MUI_FINISHPAGE_RUN_TEXT "启动 VODKA Unified"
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
        MessageBox MB_ICONSTOP "VODKA Unified 需要 64 位 Windows。" /SD IDOK
        Abort
    ${EndIf}
    SetShellVarContext current
    SetRegView 64
    StrCpy $INSTDIR "$LOCALAPPDATA\Programs\VODKA Unified"
FunctionEnd

Function un.onInit
    SetShellVarContext current
    SetRegView 64
    StrCmp $INSTDIR "$LOCALAPPDATA\Programs\VODKA Unified" +3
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

Section "VODKA Unified"
    !include "${GUARDS}"
    SetOverwrite on
    !include "${INSTALL_FILES}"
    SetOutPath "$INSTDIR"
    WriteUninstaller "$INSTDIR\Uninstall.exe"
    CreateShortcut "$DESKTOP\VODKA Unified.lnk" "$INSTDIR\vodka-unified.exe"
    CreateDirectory "$SMPROGRAMS\VODKA Unified"
    CreateShortcut "$SMPROGRAMS\VODKA Unified\VODKA Unified.lnk" "$INSTDIR\vodka-unified.exe"
    CreateShortcut "$SMPROGRAMS\VODKA Unified\卸载 VODKA Unified.lnk" "$INSTDIR\Uninstall.exe"
    WriteRegStr HKCU "${ARP}" "DisplayName" "VODKA Unified"
    WriteRegStr HKCU "${ARP}" "DisplayVersion" "${VERSION}"
    WriteRegStr HKCU "${ARP}" "InstallLocation" "$INSTDIR"
    WriteRegStr HKCU "${ARP}" "DisplayIcon" "$INSTDIR\vodka-unified.exe"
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
    Delete "$DESKTOP\VODKA Unified.lnk"
    Delete "$SMPROGRAMS\VODKA Unified\VODKA Unified.lnk"
    Delete "$SMPROGRAMS\VODKA Unified\卸载 VODKA Unified.lnk"
    RMDir "$SMPROGRAMS\VODKA Unified"
    DeleteRegKey HKCU "${ARP}"
    Delete "$INSTDIR\Uninstall.exe"
    !include "${REMOVE_DIRS}"
SectionEnd
