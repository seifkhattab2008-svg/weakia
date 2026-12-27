; Runs before uninstall. Silent uninstalls keep the data; updates are skipped.
!macro NSIS_HOOK_PREUNINSTALL
  ${If} $UpdateMode <> 1
    MessageBox MB_YESNO|MB_DEFBUTTON2 "Also remove weakia's data?$\r$\n$\r$\n$APPDATA\weakia (settings and backups, logs, history, reports)$\r$\n$APPDATA\com.weakia.app and $LOCALAPPDATA\com.weakia.app (cache)$\r$\nThe 'Start with Windows' entry$\r$\n$\r$\nRecordings, screenshots and PawnIO are kept." /SD IDNO IDNO weakia_keep
      RMDir /r "$APPDATA\weakia"
      RMDir /r "$APPDATA\com.weakia.app"
      RMDir /r "$LOCALAPPDATA\com.weakia.app"
      Delete "$TEMP\weakia-upload.bin"
      DeleteRegValue HKCU "Software\Microsoft\Windows\CurrentVersion\Run" "weakia"
    weakia_keep:
  ${EndIf}
!macroend
