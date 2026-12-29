# StretchPilot · 1.2.0

StretchPilot applies a saved display resolution when your game starts and restores your desktop when you exit. You can also set VALORANT brightness on a supported laptop. The app uses local Windows controls and has no analytics.

**Windows desktop app** · x64 Windows · Windows PowerShell 5.1 and WPF · Administrator access · One active display

[Release builds](https://github.com/AbidQayyumBaharuddin/StretchPilot/releases/latest) · [Release notes](RELEASE.md) · [Recovery](#recovery) · [Apache 2.0](LICENSE)

## Install or update

1. Close the game. If upgrading, select **Stop and restore**, verify the desktop has returned and exit the previous app. Keep local preferences and backups.
2. Download **StretchPilot-Setup.exe** and **SHA256.txt** from the same build. For portable use, download **StretchPilot.zip** instead and extract the entire archive. These builds are unsigned.
3. From the download folder, run the following command in PowerShell. Compare the hash with the matching filename in SHA256.txt. Stop if they differ. A matching hash checks file integrity only.

   ```powershell
   Get-FileHash .\StretchPilot-Setup.exe -Algorithm SHA256
   ```

4. Run the installer and leave **Run StretchPilot now** selected. Install under Program Files for optional sign-in. Portable users can run StretchPilot.exe from the extracted folder. Keep the app files together and restrict write access to trusted administrators.

## Offline installation check

The installer and launcher are unsigned. A matching checksum compares the download with the release file. It cannot establish who published it. If Windows or an administrator blocks the app, leave the protection in place and review the source or contact your administrator. Prefer the installer over manually unblocking files from the portable archive.

Download SHA256.txt and the package from the same release. Run this in the download folder, changing the filename to StretchPilot.zip for portable use.

```powershell
$file = 'StretchPilot-Setup.exe'
$actual = (Get-FileHash -LiteralPath $file -Algorithm SHA256 -ErrorAction Stop).Hash
$lines = @(Get-Content .\SHA256.txt -ErrorAction Stop | Where-Object { $_ -eq "$actual  $file" })
if ($lines.Count -ne 1) { throw 'Checksum mismatch. Do not run the download.' }
'Checksum matches.'
```

Setup runs the launcher with `--verify` after copying files. The launcher compares the dashboard, display engine, view, icon and display bridge with copies embedded at build time. This detects mixed, missing or changed files. It assumes the launcher itself is intact. Direct script execution and tray reconnection do not perform this check. No security policy changes, certificate installation or network lookups are involved.

## Quick start

1. Close the game. Steam or Riot Client may stay open.
2. On Display, choose a game. Scan checks common Riot folders on fixed drives, selected Steam games in default and registered libraries, and local Epic manifests. VALORANT and CS2 are built-in choices. Use + Add to select another game executable. Names support letters A-Z, digits, underscores, dots and hyphens without spaces. The app stores the process name locally and never launches the file. Games with identical executable names share a profile.
3. Pick a ratio or type a resolution. Check profile validates the current refresh rate. If no exact preset is listed, the app proposes dimensions. Unsupported modes stay blocked. See Recovery for missing driver modes.
4. For the original VALORANT laptop workflow, enable laptop stretch and optional brightness. Otherwise leave laptop stretch off. Save profile, select Start, wait for Ready, then launch the game.
5. Exit the game to restore the desktop. Stop and restore before changing profiles. Emergency stop is Ctrl+Alt+F10.

## Automatic game switching

1. Stop detection and close the games. Select CS2 or another game on Display. Use Scan or + Add for games outside the built-in list. Select the actual game executable, not a launcher.
2. Choose a resolution, check **Include in automatic switching** and save that profile. Repeat for up to 12 extra games. To remove one, clear the box and save again.
3. Select your main game last. If you play VALORANT, make it the main game. Keep your usual laptop stretch and brightness settings. Press Start and review the extra game list. For sign-in, apply Settings again to approve the new group.
4. Wait for **Multi-game ready**. Play one game at a time. After exiting, wait for restoration and the next ready message before launching another. Check Activity for the active profile.

Extra games use resolution only. No extra game can disable the panel or change brightness. A single Windows process event listener covers the group and requires Windows process events even if lightweight detection is off. If the listener fails, detection stops. Remove the extra selections to use the original single-game fallback. Matching is by executable name within the session, so choose distinct game names. Overlapping games cannot take over an active session. Close them all before starting again.

## Compatibility

Select **Recovery > Check hardware** with the game and detection stopped. This optional local check reports panel type, brightness read access and the adapter vendor when Windows reports one active controller. The rendering GPU can differ. Desktop CPUs require no vendor selection.

| Configuration | Use |
| --- | --- |
| Verified built-in screen | VALORANT laptop stretch or resolution only. Brightness depends on the panel interface. |
| Single external display, including NVIDIA or Intel | Resolution only. For automatic VALORANT detection leave laptop stretch off and approve the profile in Settings. |
| Hybrid graphics | Keep the working GPU mode. Recheck the profile after changing the active adapter. |
| Multiple active screens | Select a single screen before starting. |
| Custom mode missing | Check hardware for an alternative. Only supported AMD driver tables allow in-app additions. |

Suggestions rank smaller Windows modes by nearest aspect ratio, then nearest pixel count. With no valid request the target is 1.45:1. The first mode passing the Windows test at the current rate is offered. Selecting it rechecks the profile without saving it or changing the display. Stop and check again after docking or changing screens.


Resolution only works with a single healthy, identifiable Windows monitor and one active display path. It listens for a process start in your session, checks the live process and attempts one mode change. In single-game resolution-only mode an unavailable listener falls back to 850 ms polling. It skips a changed desktop size, does not disable devices or adjust brightness, and keeps a local recovery journal. Save before switching. Each game keeps its own resolution. VALORANT laptop profiles also store brightness. VALORANT laptop stretch defaults on only for a verified built-in screen. Save profile preserves an explicit choice. Other games use resolution only. Only the selected game is monitored by default. Alpha 6 preferences load as the first profile. Back up preferences.json before upgrading if you plan to downgrade. Automatic detection follows the approved main profile and any approved extras. Approve the new profile after switching games.

Test on a single display first. Dedicated GPU and external monitor support is experimental. Scaling depends on the driver and game. A game can override the mode or retain black bars. Compare gameplay with the same scene at native resolution. Check game exit, emergency stop, and a second launch. Hardware compatibility is unverified.

## Automatic sign-in

After a successful manual test, close the game and select **Stop and restore**. Check your saved game, laptop stretch, resolution and brightness. Open **Settings** and enable all three options.

- Start StretchPilot when I sign in
- Start quietly in the tray
- Start game detection when StretchPilot opens

Select **Apply settings** and approve the profile and task. Restart without pressing Start. Allow the 12-second task delay plus app startup. Wait for Ready before launching the game.

**Tray icon visible but detection paused?** Open Activity. If the approval has expired, verify Display, save the intended profile and apply Settings again. If the profile check failed, resolve the display issue first. A driver, display, app path or profile change can require renewed approval.

## Dashboard guide

Display includes resolution, brightness and session permission. Click a locked setting for guidance. Close the game and select Stop and restore before editing a running profile. The desktop reading is sampled at profile check. A new driver version detected on startup is logged locally. Activity colours warnings amber and successful checks mint. Its filter only affects the display. Copy safe summary counts the last 80 events. Logs rotate at dashboard launch at 1 MiB.

When enabled, the installed app registers a visible StretchPilot-Login task scoped to the current administrator SID. It runs the installed EXE with --login using the interactive token and highest privileges. It stores no password and leaves UAC enabled. Do not grant other users write access to the installation. Portable copies cannot register this task. To remove it, turn off sign-in and apply settings. Uninstall also checks for matching tasks. If cleanup fails, review StretchPilot-Login entries in Task Scheduler. A changed or invalid profile pauses automatic detection. Quiet sign-in shows a tray notification for review. Pending recovery can open the dashboard.

Activity shows newest entries first in both views. The on-disk log remains chronological. The dashboard avoids refreshing unchanged control states and skips log rendering in the tray. Compare resource usage on your own hardware using Measure 30 seconds. The app targets x64 Windows and one active display. Multiple inactive monitor entries are accepted only when the live route can be identified uniquely.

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

## Recovery

- Missing mode or preflight -2 means the requested mode is unavailable. Check Hz and review the editor requirements.
- Black screen or unwanted change? Press Ctrl+Alt+F10. Allow time to restore. If the watcher crashed, restart Windows, close the game, reopen the dashboard and click Stop and restore. If recovery fails, keep recovery.json. Check the internal monitor in Device Manager and restore recommended display settings manually. Never disable the GPU. No independent crash watchdog.
- A second watcher will refuse the shared session lock. Exit the other watcher first. If no new log appears, check the console and enterprise script policy.
- Windows accepting a mode does not establish that gameplay is stretched. Check in practice mode. No guarantee of game compatibility or anti-cheat approval.

## Startup recovery
After the initial grace window, three consecutive foreground native-mode samples can trigger one additional resolution-only retry within 90 seconds. Monitor and brightness are untouched by the retry. Persistent mismatches still restore the desktop. The Windows smoke test checks six eligibility cases without switching display modes.

## Measure resource use

With the same profile and power settings, keep the client open and the game closed. Enable Use less CPU while waiting for VALORANT before starting detection. In Activity turn on Detailed to check for Event listener active. Measure in Settings with the dashboard open. Then choose Hide in tray and wait five seconds. Right-click the tray icon and choose **Measure tray usage (30 seconds)**. Leave the dashboard closed and reopen the tray menu for the result. This sample covers only the detection process including its tray. Opening the dashboard cancels the tray sample. Repeat three times and compare medians. Detection keeps running while the dashboard exits. Click the icon to reopen the saved profile. If the tray host is unavailable, the dashboard stays loaded. A Settings measurement delays handoff until it finishes. With detection stopped, hiding preserves the dashboard and unsaved edits. Check launch, a second launch, focus switching, game exit and emergency stop separately.

The listener waits in the compiled bridge for a Windows process event or stop signal. A timeout checks the emergency hotkey without scanning processes. Hybrid detection remains available by turning off the CPU option. Active gameplay checks and recovery intervals are unchanged. Startup attempts to resolve the single live monitor directly and falls back to device enumeration for recovery and unusual paths.

## Internals and privacy

Dashboard.ps1 loads View.xaml and the inspection functions from Engine.ps1. In VALORANT laptop mode an isolated worker watches process events and optionally polls while Riot is active. Before changes it verifies the internal display route, tests the mode and saves a recovery journal. It attempts brightness before disabling the monitor, tolerates known loading modes for 30 seconds, handles focus changes and retries restoration. No telemetry. Local files under %LOCALAPPDATA%\StretchPilot include target.txt, preferences.json, window.json, driver-state.txt, activity.log, activity.log.old and potentially recovery.json. Logs can contain paths and device details. Never upload raw logs, journals, exports or screenshots. Copy safe summary copies only counts for six predefined events from the displayed log. Review before posting.

## Uninstall

1. Close the game and use **Stop and restore**. Resolve pending recovery before removing files.
2. Undo any unwanted AMD additions before changing drivers or removing backups. Restart Windows after an undo.
3. Disable automatic detection and sign-in, apply Settings and exit. Use Windows Installed apps to remove the installed version. For a portable copy remove its extracted folder.
4. Local settings, logs and backups remain in `%LOCALAPPDATA%\StretchPilot`. Keep them if another copy uses them. Delete only after confirming recovery is complete and backups are no longer needed.

## Build and release

Run Build.cmd on Windows with the .NET Framework x64 compiler. Use Inno Setup 6 to compile Setup.iss. The Windows workflow checks PowerShell syntax, loads the UI, tests the tray and recovery limits, builds the ZIP and installer, verifies installed files, repeats the smoke test and checks silent uninstall. It generates SHA256.txt for both downloads.

A push to main builds test artifacts. The v1.2.0 tag builds the release on Windows. A separate publishing job checks both SHA-256 hashes before publishing the installer, portable archive and checksums. Report security problems privately and keep raw logs out of public issues.
