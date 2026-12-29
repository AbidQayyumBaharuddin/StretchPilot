# StretchPilot 0.1.0-alpha.5.1
Alpha 5.1 uses a slate navigation rail and a single scrollable log with fixed filter and summary controls. Timestamps are compact in the UI. Local logs retain full timestamps.
Unsigned x64 Windows preview. Test separately from Alpha 4. Exit previous versions first.

- Graphite and gold controls, horizontal tabs, display presets and persistent Watch controls
- Precompiled display bridge and launcher exit after startup
- Lightweight event detection by default, optional hybrid polling and a local resource check
- Shared profile and recovery storage. Automatic watching needs fresh approval if moving folders.

Keep DisplayBridge.dll with the app. Windows PowerShell and UAC remain required. Test two launches, focus changes and desktop restoration before enabling sign-in. See README for recovery and uninstall steps.
