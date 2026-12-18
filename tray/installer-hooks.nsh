; The hidden `tandem-open --keep` (src/keeper.rs) may be running: end it, so its file can be
; replaced or removed. The next account opened starts it again.
!macro NSIS_HOOK_PREINSTALL
  nsExec::Exec 'taskkill /F /IM tandem-open.exe'
  Pop $0
!macroend

!macro NSIS_HOOK_PREUNINSTALL
  nsExec::Exec 'taskkill /F /IM tandem-open.exe'
  Pop $0
!macroend

; Uninstalling Tandem takes back its offer to open apps' links (see src/links.rs). Windows then
; opens them with the app itself again. Updates keep it: the new copy offers itself again anyway.
!macro NSIS_HOOK_POSTUNINSTALL
  ${If} $UpdateMode <> 1
    DeleteRegValue HKCU "Software\RegisteredApplications" "Tandem"
    DeleteRegKey HKCU "Software\Tandem\Capabilities"
    DeleteRegKey /ifempty HKCU "Software\Tandem"
    DeleteRegKey HKCU "Software\Classes\Tandem.claude"
  ${EndIf}
!macroend
