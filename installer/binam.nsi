Unicode true
RequestExecutionLevel user
ManifestDPIAware true
XPStyle on
SetCompressor /SOLID lzma

!include "MUI2.nsh"
!include "FileFunc.nsh"
!include "LogicLib.nsh"
!include "Sections.nsh"
!include "nsDialogs.nsh"

!define ARP "Software\Microsoft\Windows\CurrentVersion\Uninstall\Binam Data"
!define CLASSES "Software\Classes"
!define PROJECT "BinamData.Project"
!define WEBVIEW "Software\Microsoft\EdgeUpdate\Clients\{F3017226-FE2A-4295-8BDF-00C3A9A7E4C5}"
!define WEBVIEW_URL "https://developer.microsoft.com/microsoft-edge/webview2/"

!macro Art VAR FILE
  !ifndef ${VAR}
    !define ${VAR} "assets\${FILE}"
  !endif
  !if /FileExists "${${VAR}}"
  !else
    !error "Binam Data installer artwork missing: ${${VAR}}. Generate installer/assets or pass /D${VAR}=<absolute path>."
  !endif
!macroend
!insertmacro Art ART_HEADER "header.bmp"
!insertmacro Art ART_WELCOME "welcome.bmp"
!insertmacro Art ART_UNWELCOME "unwelcome.bmp"
!ifdef ICON
  !ifndef ART_ICON
    !define ART_ICON "${ICON}"
  !endif
!endif
!ifdef UNICON
  !ifndef ART_UNICON
    !define ART_UNICON "${UNICON}"
  !endif
!endif
!insertmacro Art ART_ICON "binam.ico"
!insertmacro Art ART_UNICON "uninstall.ico"

Name "Binam Data Analysis ${VERSION}"
BrandingText "Binam Data ${VERSION}"
OutFile "${OUT}"
InstallDir ""
ShowInstDetails show
ShowUninstDetails show

VIProductVersion "${VERSION}.0"
VIFileVersion "${VERSION}.0"
VIAddVersionKey "ProductName" "Binam Data Analysis"
VIAddVersionKey "CompanyName" "Binam Data contributors"
VIAddVersionKey "FileDescription" "Binam Data Setup"
VIAddVersionKey "LegalCopyright" "Copyright (c) 2026 Binam Data contributors"
VIAddVersionKey "InternalName" "BinamData-Setup"
VIAddVersionKey "OriginalFilename" "BinamData-Setup.exe"
VIAddVersionKey "ProductVersion" "${VERSION}"
VIAddVersionKey "FileVersion" "${VERSION}"

!searchreplace SIGN_CHECK "$%SIGN_CMD%" "%SIGN_CMD%" ""
!if "${SIGN_CHECK}" != ""
  !if "${SIGN_CHECK}" != "$"
    !finalize '$%SIGN_CMD% "%1"' = 0
    !uninstfinalize '$%SIGN_CMD% "%1"' = 0
  !endif
!endif

Var Params
Var AllUsers
Var ExplicitDir
Var ResumeScope
Var Previous
Var Repairing
Var Dialog
Var FirstChoice
Var SecondChoice
Var ThirdChoice
Var RemoveData
Var LogEnabled
Var HasDesktop
Var HasStartMenu
Var CloseWindows
Var BusyResult
Var UpdatePid
Var UpdateRecovery
Var UpdateStage
Var UpdateError
Var UpdatePaso

!define MUI_ABORTWARNING
!define MUI_UNABORTWARNING
!define MUI_ICON "${ART_ICON}"
!define MUI_UNICON "${ART_UNICON}"
!define MUI_HEADERIMAGE
!define MUI_HEADERIMAGE_RIGHT
!define MUI_HEADERIMAGE_BITMAP "${ART_HEADER}"
!define MUI_WELCOMEFINISHPAGE_BITMAP "${ART_WELCOME}"
!define MUI_UNWELCOMEFINISHPAGE_BITMAP "${ART_UNWELCOME}"
!define MUI_BGCOLOR "FFFFFF"
!define MUI_TEXTCOLOR "101820"

!define MUI_WELCOMEPAGE_TITLE "$(WelcomeTitle)"
!define MUI_WELCOMEPAGE_TEXT "$(WelcomeBody)"
!define MUI_PAGE_CUSTOMFUNCTION_PRE SkipIntro
!insertmacro MUI_PAGE_WELCOME
!define MUI_LICENSEPAGE_CHECKBOX
!define MUI_PAGE_CUSTOMFUNCTION_PRE SkipIntro
!insertmacro MUI_PAGE_LICENSE "${LICENSE}"
Page custom ModePage ModeLeave
Page custom MaintenancePage MaintenanceLeave
!define MUI_PAGE_CUSTOMFUNCTION_PRE OptionsPre
!insertmacro MUI_PAGE_COMPONENTS
Page custom WebViewPage
!define MUI_PAGE_CUSTOMFUNCTION_PRE DirectoryPre
!define MUI_PAGE_CUSTOMFUNCTION_LEAVE DirectoryLeave
!insertmacro MUI_PAGE_DIRECTORY
!insertmacro MUI_PAGE_INSTFILES
!define MUI_FINISHPAGE_TITLE "$(FinishTitle)"
!define MUI_FINISHPAGE_TEXT "$(FinishBody)"
!define MUI_FINISHPAGE_RUN
!define MUI_FINISHPAGE_RUN_TEXT "$(Launch)"
!define MUI_FINISHPAGE_RUN_FUNCTION LaunchBinamData
!define MUI_FINISHPAGE_SHOWREADME
!define MUI_FINISHPAGE_SHOWREADME_TEXT "$(ReleaseNotes)"
!define MUI_FINISHPAGE_SHOWREADME_FUNCTION ShowReleaseNotes
!define MUI_FINISHPAGE_SHOWREADME_NOTCHECKED
!define MUI_FINISHPAGE_LINK "$(OpenFolder)"
!define MUI_FINISHPAGE_LINK_LOCATION "$INSTDIR"
!define MUI_FINISHPAGE_LINK_COLOR "087952"
!insertmacro MUI_PAGE_FINISH

!define MUI_WELCOMEPAGE_TITLE "$(UnWelcomeTitle)"
!define MUI_WELCOMEPAGE_TEXT "$(UnWelcomeBody)"
!define MUI_PAGE_CUSTOMFUNCTION_SHOW un.LocalizeWelcomePanel
!insertmacro MUI_UNPAGE_WELCOME
UninstPage custom un.ConfirmPage un.ConfirmLeave
!insertmacro MUI_UNPAGE_INSTFILES
!define MUI_FINISHPAGE_TITLE "$(UnFinishTitle)"
!define MUI_FINISHPAGE_TEXT "$(UnFinishBody)"
!define MUI_FINISHPAGE_TEXT_REBOOT "$(UnFinishReboot)"
!define MUI_PAGE_CUSTOMFUNCTION_SHOW un.LocalizeFinishPanel
!insertmacro MUI_UNPAGE_FINISH

