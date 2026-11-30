!macro NSIS_HOOK_PREINSTALL
  IfFileExists "$INSTDIR\runtime\windows\system.squashfs" 0 haven_image_ready
  System::Call 'kernel32::CreateFileW(w "$INSTDIR\runtime\windows\system.squashfs", i 0x80000000, i 0, p 0, i 3, i 0x80, p 0)p.r0'
  IntCmp $0 -1 haven_image_busy
  System::Call 'kernel32::CloseHandle(p r0)'
  Goto haven_image_ready
  haven_image_busy:
    Abort "The Claude Haven system image is in use or inaccessible. Stop the environment, quit Claude Haven from the system tray, and run the installer again."
  haven_image_ready:
!macroend
