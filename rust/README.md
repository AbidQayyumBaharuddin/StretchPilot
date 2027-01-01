# StretchPilot 2.0.0-beta.4

Portable Windows x64 test build for VALORANT. The desktop baseline is one internal panel at **2560 × 1600, 165 Hz, 32-bit colour**. **Its display and recovery steps passed an automated test on the reference laptop with a stand-in program. It has not yet been tested with VALORANT.** This beta has its own preferences and log. It shares the engine lock and recovery journal with earlier builds.

## First session

1. Close VALORANT. Stop and exit any other StretchPilot version, including tray copies. Resolve pending recovery first. Use AC power, keep the laptop awake and disconnect external screens.
2. Extract the ZIP. Compare the output of `Get-FileHash .\StretchPilot-Beta.exe` with SHA256.txt. The executable is unsigned. Leave Windows protections enabled.
3. Open **StretchPilot-Beta.exe** and approve the administrator prompt. Leave Windows sign-in disabled during initial testing. On Display, use **2320 × 1600** and **100%** game brightness. Click **Check profile**. This reads brightness and verifies the modes without changing your display.
4. Set desktop brightness below 100%. Choose **Preview 10 seconds**. The screen may blink and the brightness slider may be unavailable while the monitor entry is disabled. Confirm the original mode, brightness and slider return. Test **Ctrl + Alt + F10** during a second preview.
5. Choose **Start detection**. Wait for Ready, then select **Hide in tray**. Launch VALORANT from Riot Client. Try the practice range and Alt+Tab. Exit and launch again without restarting the watcher. Left-click the tray icon to reopen the dashboard. Right-click for start, stop, open or quit.
6. Check **Activity** for restoration and resource readings. Select **Stop and restore** to end detection, or **Quit** to restore and close. The close and minimise buttons hide the dashboard.

## Profiles and startup

Use a ratio button or the resolution menu. The menu lists the common resolutions that Windows offers on your screen at 165 Hz, with the most stretched ratio first and the largest resolution first in each ratio. A ratio button picks the largest one. VALORANT stretches up to 1.45 : 1, so 4 : 3 and 5 : 4 show a warning and usually get black bars.

 Drag the brightness slider or use the minus and plus buttons. Check each mode before use. Windows support does not guarantee a stretched image in the game. Use **Save profile** or **Apply settings** to save the display and startup choices together. Changes to the target are locked while monitoring.

Sign-in is optional and uses the current user's Windows Run entry. Windows may ask for administrator approval or block launch. Disable sign-in before moving or removing the portable executable. Avoid running another version at sign-in. Automatically starting detection authorises the selected brightness and temporary monitor disable on every detected VALORANT launch.

About can check GitHub for a newer stable version. Automatic checks at launch are optional. They send the normal network request and application version to GitHub. The beta never downloads or executes an installer. The stable release page may still show 1.3.0.

## When something goes wrong

If a session is interrupted, the desktop is restored and checked. Detection then waits for the game to close and prepares for the next launch. It stops after three interrupted sessions in a row. If Windows drops the launch notification, StretchPilot subscribes again up to five times.

If Windows refuses display queries, for example while the PC is locked, monitoring pauses instead of treating it as a change. Restoration continues after you unlock. A changed display is never accepted.

If the refresh rate changes during a game, for example because G-Helper lowers it on battery, the stretch stays on. Such tools can also save the stretched resolution as your Windows desktop. StretchPilot corrects that when it restores and once more after the game has closed. Until then, switching away from the game can show a stretched desktop. To start a session, the desktop must still be at 165 Hz.

If another screen is connected during a session, StretchPilot asks you to disconnect it and finishes restoring once only the laptop screen is active. It cannot restore beside another screen, so keep the app open until then.

## Performance and recovery

Hiding the dashboard destroys its controls and fonts, keeping the tray host and any active engine. Compare 30-second readings with the dashboard open and hidden. Working set and CPU cover the main process only. A separate recovery guard and Windows WMI services are excluded. CPU is expressed relative to one logical core. Monitor timings measure elapsed time, including waits. During steady play, a missed notification can take about two seconds to detect. Restoration begins about one second after the game closes, or four seconds if it closes within 30 seconds of starting.

Use **Ctrl + Alt + F10** to request a stop. Keep both processes running during recovery. The helper attempts restoration if the main app unexpectedly exits. It cannot cover a system hang, power loss or termination of both processes. If recovery remains pending, close VALORANT, open **Recovery** and select **Recover saved session**. If the screen is unusable, restart Windows first. This also recovers a session saved by 1.3.0 on the same desktop baseline.

A saved session can be unusable, for example when the file is damaged, the monitor was replaced or brightness controls do not answer. StretchPilot then checks that the built-in monitor is enabled and the desktop is at its baseline. Only if both are verified, it asks whether the screen looks right and offers to put the record away. The file is renamed to recovery-kept-*.json, not deleted. Set your brightness yourself in that case. Do not delete recovery.json by hand.

Settings and activity are in `%LOCALAPPDATA%\StretchPilot\alpha3.json` and `alpha3.log`. At 1 MB the log moves to `alpha3.old.log`, which replaces the previous one. Review logs before sharing. The Activity page copies the recent tail of the log.

## Build

From this directory on Windows x64, use stable Rust with MSVC and the Windows SDK. Run `cargo test --locked -- --test-threads=1`, then `cargo build --release --locked`. One test subscribes to process events and needs an elevated terminal. The build embeds ../Pilot.ico. The release binary accepts --ui-test and --self-test to test the dashboard lifecycle and recovery pipe without modifying a display.