!insertmacro MUI_LANGUAGE "Spanish"
!insertmacro MUI_LANGUAGE "English"
!include "lang\setup.nsh"

!macro DeleteShortcut ROOT NAME
  Delete "${ROOT}\${NAME}.lnk"
!macroend

; Classify the desktop link as missing, owned by the supplied installation, or foreign.
!macro DesktopLinkState PREFIX
Function ${PREFIX}DesktopLinkState
  Exch $0
  Push $1
  Push $2
  Push $3
  Push $4
  Push $5
  StrCpy $1 "foreign"
  System::Call 'kernel32::GetFileAttributesW(w "$DESKTOP\Binam Data.lnk") i.r2 ?e'
  Pop $3
  ${If} $2 == -1
    ${If} $3 == 2
    ${OrIf} $3 == 3
      StrCpy $1 "missing"
    ${EndIf}
  ${ElseIf} $0 != ""
    IntOp $3 $2 & 0x410 ; FILE_ATTRIBUTE_DIRECTORY | FILE_ATTRIBUTE_REPARSE_POINT
    ${If} $3 == 0
      System::Call 'ole32::CoInitialize(p 0) i.r3'
      ${If} $3 >= 0
        ; CLSID_ShellLink, IID_IShellLinkW, IID_IPersistFile
        System::Call 'ole32::CoCreateInstance(g "{00021401-0000-0000-C000-000000000046}", p 0, i 1, g "{000214F9-0000-0000-C000-000000000046}", *p.r2) i.r3'
        ${If} $3 == 0
          System::Call '$2->0(g "{0000010B-0000-0000-C000-000000000046}", *p.r4) i.r3'
          ${If} $3 == 0
            System::Call '$4->5(w "$DESKTOP\Binam Data.lnk", i 0) i.r3' ; IPersistFile::Load
            ${If} $3 == 0
              System::Call '$2->3(w .r5, i ${NSIS_MAX_STRLEN}, p 0, i 4) i.r3' ; IShellLinkW::GetPath, SLGP_RAWPATH
              ${If} $3 == 0
              ${AndIf} $5 == "$0\BinamData.exe"
                StrCpy $1 "owned"
              ${EndIf}
            ${EndIf}
            System::Call '$4->2()'
          ${EndIf}
          System::Call '$2->2()'
        ${EndIf}
        System::Call 'ole32::CoUninitialize()'
      ${EndIf}
    ${EndIf}
  ${EndIf}
  StrCpy $0 $1
  Pop $5
  Pop $4
  Pop $3
  Pop $2
  Pop $1
  Exch $0
FunctionEnd
!macroend
!insertmacro DesktopLinkState ""
!insertmacro DesktopLinkState "un."

!macro RemoveContext EXT
  ReadRegStr $0 SHCTX "${CLASSES}\SystemFileAssociations\${EXT}\shell\BinamData.Open\command" ""
  ${If} $0 == '$\"$INSTDIR\BinamData.exe$\" $\"%1$\"'
    DeleteRegKey SHCTX "${CLASSES}\SystemFileAssociations\${EXT}\shell\BinamData.Open"
    DeleteRegKey /ifempty SHCTX "${CLASSES}\SystemFileAssociations\${EXT}\shell"
    DeleteRegKey /ifempty SHCTX "${CLASSES}\SystemFileAssociations\${EXT}"
  ${EndIf}
!macroend

!macro AddContext EXT
  WriteRegStr SHCTX "${CLASSES}\SystemFileAssociations\${EXT}\shell\BinamData.Open" "MUIVerb" "$(ContextVerb)"
  WriteRegStr SHCTX "${CLASSES}\SystemFileAssociations\${EXT}\shell\BinamData.Open" "Icon" "$INSTDIR\BinamData.exe,0"
  WriteRegStr SHCTX "${CLASSES}\SystemFileAssociations\${EXT}\shell\BinamData.Open\command" "" '$\"$INSTDIR\BinamData.exe$\" $\"%1$\"'
!macroend

!macro RemoveAssociation
  ReadRegStr $0 SHCTX "${CLASSES}\${PROJECT}\shell\open\command" ""
  ${If} $0 == '$\"$INSTDIR\BinamData.exe$\" $\"%1$\"'
    ReadRegStr $0 SHCTX "${CLASSES}\.binam" ""
    ${If} $0 == "${PROJECT}"
      ClearErrors
      ReadRegStr $0 SHCTX "${ARP}" "PreviousAssociation"
      ${If} ${Errors}
        DeleteRegValue SHCTX "${CLASSES}\.binam" ""
      ${Else}
        WriteRegStr SHCTX "${CLASSES}\.binam" "" "$0"
      ${EndIf}
    ${EndIf}
    DeleteRegValue SHCTX "${CLASSES}\.binam\OpenWithProgids" "${PROJECT}"
    DeleteRegKey /ifempty SHCTX "${CLASSES}\.binam\OpenWithProgids"
    DeleteRegKey /ifempty SHCTX "${CLASSES}\.binam"
    DeleteRegKey SHCTX "${CLASSES}\${PROJECT}"
    DeleteRegValue SHCTX "${ARP}" "PreviousAssociation"
  ${EndIf}
!macroend

!macro NotifyShell
  System::Call 'shell32::SHChangeNotify(i 0x08000000, i 0, p 0, p 0)'
!macroend

!macro ArchivosBinam DESTINO
  File "/oname=BinamData.exe" "${EXE}"
  File "/oname=WebView2Loader.dll" "${DLL}"
  File "/oname=binam-data-convert.exe" "${CONVERT}"
  File "/oname=binam-data-mcp.exe" "${MCP}"
  File "/oname=THIRD_PARTY_NOTICES.txt" "${NOTICES}"
  File "/oname=LICENSE.txt" "${LICENSE}"
  File "/oname=BinamData.Project.ico" "..\crates\binam-desktop\assets\fileicons\binam.ico"
  File "/oname=BinamData-ReleaseNotes.txt" "..\docs\NOTAS-DE-VERSION.md"
  File "/oname=BinamData-Help.md" "..\docs\GUIA-USUARIO.md"
  WriteUninstaller "${DESTINO}\Uninstall.exe"
!macroend

!macro CambiarArchivo NOMBRE INDICE
  ClearErrors
  Rename "$INSTDIR\${NOMBRE}" "$INSTDIR\${NOMBRE}.$UpdatePid.anterior"
  IfErrors update_rollback
  StrCpy $UpdatePaso ${INDICE}
  ClearErrors
  Rename "$UpdateStage\${NOMBRE}" "$INSTDIR\${NOMBRE}"
  IfErrors update_rollback
