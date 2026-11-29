; Dodatki Konvert do instalatora NSIS (bundle.windows.nsis.installerHooks).

; Przed odinstalowaniem usuń menu „Konvert” z Eksploratora (wpisy w HKCU tworzy sama aplikacja).
!macro NSIS_HOOK_PREUNINSTALL
  IfFileExists "$INSTDIR\${MAINBINARYNAME}.exe" 0 +2
    ExecWait '"$INSTDIR\${MAINBINARYNAME}.exe" --unregister-shell'
!macroend
