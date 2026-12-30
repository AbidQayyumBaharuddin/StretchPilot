![StretchPilot — Native and stretched views of an FPS training range with a rifle and centered crosshair](docs/stretchpilot-banner.png)

# StretchPilot for VALORANT

StretchPilot watches for VALORANT on a Windows laptop. It switches the built-in display to your chosen resolution at launch, optionally sets brightness, and restores the desktop when you exit. Leave detection running in the tray between matches.

**[Download a stable release](https://github.com/AbidQayyumBaharuddin/StretchPilot/releases/latest)** · [Setup](#quick-start) · [Updates](#updates) · [Recovery](#recovery)

These instructions cover **1.3.0**. Check the release number before downloading. Builds from earlier releases have a different dashboard.

## Quick start

1. Close VALORANT. Riot Client can stay open. Stop and exit any previous watcher. Resolve pending recovery before upgrading.
2. Run **StretchPilot-Setup.exe** and open StretchPilot. Use just the built-in laptop display.
3. On **Display**, enable **VALORANT laptop stretch** and choose a resolution. For a 2560 × 1600 panel, try **2320 × 1600** if Windows supports it at your current refresh rate. Use **Check Hz** and **Check profile**.
4. Optionally enable **Game brightness**, choose a level and save the profile.
5. Click **Start**. Wait for **Laptop stretch ready**, then press **Play** in Riot Client. Verify the picture in the practice range. A successful Windows mode change alone cannot confirm full-panel scaling.
6. Exit VALORANT. Check **Activity** for recovery and leave detection running for the next launch. Use **Stop and restore** before editing or quitting.

**What changes during play?** The monitor device entry is temporarily disabled. The panel may blink and brightness controls may be unavailable until recovery. StretchPilot uses Windows display controls and does not read game memory or inject code. Compatibility with future game or driver updates is not guaranteed.

## Automatic startup

With detection stopped, open **Settings**. Enable **Start StretchPilot when I sign in** and **Start VALORANT detection when StretchPilot opens**. Apply settings and confirm your profile. The installed copy creates a sign-in task for your account. Portable copies cannot register it. Reapprove settings after a driver, display or profile change.

Upgrading from a multi-game build? Only the saved VALORANT profile is loaded, even if another game was active. A previous opt-out of laptop stretch is respected. Enable it before starting. The next save stores just the VALORANT profile.

## Updates

StretchPilot checks GitHub Releases on a fresh dashboard launch when VALORANT is closed. You can also choose **About → Check for updates**. Only stable releases newer than the installed version are offered.

Close VALORANT, select **Stop and restore**, then choose **Install** in About. After confirmation the installed app downloads the installer from this repository, checks its SHA-256 digest against GitHub release metadata, closes, installs and restarts. Keep VALORANT closed until the restart. A missing or incorrect digest blocks installation. The installer is unsigned. A hash cannot protect against a compromised publisher account.

Portable users can open Releases from About and extract a fresh ZIP. If GitHub is unavailable, detection still works offline. Update requests expose normal connection information to GitHub, including your IP address and app version. No display settings or logs are uploaded.

## Troubleshooting

| Symptom | What to check |
| --- | --- |
| Start is disabled | Enable laptop stretch, check for a running watcher and finish pending recovery. |
| Launch missed | Close VALORANT, stop detection and turn off event-only detection in Settings. Apply and restart detection before pressing Play. |
| Black bars or a reset during loading | Test a supported 1.45:1 mode and check full-panel scaling on the adapter driving the screen. |
| Desktop appears while switching windows | Returning to native resolution while unfocused can be normal. Refocus the game and check Activity. |
| Recovery is stuck | Press **Ctrl + Alt + F10**, wait for restoration and follow [Recovery](#recovery). Keep the recovery journal. |

## System requirements

| Component | Requirement |
| --- | --- |
| Windows | 64-bit x64 Windows with administrator access |
| Runtime | Windows PowerShell 5.1 and Windows Presentation Foundation (WPF) |
| Display | One active screen. Windows must support the game resolution at your desktop refresh rate. |
| Graphics | AMD, Intel or NVIDIA display adapters can use Windows modes when supported. The optional custom resolution editor is AMD-only. |

<details>
<summary>Verify the download</summary>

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

</details>

<details>
<summary>Optional AMD custom resolutions</summary>

## AMD editor (experimental)

Exit the game and stop monitoring. On Display select + Mode. Choose a preset or type even dimensions within your current desktop. Select Add resolution. StretchPilot automatically finds a compatible existing entry and tests it at the desktop refresh rate. If none qualifies, the operation stops before writing. Review the adapter in the confirmation, confirm and restart Windows. Enter the new dimensions on Display and use Check Hz and Check profile before playing. No external utility is invoked.

This persistent machine-wide change appends an eight-byte record to an existing DALNonStandardModesBCD1 binary value only. Dimensions use packed decimal. The last four bytes come from one matching reference with default depth and automatic or current rate. There is no timing override. Unsupported tables, missing references and duplicate dimensions are refused. This undocumented format may differ between driver versions. A successful write cannot guarantee driver acceptance, scaling or a particular refresh rate.

Recovery > Undo last addition removes only the last matching appended record. Restart afterward. Local ModeBackups under %LOCALAPPDATA%\StretchPilot contain the original list and adapter identity. Keep them private. A driver update or outside edit may invalidate undo. Do not uninstall or clear data before undoing unwanted additions. The emergency hotkey restores gameplay changes only.

</details>

<details>
<summary><strong>Recovery and startup behavior</strong></summary>

## Recovery

- Missing mode or preflight -2 means the requested mode is unavailable. Check Hz and review the editor requirements.
- Black screen or unwanted change? Press Ctrl+Alt+F10. Allow time to restore. If the watcher crashed, restart Windows, close the game, reopen the dashboard and click Stop and restore. If recovery fails, keep recovery.json. Check the internal monitor in Device Manager and restore recommended display settings manually. Never disable the GPU. No independent crash watchdog.
- A second watcher will refuse the shared session lock. Exit the other watcher first. If no new log appears, check the console and enterprise script policy.
- Windows accepting a mode does not establish that gameplay is stretched. Check in practice mode. No guarantee of game compatibility or anti-cheat approval.

## Startup recovery
After the initial grace window, three consecutive foreground native-mode samples can trigger one additional resolution-only retry within 90 seconds. Monitor and brightness are untouched by the retry. Persistent mismatches still restore the desktop. The Windows smoke test checks six eligibility cases without switching display modes.

</details>

## Privacy

StretchPilot keeps settings and activity on your PC and sends no analytics. Use **Activity → Copy safe summary** for support. Review it before posting. Keep raw logs, backups and recovery files private because they can contain device details or local paths.

<details>
<summary><strong>Local files, uninstall and build instructions</strong></summary>

## Internals and privacy

Dashboard.ps1 loads View.xaml and the inspection functions from Engine.ps1. In VALORANT laptop mode an isolated worker watches process events and optionally polls while Riot is active. Before changes it verifies the internal display route, tests the mode and saves a recovery journal. It attempts brightness before disabling the monitor, tolerates known loading modes for 30 seconds, handles focus changes and retries restoration. No telemetry. Local files under %LOCALAPPDATA%\StretchPilot include target.txt, preferences.json, window.json, driver-state.txt, activity.log, activity.log.old and potentially recovery.json. Logs can contain paths and device details. Never upload raw logs, journals, exports or screenshots. Copy safe summary copies only counts for six predefined events from the displayed log. Review before posting.

## Uninstall

1. Close the game and use **Stop and restore**. Resolve pending recovery before removing files.
2. Undo any unwanted AMD additions before changing drivers or removing backups. Restart Windows after an undo.
3. Disable automatic detection and sign-in, apply Settings and exit. Use Windows Installed apps to remove the installed version. For a portable copy remove its extracted folder.
4. Local settings, logs and backups remain in `%LOCALAPPDATA%\StretchPilot`. Keep them if another copy uses them. Delete only after confirming recovery is complete and backups are no longer needed.

## Build and release

Run Build.cmd on Windows with the .NET Framework x64 compiler. Use Inno Setup 6 to compile Setup.iss. The Windows workflow checks PowerShell syntax, loads the UI, tests the tray and recovery limits, builds the ZIP and installer, verifies installed files, repeats the smoke test and checks silent uninstall. It generates SHA256.txt for both downloads.

Pushes to main build test artifacts. The release workflow publishes the installer, portable ZIP and checksums after a successful tagged Windows build.
</details>
