# StretchPilot 2.0.0-alpha.2.1 • Windows x64

Portable VALORANT console test for one internal 2560 × 1600 display at 165 Hz, 32-bit colour. The target is 2320 × 1600 at the same refresh rate. This build uses native Windows display calls and WMI. It has no installer, startup task or automatic updates. Keep 1.3.0 installed for recovery.

## First run

Exit VALORANT and Alpha 1. In 1.3.0 select **Stop and restore**, wait for recovery and quit. Disconnect other screens, stay on AC power and keep the laptop awake. Extract the ZIP. Compare the output of `Get-FileHash .\StretchPilot-Alpha.exe` with SHA256.txt. The build is unsigned. Leave Windows protections in place.

1. Set brightness to a comfortable value below 100%, such as 80%. Run the executable normally and choose **1**. It checks both modes five times and reads brightness without changing the display. Confirm the recorded level matches Windows. If reading fails, stop and share the error.
2. Run as administrator. Choose **2** and type **TEST**. Expect brightness to reach 100%, the screen to blink and the image to stretch for ten seconds. The brightness slider can be unavailable during stretch. Verify the original brightness, slider and desktop return. Stop if any check fails.
3. Repeat **2** and press **Ctrl + Alt + F10** during the preview. Check restoration again. Keep the console open until the result appears.
4. Run as administrator. Choose **3**, type **PLAY** and wait for Ready. Wait 30 seconds for an idle performance sample, then launch VALORANT. Try the practice range and Alt+Tab. Exit the game and wait for brightness verification and Ready. Launch a second time without restarting the console. Press **Ctrl + Alt + F10** to finish monitoring, then Enter to exit.

## Compare with Alpha 2

Keep option 3 idle for 60 seconds. Play in the practice range for three minutes before switching windows. Alt+Tab three times, then exit and launch once more. Compare complete 30-second Active samples with the previous 4.89% of one logical core. Monitor wall times include waiting for Windows and are not CPU time. The first interval includes extra startup checks. Short final intervals should be compared separately.

## What to record

Review `%LOCALAPPDATA%\StretchPilot\alpha21.log` before sharing. Include the original and restored brightness, preparation and restoration times, and any warnings. Report visible black bars, colour changes or unusual pauses separately. Windows mode checks cannot establish physical stretching.

The watcher subscribes to Windows process-start events with no five-minute timeout. It checks for the stop key every 250 ms. During gameplay it checks cached process exit signals and foreground identity every 250 ms. Launch events and process exits trigger fresh snapshots. Periodic snapshots run every 10 seconds, or every second if a handle is unavailable. No process memory is read.

A hidden window receives display and device notifications. The engine checks the route and mode every two seconds during steady play and every 250 ms at startup, during focus changes and on mismatches. If the window is unavailable it keeps the frequent checks. The maximum delay for a missed display event increases to about two seconds. The emergency key still uses the 250 ms loop. It allows native desktop mode while unfocused and ends the session on sustained foreground mismatch after startup. CPU is averaged over the sample window relative to one logical core. RAM is the main process working set at the sample time. Both exclude the separate recovery helper and Windows WMI providers.

## Recovery

Use **Ctrl + Alt + F10** first. A second process watches the console through a pipe while display changes are armed. It attempts recovery if the main process exits unexpectedly. It cannot cover a hung app, power loss or termination of both processes. Do not deliberately kill either process. Avoid display, GPU or power changes during testing.

If recovery remains pending, close VALORANT and exit the alpha. Reopen Alpha 2.1 as administrator and type **RESTORE** when prompted. If the display stays black or recovery still fails, restart Windows, close VALORANT and use 1.3.0 **Stop and restore**. Preserve recovery.json. An older journal must be handled by 1.3.0.

## Build

Use the Windows x64 MSVC Rust toolchain in this directory. Run `cargo test -- --test-threads=1` and `cargo build --release`. CI checks the executable in read-only mode. Real brightness, device switching and multi-launch recovery need laptop testing.
