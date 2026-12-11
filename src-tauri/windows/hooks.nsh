; Installer hooks for Lightsper (wired through bundle.windows.nsis.installerHooks).
;
; Uninstall removes the "start with Windows" entry. The autostart plugin names
; it after the product name (tauri_plugin_autostart uses package_info().name,
; which is productName), so "${PRODUCTNAME}" is the exact value name.
;
; The Tauri updater installs an update by running the new installer with
; /UPDATE; the template stores that flag in $UpdateMode (1 = updating). An
; update must keep the entry, so everything here is skipped while updating.
!macro NSIS_HOOK_POSTUNINSTALL
  ${If} $UpdateMode <> 1
    DeleteRegValue HKCU "Software\Microsoft\Windows\CurrentVersion\Run" "${PRODUCTNAME}"
    ; The Task Manager on/off state for that entry.
    DeleteRegValue HKCU "Software\Microsoft\Windows\CurrentVersion\Explorer\StartupApproved\Run" "${PRODUCTNAME}"
  ${EndIf}
!macroend

; Until 0.4.0 the program file was captiontool.exe; it is Lightsper.exe now,
; so Task Manager shows the app's name. Remove the old file so nothing keeps
; starting the old version. The "start with Windows" entry is pointed at the
; new file by the app itself on its first start (autostart::repair).
!macro NSIS_HOOK_POSTINSTALL
  Delete "$INSTDIR\captiontool.exe"
!macroend
