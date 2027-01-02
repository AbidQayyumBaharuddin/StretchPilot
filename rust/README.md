# StretchPilot 2.0.0-beta.5

This is a beta for Windows x64 laptops and VALORANT. It uses one built-in screen at the resolution and refresh rate that you normally use. **StretchPilot has only been tried on one laptop, at 2560 × 1600 and 165 Hz.** An earlier beta has been used with VALORANT there, this one has not. The release notes say what has been tested.

There are two ways to use it:

| Download | What you get |
| --- | --- |
| `StretchPilot-Setup.exe` | An installed copy in Program Files. It can update itself and start at sign-in without asking. It replaces 1.3.0 and keeps your data |
| `StretchPilot-2.0.0-beta.5-win64.zip` | A portable copy. Extract it and open `StretchPilot-Beta.exe` |

Neither file is signed, so Windows may warn you. Compare the output of `Get-FileHash` with SHA256.txt and leave Windows protections enabled. [UPDATES.md](https://github.com/AbidQayyumBaharuddin/StretchPilot/blob/rust-alpha31/rust/UPDATES.md) describes the setup, updates and removal.

## First session

1. Close VALORANT. Quit any other StretchPilot version from its tray icon and finish a pending recovery first. Use AC power, keep the laptop awake and disconnect external screens.
2. Open StretchPilot and approve the administrator prompt.
3. On **Display**, choose a resolution. For a 2560 × 1600 screen, try **2320 × 1600**. Click **Check profile**. This reads brightness and verifies the modes without changing your display.
4. Choose **Preview 10 seconds**. The screen may blink, and the brightness slider of Windows may be unavailable while the monitor entry is disabled. Confirm that the original picture and brightness return. Test **Ctrl + Alt + F10** during a second preview.
5. Press **Start** and wait for Ready. Launch VALORANT from Riot Client and try the practice range and Alt+Tab. Exit and launch again without touching StretchPilot. **Hide in tray** keeps detection running. A click on the tray icon opens the dashboard again.
6. Look at **Activity** afterwards. Select **Stop and restore** to end detection, or **Quit** to restore and close.

## Profiles

Use a ratio button or the resolution menu. The menu lists resolutions that Windows offers on your screen at your refresh rate, with the most stretched ratio first and the largest resolution first in each ratio. These are the common ones, those of a usual ratio with the full width or height of your desktop, and everything at 1.45 : 1. Use **+ Mode** for any other size that Windows offers. Sizes for other screens have only been simulated. VALORANT stretches up to 1.45 : 1, so 4 : 3 and 5 : 4 show a warning and usually get black bars. Windows support does not guarantee a stretched image in the game. On Intel or NVIDIA, use a size Windows already offers and check scaling on the adapter driving the panel.

Turn off **Set brightness** if StretchPilot should leave your brightness alone. Otherwise it applies the chosen level for the game and returns to the original one afterwards. If the original brightness cannot be read, the game starts with brightness unchanged. If writing or verifying a requested level fails, StretchPilot stops the session and restores the display.

**+ Mode** opens the editor for another size. **Check Hz** shows the refresh rates that Windows offers for it, and **Use mode** selects it. If Windows does not offer the size at all, **Add to AMD** can add it to the resolution list of the AMD driver, if that one drives the built-in screen. This is experimental, changes a driver setting for everyone on the PC and needs a restart. StretchPilot saves a backup first, and **Undo last addition** takes the newest addition back, also one made by 1.3.0, as long as the driver and its list have not changed since. Adding works only if the driver already has such a list. Neither has been tried with a real driver in this version.

**Save profile** or **Apply settings** saves the display and startup choices together. **Start** saves only the resolution and brightness. It does not save them before your first **Save profile**, or while automatic detection is turned on in your saved settings. Activity then says so. Changes are locked while detection runs.

## Starting automatically

- **Start StretchPilot at sign-in** uses Task Scheduler in an installed copy, so Windows does not ask each time. A portable copy uses the Run entry of your account, and Windows asks for approval at each sign-in. Turn it off before you move or delete a portable copy.
- **Start detection when the app opens** allows StretchPilot to change the display at every launch without another click. It belongs to one screen, desktop resolution, display driver, profile and program file. If one of them changes, detection waits until you have saved your settings again. So approve it again after every update. If VALORANT is already open, or Windows does not offer your resolution at the present refresh rate, detection starts by itself later.
- **Hide in the tray at sign-in** keeps the window closed when Windows starts StretchPilot. Opening it yourself always shows the window.
- Closing or minimizing the window keeps StretchPilot in the tray. **Quit** ends it. Turn off **Minimize to tray** to minimize to the taskbar.
- **Event-only detection** does nothing while it waits. If a launch is ever missed, turn it off. StretchPilot then also looks for VALORANT every two seconds.
- **Check GitHub for updates at launch** is off at first. A check sends a normal network request with the version of the app. Nothing is downloaded until you agree, and betas are never offered.

## When something goes wrong

If a launch cannot be served, for example because the desktop resolution changed, StretchPilot leaves that game alone, says why in Activity and is ready again after the game has closed. A lower refresh rate, as some laptops use on battery, is no reason to skip a launch. StretchPilot uses the rate that the desktop has at that moment, if Windows has saved it and offers your resolution at that rate. The desktop then returns to that same rate. A temporary rate that Windows has not saved can still cause a skip. Launches on battery have only been simulated.

Stop or Quit during a game restores the desktop immediately. The recovery record stays until the game closes and the display is checked again. After Stop, the app waits for that. After Quit, the window closes and the recovery helper waits instead. If you open StretchPilot before the game has closed, it shows a pending recovery. That goes away by itself a few seconds after you close the game. Detection does not start by itself after that, so press **Start**.

If a session is interrupted, the desktop is restored and checked. Detection then waits for the game to close and prepares for the next launch. It stops after three interrupted sessions in a row. If Windows drops the launch notification, StretchPilot subscribes again up to five times. A game that is already running keeps its stretch.

If Windows refuses display queries, for example while the PC is locked, monitoring pauses instead of treating it as a change. Restoration continues after you unlock. A changed display is never accepted.

If the refresh rate changes during a game, for example because G-Helper lowers it on battery, the stretch stays on. Such tools can also save the stretched resolution as your Windows desktop. StretchPilot remembers what was saved before and puts that back when it restores, and once more after the game has closed. It never replaces another resolution that you or Windows chose. Until the game has closed, switching away from it can show a stretched desktop.

If another screen is connected during a session, StretchPilot asks you to disconnect it and finishes restoring once only the laptop screen is active. It cannot restore beside another screen, so keep the app open until then.

## Recovery

Use **Ctrl + Alt + F10** to request a stop. The old PowerShell stop and restore commands have been replaced by dashboard controls. A second process watches StretchPilot during a session and restores the display if the app ends unexpectedly. It cannot cover a system hang, a power loss or the end of both processes. If recovery remains pending, close VALORANT, open **Recovery** and select **Recover saved session**. If the screen is unusable, restart Windows first. Recovery also accepts sessions that 1.3.0 left unfinished, on other laptop screens too, when the panel and mode checks pass. Other screens have only been simulated here. Earlier betas cannot read the recovery record of this one, so finish a recovery before you go back.

A saved session can be unusable, for example when the file is damaged, the monitor was replaced or brightness controls do not answer. StretchPilot then checks that the built-in monitor is enabled and the desktop is at its normal mode. Only if both are verified, it asks whether the screen looks right and offers to put the record away. The file is renamed to recovery-kept-*.json, not deleted. Set your brightness yourself in that case. Do not delete recovery.json by hand.

## Performance and files

Hiding the dashboard destroys its controls and fonts and keeps the tray icon and any active engine. **Measure 30 s** on the Activity page shows processor time and private memory of the app. The recovery helper and the Windows WMI services are not included. Restoration begins about one second after the game closes, or four seconds if it closes within 30 seconds of starting.

Settings and activity are in `%LOCALAPPDATA%\StretchPilot\alpha3.json` and `alpha3.log`, colours in `appearance-rust.json`. At 1 MB the log moves to `alpha3.old.log`, which replaces the previous one. Review logs before sharing. **Copy event counts** copies only how often something happened.

## Build

From this directory on Windows x64, use stable Rust with MSVC and the Windows SDK. Run `cargo test --locked -- --test-threads=1`, then `cargo build --release --locked`. One test subscribes to process events and needs an elevated terminal. The build embeds ../Pilot.ico. The release binary accepts --ui-test and --self-test to test the dashboard lifecycle and recovery pipe without modifying a display. `installer/Setup.iss` needs Inno Setup 6. The workflow `rust-alpha.yml` shows how the setup is built and tested.
