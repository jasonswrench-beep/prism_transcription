; Included by the installer Tauri generates (tauri.conf.json, bundle.windows.nsis.installerHooks).
;
; After uninstalling with "Delete the application data" ticked (never on an update), the settings folder goes too: it
; lists where each project's key file and linked recordings are. Tauri's own step removes only the io.github... folders.
; Only the files Prism Transcribe writes there are named, and the folder goes only if nothing else is in it. Projects,
; recordings, key files and the shared speech models are never touched.

!ifndef PT_SETTINGS
  !define PT_SETTINGS "$APPDATA\Prism Transcribe"
!endif

!macro NSIS_HOOK_POSTUNINSTALL
  ${If} $DeleteAppDataCheckboxState = 1
  ${AndIf} $UpdateMode <> 1
    SetShellVarContext current
    Delete "${PT_SETTINGS}\settings.json"
    Delete "${PT_SETTINGS}\settings.json.saving"
    Delete "${PT_SETTINGS}\projects.json"
    Delete "${PT_SETTINGS}\projects.json.saving"
    RMDir "${PT_SETTINGS}"
  ${EndIf}
!macroend
