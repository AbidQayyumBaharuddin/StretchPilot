**This beta has not been used with VALORANT yet.** It is a test build. Use [version 1.3.0](https://github.com/AbidQayyumBaharuddin/StretchPilot/releases/tag/v1.3.0) if you want the stable app.

StretchPilot 2.0 is a rewrite as a small native Windows app. It detects VALORANT, switches a laptop to a stretched resolution and restores the desktop when the game closes.

Coming from 1.3.0? Automatic update checks are off by default. Turn on **Check GitHub for updates at launch** in Settings if you want them.

## Changes since Beta 2

New

- An installer, and updates from inside the installed app. Updates are offered for stable releases only, start when you agree and are verified before they run.
- Other laptop screens than 2560 × 1600 at 165 Hz. StretchPilot uses the resolution and refresh rate that your desktop has.
- A new resolution menu, grouped by ratio. It lists only what Windows offers on your screen, and warns when a ratio is more stretched than VALORANT allows. You can also enter your own size, and add one to an AMD driver or undo that. Adding is experimental.
- Brightness is optional.
- Sign-in without a prompt for the installed copy, a simpler Activity page, your own accent colour, and a switch for a second way to notice the game.

Display and recovery

- Unplugging the charger during a game no longer ends the stretch or leaves the desktop stretched afterwards. This happened when a tool such as G-Helper lowered the refresh rate on battery.
- StretchPilot remembers which desktop mode Windows had saved, and corrects only a stretch that it left there itself.
- When a launch cannot be served, for example after a desktop resolution change, StretchPilot leaves that game alone, says why and is ready for the next one. Before, detection ended.
- Connecting another screen or locking the PC during a session no longer leaves recovery pending. This now also holds for the helper that restores the display after a crash.
- Recovery no longer depends on version 1.3.0. A saved session that cannot be used no longer blocks the app for good. StretchPilot first checks that your display is back to normal, then asks you, and keeps the file.
- A game keeps its stretch when Windows drops the launch notification.

Interface

- Cleaner texts throughout the app, no more dotted rectangles, and a clearer button on the Recovery page.

## Changes by version

- 1.3.0 used PowerShell and included an installer, AMD mode editing and updates.
- Rust Beta 4 added an independent recovery helper and focused on one laptop configuration.
- The first Beta 5 build restored the installer, updates and AMD tools, and added support for other desktop sizes.
- This Beta 5 build retains the recovery record after Stop or Quit until the game closes. It can stretch at a saved battery refresh rate and restore that exact rate. It tolerates short Windows failures and slower returns from Alt-Tab. Sign-in preferences carry over from 1.3.0, and automatic detection requires approval after every update.

## What has been tested

- Automated tests, including simulated failures at every step of a session.
- Live tests of the earlier Beta 5 build on one laptop, with a stand-in program in place of the game. They covered previews, repeated launches, stopping, quitting, a lower refresh rate before and during the game, another program changing the resolution, and recovery after a crash, also when the recovery helper had ended too.
- The earlier Beta 5 setup, on that laptop: installation and the sign-in task. On a GitHub machine also the update from 1.3.0, every refusal, kept settings and removal.
- Beta 3 was used with VALORANT for one evening. The charger problem found there is fixed here.
- The Windows CI runner rehearsed a complete in-app update using an isolated release and a newer test build.
- Only simulated for this build: battery launches at 60 Hz, deferred recovery after Stop or Quit, other laptop screens and connecting another screen.
- Not tested: adding a resolution to an AMD driver, restarting Windows or signing out while stretched, and an in-app update to a public stable 2.0 release.

## Requirements

- Windows x64 laptop with one active built-in screen and 32-bit colour. Other screens have to be disconnected.
- Administrator approval. The files are not signed, so Windows may warn you.

## Install

1. Close VALORANT and quit any other StretchPilot version from its tray icon.
2. Run **StretchPilot-Setup.exe**, or extract the ZIP and open **StretchPilot-Beta.exe**. Compare the files with SHA256.txt.
3. Choose **Check profile**, then **Preview 10 seconds**. README.md has the full steps.

Coming from an earlier beta: that copy stays where it is, so delete it yourself. If detection started by itself, save your settings once, because this beta asks again.

**Ctrl + Alt + F10** stops detection and restores the display while the app is active. The app does not inject into the game or read its memory, and it has no telemetry.
