; P3.11.5 — register DocuPro's read-only PDF thumbnail and preview handlers for the current user.
;
; Registration mirrors `resources/shell/registration-manifest.json`; `tests/shell_handlers.rs`
; holds every entry here to the manifest, so the two cannot drift. Per-user (`HKCU`) because the
; NSIS install mode is `currentUser` and the installer never elevates.

!macro NSIS_HOOK_POSTINSTALL
  ; Thumbnail provider -> .pdf ShellEx -> CLSID -> InprocServer32.
  WriteRegStr HKCU "Software\Classes\.pdf\ShellEx\{e357fccd-a995-4576-b01f-234630154e96}" "" "{7B9C1E4A-2D6F-4B8B-9C7E-1A2B3C4D5E61}"
  WriteRegStr HKCU "Software\Classes\CLSID\{7B9C1E4A-2D6F-4B8B-9C7E-1A2B3C4D5E61}" "" "DocuPro PDF Thumbnail Handler"
  WriteRegStr HKCU "Software\Classes\CLSID\{7B9C1E4A-2D6F-4B8B-9C7E-1A2B3C4D5E61}\InprocServer32" "" "$INSTDIR\shell\docupro_shell.dll"
  WriteRegStr HKCU "Software\Classes\CLSID\{7B9C1E4A-2D6F-4B8B-9C7E-1A2B3C4D5E61}\InprocServer32" "ThreadingModel" "Apartment"

  ; Preview handler -> .pdf ShellEx -> CLSID -> InprocServer32.
  WriteRegStr HKCU "Software\Classes\.pdf\ShellEx\{8895b1c6-b41f-4c1c-a562-0d564250836f}" "" "{7B9C1E4A-2D6F-4B8B-9C7E-1A2B3C4D5E62}"
  WriteRegStr HKCU "Software\Classes\CLSID\{7B9C1E4A-2D6F-4B8B-9C7E-1A2B3C4D5E62}" "" "DocuPro PDF Preview Handler"
  WriteRegStr HKCU "Software\Classes\CLSID\{7B9C1E4A-2D6F-4B8B-9C7E-1A2B3C4D5E62}\InprocServer32" "" "$INSTDIR\shell\docupro_shell.dll"
  WriteRegStr HKCU "Software\Classes\CLSID\{7B9C1E4A-2D6F-4B8B-9C7E-1A2B3C4D5E62}\InprocServer32" "ThreadingModel" "Apartment"

  ; P3.17.1 — .pdf file-type icon: set only when the current default icon is empty or already
  ; DocuPro's own, so a user's chosen PDF application is never overridden.
  ReadRegStr $0 HKCU "Software\Classes\.pdf\DefaultIcon" ""
  StrCmp $0 "" 0 docupro_pdf_icon_own
    WriteRegStr HKCU "Software\Classes\.pdf\DefaultIcon" "" "$INSTDIR\icons\pdf-file.ico,0"
    Goto docupro_pdf_icon_done
docupro_pdf_icon_own:
  StrCmp $0 "$INSTDIR\icons\pdf-file.ico,0" 0 docupro_pdf_icon_done
    WriteRegStr HKCU "Software\Classes\.pdf\DefaultIcon" "" "$INSTDIR\icons\pdf-file.ico,0"
docupro_pdf_icon_done:
!macroend

!macro NSIS_HOOK_POSTUNINSTALL
  ; Remove the .pdf ShellEx values only while they still point at DocuPro's CLSIDs, so an
  ; uninstall cannot delete another application's handler if it took the association over.
  ReadRegStr $0 HKCU "Software\Classes\.pdf\ShellEx\{e357fccd-a995-4576-b01f-234630154e96}" ""
  StrCmp $0 "{7B9C1E4A-2D6F-4B8B-9C7E-1A2B3C4D5E61}" 0 +2
    DeleteRegValue HKCU "Software\Classes\.pdf\ShellEx\{e357fccd-a995-4576-b01f-234630154e96}" ""
  ReadRegStr $0 HKCU "Software\Classes\.pdf\ShellEx\{8895b1c6-b41f-4c1c-a562-0d564250836f}" ""
  StrCmp $0 "{7B9C1E4A-2D6F-4B8B-9C7E-1A2B3C4D5E62}" 0 +2
    DeleteRegValue HKCU "Software\Classes\.pdf\ShellEx\{8895b1c6-b41f-4c1c-a562-0d564250836f}" ""

  DeleteRegKey HKCU "Software\Classes\CLSID\{7B9C1E4A-2D6F-4B8B-9C7E-1A2B3C4D5E61}"
  DeleteRegKey HKCU "Software\Classes\CLSID\{7B9C1E4A-2D6F-4B8B-9C7E-1A2B3C4D5E62}"

  ; Remove the .pdf DefaultIcon only while it still points at DocuPro's icon file.
  ReadRegStr $0 HKCU "Software\Classes\.pdf\DefaultIcon" ""
  StrCmp $0 "$INSTDIR\icons\pdf-file.ico,0" 0 +2
    DeleteRegValue HKCU "Software\Classes\.pdf\DefaultIcon" ""
!macroend
