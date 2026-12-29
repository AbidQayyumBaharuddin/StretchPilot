# StretchPilot · 0.1.0-alpha.11

The resolution menu groups available modes by exact aspect ratio, narrowest first for the strongest horizontal stretch. A wheel notch moves the open menu by one row without changing the selection. Within each group the largest size comes first. For example, 2320x1600 and 1740x1200 appear under 1.45:1 when both are available at the current desktop refresh rate. Type a size directly to check a custom mode.

A portable, experimental Windows dashboard for one active display. Requires Windows PowerShell 5.1, WPF, administrator access and a driver that exposes the chosen mode. The optional executable starts Windows PowerShell with UAC. It still requires the adjacent app files. No scheduled task or network connection is required. Apache 2.0.

## Hands-free sign-in

Install the build in Program Files. Stop detection, select VALORANT and verify laptop stretch. In Settings enable sign-in, Start quietly in the tray and automatic detection, then apply and approve once. Apply saves the selected game profile. Sign-in waits about 12 seconds before starting the dashboard in the tray. Wait for detection before pressing Play. Calling the app manually still opens the dashboard. Recheck approval when switching modes, displays or drivers.

## Upgrading from Alpha 9

VALORANT automatic detection requires explicit laptop stretch approval again if the previous profile was resolution only. Close the game, stop detection, select VALORANT, enable laptop stretch, save the profile and apply Settings with automatic detection enabled. Wait for Laptop stretch ready. Resolution only remains available manually. Other games can still start automatically in resolution-only mode.

Activity verifies Windows display state. Check actual gameplay in the practice range because the game can override scaling after launch.

## Alpha 11 performance test

With the same profile and power settings, keep the client open and the game closed. Enable Use less CPU while waiting for VALORANT before starting detection. In Activity turn on Detailed to check for Event listener active. Measure in Settings with the dashboard open. Then choose Hide in tray and wait five seconds. Right-click the tray icon and choose **Measure tray usage (30 seconds)**. Leave the dashboard closed and reopen the tray menu for the result. This sample covers only the detection process including its tray. Opening the dashboard cancels the tray sample. Repeat three times and compare medians. Detection keeps running while the dashboard exits. Click the icon to reopen the saved profile. If the tray host is unavailable, the dashboard stays loaded. A Settings measurement delays handoff until it finishes. With detection stopped, hiding preserves the dashboard and unsaved edits. Check launch, a second launch, focus switching, game exit and emergency stop separately.

The listener waits in the compiled bridge for a Windows process event or stop signal. A timeout checks the emergency hotkey without scanning processes. Hybrid detection remains available by turning off the CPU option. Active gameplay checks and recovery intervals are unchanged. Startup attempts to resolve the single live monitor directly and falls back to device enumeration for recovery and unusual paths.

## Quick start

1. Close the game. Steam or Riot Client may stay open.
2. On Display, choose a game. Scan checks common Riot folders on fixed drives, selected Steam games in default and registered libraries, and local Epic manifests. VALORANT and CS2 are built-in choices. Use + Add to select another game executable. Names support letters A-Z, digits, underscores, dots and hyphens without spaces. The app stores the process name locally and never launches the file. Games with identical executable names share a profile.
3. Pick a ratio or type a resolution. Check profile validates the current refresh rate. If no exact preset is listed, the app proposes dimensions. Unsupported modes stay blocked. See Recovery for missing driver modes.
4. For the original VALORANT laptop workflow, enable laptop stretch and optional brightness. Otherwise leave laptop stretch off. Save profile, select Start, wait for Ready, then launch the game.
5. Exit the game to restore the desktop. Stop and restore before changing profiles. Emergency stop is Ctrl+Alt+F10.

### Compatibility preview

Resolution only works with a single healthy, identifiable Windows monitor and one active display path. It listens for a process start in your session, checks the live process and attempts one mode change. If the listener is unavailable, detection falls back to 850 ms polling. It skips a changed desktop size, does not disable devices or adjust brightness, and keeps a local recovery journal. Save before switching. Each game keeps its own resolution. VALORANT laptop profiles also store brightness. VALORANT laptop stretch defaults on only for a verified built-in screen. Save profile preserves an explicit choice. Other games use resolution only. Only the selected game is monitored. Alpha 6 preferences load as the first profile. Back up preferences.json before upgrading if you plan to downgrade. Automatic detection follows one approved profile. Approve the new profile after switching games.

Test on a single display first. Dedicated GPU and external monitor support is experimental. Scaling depends on the driver and game. A game can override the mode or retain black bars. Compare gameplay with the same scene at native resolution. Check game exit, emergency stop, and a second launch. Hardware compatibility is unverified.

## Check a missing mode