!macroend

!macro RestaurarArchivo NOMBRE INDICE
  ${If} $UpdatePaso >= ${INDICE}
    ClearErrors
    Delete "$INSTDIR\${NOMBRE}"
    Rename "$INSTDIR\${NOMBRE}.$UpdatePid.anterior" "$INSTDIR\${NOMBRE}"
    ${If} ${Errors}
      StrCpy $UpdateError 8
    ${EndIf}
  ${EndIf}
!macroend

Function ActualizarInstalacion
  StrLen $0 $UpdatePid
  IntCmp $0 1 update_pid update_invalid 0
  IntCmp $0 10 update_pid update_pid update_invalid
  update_pid:
  StrCpy $1 0
  update_pid_loop:
  StrCpy $2 $UpdatePid 1 $1
  ${If} $2 == ""
    Goto update_id
  ${EndIf}
  ${If} $2 S< "0"
  ${OrIf} $2 S> "9"
    Goto update_invalid
  ${EndIf}
  IntOp $1 $1 + 1
  Goto update_pid_loop
  update_id:
  StrLen $0 $UpdateRecovery
  IntCmp $0 32 0 update_invalid update_invalid
  StrCpy $1 0
  update_id_loop:
  StrCpy $2 $UpdateRecovery 1 $1
  ${If} $2 == ""
    Goto update_scope
  ${EndIf}
  ${If} $2 S< "0"
  ${OrIf} $2 S> "f"
    Goto update_invalid
  ${EndIf}
  ${If} $2 S> "9"
  ${AndIf} $2 S< "a"
    Goto update_invalid
  ${EndIf}
  IntOp $1 $1 + 1
  Goto update_id_loop
  update_scope:
  IfSilent 0 update_invalid
  ReadRegStr $INSTDIR HKCU "${ARP}" "InstallLocation"
  StrCmp $INSTDIR "" update_invalid
  IfFileExists "$INSTDIR\BinamData.exe" 0 update_invalid
  ReadEnvStr $3 "LOCALAPPDATA"
  StrCmp $3 "" update_invalid
  IfFileExists "$3\Binam Data\recuperacion\$UpdateRecovery\estado.json" 0 update_invalid
  System::Call 'kernel32::OpenProcess(i 0x100000, i 0, i $UpdatePid) p.r0 ?e'
  Pop $1
  ${If} $0 P<> 0
    System::Call 'kernel32::WaitForSingleObject(p r0, i 60000) i.r2'
    System::Call 'kernel32::CloseHandle(p r0)'
    StrCmp $2 0 update_stage update_timeout
  ${EndIf}
  StrCmp $1 87 update_stage update_timeout
  update_stage:
  StrCpy $UpdateStage "$INSTDIR\nuevo-$UpdatePid"
  System::Call 'kernel32::CreateDirectoryW(w "$UpdateStage", p 0) i.r0'
  StrCmp $0 0 update_stage_failed
  SetOutPath "$UpdateStage"
  ClearErrors
  !insertmacro ArchivosBinam "$UpdateStage"
  IfErrors update_extract_failed
  SetOutPath "$INSTDIR"
  StrCpy $UpdatePaso 0
  !insertmacro CambiarArchivo "BinamData.exe" 1
  !insertmacro CambiarArchivo "WebView2Loader.dll" 2
  !insertmacro CambiarArchivo "binam-data-convert.exe" 3
  !insertmacro CambiarArchivo "binam-data-mcp.exe" 4
  !insertmacro CambiarArchivo "THIRD_PARTY_NOTICES.txt" 5
  !insertmacro CambiarArchivo "LICENSE.txt" 6
  !insertmacro CambiarArchivo "BinamData.Project.ico" 7
  !insertmacro CambiarArchivo "BinamData-ReleaseNotes.txt" 8
  !insertmacro CambiarArchivo "BinamData-Help.md" 9
  !insertmacro CambiarArchivo "Uninstall.exe" 10
  ClearErrors
  Exec '"$INSTDIR\BinamData.exe" --recuperar=$UpdateRecovery'
  IfErrors update_rollback
  RMDir "$UpdateStage"
  WriteRegStr HKCU "${ARP}" "DisplayVersion" "${VERSION}"
  SetErrorLevel 0
  Quit
  update_rollback:
  StrCpy $UpdateError 7
  !insertmacro RestaurarArchivo "Uninstall.exe" 10
  !insertmacro RestaurarArchivo "BinamData-Help.md" 9
  !insertmacro RestaurarArchivo "BinamData-ReleaseNotes.txt" 8
  !insertmacro RestaurarArchivo "BinamData.Project.ico" 7
  !insertmacro RestaurarArchivo "LICENSE.txt" 6
  !insertmacro RestaurarArchivo "THIRD_PARTY_NOTICES.txt" 5
  !insertmacro RestaurarArchivo "binam-data-mcp.exe" 4
  !insertmacro RestaurarArchivo "binam-data-convert.exe" 3
  !insertmacro RestaurarArchivo "WebView2Loader.dll" 2
  !insertmacro RestaurarArchivo "BinamData.exe" 1
  Goto update_cleanup
  update_extract_failed:
  StrCpy $UpdateError 5
  update_cleanup:
  SetOutPath "$INSTDIR"
  RMDir /r "$UpdateStage"
  Goto update_reopen
  update_stage_failed:
  StrCpy $UpdateError 5
  update_reopen:
  Exec '"$INSTDIR\BinamData.exe" --recuperar=$UpdateRecovery --actualizacion-fallida=$UpdateError'
  SetErrorLevel $UpdateError
  Quit
  update_timeout:
  SetErrorLevel 4
  Quit
  update_invalid:
  SetErrorLevel 6
  Quit
FunctionEnd

