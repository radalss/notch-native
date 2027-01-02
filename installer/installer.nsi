; Notch Island (native) installer — per-user, no admin needed.
; Build: makensis /DVERSION=x.y.z /DEXE_PATH=path\to\notch-native.exe installer.nsi
Unicode True
!include "MUI2.nsh"
!include "FileFunc.nsh"
!include "LogicLib.nsh"

!ifndef VERSION
  !define VERSION "0.5.34"
!endif
!ifndef EXE_PATH
  !define EXE_PATH "..\target\release\notch-native.exe"
!endif

Name "Notch Island"
OutFile "Notch-Island-Setup-v${VERSION}.exe"
InstallDir "$LOCALAPPDATA\Programs\Notch Island"
InstallDirRegKey HKCU "Software\NotchNative" "InstallDir"
RequestExecutionLevel user
SetCompressor /SOLID lzma
BrandingText "Notch Island ${VERSION}"

Var RelaunchAfterInstall

Function .onInit
  StrCpy $RelaunchAfterInstall "0"
  ${GetOptions} $CMDLINE "/RELAUNCH" $R0
  ${IfNot} ${Errors}
    StrCpy $RelaunchAfterInstall "1"
  ${EndIf}
FunctionEnd

Function .onInstSuccess
  ; Auto-update path: installer was launched explicitly from
  ; Settings > About with /S /RELAUNCH. Relaunch the new exe
  ; only after a successful install. Interactive installs use
  ; the finish-page Launch checkbox instead.
  ${If} $RelaunchAfterInstall == "1"
    Exec '"$INSTDIR\notch-native.exe"'
  ${EndIf}
FunctionEnd

!define MUI_ICON "..\assets\icon.ico"
!define MUI_UNICON "..\assets\icon.ico"
!define MUI_ABORTWARNING
!define MUI_FINISHPAGE_RUN "$INSTDIR\notch-native.exe"
!define MUI_FINISHPAGE_RUN_TEXT "Launch Notch Island"

!insertmacro MUI_PAGE_WELCOME
!insertmacro MUI_PAGE_COMPONENTS
!insertmacro MUI_PAGE_DIRECTORY
!insertmacro MUI_PAGE_INSTFILES
!insertmacro MUI_PAGE_FINISH
!insertmacro MUI_UNPAGE_CONFIRM
!insertmacro MUI_UNPAGE_INSTFILES
!insertmacro MUI_LANGUAGE "English"

VIProductVersion "${VERSION}.0"
VIAddVersionKey "ProductName" "Notch Island"
VIAddVersionKey "FileDescription" "Notch Island Setup"
VIAddVersionKey "FileVersion" "${VERSION}"
VIAddVersionKey "ProductVersion" "${VERSION}"

Section "Notch Island (required)" SecMain
  SectionIn RO
  ; Close a running copy so the exe can be replaced on upgrade.
  nsExec::ExecToLog 'taskkill /IM notch-native.exe /F'
  nsExec::ExecToLog 'taskkill /IM notch-native-prototype.exe /F'
  Sleep 500
  SetOutPath "$INSTDIR"
  File "/oname=notch-native.exe" "${EXE_PATH}"
  WriteUninstaller "$INSTDIR\Uninstall.exe"
  CreateDirectory "$SMPROGRAMS"
  CreateShortcut "$SMPROGRAMS\Notch Island.lnk" "$INSTDIR\notch-native.exe" "" "$INSTDIR\notch-native.exe" 0
  WriteRegStr HKCU "Software\NotchNative" "InstallDir" "$INSTDIR"
  WriteRegStr HKCU "Software\Microsoft\Windows\CurrentVersion\Uninstall\NotchNative" "DisplayName" "Notch Island"
  WriteRegStr HKCU "Software\Microsoft\Windows\CurrentVersion\Uninstall\NotchNative" "DisplayVersion" "${VERSION}"
  WriteRegStr HKCU "Software\Microsoft\Windows\CurrentVersion\Uninstall\NotchNative" "Publisher" "Notch Island"
  WriteRegStr HKCU "Software\Microsoft\Windows\CurrentVersion\Uninstall\NotchNative" "InstallLocation" "$INSTDIR"
  WriteRegStr HKCU "Software\Microsoft\Windows\CurrentVersion\Uninstall\NotchNative" "DisplayIcon" "$INSTDIR\notch-native.exe"
  WriteRegStr HKCU "Software\Microsoft\Windows\CurrentVersion\Uninstall\NotchNative" "UninstallString" '"$INSTDIR\Uninstall.exe"'
  WriteRegDWORD HKCU "Software\Microsoft\Windows\CurrentVersion\Uninstall\NotchNative" "NoModify" 1
  WriteRegDWORD HKCU "Software\Microsoft\Windows\CurrentVersion\Uninstall\NotchNative" "NoRepair" 1
SectionEnd

Section /o "Start with Windows" SecAutostart
  WriteRegStr HKCU "Software\Microsoft\Windows\CurrentVersion\Run" "NotchNative" '"$INSTDIR\notch-native.exe"'
SectionEnd

!insertmacro MUI_FUNCTION_DESCRIPTION_BEGIN
  !insertmacro MUI_DESCRIPTION_TEXT ${SecMain} "Install Notch Island for the current user, with a Start Menu shortcut and uninstaller."
  !insertmacro MUI_DESCRIPTION_TEXT ${SecAutostart} "Open Notch Island automatically when you sign in to Windows."
!insertmacro MUI_FUNCTION_DESCRIPTION_END

Section "Uninstall"
  nsExec::ExecToLog 'taskkill /IM notch-native.exe /F'
  Sleep 500
  Delete "$INSTDIR\notch-native.exe"
  Delete "$INSTDIR\Uninstall.exe"
  RMDir "$INSTDIR"
  Delete "$SMPROGRAMS\Notch Island.lnk"
  DeleteRegValue HKCU "Software\Microsoft\Windows\CurrentVersion\Run" "NotchNative"
  DeleteRegKey HKCU "Software\Microsoft\Windows\CurrentVersion\Uninstall\NotchNative"
  DeleteRegKey HKCU "Software\NotchNative"
  ; Settings/data in %APPDATA%\NotchNative are kept on purpose,
  ; so a reinstall picks up the previous choices.
SectionEnd
