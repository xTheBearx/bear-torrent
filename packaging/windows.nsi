; Windows setup program. Installs for the current user, without administrator rights.
; Built by windows.sh.
Unicode true
!include MUI2.nsh
!include FileFunc.nsh
!include x64.nsh

!define NAME "Bear Torrent"
!define CLASSES "Software\Classes"
!define CAPABILITIES "Software\BearTorrent\Capabilities"
!define UNINSTALL "Software\Microsoft\Windows\CurrentVersion\Uninstall\BearTorrent"

Name "${NAME}"
OutFile "${OUTPUT}"
!uninstfinalize 'bash "${SIGN}" "%1"' = 0
RequestExecutionLevel user
; Fixed, so that uninstalling can never remove files from a folder with other things in it.
InstallDir "$LOCALAPPDATA\Programs\Bear Torrent"
SetCompressor /SOLID lzma
ManifestDPIAware true
BrandingText "${NAME} ${VERSION}"
VIProductVersion "${VERSION}.0"
VIAddVersionKey ProductName "${NAME}"
VIAddVersionKey ProductVersion "${VERSION}"
VIAddVersionKey FileVersion "${VERSION}"
VIAddVersionKey FileDescription "${NAME} Setup"
VIAddVersionKey LegalCopyright "GNU General Public License, version 3"

!define MUI_ICON "bear-torrent.ico"
!define MUI_UNICON "bear-torrent.ico"
!define MUI_WELCOMEPAGE_TEXT "This installs ${NAME} ${VERSION} for your account. Close ${NAME} if it is open.$\r$\n$\r$\nChoose Install to continue."
!define MUI_FINISHPAGE_RUN "$INSTDIR\bear-torrent.exe"
!define MUI_FINISHPAGE_LINK "Choose ${NAME} for magnet links and .torrent files"
!define MUI_FINISHPAGE_LINK_LOCATION "ms-settings:defaultapps"
!define MUI_WELCOMEFINISHPAGE_BITMAP "setup.bmp"
!define MUI_UNWELCOMEFINISHPAGE_BITMAP "setup.bmp"
!define MUI_WELCOMEPAGE_TITLE "${NAME}"
!define MUI_ABORTWARNING

!insertmacro MUI_PAGE_WELCOME
!insertmacro MUI_PAGE_INSTFILES
!insertmacro MUI_PAGE_FINISH
!insertmacro MUI_UNPAGE_CONFIRM
!insertmacro MUI_UNPAGE_INSTFILES
!insertmacro MUI_LANGUAGE English

; Given by the app when it updates itself. It opens again afterwards.
Var update

; Windows refuses to delete a running program. Stop before changing anything else.
!macro DeleteProgram
  ClearErrors
  Delete "$INSTDIR\bear-torrent.exe"
  ${If} ${Errors}
    MessageBox MB_OK|MB_ICONEXCLAMATION "Close ${NAME}, then try again." /SD IDOK
    SetErrorLevel 2
    Quit
  ${EndIf}
!macroend

!define NOTIFICATIONS "${CLASSES}\AppUserModelId\BearTorrent"

!macro RegisterType KIND
  WriteRegStr HKCU "${CLASSES}\BearTorrent.${KIND}" "" "${NAME} (${KIND})"
  WriteRegStr HKCU "${CLASSES}\BearTorrent.${KIND}\DefaultIcon" "" '"$INSTDIR\bear-torrent.exe",0'
  WriteRegStr HKCU "${CLASSES}\BearTorrent.${KIND}\shell\open\command" "" '"$INSTDIR\bear-torrent.exe" "%1"'
!macroend

Function .onInit
!if ${ARCH} == arm64
  ${IfNot} ${IsNativeARM64}
    MessageBox MB_OK|MB_ICONSTOP "This ${NAME} setup is for ARM computers. Download the x64 one." /SD IDOK
!else
  ${IfNot} ${RunningX64}
    MessageBox MB_OK|MB_ICONSTOP "${NAME} needs 64-bit Windows." /SD IDOK
!endif
    SetErrorLevel 2
    Quit
  ${EndIf}
  SetRegView 64
  ; Ignore a folder given with /D, for the reason above.
  StrCpy $INSTDIR "$LOCALAPPDATA\Programs\Bear Torrent"
  ${GetParameters} $0
  ClearErrors
  ${GetOptions} $0 "/UPDATE" $1
  ${IfNot} ${Errors}
    StrCpy $update 1
  ${EndIf}
FunctionEnd

Function un.onInit
  SetRegView 64
FunctionEnd

