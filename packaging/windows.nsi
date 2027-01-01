; Windows setup program. Installs for the current user, without administrator rights.
; Built by windows.sh.
Unicode true
CRCCheck force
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
Var stage
Var retries
Var problem

; A second setup or uninstaller must not interfere with the first transaction.
!macro SetupLock
  System::Call 'kernel32::CreateMutexW(p 0, i 0, w "Local\${NAME} Setup") p.r0 ?e'
  Pop $1
  ${If} $0 == 0
  ${OrIf} $1 == 183
    MessageBox MB_OK|MB_ICONSTOP "Another ${NAME} setup is running." /SD IDOK
    SetErrorLevel 2
    Quit
  ${EndIf}
  ; The OS releases the handle even on an interrupted install.
!macroend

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
  !insertmacro SetupLock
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
  !insertmacro SetupLock
  SetRegView 64
FunctionEnd

; The executable is always replaced last. Only touch our own files.
!macro Payload ACTION
  !insertmacro ${ACTION} "LICENSE.txt"
  !insertmacro ${ACTION} "bear-torrent.png"
  !insertmacro ${ACTION} "THIRD-PARTY.txt"
  !insertmacro ${ACTION} "OFL-Inter.txt"
  !insertmacro ${ACTION} "OFL-JetBrainsMonoNL.txt"
  !insertmacro ${ACTION} "uninstall.exe"
  !insertmacro ${ACTION} "bear-torrent.exe"
!macroend

!macro Discard ITEM
  Delete "$stage\${ITEM}"
  Delete "$stage\old-${ITEM}"
  Delete "$stage\absent-${ITEM}"
!macroend

Function DiscardStage
  !insertmacro Payload Discard
  RMDir "$stage"
FunctionEnd

; A failed backup stops the install before any live file changes.
!macro Backup ITEM
  ${If} ${FileExists} "$INSTDIR\${ITEM}"
    System::Call 'kernel32::CopyFileW(w "$INSTDIR\${ITEM}", w "$stage\old-${ITEM}", i 1) i.r0'
    StrCmp $0 1 +2
    Goto stageFailed
  ${Else}
    ClearErrors
    FileOpen $0 "$stage\absent-${ITEM}" w
    IfErrors stageFailed
    FileClose $0
  ${EndIf}
!macroend

!macro Replace ITEM
  ; MOVEFILE_REPLACE_EXISTING | MOVEFILE_WRITE_THROUGH, same volume.
  ${Do}
    System::Call 'kernel32::MoveFileExW(w "$stage\${ITEM}", w "$INSTDIR\${ITEM}", i 9) i.r0'
    ${If} $0 == 1
      ${Break}
    ${EndIf}
    StrCmp $retries 0 replaceFailed
    IntOp $retries $retries - 1
    Sleep 250
  ${Loop}
!macroend

; A missing staged file crossed the atomic rename. Restoring a backup
; consumes it, so even an interrupted rollback can be retried.
!macro Restore ITEM
  ${IfNot} ${FileExists} "$stage\${ITEM}"
    ${If} ${FileExists} "$stage\old-${ITEM}"
      System::Call 'kernel32::MoveFileExW(w "$stage\old-${ITEM}", w "$INSTDIR\${ITEM}", i 9) i.r0'
      StrCmp $0 1 +2
      Goto rollbackFailed
    ${ElseIf} ${FileExists} "$stage\absent-${ITEM}"
      Delete "$INSTDIR\${ITEM}"
      IfFileExists "$INSTDIR\${ITEM}" rollbackFailed
    ${EndIf}
  ${EndIf}
!macroend

Function Recover
  ${If} ${FileExists} "$stage\pending"
    !insertmacro Payload Restore
    Delete "$stage\pending"
    IfFileExists "$stage\pending" rollbackFailed
  ${EndIf}
  Call DiscardStage
  Return
rollbackFailed:
  StrCpy $problem "Close ${NAME} and run setup again to finish restoring the previous version."
  Call FailSetup
FunctionEnd

