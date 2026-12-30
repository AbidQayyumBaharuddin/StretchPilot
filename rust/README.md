# StretchPilot 2.0.0-alpha.1 • Windows x64

This portable Rust experiment tests one built-in laptop panel at 2560 × 1600, 165 Hz, 32-bit colour. It targets 2320 × 1600 with the same refresh rate and depth. Keep 1.3.0 installed for recovery. No brightness edits, sign-in task, automatic update or permanent resolution registration.

1. Exit VALORANT. In the stable dashboard choose **Stop and restore**, wait for recovery and quit. Disconnect external displays. Keep the laptop awake and plugged in throughout testing.
2. Extract the entire ZIP. Compare the output of `Get-FileHash .\StretchPilot-Alpha.exe` with SHA256.txt. This experimental build is unsigned. Leave Windows protections in place.
3. Run StretchPilot-Alpha.exe normally. Choose **1** to benchmark five panel and mode checks. This writes a log but leaves the display unchanged. Stop here if the checks fail.
4. Run as administrator and choose **2**. Type **TEST**. The screen may blink. The monitor entry is temporarily disabled and the desktop should revert after 10 seconds. Check that the desktop, brightness control and refresh rate return. Do not continue if anything looks wrong.
5. Run as administrator again. Choose **3**, type **PLAY**, wait for Ready and launch VALORANT from Riot Client. Try the practice range, Alt+Tab out and back, then quit VALORANT. Wait for the restoration message before closing. The watcher ends after one session. It samples launches every 150 ms for up to five minutes. It logs changes and restores on persistent foreground mismatches after startup. It never forces a second application.

**Emergency stop** — Press Ctrl + Alt + F10. Do not kill the process. If the screen stays black or recovery fails, restart Windows, close VALORANT and use 1.3.0 **Stop and restore**. Preserve recovery.json. There is no independent crash watchdog. Do not run other display tools or change GPU routing while testing.

The log is %LOCALAPPDATA%\StretchPilot\alpha1.log. Review before sharing. The first check can take longer than subsequent checks. Windows mode verification cannot confirm physical stretching. Record black bars and any brightness issue separately.

Build on x64 Windows with stable Rust and MSVC. Run `cargo test` and `cargo build --release` from this directory. The executable has no third-party Rust dependencies.