Section "Install"
  ; The app starts this just before it ends. It can take a moment.
  ${If} $update == 1
    StrCpy $1 120
    ${Do}
      ClearErrors
      Delete "$INSTDIR\bear-torrent.exe"
      ${IfNot} ${Errors}
      ${OrIf} $1 == 0
        ${Break}
      ${EndIf}
      IntOp $1 $1 - 1
      Sleep 250
    ${Loop}
  ${EndIf}
  !insertmacro DeleteProgram
  SetOutPath "$INSTDIR"
  File "/oname=bear-torrent.exe" "${BINARY}"
  File "bear-torrent.png"
  File "/oname=LICENSE.txt" "..\LICENSE"
  File "..\THIRD-PARTY.txt"
  File "..\assets\fonts\OFL-Inter.txt"
  File "..\assets\fonts\OFL-JetBrainsMonoNL.txt"
  WriteUninstaller "$INSTDIR\uninstall.exe"
  CreateShortcut "$SMPROGRAMS\${NAME}.lnk" "$INSTDIR\bear-torrent.exe"

  !insertmacro RegisterType Magnet
  !insertmacro RegisterType Torrent
  WriteRegStr HKCU "${CLASSES}\BearTorrent.Magnet" "URL Protocol" ""
  ; Take over magnet links only if no other app has them.
  ReadRegStr $0 HKCR "magnet\shell\open\command" ""
  ${If} $0 == ""
    WriteRegStr HKCU "${CLASSES}\magnet" "" "URL:Magnet"
    WriteRegStr HKCU "${CLASSES}\magnet" "URL Protocol" ""
    WriteRegStr HKCU "${CLASSES}\magnet\shell\open\command" "" '"$INSTDIR\bear-torrent.exe" "%1"'
  ${EndIf}
  ; The same for .torrent files. An entry left by a removed app does not count.
  WriteRegStr HKCU "${CLASSES}\.torrent\OpenWithProgids" "BearTorrent.Torrent" ""
  ReadRegStr $0 HKCR ".torrent" ""
  StrCpy $1 ""
  ${If} $0 != ""
    ReadRegStr $1 HKCR "$0\shell\open\command" ""
  ${EndIf}
  ${If} $1 == ""
    WriteRegStr HKCU "${CLASSES}\.torrent" "" "BearTorrent.Torrent"
  ${EndIf}
  WriteRegStr HKCU "${CAPABILITIES}" "ApplicationName" "${NAME}"
  WriteRegStr HKCU "${CAPABILITIES}" "ApplicationDescription" "Open magnet links and BitTorrent files"
  WriteRegStr HKCU "${CAPABILITIES}\URLAssociations" "magnet" "BearTorrent.Magnet"
  WriteRegStr HKCU "${CAPABILITIES}\FileAssociations" ".torrent" "BearTorrent.Torrent"
  WriteRegStr HKCU "Software\RegisteredApplications" "${NAME}" "${CAPABILITIES}"

  ; Windows shows notifications only from apps it knows.
  WriteRegStr HKCU "${NOTIFICATIONS}" "DisplayName" "${NAME}"
  WriteRegStr HKCU "${NOTIFICATIONS}" "IconUri" "$INSTDIR\bear-torrent.png"

  WriteRegStr HKCU "${UNINSTALL}" "DisplayName" "${NAME}"
  WriteRegStr HKCU "${UNINSTALL}" "DisplayVersion" "${VERSION}"
  WriteRegStr HKCU "${UNINSTALL}" "DisplayIcon" "$INSTDIR\bear-torrent.exe"
  WriteRegStr HKCU "${UNINSTALL}" "UninstallString" '"$INSTDIR\uninstall.exe"'
  WriteRegStr HKCU "${UNINSTALL}" "QuietUninstallString" '"$INSTDIR\uninstall.exe" /S'
  WriteRegDWORD HKCU "${UNINSTALL}" "NoModify" 1
  WriteRegDWORD HKCU "${UNINSTALL}" "NoRepair" 1
  SectionGetSize 0 $0
  WriteRegDWORD HKCU "${UNINSTALL}" "EstimatedSize" $0
  System::Call 'shell32::SHChangeNotify(i 0x08000000, i 0, p 0, p 0)'
  ${If} $update == 1
    Exec '"$INSTDIR\bear-torrent.exe"'
  ${EndIf}
SectionEnd

; Downloads and settings are kept.
Section "Uninstall"
  !insertmacro DeleteProgram
  Delete "$INSTDIR\bear-torrent.png"
  Delete "$INSTDIR\LICENSE.txt"
  Delete "$INSTDIR\THIRD-PARTY.txt"
  Delete "$INSTDIR\OFL-Inter.txt"
  Delete "$INSTDIR\OFL-JetBrainsMonoNL.txt"
  ; Interactive and /S uninstalls run from a temporary copy. Windows on ARM
  ; can keep the original launcher locked briefly after it has exited.
  ; With _?= the calling script cleans up the in-place uninstaller instead.
  ${If} $EXEDIR != $INSTDIR
    StrCpy $1 120
    retryLauncher:
      Delete "$INSTDIR\uninstall.exe"
      IfFileExists "$INSTDIR\uninstall.exe" 0 launcherRemoved
      IntOp $1 $1 - 1
      IntCmp $1 0 launcherBusy
      Sleep 250
      Goto retryLauncher
    launcherBusy:
      SetErrorLevel 2
    launcherRemoved:
      RMDir "$INSTDIR"
  ${EndIf}
  Delete "$SMPROGRAMS\${NAME}.lnk"
  ReadRegStr $0 HKCU "${CLASSES}\magnet\shell\open\command" ""
  ${If} $0 == '"$INSTDIR\bear-torrent.exe" "%1"'
    DeleteRegKey HKCU "${CLASSES}\magnet"
  ${EndIf}
  ReadRegStr $0 HKCU "${CLASSES}\.torrent" ""
  ${If} $0 == "BearTorrent.Torrent"
    DeleteRegValue HKCU "${CLASSES}\.torrent" ""
  ${EndIf}
  DeleteRegValue HKCU "${CLASSES}\.torrent\OpenWithProgids" "BearTorrent.Torrent"
  DeleteRegKey /ifempty HKCU "${CLASSES}\.torrent\OpenWithProgids"
  DeleteRegKey /ifempty HKCU "${CLASSES}\.torrent"
  DeleteRegKey HKCU "${CLASSES}\BearTorrent.Magnet"
  DeleteRegKey HKCU "${CLASSES}\BearTorrent.Torrent"
  DeleteRegKey HKCU "Software\BearTorrent"
  DeleteRegKey HKCU "${NOTIFICATIONS}"
  DeleteRegValue HKCU "Software\RegisteredApplications" "${NAME}"
  DeleteRegKey HKCU "${UNINSTALL}"
  System::Call 'shell32::SHChangeNotify(i 0x08000000, i 0, p 0, p 0)'
SectionEnd
