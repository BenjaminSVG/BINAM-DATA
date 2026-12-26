; Portable launcher. Files are unpacked for the lifetime of the application.
Unicode true
RequestExecutionLevel user
ManifestDPIAware true
XPStyle on
SetCompressor /SOLID lzma

!include "FileFunc.nsh"
!include "LogicLib.nsh"

!ifndef ART_ICON
  !ifdef ICON
    !define ART_ICON "${ICON}"
  !else
    !define ART_ICON "assets\binam.ico"
  !endif
!endif
!if /FileExists "${ART_ICON}"
!else
  !error "Binam Data portable artwork missing: ${ART_ICON}. Generate installer/assets or pass /DART_ICON=<absolute path>."
!endif

Name "Binam Data Analysis Portable ${VERSION}"
BrandingText "Binam Data ${VERSION}"
OutFile "${OUT}"
Icon "${ART_ICON}"
VIProductVersion "${VERSION}.0"
VIFileVersion "${VERSION}.0"
VIAddVersionKey "ProductName" "Binam Data Analysis"
VIAddVersionKey "CompanyName" "Binam Data contributors"
VIAddVersionKey "FileDescription" "Binam Data Portable"
VIAddVersionKey "LegalCopyright" "Copyright (c) 2026 Binam Data contributors"
VIAddVersionKey "InternalName" "BinamData-portable"
VIAddVersionKey "OriginalFilename" "BinamData-portable.exe"
VIAddVersionKey "ProductVersion" "${VERSION}"
VIAddVersionKey "FileVersion" "${VERSION}"

!searchreplace SIGN_CHECK "$%SIGN_CMD%" "%SIGN_CMD%" ""
!if "${SIGN_CHECK}" != ""
  !if "${SIGN_CHECK}" != "$"
    !finalize '$%SIGN_CMD% "%1"' = 0
  !endif
!endif

LoadLanguageFile "${NSISDIR}\Contrib\Language files\Spanish.nlf"
LoadLanguageFile "${NSISDIR}\Contrib\Language files\English.nlf"
!include "lang\portable.nsh"

Function .onInit
  System::Call 'kernel32::GetUserDefaultUILanguage() i.r0'
  IntOp $0 $0 & 0x3ff
  StrCpy $LANGUAGE ${LANG_SPANISH}
  ${If} $0 == 9
    StrCpy $LANGUAGE ${LANG_ENGLISH}
  ${EndIf}
  IfSilent +2
    Banner::show /set 1030 "$(PortableBody)" "$(PortableTitle)"
  SetSilent silent
FunctionEnd

Section
  ${GetParameters} $0
  StrCpy $1 $0 3
  ${If} $0 == "/S"
    StrCpy $0 ""
  ${ElseIf} $1 == "/S "
    StrCpy $0 $0 "" 3
  ${EndIf}
  InitPluginsDir
  ClearErrors
  SetOutPath "$PLUGINSDIR"
  File "/oname=BinamData.exe" "${EXE}"
  File "/oname=WebView2Loader.dll" "${DLL}"
  File "/oname=binam-data-convert.exe" "${CONVERT}"
  File "/oname=THIRD_PARTY_NOTICES.txt" "${NOTICES}"
  File "/oname=LICENSE.txt" "..\LICENSE"
  ${If} ${Errors}
    Banner::destroy
    SetErrorLevel 5
    Quit
  ${EndIf}
  Banner::destroy
  ClearErrors
  ExecWait '"$PLUGINSDIR\BinamData.exe" $0' $1
  ${If} ${Errors}
    StrCpy $1 5
  ${EndIf}
  ; The current directory must be outside the temporary directory before removal.
  SetOutPath "$TEMP"
  RMDir /r "$PLUGINSDIR"
  SetErrorLevel $1
SectionEnd
