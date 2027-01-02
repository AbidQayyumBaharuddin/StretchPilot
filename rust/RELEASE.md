**This is a beta, and it has not been used with VALORANT yet.** Use [version 1.3.0](https://github.com/AbidQayyumBaharuddin/StretchPilot/releases/tag/v1.3.0) if you want the stable app.

StretchPilot 2.0 is a rewrite as a small native Windows app. It detects VALORANT, switches a laptop to a stretched resolution and restores the desktop when the game closes.

Coming from 1.3.0? Your VALORANT profile, accent colour and, in the installed copy, sign-in choice carry over. Review the profile and save it once. Automatic detection, tray and update choices do not carry over. Update checks at launch are off, so turn on **Check GitHub for updates at launch** in Settings if you want them. Closing the window now keeps StretchPilot in the tray. **Quit** ends it.

## Changes since Beta 4

Beta 3 and Beta 4 were not published.

- New: the installer, updates from inside the app, other laptop screens, your own sizes, optional brightness, AMD add and undo, and sign-in without a prompt for the installed copy.
- A launch at another refresh rate, for example on battery, is stretched at that rate, and the desktop returns to it. Windows must have saved that rate and offer your resolution at it.
- After Stop or Quit during a game, the recovery record stays until the game has closed and the display was checked again. After Quit the recovery helper does this.
- Short Windows failures and a slow return with Alt+Tab no longer end the stretch at once.
- If brightness cannot be read, the game is stretched with brightness unchanged.
- **Start** keeps your resolution and brightness for the next time, unless automatic detection is on.
- Automatic detection asks for approval again after every update.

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
- Connecting another screen during a session no longer leaves recovery pending. StretchPilot asks you to disconnect it, then finishes restoring. The helper that restores the display after a crash waits in the same way.
- Recovery no longer depends on version 1.3.0. A saved session that cannot be used no longer blocks the app for good. StretchPilot first checks that your display is back to normal, then asks you, and keeps the file.
- A game keeps its stretch when Windows drops the launch notification.

Interface

- Cleaner texts throughout the app, no more dotted rectangles, and a clearer button on the Recovery page.
- Circles, corners and the logo have smooth edges.

## What has been tested

- Automated tests, including simulated failures at every step of a session.
- Live tests of the earlier Beta 5 build on one laptop, with a stand-in program in place of the game. They covered previews, repeated launches, stopping, quitting, a lower refresh rate before and during the game, another program changing the resolution, and recovery after a crash, also when the recovery helper had ended too.
- The earlier Beta 5 setup, on that laptop: installation and the sign-in task. On a GitHub machine also the update from 1.3.0, every refusal, kept settings and removal.
- Beta 3 was used with VALORANT for one evening. The charger problem found there is fixed. The fix has only been tried with a stand-in program.
- The Windows CI runner rehearsed a complete in-app update using an isolated release and a newer test build.
- Only simulated: launches on battery, the recovery record that stays after Stop or Quit, other laptop screens, connecting another screen, and sessions that 1.3.0 left unfinished on other laptops.
- Not tested: this build with VALORANT, other laptops, adding or undoing a resolution on a real AMD driver, restarting Windows or signing out while stretched, and an in-app update to a public stable 2.0 release.

## Requirements

- Windows x64 laptop with one active built-in screen and 32-bit colour. Other screens have to be disconnected.
- Administrator approval. The files are not signed, so Windows may warn you.

## Install

1. Close VALORANT and quit any other StretchPilot version from its tray icon.
2. Run **StretchPilot-Setup.exe**, or extract the ZIP and open **StretchPilot-Beta.exe**. Compare the files with SHA256.txt.
3. Choose **Check profile**, then **Preview 10 seconds**. README.md has the full steps.

Coming from an earlier beta: first turn off **Start StretchPilot at sign-in** there and apply it, or Windows keeps starting the old copy. That copy stays where it is, so delete it yourself. Turn sign-in on again in this one. If detection started by itself, save your settings once, because this beta asks again.

**Ctrl + Alt + F10** stops detection and restores the display while the app is active. The app does not inject into the game or read its memory, and it has no telemetry.
