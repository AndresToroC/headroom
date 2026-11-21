; Headroom NSIS installer hooks.
; The helper service (HeadroomHelper) is only installed when Headroom is installed for all users
; (in Program Files); headroom.exe --install-service refuses any other location.

!macro NSIS_HOOK_PREINSTALL
  ; Stop the service so the executable can be replaced on update
  IfFileExists "$INSTDIR\headroom.exe" 0 +2
    nsExec::Exec '"$INSTDIR\headroom.exe" --stop-service'
!macroend

!macro NSIS_HOOK_POSTINSTALL
  nsExec::Exec '"$INSTDIR\headroom.exe" --install-service'
!macroend

!macro NSIS_HOOK_PREUNINSTALL
  nsExec::Exec '"$INSTDIR\headroom.exe" --uninstall-service'
!macroend