Select 3:2 or type the dimensions, then click Check Hz. This lists rates exposed by Windows for the selected dimensions and colour depth. Check profile tests the current desktop rate. A 3:2 mode at a different rate will not automatically lower the refresh rate. If a mode is missing, select + Mode for the optional AMD editor. In VALORANT, 4:3 may produce top and bottom black bars. Try a wider supported mode.

## AMD editor (experimental)

Exit the game and stop monitoring. On Display select + Mode. Choose a preset or type even dimensions within your current desktop. Select Add resolution. StretchPilot automatically finds a compatible existing entry and tests it at the desktop refresh rate. If none qualifies, the operation stops before writing. Review the adapter in the confirmation, confirm and restart Windows. Enter the new dimensions on Display and use Check Hz and Check profile before playing. No external utility is invoked.

This persistent machine-wide change appends an eight-byte record to an existing DALNonStandardModesBCD1 binary value only. Dimensions use packed decimal. The last four bytes come from one matching reference with default depth and automatic or current rate. There is no timing override. Unsupported tables, missing references and duplicate dimensions are refused. This undocumented format may differ between driver versions. A successful write cannot guarantee driver acceptance, scaling or a particular refresh rate.

Recovery > Undo last addition removes only the last matching appended record. Restart afterward. Local ModeBackups under %LOCALAPPDATA%\StretchPilot contain the original list and adapter identity. Keep them private. A driver update or outside edit may invalidate undo. Do not uninstall or clear data before undoing unwanted additions. The emergency hotkey restores gameplay changes only.

## Appearance and activity

Settings follows the Windows accent by default. Choose Custom and pick a colour to override it. The app checks for Windows colour changes on activation. Labels switch to light text for dark accents. Appearance and the Detailed switch are saved locally in appearance.json, independently of monitoring permission.

Activity defaults to short, plain-language events. Turn on Detailed for timestamps, technical messages and timing. Warnings only works in both modes. Copy safe summary still exports predefined counts only.

Display offers 16:9, 3:2 and 1.45:1 (29:20) and 4:3 plus manual entry. Below 1.45:1 a compatibility warning appears based on observed fullscreen resets. This is a recommendation, not a universal game restriction. The selected mode must also be available in Windows.

## VALORANT laptop resource settings

Build.cmd now compiles DisplayBridge.dll and the launcher together. Keep the DLL beside the EXE. The interface uses local WPF controls, static vector shapes and system fonts. The PowerShell dashboard and watcher remain separate. Manual launch may request elevation. Installed copies can use the optional sign-in task.

- Display presets pick the largest available smaller mode matching the requested aspect ratio. Type custom dimensions directly in Display.
- Lightweight detection defaults on. It uses Windows process events instead of frequent process scans. If an event is late or missed, stop watching, disable Lightweight detection in Settings, apply and restart watching before the next game launch.
- To compare, keep Riot open, watch without launching the game, select Measure 30 seconds under Settings and leave the window open for 35 seconds. Repeat under the same conditions with lightweight detection disabled. CPU is process time divided by elapsed time and logical CPU count. Memory is the end sample of private bytes. Both include only the dashboard and its active watcher. These are local readings, not FPS or total system impact.
- The dashboard waits for the service tray to be ready before exiting. The service checks for an open dashboard every 750 ms. Activity paragraphs are created only on the Activity page.

## Setup

Exit every previous watcher. Choose either StretchPilot-Setup.exe for a Start menu entry and Windows uninstall support, or the portable ZIP. The build is unsigned. Review source and verify the corresponding SHA256.txt before running. The installer uses Inno Setup 6. Windows CI builds the launcher and tests a silent install and uninstall. PowerShell remains required.

1. Check and save the profile. Test with manual watching first. Stop and restore.
2. After upgrading, select your game, re-enable laptop stretch and brightness if wanted, check the profile and save it. In Settings enable Start game detection when StretchPilot opens. Confirm the profile again after any game, adapter, driver or display change.
3. To launch at Windows sign-in, install under Program Files using the administrator account you use for gaming. Select Start StretchPilot when I sign in and optionally Start quietly in the tray. Apply settings and approve the task. This replaces the old matching Startup shortcut. Sign out and back in to test. Allow about 12 seconds plus app startup before launching a game. Check Activity for Ready. Windows policy can prevent task creation.
4. To remove, disable all sign-in and auto-watch options, apply, exit, then use Windows Installed apps. Local preferences, recovery journals, mode backups and logs are retained. A portable copy shares these settings. Do not delete recovery data while restoration is pending.
5. Use Recovery to undo the latest AMD addition before changing drivers or deleting local backups.

## Before first use

Save work. Close the game. Disconnect extra displays and virtual screens. Set the desktop to the recommended resolution at the desired refresh rate. Stop any previous stretch watcher and pause its automatic task before testing. Keep a copy of its settings. Do not run two display managers. Use a trusted folder writable only by you and administrators. Review the scripts before elevation. If downloaded scripts are blocked, inspect the source and use the trusted archive's Properties > Unblock before extracting again if allowed by local policy.