Section "Binam Data" Core
  SectionIn RO
  Call ValidateDirectory
  ${If} $0 != 0
    SetErrorLevel $0
    Call FailInstall
  ${EndIf}
  Call CheckProcess
  ${If} $BusyResult != 0
    SetErrorLevel 4
    Call FailInstall
  ${EndIf}
  DetailPrint "$(Copying)"
  Push "Copying application files to $INSTDIR"
  Call WriteLog
  ClearErrors
  SetOutPath "$INSTDIR"
  !insertmacro ArchivosBinam "$INSTDIR"
  ${If} ${Errors}
    SetErrorLevel 5
    Call FailInstall
  ${EndIf}
  ; Moved from an unprotected folder: drop what still starts the old copy. Its files stay, and are never run here.
  ${If} $AllUsers == 1
  ${AndIf} $Previous != ""
  ${AndIf} $Previous != $INSTDIR
    Push $Previous
    Call DesktopLinkState
    Pop $0
    ${If} $0 == "owned"
      Delete "$DESKTOP\Binam Data.lnk"
    ${EndIf}
    Push $INSTDIR
    StrCpy $INSTDIR $Previous
    !insertmacro RemoveAssociation
    !insertmacro RemoveContext ".csv"
    !insertmacro RemoveContext ".xlsx"
    !insertmacro RemoveContext ".tsv"
    Pop $INSTDIR
    DetailPrint "$(Moved)"
    MessageBox MB_ICONINFORMATION "$(Moved)" /SD IDOK
  ${EndIf}
  ClearErrors
  WriteRegStr SHCTX "${ARP}" "DisplayName" "Binam Data"
  WriteRegStr SHCTX "${ARP}" "DisplayVersion" "${VERSION}"
  WriteRegStr SHCTX "${ARP}" "Publisher" "Binam Data contributors"
  WriteRegStr SHCTX "${ARP}" "DisplayIcon" '$\"$INSTDIR\BinamData.exe$\",0'
  WriteRegStr SHCTX "${ARP}" "InstallLocation" "$INSTDIR"
  WriteRegStr SHCTX "${ARP}" "URLInfoAbout" "file:///$INSTDIR\BinamData-Help.md"
  WriteRegStr SHCTX "${ARP}" "UninstallString" '$\"$INSTDIR\Uninstall.exe$\"'
  WriteRegStr SHCTX "${ARP}" "QuietUninstallString" '$\"$INSTDIR\Uninstall.exe$\" /S'
  WriteRegDWORD SHCTX "${ARP}" "NoModify" 1
  WriteRegDWORD SHCTX "${ARP}" "NoRepair" 1
  WriteRegDWORD SHCTX "${ARP}" "Language" $LANGUAGE
  ${GetTime} "" "L" $0 $1 $2 $3 $4 $5 $6
  WriteRegStr SHCTX "${ARP}" "InstallDate" "$2$1$0"

  ; Count only the files shipped by setup, even if the directory contains user files.
  StrCpy $3 0
  !macro CountFile FILE
    FileOpen $0 "$INSTDIR\${FILE}" r
    FileSeek $0 0 END $1
    FileClose $0
    IntOp $3 $3 + $1
  !macroend
  !insertmacro CountFile "BinamData.exe"
  !insertmacro CountFile "WebView2Loader.dll"
  !insertmacro CountFile "binam-data-convert.exe"
  !insertmacro CountFile "binam-data-mcp.exe"
  !insertmacro CountFile "THIRD_PARTY_NOTICES.txt"
  !insertmacro CountFile "LICENSE.txt"
  !insertmacro CountFile "BinamData.Project.ico"
  !insertmacro CountFile "BinamData-ReleaseNotes.txt"
  !insertmacro CountFile "BinamData-Help.md"
  !insertmacro CountFile "Uninstall.exe"
  IntOp $3 $3 + 1023
  IntOp $3 $3 / 1024
  WriteRegDWORD SHCTX "${ARP}" "EstimatedSize" $3
  ${If} ${Errors}
    SetErrorLevel 5
    Call FailInstall
  ${EndIf}
SectionEnd

Section "$(Desktop)" DesktopOpt
  Push $INSTDIR
  Call DesktopLinkState
  Pop $0
  StrCpy $1 0
  ${If} $0 == "owned"
    StrCpy $1 1
  ${ElseIf} $0 == "missing"
    ClearErrors
    CreateShortcut "$DESKTOP\Binam Data.lnk" "$INSTDIR\BinamData.exe"
    ${IfNot} ${Errors}
      StrCpy $1 1
    ${EndIf}
  ${EndIf}
  WriteRegDWORD SHCTX "${ARP}" "DesktopShortcut" $1
SectionEnd

Section "$(StartMenu)" StartOpt
  ${If} $HasStartMenu == 1
    Call RemoveStartMenu
  ${EndIf}
  CreateDirectory "$SMPROGRAMS\Binam Data"
  CreateShortcut "$SMPROGRAMS\Binam Data\Binam Data.lnk" "$INSTDIR\BinamData.exe"
  CreateShortcut "$SMPROGRAMS\Binam Data\$(Remove).lnk" "$INSTDIR\Uninstall.exe"
  WriteRegDWORD SHCTX "${ARP}" "StartMenu" 1
SectionEnd

Section "$(Assoc)" AssocOpt
  ClearErrors
  ReadRegStr $0 SHCTX "${CLASSES}\.binam" ""
  ${If} ${Errors}
    DeleteRegValue SHCTX "${ARP}" "PreviousAssociation"
  ${ElseIf} $0 != "${PROJECT}"
    WriteRegStr SHCTX "${ARP}" "PreviousAssociation" "$0"
  ${EndIf}
  WriteRegStr SHCTX "${CLASSES}\.binam" "" "${PROJECT}"
  WriteRegStr SHCTX "${CLASSES}\.binam\OpenWithProgids" "${PROJECT}" ""
  WriteRegStr SHCTX "${CLASSES}\${PROJECT}" "" "$(ProjectType)"
  WriteRegStr SHCTX "${CLASSES}\${PROJECT}\DefaultIcon" "" '$\"$INSTDIR\BinamData.Project.ico$\",0'
  WriteRegStr SHCTX "${CLASSES}\${PROJECT}\shell\open\command" "" '$\"$INSTDIR\BinamData.exe$\" $\"%1$\"'
SectionEnd

Section /o "$(Context)" ContextOpt
  !insertmacro AddContext ".csv"
  !insertmacro AddContext ".xlsx"
  !insertmacro AddContext ".tsv"
SectionEnd

Section "-Integrations"
  ${IfNot} ${SectionIsSelected} ${DesktopOpt}
  ${AndIf} $HasDesktop == 1
    Push $Previous
    Call DesktopLinkState
    Pop $0
    ${If} $0 == "owned"
      Delete "$DESKTOP\Binam Data.lnk"
    ${EndIf}
    WriteRegDWORD SHCTX "${ARP}" "DesktopShortcut" 0
  ${EndIf}
  ${IfNot} ${SectionIsSelected} ${StartOpt}
  ${AndIf} $HasStartMenu == 1
    Call RemoveStartMenu
    WriteRegDWORD SHCTX "${ARP}" "StartMenu" 0
  ${EndIf}
  ${IfNot} ${SectionIsSelected} ${AssocOpt}
    !insertmacro RemoveAssociation
  ${EndIf}
  ${IfNot} ${SectionIsSelected} ${ContextOpt}
    !insertmacro RemoveContext ".csv"
    !insertmacro RemoveContext ".xlsx"
    !insertmacro RemoveContext ".tsv"
  ${EndIf}
  !insertmacro NotifyShell
SectionEnd

