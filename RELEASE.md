# StretchPilot 1.0.0-rc.1

Release candidate for x64 Windows with one active display. The installer and portable ZIP are unsigned. Use the installer for automatic sign-in.

- Save a display profile for each game and monitor one selected game at a time.
- Use optional laptop stretch and brightness control for VALORANT on a verified internal panel.
- Hide the dashboard during detection to release its memory. Right-click the tray icon to measure usage.
- Review a paused automatic start in Activity. RC 1 distinguishes a failed profile check, a laptop mode change and an outdated approval.
- Display and worker checks now reject desktop modes outside recovery limits before changing the screen.

## Upgrade and test

Close the game, select Stop and restore, then exit StretchPilot. Install over Alpha 11. Keep your local settings and recovery files. Review Display and reapply Settings if prompted. Wait for Ready before launching the game.

Test two game launches, focus switching, normal exit, emergency stop (Ctrl+Alt+F10), tray reopening and sign-in. Verify your original brightness and desktop mode after each session. Report only a reviewed safe summary.

## Limits

Games and drivers can override scaling. External displays and dedicated GPU configurations need additional testing. The experimental AMD editor changes the driver list for all users and requires a restart. Undo depends on the original backup and an unchanged driver list. The emergency stop covers gameplay changes only. See README.md for recovery after a crash.
