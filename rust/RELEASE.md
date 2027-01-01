**Not yet tested with VALORANT.** This is a test build. Use [version 1.3.0](https://github.com/AbidQayyumBaharuddin/StretchPilot/releases/tag/v1.3.0) if you want the stable app.

StretchPilot 2.0 is a rewrite as a small native Windows app. It detects VALORANT, switches a laptop to a stretched resolution and restores the desktop when the game closes.

## Changes since Beta 2

- Unplugging the charger during a game no longer ends the stretch or leaves the desktop stretched afterwards. This happened when a tool such as G-Helper lowered the refresh rate on battery.
- New resolution menu, grouped by ratio, with more resolutions. It lists only what Windows offers on your screen, and warns when a ratio is more stretched than VALORANT allows.
- Cleaner texts and labels throughout the app. No more dotted rectangles around the control you used last, and a clearer button on the Recovery page.
- The name in the sidebar opens this project on GitHub.
- Recovery no longer depends on version 1.3.0. A session left unfinished by 1.3.0 on the same 2560 × 1600, 165 Hz desktop is restored too.
- A saved session that cannot be used no longer blocks the app for good, for example when its file is damaged or it names a monitor that was replaced. StretchPilot first checks that your display is back to normal, then asks you, and keeps the file.
- Connecting another screen during a session no longer leaves recovery pending. StretchPilot asks you to disconnect it, then finishes restoring.
- Clearer messages when recovery needs a Windows restart.

## What has been tested

- Automated tests, and live tests on one laptop with a stand-in program in place of the game. That covered previews, repeated launches, stopping, quitting, and recovery after both the app and its recovery helper were ended while the screen was stretched. The display was restored every time.
- Connecting another screen during a session has only been simulated.
- Not tested: VALORANT itself, restarting Windows while stretched, locking the PC or signing out during a game, and starting at sign-in.

## Requirements

- Windows x64 laptop with one active built-in screen at exactly **2560 × 1600, 165 Hz, 32-bit colour**. Other screens are refused without changing anything.
- Administrator approval each time it opens. The app is unsigned, so Windows may warn you.

## Install

1. Close VALORANT and quit any other StretchPilot version from its tray icon.
2. Download the ZIP, extract it and compare the files with SHA256.txt.
3. Open **StretchPilot-Beta.exe**, choose **Check profile**, then **Preview 10 seconds**. README.md has the full steps.

**Ctrl + Alt + F10** stops detection and restores the display while the app is active. The app does not inject into the game or read its memory, and it has no telemetry.