!insertmacro MUI_FUNCTION_DESCRIPTION_BEGIN
  !insertmacro MUI_DESCRIPTION_TEXT ${Core} "$(CoreDesc)"
!insertmacro MUI_FUNCTION_DESCRIPTION_END

Function .onInit
  ${GetParameters} $Params
  ClearErrors
  ${GetOptions} $Params "/ACTUALIZAR=" $UpdatePid
  ${IfNot} ${Errors}
    ClearErrors
    ${GetOptions} $Params "/RECUPERAR=" $UpdateRecovery
    Call ActualizarInstalacion
  ${EndIf}
  StrCpy $ExplicitDir "$INSTDIR"
  StrCpy $AllUsers 0
  StrCpy $Repairing 0
  Call SelectLanguage
  ClearErrors
  ${GetOptions} $Params "/LOG" $0
  ${IfNot} ${Errors}
    StrCpy $LogEnabled 1
  ${EndIf}
  Push "Binam Data Setup ${VERSION} started"
  Call WriteLog
  ClearErrors
  ${GetOptions} $Params "/ALLUSERS" $0
  ${IfNot} ${Errors}
    Call UseAllUsers
    ClearErrors
    ${GetOptions} $Params "/RESUMESCOPE" $0
    ${IfNot} ${Errors}
      StrCpy $ResumeScope 1
    ${EndIf}
  ${EndIf}
  Call LoadScope
  IfSilent 0 +2
    Call DetectWebView
FunctionEnd

Function SkipIntro
  ${If} $ResumeScope == 1
    Abort
  ${EndIf}
FunctionEnd

Function SelectLanguage
  System::Call 'kernel32::GetUserDefaultUILanguage() i.r0'
  IntOp $0 $0 & 0x3ff
  StrCpy $LANGUAGE ${LANG_SPANISH}
  ${If} $0 == 9
    StrCpy $LANGUAGE ${LANG_ENGLISH}
  ${EndIf}
  ClearErrors
  ${GetOptions} $Params "/LANG=" $0
  ${If} $0 == "es"
    StrCpy $LANGUAGE ${LANG_SPANISH}
  ${ElseIf} $0 == "en"
    StrCpy $LANGUAGE ${LANG_ENGLISH}
  ${EndIf}
FunctionEnd

; Request elevation only for machine scope, using the same signed executable when signed.
; The silent parent waits and returns the elevated process's exit status.
!macro ElevationCall
  System::Call '*(i 60, i 0x140, p $HWNDPARENT, w "runas", w r0, w r1, p 0, i 1, p 0, p 0, p 0, p 0, p 0, p 0, p 0) p.r2'
  System::Call 'shell32::ShellExecuteExW(p r2) i.r3'
  System::Call '*$2(i, i, p, p, p, p, p, i, p, p, p, p, p, p, p.r4)'
  System::Free $2
!macroend

!macro AwaitElevation
  StrCpy $0 0
  IfSilent 0 +4
    System::Call 'kernel32::WaitForSingleObject(p r4, i -1)'
    System::Call 'kernel32::GetExitCodeProcess(p r4, *i.r0)'
    SetErrorLevel $0
  System::Call 'kernel32::CloseHandle(p r4)'
  Quit
!macroend

Function UseAllUsers
  System::Call 'shell32::IsUserAnAdmin() i.r0'
  ${If} $0 == 0
    StrCpy $0 "$EXEPATH"
    StrCpy $1 '$Params /ALLUSERS'
    IfSilent elevation_arguments_ready
    ${If} $HWNDPARENT != 0
      StrCpy $1 '$1 /RESUMESCOPE'
    ${EndIf}
    elevation_arguments_ready:
    ${If} $ExplicitDir != ""
      StrCpy $1 '$1 /D=$ExplicitDir'
    ${EndIf}
    !insertmacro ElevationCall
    ${If} $3 != 0
      !insertmacro AwaitElevation
    ${EndIf}
    MessageBox MB_ICONEXCLAMATION "$(ElevationFailed)" /SD IDOK
    IfSilent 0 +3
      SetErrorLevel 2
      Quit
    Abort
  ${EndIf}
  StrCpy $AllUsers 1
FunctionEnd

Function LoadScope
  ${If} $AllUsers == 1
    SetShellVarContext all
    StrCpy $INSTDIR "$PROGRAMFILES64\Binam Data"
  ${Else}
    SetShellVarContext current
    StrCpy $INSTDIR "$LOCALAPPDATA\Programs\Binam Data"
  ${EndIf}
  ReadRegStr $Previous SHCTX "${ARP}" "InstallLocation"
  ${If} $Previous != ""
    StrCpy $INSTDIR $Previous
    ; All users registered outside the protected folder: move the installation there.
    ${If} $AllUsers == 1
    ${AndIf} $Previous != "$PROGRAMFILES64\Binam Data"
      StrCpy $INSTDIR "$PROGRAMFILES64\Binam Data"
    ${EndIf}
  ${EndIf}
  ${If} $ExplicitDir != ""
    StrCpy $INSTDIR $ExplicitDir
  ${EndIf}

  StrCpy $HasDesktop 0
  StrCpy $HasStartMenu 0
  !insertmacro SelectSection ${DesktopOpt}
  !insertmacro SelectSection ${StartOpt}
  !insertmacro SelectSection ${AssocOpt}
  !insertmacro UnselectSection ${ContextOpt}
  ${If} $Previous != ""
    ReadRegDWORD $HasDesktop SHCTX "${ARP}" "DesktopShortcut"
    ${If} $HasDesktop == ""
      StrCpy $HasDesktop 0
      Push $Previous
      Call DesktopLinkState
      Pop $0
      ${If} $0 == "owned"
        StrCpy $HasDesktop 1
      ${EndIf}
    ${EndIf}
    ${If} $HasDesktop == 0
      !insertmacro UnselectSection ${DesktopOpt}
    ${EndIf}
    ReadRegDWORD $HasStartMenu SHCTX "${ARP}" "StartMenu"
    ${If} $HasStartMenu == ""
      StrCpy $HasStartMenu 1
    ${EndIf}
    ${If} $HasStartMenu == 0
      !insertmacro UnselectSection ${StartOpt}
    ${EndIf}
    ReadRegStr $0 SHCTX "${CLASSES}\.binam" ""
    ${If} $0 != "${PROJECT}"
      !insertmacro UnselectSection ${AssocOpt}
    ${EndIf}
    ReadRegStr $0 SHCTX "${CLASSES}\SystemFileAssociations\.csv\shell\BinamData.Open\command" ""
    ${If} $0 == '$\"$Previous\BinamData.exe$\" $\"%1$\"'
      !insertmacro SelectSection ${ContextOpt}
    ${EndIf}
  ${EndIf}

  ClearErrors
  ${GetOptions} $Params "/NOSHORTCUTS" $0
  ${IfNot} ${Errors}
    !insertmacro UnselectSection ${DesktopOpt}
    !insertmacro UnselectSection ${StartOpt}
  ${EndIf}
  ClearErrors
  ${GetOptions} $Params "/NOASSOC" $0
  ${IfNot} ${Errors}
    !insertmacro UnselectSection ${AssocOpt}
    !insertmacro UnselectSection ${ContextOpt}
  ${EndIf}