1. Extract all files together. Use StretchPilot.exe from a Windows build. From source, run Build.cmd on x64 Windows to compile it or right-click StretchPilot.cmd and run as administrator. Keep any console open.
2. Pick a smaller resolution or type e.g. 1440x1080. Check profile tests Windows support without switching modes. The refresh rate and colour depth follow the desktop.
3. Optional brightness uses the internal WMI interface. Leave it unchecked to preserve brightness. Save profile remembers resolution and brightness locally. Start also saves these settings. Monitor permission resets unless explicitly remembered.
4. Optional VALORANT laptop stretch temporarily disables the verified internal monitor device. This can blank the screen or interrupt brightness controls. Only opt in on compatible hardware. Click Start and wait for Ready. Minimize to the taskbar or choose Hide in tray. Click the mint tray icon or launch the app again to reopen. Right-click for stop and exit controls. Riot Client alone does not activate the profile.
5. Exit the game and wait for Recovery complete. The watcher stays ready. Stop and restore before closing. To revert to an older watcher, close this app after recovery before resuming the previous task.

## Dashboard guide

Display includes resolution, brightness and session permission. Click a locked setting for guidance. Close the game and select Stop and restore before editing a running profile. The desktop reading is sampled at profile check. A new driver version detected on startup is logged locally. Activity colours warnings amber and successful checks mint. Its filter only affects the display. Copy safe summary counts the last 80 events. Logs rotate at dashboard launch at 1 MiB.

The installed app registers a visible StretchPilot-Login task scoped to the current administrator SID. It runs the installed EXE with --login using the interactive token and highest privileges. It stores no password and leaves UAC enabled. Do not grant other users write access to the installation. Portable copies cannot register this task. To remove it, turn off sign-in and apply settings. Uninstall also checks for matching tasks. If cleanup fails, review StretchPilot-Login entries in Task Scheduler. A changed or invalid profile pauses automatic detection. Quiet sign-in shows a tray notification for review. Pending recovery can open the dashboard.

Activity shows newest entries first in both views. The on-disk log remains chronological. The dashboard avoids refreshing unchanged control states and skips log rendering in the tray. Compare resource usage on your own hardware using Measure 30 seconds. The app targets x64 Windows and one active display. Multiple inactive monitor entries are accepted only when the live route can be identified uniquely.

## Recovery

- Missing mode or preflight -2 means the requested mode is unavailable. Check Hz and review the editor requirements.
- Black screen or unwanted change? Press Ctrl+Alt+F10. Allow time to restore. If the watcher crashed, restart Windows, close the game, reopen the dashboard and click Stop and restore. If recovery fails, keep recovery.json. Check the internal monitor in Device Manager and restore recommended display settings manually. Never disable the GPU. No independent crash watchdog.
- A second watcher will refuse the shared session lock. Exit the other watcher first. If no new log appears, check the console and enterprise script policy.
- Windows accepting a mode does not establish that gameplay is stretched. Check in practice mode. No guarantee of game compatibility or anti-cheat approval.

## Internals and privacy

Dashboard.ps1 loads View.xaml and the inspection functions from Engine.ps1. In VALORANT laptop mode an isolated worker watches process events and optionally polls while Riot is active. Before changes it verifies the internal display route, tests the mode and saves a recovery journal. It attempts brightness before disabling the monitor, tolerates known loading modes for 30 seconds, handles focus changes and retries restoration. No telemetry. Local files under %LOCALAPPDATA%\StretchPilot include target.txt, preferences.json, window.json, driver-state.txt, activity.log, activity.log.old and potentially recovery.json. Logs can contain paths and device details. Never upload raw logs, journals, exports or screenshots. Copy safe summary copies only counts for six predefined events from the displayed log. Review before posting. Disable sign-in in Settings before moving or uninstalling. If needed remove only the StretchPilot.lnk shortcut in shell:startup. After successful restoration and exit remove the app folder and local data to uninstall.

## Release checks

Review all tracked files and verify anonymous commit metadata before pushing. Every main push runs Windows syntax checks, UI binding smoke tests and launcher compilation. Download the artifact from the run. Push tag v0.1.0-alpha.11 to run the Windows workflow. Inspect the draft and checksum. Test a missing mode, a duplicate worker, launch twice, switch focus, exit, emergency stop and recovery on real hardware before publishing. Confirm original brightness and resolution after each run. Do not publish if recovery fails. Report security issues privately to the repository owner.

## Startup recovery
After the initial grace window, three consecutive foreground native-mode samples can trigger one additional resolution-only retry within 90 seconds. Monitor and brightness are untouched by the retry. Persistent mismatches still restore the desktop. The Windows smoke test checks six eligibility cases without switching display modes.
