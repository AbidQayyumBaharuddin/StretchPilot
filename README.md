![StretchPilot — Native and stretched views of an FPS training range with a rifle and centered crosshair](docs/stretchpilot-banner.png)

# StretchPilot

Pick a resolution for your game. StretchPilot switches to it when the game opens and restores your desktop when you exit. On supported laptops, it can also turn up the brightness for VALORANT and put it back afterward.

**[Download for Windows](https://github.com/AbidQayyumBaharuddin/StretchPilot/releases/latest)** · [Quick start](#quick-start) · [Performance](#performance) · [Troubleshooting](#troubleshooting)

## Why I built StretchPilot

I like playing VALORANT with a stretched resolution, but when I’m working, I want my laptop back at its native resolution. I also like the screen brighter in-game than I do when I’m reading or writing.

On my laptop, getting that stretch meant opening the graphics control panel to change the resolution and going into Device Manager to disable the built-in monitor entry. After every session, I had to undo those changes before I could get back to work.

I built StretchPilot so I could **press Play in Riot Client, then close the game and get back to work**. With automatic detection set up, I can leave Riot Client open all day. My display settings only change when the game starts.

## Quick start

1. **Close the game.** You can leave Riot Client or Steam open.
2. From the [latest release](https://github.com/AbidQayyumBaharuddin/StretchPilot/releases/latest), download **StretchPilot-Setup.exe** and **SHA256.txt**. Verify the download using the instructions below, then install.
3. Open **Display**, select your game and choose a resolution. Use **Scan** or **+ Add** if your game is missing.
4. Click **Check profile**, then **Save profile**. For VALORANT on a supported built-in screen, enable **VALORANT laptop stretch** before saving if you want that mode.
5. Press **Start** and wait for **Ready**. Now launch the game as usual.

**To change a setting**, exit the game and click **Stop and restore**. For an emergency stop, press **Ctrl + Alt + F10**.

> The installer is unsigned, so Windows may show an unknown publisher warning. Keep Windows security protections enabled. The portable ZIP is available if you prefer to run without installing.

<details>
<summary><strong>Verify the download, install or update</strong></summary>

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

</details>

## Which mode should I use?

| Your setup | Choose | What changes |
| --- | --- | --- |
| VALORANT on a supported laptop screen | **Laptop stretch** | Resolution and optional brightness. The built-in monitor entry is temporarily disabled. The screen may blink at launch and exit. |
| Desktop PC, external monitor or another game | **Resolution only** | Windows changes resolution and leaves monitor controls and brightness alone. |

Save separate profiles for different games. **Version 1.1 monitors one selected game at a time.** Choose the actual game executable, not its launcher.

For example, a **2560 × 1600** desktop can switch to **2320 × 1600** for VALORANT at **165 Hz** if Windows supports that mode. Both screens in the banner are full. The wider target illustrates horizontal stretching, exaggerated for clarity. Some games keep black bars or override scaling, so check the actual gameplay.

## Performance

With detection active, choose **Hide in tray** to unload the dashboard while StretchPilot waits for the game.

| 30-second idle measurement | Result |
| --- | ---: |
| Average CPU usage | **0.09%** |
| Private memory at the end of the test | **79.1 MiB** |

These are results from one laptop running the Alpha 11 tray build with the dashboard closed. They describe idle detection only. CPU use and memory vary by system, and this test did not measure in-game FPS.

**Measure your own PC:** Right-click the StretchPilot tray icon, choose **Measure tray usage (30 seconds)** and leave the dashboard closed. Reopen the tray menu to see your result.

## System requirements

| Component | Requirement |
| --- | --- |
| Windows | 64-bit x64 Windows with administrator access |
| Runtime | Windows PowerShell 5.1 and Windows Presentation Foundation (WPF) |
| Display | One active screen. Windows must support the game resolution at your desktop refresh rate. |
| Graphics | AMD, Intel or NVIDIA display adapters can use Windows modes when supported. The optional custom resolution editor is AMD-only. |

No specific CPU or GPU model is required. Dedicated GPU and external display configurations have limited testing. **Recovery → Check hardware** looks for a compatible size without changing your display.

## Start automatically with Windows

Once manual play works, close the game and click **Stop and restore**. In **Settings**, enable these three options and click **Apply settings**.

- Start StretchPilot when I sign in
- Start quietly in the tray
- Start game detection when StretchPilot opens

Approve the profile and sign-in task. The installed app can now wait in the tray after sign-in. Give it about 12 seconds plus startup time before launching your game.

## Troubleshooting

| Problem | What to try |
| --- | --- |
| Tray icon appears but detection is paused | Read **Activity**. Verify the saved profile, then reapply **Settings** if the approval changed. |
| Resolution is missing | Try **Check Hz**, then **Recovery → Check hardware** for a similar size. |
| VALORANT has black bars at 4:3 | Try 1.45:1 or wider. This is a suggestion, not a guaranteed limit. |
| Controls are greyed out | Close the game and choose **Stop and restore** before editing. |
| Screen stays blank or settings do not return | Press **Ctrl + Alt + F10**. If the app crashed, restart Windows, close the game and use **Stop and restore**. Keep the recovery file if this fails. |

<details>
<summary><strong>Custom AMD resolutions, backups and undo</strong></summary>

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

A push to main builds test artifacts. The v1.1.0 tag builds the release on Windows. A separate publishing job checks both SHA-256 hashes before publishing the installer, portable archive and checksums. Report security problems privately and keep raw logs out of public issues.

</details>

[Apache 2.0 license](LICENSE) · [Release notes](RELEASE.md)