FunctionEnd

!macro CreateDialog TITLE DESC
  !insertmacro MUI_HEADER_TEXT "$(${TITLE})" "$(${DESC})"
  nsDialogs::Create 1018
  Pop $Dialog
  ${If} $Dialog == error
    Abort
  ${EndIf}
!macroend

Function ModePage
  ClearErrors
  ${GetOptions} $Params "/ALLUSERS" $0
  ${IfNot} ${Errors}
    Abort
  ${EndIf}
  !insertmacro CreateDialog ModeTitle ModeDesc
  ${NSD_CreateRadioButton} 0 20u 100% 15u "$(ModeUser)"
  Pop $FirstChoice
  ${NSD_CreateRadioButton} 0 45u 100% 15u "$(ModeAll)"
  Pop $SecondChoice
  ${If} $AllUsers == 1
    ${NSD_Check} $SecondChoice
  ${Else}
    ${NSD_Check} $FirstChoice
  ${EndIf}
  nsDialogs::Show
FunctionEnd

Function ModeLeave
  ${NSD_GetState} $SecondChoice $0
  ${If} $0 == ${BST_CHECKED}
    Call UseAllUsers
  ${Else}
    StrCpy $AllUsers 0
  ${EndIf}
  Call LoadScope
FunctionEnd

Function MaintenancePage
  ${If} $Previous == ""
    Abort
  ${EndIf}
  !insertmacro CreateDialog MaintenanceTitle MaintenanceDesc
  ${NSD_CreateLabel} 0 5u 100% 20u "$(ExistingPath)"
  Pop $0
  ${NSD_CreateRadioButton} 0 28u 100% 14u "$(Update)"
  Pop $FirstChoice
  ${NSD_CreateRadioButton} 0 48u 100% 14u "$(Repair)"
  Pop $SecondChoice
  ${NSD_CreateRadioButton} 0 68u 100% 14u "$(Remove)"
  Pop $ThirdChoice
  ${If} $Repairing == 1
    ${NSD_Check} $SecondChoice
  ${Else}
    ${NSD_Check} $FirstChoice
  ${EndIf}
  nsDialogs::Show
FunctionEnd

Function MaintenanceLeave
  ${NSD_GetState} $ThirdChoice $0
  ${If} $0 == ${BST_CHECKED}
    ; Setup is elevated here: never run an uninstaller from a folder other users may be able to change.
    ${If} $AllUsers == 1
    ${AndIf} $Previous != "$PROGRAMFILES64\Binam Data"
      MessageBox MB_ICONEXCLAMATION "$(MoveFirst)"
      Abort
    ${EndIf}
    ClearErrors
    ExecShell "open" "$Previous\Uninstall.exe"
    ${If} ${Errors}
      MessageBox MB_ICONEXCLAMATION "$(InstallError)"
      Abort
    ${EndIf}
    Quit
  ${EndIf}
  ${NSD_GetState} $SecondChoice $Repairing
  Call LoadScope
FunctionEnd

Function OptionsPre
  ${If} $Repairing == 1
    Abort
  ${EndIf}
FunctionEnd

Function DetectWebView
  ReadRegStr $0 HKLM "${WEBVIEW}" "pv"
  ${If} $0 == ""
  ${OrIf} $0 == "0.0.0.0"
    ReadRegStr $0 HKCU "${WEBVIEW}" "pv"
  ${EndIf}
  ${If} $0 == ""
  ${OrIf} $0 == "0.0.0.0"
    Push "WebView2 Runtime missing; see ${WEBVIEW_URL}"
    Call WriteLog
    StrCpy $0 0
  ${Else}
    StrCpy $0 1
  ${EndIf}
FunctionEnd

Function WebViewPage
  Call DetectWebView
  ${If} $0 == 1
    Abort
  ${EndIf}
  !insertmacro CreateDialog WebTitle WebDesc
  ${NSD_CreateLabel} 0 12u 100% 35u "$(WebMissing)"
  Pop $0
  ${NSD_CreateLink} 0 55u 100% 15u "$(WebLink)"
  Pop $0
  ${NSD_OnClick} $0 OpenWebView
  nsDialogs::Show
FunctionEnd

Function OpenWebView
  Pop $0
  ExecShell "open" "${WEBVIEW_URL}"
FunctionEnd

Function DirectoryPre
  ; A registered install is serviced in place so its files and registration stay consistent.
  ${If} $Previous != ""
    Abort
  ${EndIf}
FunctionEnd

Function DirectoryLeave
  Call ValidateDirectory
  ${If} $0 == 3
    MessageBox MB_ICONEXCLAMATION "$(SpaceError)"
    Abort
  ${ElseIf} $0 != 0
    ${If} $AllUsers == 1
      MessageBox MB_ICONEXCLAMATION "$(AllUsersPathError)"
    ${Else}
      MessageBox MB_ICONEXCLAMATION "$(PathError)"
    ${EndIf}
    Abort
  ${EndIf}
FunctionEnd

