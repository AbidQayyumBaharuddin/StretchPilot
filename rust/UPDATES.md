# Installing and updating StretchPilot

Every release has three files:

| File | Use |
| --- | --- |
| `StretchPilot-Setup.exe` | Installs StretchPilot in Program Files. This copy can update itself and start at sign-in |
| `StretchPilot-<version>-win64.zip` | Portable copy. Replace it by hand |
| `SHA256.txt` | Checksums of both, and of the program in the ZIP |

The setup is not signed, so Windows may warn about an unknown publisher. Download it only from this repository.

## Updating from inside the app

StretchPilot looks for a new version only when you ask for it, or at each start if you turned that on. It then tells you
the version number. Nothing is downloaded until you agree.

After you agree, StretchPilot

1. checks that it is an installed copy, VALORANT is closed, no session is running and no display recovery is pending,
2. asks GitHub for the newest release again. It has to be the version you agreed to, stable, and newer than yours,
3. downloads `StretchPilot-Setup.exe` from this repository over HTTPS and compares its SHA-256 checksum with the one in the
   `SHA256.txt` of the same release,
4. repeats the checks of step 1, as the download takes a while,
5. saves the setup in the Program Files folder, where only administrators can change it, checks the saved file once more, and
   keeps it locked until Windows has started it,
6. closes. The setup waits for that, installs, and opens the new version.

If any step fails, the update stops and your version stays as it is. Betas are never offered. Install those by hand.

## What the setup does

- It uses the same name and folder as 1.3.0 and replaces it. Version 1.3.0 can also update itself to a stable 2.0.
- It refuses to run while StretchPilot or VALORANT is open, or while a display recovery is pending.
- It runs the self-check of the new program before it replaces the old one, and removes the files of 1.3.0 only after the
  installed program has passed it too.
- It does not change your display, your settings or your sign-in choice.

To go back, remove StretchPilot and install the earlier version from Releases.

## Removing it

Uninstall StretchPilot from Windows Settings. That removes the program, its shortcut and its own sign-in task. It is refused
while a display recovery is pending, because only StretchPilot can finish that.

Your data stays in `%LOCALAPPDATA%\StretchPilot`: settings, log, recovery record and AMD backups. Resolutions that you
added to the AMD driver stay as well. Undo them in StretchPilot before you remove it.

## What the checks cannot do

The checksum comes from GitHub, like the setup itself. It protects against a damaged or exchanged download, but not
against someone who controls this GitHub account. Only a code signature could do that, and there is none yet.

## For developers

The setup is built and tested by `.github/workflows/rust-alpha.yml` on a disposable GitHub runner: update from the published
1.3.0, every refusal, kept data, sign-in tasks and removal. `installer/test.ps1` refuses to run anywhere else.

Only releases that are neither draft nor pre-release reach the updater. A stable release needs `StretchPilot-Setup.exe` and
a `SHA256.txt` that lists it in the format of `sha256sum`, both with exactly these names. The app asks the GitHub website for
the newest release, because the GitHub API allows only 60 requests an hour for everyone who shares an internet address.

To check that GitHub still answers the way the updater expects, which only reads:

    cargo test --locked updater::tests::github_still_answers_as_expected -- --ignored --exact
