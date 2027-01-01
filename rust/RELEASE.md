**Not yet tested with VALORANT.** This is a test build. Use [version 1.3.0](https://github.com/AbidQayyumBaharuddin/StretchPilot/releases/tag/v1.3.0) if you want the stable app, and keep it available for recovery.

StretchPilot 2.0 is a rewrite as a small native Windows app. It detects VALORANT, switches a laptop to a stretched resolution and restores the desktop when the game closes.

## Changes since Beta 1

- Dragging the brightness slider no longer makes the other buttons flash white. It also uses about a third of the processor time it did.
- After a game that ran for at least 30 seconds, the display is restored about 2 seconds after it closes instead of about 5. Right after a launch the longer wait stays, in case the game is still starting.
- Less background work while you play. In a one-minute test with a stand-in program, processor use fell from about 0.2% to 0.1% of one core or less.

## What has been tested

- Automated tests, and live tests on one laptop with a stand-in program in place of the game. That covered previews, repeated launches, stopping, quitting and a forced crash. The display was restored every time.
- Not tested: VALORANT itself, locking the PC or signing out during a game, and starting at sign-in.

## Requirements

- Windows x64 laptop with one active built-in screen at exactly **2560 × 1600, 165 Hz, 32-bit colour**. Other screens are refused without changing anything.
- Administrator approval each time it opens. The app is unsigned, so Windows may warn you.

## Install

1. Close VALORANT and quit any other StretchPilot version from its tray icon.
2. Download the ZIP, extract it and compare the files with SHA256.txt.
3. Open **StretchPilot-Beta.exe**, choose **Check profile**, then **Preview 10 seconds**. README.md has the full steps.

**Ctrl + Alt + F10** stops detection and restores the display while the app is active. The app does not inject into the game or read its memory, and it has no telemetry.