Function ValidateDirectory
  StrCpy $0 5
  ${If} $INSTDIR == ""
    Return
  ${EndIf}
  ; Win32, not GetFullPathName: the NSIS instruction returns "" for a folder that doesn't exist yet.
  Push $4
  StrCpy $3 $INSTDIR
  System::Call 'kernel32::GetFullPathNameW(w r3, i ${NSIS_MAX_STRLEN}, w .r4, p 0) i.r2'
  ${If} $2 != 0
  ${AndIf} $2 < ${NSIS_MAX_STRLEN}
    StrCpy $3 $4
  ${Else}
    StrCpy $3 ""
  ${EndIf}
  Pop $4
  ${If} $3 == ""
    Return
  ${EndIf}
  StrCpy $INSTDIR $3

  ; All users: only the fixed folder under Program Files, which only administrators can change. Files run elevated from it.
  ; Checked for updates too; a junction there would redirect the writes (0x400 = reparse point).
  ${If} $AllUsers == 1
    StrCmp $INSTDIR "$PROGRAMFILES64\Binam Data" +2
    Return
    System::Call 'kernel32::GetFileAttributesW(w "$INSTDIR") i.r1'
    ${If} $1 != -1
      IntOp $1 $1 & 0x400
      ${If} $1 != 0
        Return
      ${EndIf}
    ${EndIf}
  ${EndIf}
  ${If} $Previous != ""
    StrCmp $INSTDIR $Previous check_space
    ; A machine install being moved into Program Files is checked like a new one.
    ${If} $AllUsers != 1
      Return
    ${EndIf}
  ${EndIf}

  ; A new install doesn't overwrite names in an existing non-empty folder.
  ClearErrors
  FindFirst $1 $2 "$INSTDIR\*"
  ${IfNot} ${Errors}
    ${Do}
      ${If} $2 != "."
      ${AndIf} $2 != ".."
        FindClose $1
        Return
      ${EndIf}
      FindNext $1 $2
    ${LoopUntil} ${Errors}
    FindClose $1
  ${EndIf}

  check_space:
  StrCpy $0 3
  StrCpy $1 "$INSTDIR"
  ${DoUntil} ${FileExists} "$1\*.*"
    ${GetParent} "$1" $2
    ${If} $2 == ""
      ${GetRoot} "$INSTDIR" $1
      StrCpy $1 "$1\"
      ${ExitDo}
    ${EndIf}
    StrCpy $1 "$2"
  ${Loop}
  System::Call 'kernel32::GetDiskFreeSpaceExW(w r1, *l.r2, p 0, p 0) i.r3'
  ${If} $3 == 0
    Return
  ${EndIf}
  System::Int64Op $2 / 1024
  Pop $2
  SectionGetSize ${Core} $3
  IntOp $3 $3 + 256 ; uninstaller and filesystem overhead
  System::Int64Op $2 < $3
  Pop $2
  ${If} $2 == 0
    StrCpy $0 0
  ${EndIf}
FunctionEnd

Function LaunchBinamData
  ${If} $AllUsers == 1
    ; Delegate to the interactive shell so the app runs in the desktop user's context.
    Exec '"$WINDIR\explorer.exe" "$INSTDIR\BinamData.exe"'
  ${Else}
    Exec '"$INSTDIR\BinamData.exe"'
  ${EndIf}
FunctionEnd

Function ShowReleaseNotes
  ExecShell "open" "$INSTDIR\BinamData-ReleaseNotes.txt"
FunctionEnd

!macro StartMenuCleanup PREFIX
Function ${PREFIX}RemoveStartMenu
  !insertmacro DeleteShortcut "$SMPROGRAMS\Binam Data" "Binam Data"
  !insertmacro DeleteShortcut "$SMPROGRAMS\Binam Data" "Desinstalar Binam Data"
  !insertmacro DeleteShortcut "$SMPROGRAMS\Binam Data" "Uninstall Binam Data"
  RMDir "$SMPROGRAMS\Binam Data"
FunctionEnd
!macroend
!insertmacro StartMenuCleanup ""
!insertmacro StartMenuCleanup "un."

Function .onInstSuccess
  Push "Installation completed"
  Call WriteLog
FunctionEnd

Function FailInstall
  Push "Installation stopped before completion"
  Call WriteLog
  MessageBox MB_ICONEXCLAMATION "$(InstallError)" /SD IDOK
  Quit
FunctionEnd

Function WriteLog
  Exch $0
  Push $1
  ${If} $LogEnabled == 1
    ClearErrors
    FileOpen $1 "$TEMP\BinamData-setup.log" a
    ${IfNot} ${Errors}
      FileSeek $1 0 END
      FileWrite $1 "$0$\r$\n"
      FileClose $1
    ${EndIf}
  ${EndIf}
  Pop $1
  Pop $0
FunctionEnd

; A write-open detects an in-use executable even when it has no top-level window.
; WM_CLOSE is sent only after checking the owning PID's full executable path.
!macro ProcessCheck PREFIX
Function ${PREFIX}CheckProcess
  StrCpy $BusyResult 0
  ${IfNot} ${FileExists} "$INSTDIR\BinamData.exe"
    Return
  ${EndIf}
  recheck:
  System::Call 'kernel32::CreateFileW(w "$INSTDIR\BinamData.exe", i 0x40000000, i 7, p 0, i 3, i 0x80, p 0) p.r0'
  ${If} $0 != -1
    System::Call 'kernel32::CloseHandle(p r0)'
    Return
  ${EndIf}
  StrCpy $BusyResult 1
  IfSilent done
  MessageBox MB_YESNO|MB_ICONQUESTION "$(Busy)" IDNO done
  StrCpy $CloseWindows 0
  next_window:
  System::Call 'user32::FindWindowExW(p 0, p $CloseWindows, p 0, p 0) p.r0'
  StrCpy $CloseWindows $0
  ${If} $CloseWindows == 0
    Goto retry_dialog
  ${EndIf}
  System::Call 'user32::GetWindowThreadProcessId(p $CloseWindows, *i.r1)'
  System::Call 'kernel32::OpenProcess(i 0x1000, i 0, i r1) p.r2'
  ${If} $2 != 0
    StrCpy $3 ${NSIS_MAX_STRLEN}
    System::Call 'kernel32::QueryFullProcessImageNameW(p r2, i 0, w .r4, *i r3) i.r5'
    System::Call 'kernel32::CloseHandle(p r2)'
    ${If} $5 != 0
    ${AndIf} $4 == "$INSTDIR\BinamData.exe"
      System::Call 'user32::PostMessageW(p $CloseWindows, i 0x10, p 0, p 0)'
    ${EndIf}
  ${EndIf}
  Goto next_window

  retry_dialog:
  Sleep 750
  System::Call 'kernel32::CreateFileW(w "$INSTDIR\BinamData.exe", i 0x40000000, i 7, p 0, i 3, i 0x80, p 0) p.r0'
  ${If} $0 != -1
    System::Call 'kernel32::CloseHandle(p r0)'
    StrCpy $BusyResult 0
    Return
  ${EndIf}
  MessageBox MB_RETRYCANCEL|MB_ICONEXCLAMATION "$(StillBusy)" IDCANCEL done
  StrCpy $BusyResult 0
  Goto recheck
  done:
FunctionEnd
!macroend
!insertmacro ProcessCheck ""
!insertmacro ProcessCheck "un."

Function un.onInit
  ; NSIS passes the original directory with a trailing slash to its temporary copy.
  StrCpy $0 $INSTDIR 1 -1
  ${If} $0 == "\"
    StrCpy $INSTDIR $INSTDIR -1
  ${EndIf}
  StrCpy $RemoveData 0
  SetShellVarContext current
  ReadRegStr $0 SHCTX "${ARP}" "InstallLocation"
  ${If} $0 != "$INSTDIR"
    SetShellVarContext all
    ReadRegStr $0 SHCTX "${ARP}" "InstallLocation"
    ${If} $0 != "$INSTDIR"
      SetErrorLevel 5
      Quit
    ${EndIf}
    System::Call 'shell32::IsUserAnAdmin() i.r0'
    ${If} $0 == 0
      ${GetParameters} $1
      StrCpy $0 "$INSTDIR\Uninstall.exe"
      !insertmacro ElevationCall
      ${If} $3 != 0
        !insertmacro AwaitElevation
      ${EndIf}
      MessageBox MB_ICONEXCLAMATION "$(ElevationFailed)" /SD IDOK
      SetErrorLevel 2
      Quit
    ${EndIf}
  ${EndIf}
  ReadRegDWORD $0 SHCTX "${ARP}" "Language"
  ${If} $0 != ""
    StrCpy $LANGUAGE $0
  ${EndIf}
