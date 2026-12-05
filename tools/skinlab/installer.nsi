; Kororythm SkinLab installer (NSIS, Modern UI 2).
; Build: makensis -DVERSION=0.1.0 -DEXE=path\to\skinlab.exe -DOUT=SkinLab-Setup.exe installer.nsi
; Installs for the current user only, so no administrator rights are needed.

Unicode true
!include "MUI2.nsh"

!ifndef VERSION
  !define VERSION "0.1.0"
!endif
!ifndef EXE
  !define EXE "target\x86_64-pc-windows-gnu\release\skinlab.exe"
!endif
!ifndef EXE32
  !define EXE32 "target\i686-pc-windows-gnu\release\skinlab.exe"
!endif
!ifndef OUT
  !define OUT "Kororythm-SkinLab-${VERSION}-Setup.exe"
!endif

Name "Kororythm SkinLab"
OutFile "${OUT}"
InstallDir "$LOCALAPPDATA\Programs\Kororythm SkinLab"
InstallDirRegKey HKCU "Software\Kororythm SkinLab" "InstallDir"
RequestExecutionLevel user
SetCompressor /SOLID lzma
BrandingText "Kororythm SkinLab ${VERSION}"

VIProductVersion "${VERSION}.0"
VIAddVersionKey "ProductName" "Kororythm SkinLab"
VIAddVersionKey "FileDescription" "Kororythm SkinLab installer"
VIAddVersionKey "FileVersion" "${VERSION}"
VIAddVersionKey "ProductVersion" "${VERSION}"
VIAddVersionKey "LegalCopyright" "GPL-3.0"

!define MUI_ICON "..\..\desktop\build\appicon.ico"
!define MUI_UNICON "..\..\desktop\build\appicon.ico"
!define MUI_ABORTWARNING
!define MUI_WELCOMEPAGE_TEXT "This will install Kororythm SkinLab ${VERSION}.$\r$\n$\r$\nSkinLab reads a mounted Windows 7 volume and, step by step, pulls out Windows Media Player 12's images, layouts and visualizations, upscales them and builds a skin pack for Kororythm.$\r$\n$\r$\nIt only reads the Windows 7 volume; it never changes it."
!define MUI_FINISHPAGE_RUN "$INSTDIR\skinlab.exe"
!define MUI_FINISHPAGE_RUN_TEXT "Start SkinLab"

!insertmacro MUI_PAGE_WELCOME
!insertmacro MUI_PAGE_DIRECTORY
!insertmacro MUI_PAGE_INSTFILES
!insertmacro MUI_PAGE_FINISH
!insertmacro MUI_UNPAGE_CONFIRM
!insertmacro MUI_UNPAGE_INSTFILES
!insertmacro MUI_LANGUAGE "English"
!insertmacro MUI_LANGUAGE "Spanish"

!define UNINST "Software\Microsoft\Windows\CurrentVersion\Uninstall\Kororythm SkinLab"

Section "SkinLab" SecMain
  SectionIn RO
  SetOutPath "$INSTDIR"
  File "/oname=skinlab.exe" "${EXE}"
  ; records visualizations from a 32-bit Windows 7 (its plug-ins are 32-bit DLLs)
  File "/oname=skinlab-x86.exe" "${EXE32}"
  File "/oname=README.txt" "README.txt"
  CreateShortCut "$SMPROGRAMS\Kororythm SkinLab.lnk" "$INSTDIR\skinlab.exe"
  CreateShortCut "$DESKTOP\Kororythm SkinLab.lnk" "$INSTDIR\skinlab.exe"
  WriteRegStr HKCU "Software\Kororythm SkinLab" "InstallDir" "$INSTDIR"
  WriteUninstaller "$INSTDIR\uninstall.exe"
  WriteRegStr HKCU "${UNINST}" "DisplayName" "Kororythm SkinLab"
  WriteRegStr HKCU "${UNINST}" "DisplayVersion" "${VERSION}"
  WriteRegStr HKCU "${UNINST}" "Publisher" "Kororythm"
  WriteRegStr HKCU "${UNINST}" "DisplayIcon" "$INSTDIR\skinlab.exe"
  WriteRegStr HKCU "${UNINST}" "UninstallString" '"$INSTDIR\uninstall.exe"'
  WriteRegDWORD HKCU "${UNINST}" "NoModify" 1
  WriteRegDWORD HKCU "${UNINST}" "NoRepair" 1
SectionEnd

Section "Uninstall"
  Delete "$SMPROGRAMS\Kororythm SkinLab.lnk"
  Delete "$DESKTOP\Kororythm SkinLab.lnk"
  Delete "$INSTDIR\skinlab.exe"
  Delete "$INSTDIR\skinlab-x86.exe"
  Delete "$INSTDIR\README.txt"
  Delete "$INSTDIR\uninstall.exe"
  RMDir "$INSTDIR"
  DeleteRegKey HKCU "${UNINST}"
  DeleteRegKey HKCU "Software\Kororythm SkinLab"
SectionEnd
