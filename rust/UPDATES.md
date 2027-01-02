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

1. checks that it is an installed copy, VALORANT is closed, detection is stopped and no display recovery is pending,
2. asks GitHub for the newest release again. It has to be the version you agreed to, stable, and newer than yours,
3. downloads `StretchPilot-Setup.exe` from this repository over HTTPS and compares its SHA-256 checksum with the one in the
   `SHA256.txt` of the same release,
4. checks that the agreed release is still the latest and repeats the checks of step 1,
5. saves the setup in the Program Files folder, where only administrators can change it, checks the saved file once more, and
   keeps it locked until Windows has started it,
6. closes. The setup waits for that, installs, and opens the new version.

If any step fails, the update stops and your version stays as it is. Betas are never offered. Install those by hand.
The download may take up to two and a half minutes. You can quit StretchPilot meanwhile, which ends the update.
The used setup is deleted when StretchPilot opens again.

## What the setup does

- It uses the same name and folder as 1.3.0 and replaces it. Version 1.3.0 can also update itself to a stable 2.0.
- It refuses to run while StretchPilot or VALORANT is open, or while the installed copy still has a display recovery to finish.
- It runs the self-check of the new program before it replaces the old one, and removes the files of 1.3.0 only after the
  installed program has passed it too. If that check fails, it puts the earlier program back.
- It keeps your display, settings and sign-in choice. The sign-in choice of 1.3.0 is kept too, and the app asks before your
  first save would remove that task. Automatic detection needs your approval again after every update, and whenever the program file is another one.

To go back to 1.3.0, finish any display recovery first, then remove StretchPilot and install 1.3.0 from Releases. Turn on sign-in there
again, because removing StretchPilot also removes its sign-in task. Betas before Beta 5 are only portable copies. They cannot read a
recovery record of this version, and Beta 2 may not read its settings and then starts with its defaults.

## Removing it

Uninstall StretchPilot from Windows Settings. That removes the program, its shortcut and its own sign-in task. It is refused
while a display recovery is pending, because only StretchPilot can finish that.

Your data stays in `%LOCALAPPDATA%\StretchPilot`: settings, log, recovery record and AMD backups. Resolutions that you
added to the AMD driver stay as well. Undo them in StretchPilot before you remove it.

## What the checks cannot do

The checksum comes from GitHub, like the setup itself. It protects against a damaged or exchanged download, but not
against someone who controls this GitHub account. It does not prove who made the setup. That would take a signature with a
key that this account cannot use, and there is none yet.

## For developers

The setup is built and tested by `.github/workflows/rust-alpha.yml` on a disposable GitHub runner: update from the published
1.3.0, every refusal, kept data, sign-in tasks and removal. `installer/test.ps1` refuses to run anywhere else. The workflow also rehearses a complete update from
inside the app, with a stand-in for GitHub on the runner, and the refusals that matter most. `installer/rehearse-update.ps1`
refuses to run anywhere else as well.

Only releases that are neither draft nor pre-release reach the updater. A stable release needs `StretchPilot-Setup.exe` and
a `SHA256.txt` that lists it in the format of `sha256sum`, both with exactly these names. The app asks the GitHub website for
the newest release, because the GitHub API allows only 60 requests an hour for everyone who shares an internet address.

To check that GitHub still answers the way the updater expects, which only reads:

    cargo test --locked updater::tests::github_still_answers_as_expected -- --ignored --exact

### Names of saved setups

The updater saves a setup as `update-`, 16 characters of `0-9a-f`, `.exe`. Version 1.3.0 used 32 characters. The app deletes
only regular files with exactly these names, in lower case, and no folders or links. Anything else in the folder is left alone.

### Signed updates, a design for later

Nothing of this is written yet. It needs a code-signing certificate. Until then the app must not claim that it knows
the publisher.

**Check.** The checksum stays, as it ties the setup to the release. The signature is checked in addition, on the saved and
locked file, just before it starts:

1. `WinVerifyTrust` with `WINTRUST_ACTION_GENERIC_VERIFY_V2`, without any window, with revocation checked for the whole chain,
   and with the handle of the locked file. Every answer except success ends the update, also when revocation cannot be checked.
2. That only proves that somebody with a certificate signed the file. So the app reads the signer from the same
   result (`WTHelperProvDataFromStateData`, `WTHelperGetProvSignerFromChain`) and compares it with the signers built into it.
3. An old setup stays correctly signed forever. So the product name and version inside the signed file have to be
   StretchPilot and the version that the user agreed to. `Setup.iss` has to write both.

**Which signer.** Not the thumbprint of the certificate, because every renewal changes it. Some signing services even use a new
certificate every few days. Compare the lasting identity: the complete subject together with the issuing authority, or the
identifier that the service guarantees to keep for one customer. A service that signs many projects under its own name does
not tell them apart, so its name alone is not enough. Decide this when the certificate is known.

**Release.** Sign the program first, then build the setup, sign the setup and its uninstaller, and write `SHA256.txt` last, because signing
changes the file. Every signature needs a timestamp, or it ends with the certificate. If the workflow can sign
without anyone's approval, whoever controls the GitHub account can sign too. The signing step therefore needs an
approval outside this account.

**First signed release.** Versions without the check accept it by its checksum, as before, so that one update is not proven.
Only the versions after it are. From then on an unsigned setup is always refused, with no setting and no question to get around it.

**Changed certificate.** A renewal with the same identity needs nothing. For a new identity, first publish a version that is signed by
the old one and knows both. Drop the old one in a later version. Someone who skipped the version in between, or a lost
or revoked certificate, needs an installation by hand. The app should say so and open the releases page.

**Alternative: a detached signature.** A small file beside the setup, signed with a key of our own and checked with a public key in the app.

| | Authenticode | Detached signature |
| --- | --- | --- |
| Cost | Certificate or signing service | None |
| First installation by hand | Windows shows and checks the publisher | No help, Windows still warns |
| Lost or stolen key | The authority can revoke it | Nobody can revoke it. Needs a second key in the app from the start |
| What is signed | The file. The version has to be checked separately | Can cover name, version and checksum together |
| Dependence on others | Certificate authorities | Only on keeping the key safe and offline |

For proving an update, both work if the key is out of reach of the GitHub account. Authenticode is the better choice here,
because it also covers the first installation, can be revoked, and uses checks that Windows maintains. A detached
signature is worth it only if no certificate can be had, and then only with a key that never reaches GitHub.