FunctionEnd

; Use the Binam Data panel without the Spanish caption in the English UI.
!macro LocalizePanel PAGE
Function un.Localize${PAGE}Panel
  ${If} $LANGUAGE == ${LANG_ENGLISH}
    InitPluginsDir
    File "/oname=$PLUGINSDIR\binam-panel.bmp" "${ART_WELCOME}"
    ${NSD_FreeImage} $mui.${PAGE}Page.Image.Bitmap
    !insertmacro MUI_INTERNAL_FULLWINDOW_LOADWIZARDIMAGE "UN" $mui.${PAGE}Page.Image $PLUGINSDIR\binam-panel.bmp $mui.${PAGE}Page.Image.Bitmap
  ${EndIf}
FunctionEnd
!macroend
!insertmacro LocalizePanel Welcome
!insertmacro LocalizePanel Finish

!macro ProfileDirectory PATH
  System::Call 'kernel32::GetFileAttributesW(w "${PATH}") i.r0'
  IntOp $0 $0 & 0x410
!macroend

Function un.ClearProfile
  ClearErrors
  ExecWait '"$INSTDIR\BinamData.exe" --forget-credentials' $0
  ${If} ${Errors}
  ${OrIf} $0 != 0
    MessageBox MB_ICONEXCLAMATION "$(InstallError)" /SD IDOK
    SetErrorLevel 5
    Quit
  ${EndIf}
  ; 0x10 is FILE_ATTRIBUTE_DIRECTORY. The mask rejects reparse points.
  !insertmacro ProfileDirectory "$APPDATA\Binam Data"
  ${If} $0 == 0x10
    Delete "$APPDATA\Binam Data\settings.json"
    Delete "$APPDATA\Binam Data\window.json"
    Delete "$APPDATA\Binam Data\privacy-accepted"
    Delete "$APPDATA\Binam Data\recent.json"
    Delete "$APPDATA\Binam Data\project-paths.json"
    Delete "$APPDATA\Binam Data\mcp-session.json"
    RMDir "$APPDATA\Binam Data"
  ${EndIf}
  !insertmacro ProfileDirectory "$LOCALAPPDATA\Binam Data"
  ${If} $0 == 0x10
    !insertmacro ProfileDirectory "$LOCALAPPDATA\Binam Data\webview"
    ${If} $0 == 0x10
      RMDir /r "$LOCALAPPDATA\Binam Data\webview"
    ${EndIf}
    !insertmacro ProfileDirectory "$LOCALAPPDATA\Binam Data\recuperacion"
    ${If} $0 == 0x10
      RMDir /r "$LOCALAPPDATA\Binam Data\recuperacion"
    ${EndIf}
    !insertmacro ProfileDirectory "$LOCALAPPDATA\Binam Data\actualizador"
    ${If} $0 == 0x10
      RMDir /r "$LOCALAPPDATA\Binam Data\actualizador"
    ${EndIf}
    RMDir "$LOCALAPPDATA\Binam Data"
  ${EndIf}
FunctionEnd

Function un.ConfirmPage
  !insertmacro CreateDialog UnConfirmTitle UnConfirmDesc
  ${NSD_CreateLabel} 0 8u 100% 36u "$(UnConfirmBody)"
  Pop $0
  ${NSD_CreateCheckbox} 0 50u 100% 36u "$(DeleteData)"
  Pop $FirstChoice
  ${NSD_SetState} $FirstChoice $RemoveData
  nsDialogs::Show
FunctionEnd

Function un.ConfirmLeave
  ${NSD_GetState} $FirstChoice $RemoveData
FunctionEnd

Section "Uninstall"
  Call un.CheckProcess
  ${If} $BusyResult != 0
    SetErrorLevel 4
    Quit
  ${EndIf}
  DetailPrint "$(UnRemoving)"
  ; Las actualizaciones programadas dejan de tener sentido sin el programa.
  ExecWait '"$INSTDIR\BinamData.exe" --quitar-tareas' $0
  ${If} $0 != 0
    MessageBox MB_OK|MB_ICONEXCLAMATION "No se pudieron quitar todas las actualizaciones programadas. Revisa la carpeta Binam Data del Programador de tareas de Windows." /SD IDOK
  ${EndIf}
  ${If} $RemoveData == ${BST_CHECKED}
    Call un.ClearProfile
  ${EndIf}
  Push $INSTDIR
  Call un.DesktopLinkState
  Pop $0
  ${If} $0 == "owned"
    Delete "$DESKTOP\Binam Data.lnk"
  ${EndIf}
  ReadRegDWORD $0 SHCTX "${ARP}" "StartMenu"
  ${If} $0 == 1
    Call un.RemoveStartMenu
  ${EndIf}
  !insertmacro RemoveAssociation
  !insertmacro RemoveContext ".csv"
  !insertmacro RemoveContext ".xlsx"
  !insertmacro RemoveContext ".tsv"
  DeleteRegKey SHCTX "${ARP}"
  !insertmacro NotifyShell

  SetOutPath "$TEMP"
  Delete /REBOOTOK "$INSTDIR\BinamData.exe"
  Delete /REBOOTOK "$INSTDIR\WebView2Loader.dll"
  Delete /REBOOTOK "$INSTDIR\binam-data-convert.exe"
  Delete /REBOOTOK "$INSTDIR\binam-data-mcp.exe"
  Delete /REBOOTOK "$INSTDIR\THIRD_PARTY_NOTICES.txt"
  Delete /REBOOTOK "$INSTDIR\LICENSE.txt"
  Delete /REBOOTOK "$INSTDIR\BinamData.Project.ico"
  Delete /REBOOTOK "$INSTDIR\BinamData-ReleaseNotes.txt"
  Delete /REBOOTOK "$INSTDIR\BinamData-Help.md"
  Delete /REBOOTOK "$INSTDIR\Uninstall.exe"
  ; A non-empty directory can contain reports or other files owned by the user.
  RMDir "$INSTDIR"
  IfRebootFlag 0 +3
    RMDir /REBOOTOK "$INSTDIR"
    SetErrorLevel 3010
SectionEnd