Function FailSetup
  ; In-app updates are silent and the caller has already exited.
  ${If} $update == 1
    MessageBox MB_OK|MB_ICONSTOP "$problem"
  ${Else}
    MessageBox MB_OK|MB_ICONSTOP "$problem" /SD IDOK
  ${EndIf}
  SetErrorLevel 2
  Quit
FunctionEnd

; SHA-256 of the signed bytes in the ZIP. Use the Windows provider so a
; per-user installation needs neither PowerShell nor an external tool.
Function CheckProgram
  StrCpy $5 ""
  System::Call 'advapi32::CryptAcquireContextW(*p .r0, p 0, p 0, i 24, i 0xf0000000) i.r9'
  StrCmp $9 0 hashDone
  System::Call 'advapi32::CryptCreateHash(p r0, i 0x800c, p 0, i 0, *p .r1) i.r9'
  StrCmp $9 0 releaseProvider
  ClearErrors
  FileOpen $2 "$stage\bear-torrent.exe" r
  IfErrors releaseHash
  System::Alloc 65536
  Pop $3
  StrCmp $3 0 closeFile
  ${Do}
    System::Call 'kernel32::ReadFile(p r2, p r3, i 65536, *i .r4, p 0) i.r9'
    StrCmp $9 0 freeBuffer
    ${If} $4 == 0
      ${Break}
    ${EndIf}
    System::Call 'advapi32::CryptHashData(p r1, p r3, i r4, i 0) i.r9'
    StrCmp $9 0 freeBuffer
  ${Loop}
  System::Call 'advapi32::CryptGetHashParam(p r1, i 2, p r3, *i 32, i 0) i.r9'
  StrCmp $9 0 freeBuffer
  System::Call 'crypt32::CryptBinaryToStringW(p r3, i 32, i 0x4000000c, w .r5, *i 65) i.r9'
  StrCmp $9 0 +1 freeBuffer
  StrCpy $5 ""
freeBuffer:
  System::Free $3
closeFile:
  FileClose $2
releaseHash:
  System::Call 'advapi32::CryptDestroyHash(p r1)'
releaseProvider:
  System::Call 'advapi32::CryptReleaseContext(p r0, i 0)'
hashDone:
  StrCmp $5 "${BINARY_SHA256}" +2
  SetErrors
FunctionEnd

Section "Install"
  StrCpy $stage "$INSTDIR\.setup"
  Call Recover
  IfFileExists "$stage" stageFailed
  ClearErrors
  SetOutPath "$stage"
  IfErrors stageFailed
  SetOverwrite try
  File "/oname=bear-torrent.exe" "${BINARY}"
  File "bear-torrent.png"
  File "/oname=LICENSE.txt" "..\LICENSE"
  File "..\THIRD-PARTY.txt"
  File "..\assets\fonts\OFL-Inter.txt"
  File "..\assets\fonts\OFL-JetBrainsMonoNL.txt"
  WriteUninstaller "$stage\uninstall.exe"
  IfErrors stageFailed
  Call CheckProgram
  IfErrors stageFailed
  SetOutPath "$INSTDIR"
  !insertmacro Payload Backup
  ClearErrors
  FileOpen $0 "$stage\pending" w
  IfErrors stageFailed
  FileClose $0
  ; The caller exits just after launching /UPDATE. Allow up to 30 seconds.
  StrCpy $retries 0
  ${If} $update == 1
    StrCpy $retries 120
  ${EndIf}
  !insertmacro Payload Replace
  Delete "$stage\pending"
  IfFileExists "$stage\pending" replaceFailed
  Call DiscardStage
  Goto register
stageFailed:
  SetOutPath "$INSTDIR"
  Call DiscardStage
  StrCpy $problem "Setup could not prepare ${NAME}. Check free space, close the app and try again."
  Call FailSetup
replaceFailed:
  Call Recover
  StrCpy $problem "Setup could not replace ${NAME}. Close the app and try again."
  Call FailSetup
register:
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
    ClearErrors
    Exec '"$INSTDIR\bear-torrent.exe"'
    ${If} ${Errors}
      StrCpy $problem "The update was installed. Start ${NAME} from the Start menu."
      Call FailSetup
    ${EndIf}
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
