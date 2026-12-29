# StretchPilot | internal panel engine


# Transient WMI events; fast process polling only while Riot Client is open.
# No game memory, input interception, driver/GPU-mode/colour-profile edits or task registration.
# Monitor-first by default; optional -ResolutionFirst. Windows hardware testing required.
# Run as the same administrator user in the interactive session. Keep old versions stopped.
[CmdletBinding()]
param(
    [string]$ExtraGames,
    [switch]$Restore, [switch]$Inspect, [switch]$AllowPanel, [int]$GameW, [int]$GameH, [int]$BaseW, [int]$BaseH,
    [ValidatePattern('^[a-zA-Z0-9_][a-zA-Z0-9_.-]{0,79}\z')][string]$StandardGame,
    [switch]$Stop,
    [switch]$ObserveOnly,
    [ValidateRange(-1,100)][int]$GameBrightness = -1, # optional; best effort BEFORE monitor disable
    [switch]$ResolutionFirst,
    [switch]$EventOnly,
    [switch]$LegacyPnP,
    [ValidateRange(100,1000)][int]$LaunchPollMs = 150,
    [ValidateRange(100,1000)][int]$PollMs = 500, # active-session checks only
    [ValidateRange(2,5)][int]$MismatchChecks = 3,
    [ValidateRange(2,20)][int]$ExitGraceSeconds = 5
)
$ErrorActionPreference = 'Stop'
$Root = Join-Path $env:LOCALAPPDATA 'StretchPilot'


$StateFile = Join-Path $Root 'recovery.json'
$LogFile = Join-Path $Root 'activity.log'
$StopName = 'Local\StretchPilotStop'
$admin = [Security.Principal.WindowsPrincipal]::new([Security.Principal.WindowsIdentity]::GetCurrent())
if (-not $admin.IsInRole([Security.Principal.WindowsBuiltInRole]::Administrator)) { throw 'Run Windows PowerShell as administrator.' }
if ($Stop) {
    try { $signal = [System.Threading.EventWaitHandle]::OpenExisting($StopName) }
    catch [System.Threading.WaitHandleCannotBeOpenedException] { Write-Host 'V4/V5/V5.1 is not running. Use -Restore if needed.'; return }
    try { [void]$signal.Set(); Write-Host 'Stop requested. Wait for V4/V5/V5.1 to restore the display and exit; check its log.' }
    finally { $signal.Dispose() }
    return
}
if (-not [Environment]::UserInteractive -or (Get-Process -Id $PID).SessionId -eq 0) { throw 'An interactive Windows desktop is required.' }
New-Item -ItemType Directory -Path $Root -Force | Out-Null
function Log([string]$Text) {
    Write-Host $Text
    try { Add-Content -LiteralPath $LogFile -Value "$(Get-Date -Format 'yyyy-MM-dd HH:mm:ss.fff')  $Text" } catch { Write-Warning 'Cannot append log.' }
}
if (-not ('StretchV51FocusDisplay' -as [type])) {
Add-Type -Path (Join-Path $PSScriptRoot 'DisplayBridge.dll')
}
$SessionId = (Get-Process -Id $PID).SessionId
function Get-Game { [StretchV51FocusDisplay]::GameProcess($SessionId) }
function Test-Game {
    if ($StandardGame) { return [StretchV51FocusDisplay]::RunningGame($StandardGame,$SessionId) }
    return [bool](Get-Game)
}
# Ignore inactive monitor entries only when one live target matches exactly.
function Resolve-ActiveMonitor {
    if(![IO.File]::Exists($StateFile)){
        try{return [StretchV51FocusDisplay]::ActiveMonitorId()}catch{ # Nonstandard paths use the original resolver.
        }
    }
    $devices=@(Get-PnpDevice -Class Monitor -PresentOnly)
    if($devices.Count -eq 1){return $devices[0].InstanceId}
    $live=@(foreach($device in $devices){
        if(!$device.InstanceId){continue}
        try{
            [void][StretchV51FocusDisplay]::VerifyDisplay($device.InstanceId,$false)
            $device.InstanceId
        }catch{continue}
    })
    if($live.Count -ne 1){throw 'Use one active display and disconnect virtual screens.'}
    return $live[0]
}
function Get-PanelProblem { [StretchV51FocusDisplay]::Problem($MonitorId) }
function Assert-Panel([switch]$PassThru) {
    $route = [StretchV51FocusDisplay]::VerifyDisplay($MonitorId,(!$StandardGame))
    if ((Get-PanelProblem) -ne 0) { throw 'Expected integrated monitor is not present and healthy.' }
    if ($PassThru) { return $route }
}
function Disable-Panel {
    if ($LegacyPnP) { Disable-PnpDevice -InstanceId $MonitorId -Confirm:$false -ErrorAction Stop }
    else { [StretchV51FocusDisplay]::DisablePanel($MonitorId) }
}
function Enable-Panel {
    # Native disable is nonpersistent. Legacy PnP is retained for old journals/recovery.
    if ($LegacyPnP) { Enable-PnpDevice -InstanceId $MonitorId -Confirm:$false -ErrorAction Stop }
    else {
        try { [StretchV51FocusDisplay]::EnablePanel($MonitorId) }
        catch {
            if ((Get-PanelProblem) -eq 22) { Enable-PnpDevice -InstanceId $MonitorId -Confirm:$false -ErrorAction Stop }
            elseif ((Get-PanelProblem) -ne 0) { throw }
        }
    }
}
function Get-Brightness {
    $b = @(Get-CimInstance -Namespace root/wmi -ClassName WmiMonitorBrightness | Where-Object { $_.Active -and $_.InstanceName -ieq ($MonitorId + '_0') })
    if ($b.Count -ne 1) { throw 'Expected one active brightness interface for the exact monitor.' }
    return [int]$b[0].CurrentBrightness
}
function Set-Brightness([int]$Value) {
    $m = @(Get-CimInstance -Namespace root/wmi -ClassName WmiMonitorBrightnessMethods | Where-Object { $_.Active -and $_.InstanceName -ieq ($MonitorId + '_0') })
    if ($m.Count -ne 1) { throw 'Brightness method for the expected monitor is not available.' }
    $r = Invoke-CimMethod -InputObject $m[0] -MethodName WmiSetBrightness -Arguments @{Timeout=[uint32]1;Brightness=[byte]$Value}
    if ($null -ne $r.ReturnValue -and $r.ReturnValue -ne 0) { throw "Brightness returned $($r.ReturnValue)." }
    $timer = [Diagnostics.Stopwatch]::StartNew()
    do {
        if ((Get-Brightness) -eq $Value) { Log "Brightness verified: $Value"; return }
        Start-Sleep -Milliseconds 100
    } while ($timer.ElapsedMilliseconds -lt 2500)
    throw "Brightness did not verify at $Value."
}
function Test-RestorableMode($mode) {
    return (@($mode).Count -eq 4 -and
        [int]$mode[0] -ge 640 -and [int]$mode[0] -le 8192 -and
        [int]$mode[1] -ge 480 -and [int]$mode[1] -le 8192 -and
        [int]$mode[2] -ge 24 -and [int]$mode[2] -le 500 -and
        [int]$mode[3] -in @(16,24,32))
}
function Test-Mode($Mode) {
    return (([StretchV51FocusDisplay]::Current() -join ',') -eq ($Mode -join ','))
}
function Set-Mode($Mode) {
    [void][StretchV51FocusDisplay]::VerifyDisplay($MonitorId,(!$StandardGame))
    $r = [StretchV51FocusDisplay]::Change([int]$Mode[0],[int]$Mode[1],[int]$Mode[2],[int]$Mode[3],$false)
    Log "Apply mode $($Mode -join 'x'): $r"
    if ($r -ne 0) { throw "Display change failed ($r)." }
    $timer = [Diagnostics.Stopwatch]::StartNew()
    do {
        if (Test-Mode $Mode) { [void][StretchV51FocusDisplay]::VerifyDisplay($MonitorId,(!$StandardGame)); return }
        Start-Sleep -Milliseconds 100
    } while ($timer.ElapsedMilliseconds -lt 2500)
    throw 'Display mode did not verify.'
}
$script:Stopping = $false
$script:HotkeyArmed = $false
$script:StopSignal = $null
function Test-Stop {
    if ($script:Stopping) { return $true }
    if (($script:StopSignal -and $script:StopSignal.WaitOne(0)) -or ($script:HotkeyArmed -and [StretchV51FocusDisplay]::StopKey())) {
        $script:Stopping = $true
        Log 'Emergency/normal stop requested; restoring if needed and exiting.'
    }
    return $script:Stopping
}
function Assert-Continue {
    if (Test-Stop) { throw 'Stop requested.' }
}
$script:RecoveryFailed = $false
function Recover {
    if (-not (Test-Path -LiteralPath $StateFile)) { Log 'No recorded unfinished session.'; return }
    $script:RecoveryFailed = $true
    $s = Get-Content -LiteralPath $StateFile -Raw | ConvertFrom-Json
    if ($s.monitorId -ine $MonitorId -or !(Test-RestorableMode $s.mode) -or
        $s.disableMonitor -isnot [bool] -or
        ($null -ne $s.brightness -and ([int]$s.brightness -lt 0 -or [int]$s.brightness -gt 100))) {
        throw 'Recovery file is invalid; preserve it and restore manually.'
    }
    if (!$s.disableMonitor) {
        if ($s.game -isnot [string] -or $s.game -notmatch '^[a-zA-Z0-9_][a-zA-Z0-9_.-]{0,79}\z' -or $null -ne $s.brightness) { throw 'Invalid resolution-only recovery data.' }
        $StandardGame=$s.game
        if ($Restore -and (Test-Game)) { throw 'Close the selected game before restoring.' }
    } else { $StandardGame=$null }
    $last = ''
    for ($attempt=1; $attempt -le 3; $attempt++) {
        try {
            if ($s.disableMonitor) {
                $problem = Get-PanelProblem
                if ($problem -eq 22) {
                    Enable-Panel
                    Log 'Re-enabled saved integrated monitor.'
                } elseif ($problem -ne 0) { throw "Panel problem code $problem is not a disabled-device state." }
            }
            # Device may take a few seconds to re-enumerate. Never apply mode to a different path.
            $settle = [Diagnostics.Stopwatch]::StartNew()
            do {
                try { Assert-Panel; $ready=$true } catch { $ready=$false; $last="$_" }
                if (-not $ready) { Start-Sleep -Milliseconds 400 }
            } while (-not $ready -and $settle.ElapsedMilliseconds -lt 6000)
            if (-not $ready) { throw "panel did not recover: $last" }
            if (-not (Test-Mode $s.mode)) { Set-Mode $s.mode }
            Log "Restored original display mode: $($s.mode -join 'x')"
            if ($null -ne $s.brightness) {
                $brightReady = [Diagnostics.Stopwatch]::StartNew()
                do {
                    try { $currentBrightness = Get-Brightness; $hasBrightness=$true }
                    catch { $hasBrightness=$false; Start-Sleep -Milliseconds 200 }
                } while (-not $hasBrightness -and $brightReady.ElapsedMilliseconds -lt 4000)
                if (-not $hasBrightness) { throw 'Brightness interface did not recover.' }
                if ($currentBrightness -ne [int]$s.brightness) { Set-Brightness ([int]$s.brightness) }
                else { Log "Brightness verified: $($s.brightness)" }
            }
            Assert-Panel
            if (-not (Test-Mode $s.mode)) { throw 'Restored mode changed unexpectedly.' }
            Remove-Item -LiteralPath $StateFile -ErrorAction Stop
            $script:RecoveryFailed = $false
            Log 'Recovery complete. No colour profile or GPU setting was changed.'
            return
        } catch { $last="$_"; Log "Recovery attempt ${attempt}: $last"; Start-Sleep -Milliseconds 750 }
    }
    throw "Recovery incomplete; journal retained. Close the game, disconnect other displays and run -Restore. $last"
}
function Begin-Session {
    $timer = [Diagnostics.Stopwatch]::StartNew()
    $step = [Diagnostics.Stopwatch]::StartNew()
    Assert-Continue
    if (Test-Path -LiteralPath $StateFile) { throw 'Unfinished session exists; recovery required.' }
    $script:SessionRoute = Assert-Panel -PassThru
    $mode = [StretchV51FocusDisplay]::Current()
    if (!(Test-RestorableMode $mode)) { throw 'Desktop mode outside recovery limits. Display unchanged.' }
    if ($mode[0] -ne $BaseW -or $mode[1] -ne $BaseH) { throw 'Desktop changed. Stop and check again.' }
    $target = @($GameW,$GameH,$mode[2],$mode[3])
    $check = [StretchV51FocusDisplay]::Change($GameW,$GameH,$mode[2],$mode[3],$true)
    if ($check -ne 0) { throw "Custom resolution preflight failed ($check); no changes made." }
    Log "Timing: display preflight $($step.ElapsedMilliseconds) ms; target $($target -join 'x')"
    $step.Restart()
    # Default: do not call slow brightness WMI methods at all. Optional brightness
    # requires a snapshot before disable, since the interface can disappear.
    $brightness = $null
    if ($GameBrightness -ge 0) {
        try { $brightness = Get-Brightness } catch { Log 'Brightness snapshot unavailable; leaving brightness unchanged.' }
    }
    Assert-Continue
    if (-not (Test-Game)) { throw 'Game process exited before preparation.' }
    $state = @{monitorId=$MonitorId;mode=$mode;disableMonitor=$true;brightness=$brightness;version=51;createdUtc=[DateTime]::UtcNow.ToString('o')}
    $state | ConvertTo-Json | Set-Content -LiteralPath ($StateFile + '.tmp') -Encoding UTF8
    Move-Item -LiteralPath ($StateFile + '.tmp') -Destination $StateFile -Force
    Log "Timing: recovery journal $($step.ElapsedMilliseconds) ms"
    $step.Restart()
    Assert-Continue
    if (((Assert-Panel -PassThru) -ne $script:SessionRoute) -or (-not (Test-Game))) { throw 'Display route or game changed before preparation.' }
    # Best effort BEFORE disabling the monitor, after the recovery journal is saved.
    # The original brightness remains recoverable even if this operation fails.
    if ($GameBrightness -ge 0 -and $null -ne $brightness -and $brightness -ne $GameBrightness) {
        Assert-Continue
        $step.Restart()
        try { Set-Brightness $GameBrightness } catch { Log "Optional pre-stretch brightness unavailable: $_" }
        Log "Timing: pre-stretch brightness $($step.ElapsedMilliseconds) ms"
        $step.Restart()
        Assert-Continue
        if (((Assert-Panel -PassThru) -ne $script:SessionRoute) -or (-not (Test-Game))) { throw 'Display route or game changed after brightness adjustment.' }
    }
    if ($ResolutionFirst) {
        Set-Mode $target
        Log "Timing: resolution first $($step.ElapsedMilliseconds) ms"
        $step.Restart()
        Assert-Continue
        if (((Assert-Panel -PassThru) -ne $script:SessionRoute) -or (-not (Test-Game))) { throw 'Display route or game changed before monitor disable.' }
    }
    Disable-Panel
    Log "Timing: disabled verified monitor $($step.ElapsedMilliseconds) ms; legacy=$LegacyPnP"
    $step.Restart()
    # Never apply a mode to an unexpected route. Wait briefly only if the device
    # is still transitioning; no unconditional sleep or second disable operation.
    $settle = [Diagnostics.Stopwatch]::StartNew()
    do {
        Assert-Continue
        if (-not (Test-Game)) { throw 'Game exited during monitor transition.' }
        try { $route = [StretchV51FocusDisplay]::ActivePanel($null); $problem = Get-PanelProblem; $ready = ($route -eq $script:SessionRoute -and $problem -eq 22) }
        catch { $ready=$false }
        if (-not $ready) { Start-Sleep -Milliseconds 75 }
    } while (-not $ready -and $settle.ElapsedMilliseconds -lt 2000)
    if (-not $ready) { throw 'Disabled monitor or original display route could not be verified.' }
    if (-not $ResolutionFirst) {
        # Re-enumerate AFTER disable. SRE mode may not survive monitor removal.
        # No unsupported mode is forced and no order-switch retry in this launch.
        $r = [StretchV51FocusDisplay]::Change($GameW,$GameH,$mode[2],$mode[3],$false)
        Log "Apply mode after monitor disable: $r"
        if ($r -ne 0) { throw "Monitor-first mode rejected ($r). Try -ResolutionFirst on a new launch after recovery." }
    }
    Log "Timing: monitor transition and target apply $($step.ElapsedMilliseconds) ms"
    $step.Restart()
    $settle.Restart()
    do {
        Assert-Continue
        if (-not (Test-Game)) { throw 'Game exited during verification.' }
        try { $route = [StretchV51FocusDisplay]::ActivePanel($null); $verified = ($route -eq $script:SessionRoute) -and ((Get-PanelProblem) -eq 22) -and (Test-Mode $target) } catch { $verified=$false }
        if (-not $verified) { Start-Sleep -Milliseconds 75 }
    } while (-not $verified -and $settle.ElapsedMilliseconds -lt 3000)
    if (-not $verified) { throw 'Stretch could not be verified; rolling back.' }
    Log "Laptop mode applied in $($timer.ElapsedMilliseconds) ms from preparation start: $($target -join 'x')."
    return ,$target
}
function Wait-ForGameExit {
    $gone = $null
    while (-not (Test-Stop)) {
        if (Test-Game) { $gone = $null }
        elseif ($null -eq $gone) { $gone = [Diagnostics.Stopwatch]::StartNew() }
        elseif ($gone.Elapsed.TotalSeconds -ge $ExitGraceSeconds) { return }
        Start-Sleep -Milliseconds $PollMs
    }
}
# No hardware checks are performed in the idle detection loop.
# Focus-aware active-session verification. Only the saved native desktop mode
# is tolerated while the game is unfocused AND the exact panel is still disabled
# on the original single-display route. No mode writes while out of the game.
function Test-LateRetry($focusBreak,$lateRetryUsed,$startupPending,$seconds,$nativeSamples,$MismatchChecks) {
    return (!$focusBreak -and !$lateRetryUsed -and !$startupPending -and $seconds -le 90 -and $nativeSamples -ge $MismatchChecks)
}

function Watch-Session($Target) {
    $saved = Get-Content -LiteralPath $StateFile -Raw | ConvertFrom-Json
    $native = @($saved.mode)
    if ($saved.monitorId -ine $MonitorId -or $native.Count -ne 4 -or
        [int]$native[0] -ne $BaseW -or [int]$native[1] -ne $BaseH -or
        [int]$native[2] -ne [int]$Target[2] -or [int]$native[3] -ne [int]$Target[3]) {
        throw 'Cannot validate saved native mode for focus-aware monitoring.'
    }
    $gone = $null
    $check = [Diagnostics.Stopwatch]::StartNew()
    $mismatches = 0
    $focusBreak = $false
    $resumeAttempted = $false
    $returnLogged = $false
    # Startup grace starts AFTER initial stretch verification; it never delays preparation.
    # Only the two observed loading modes, on the same disabled panel and route,
    # qualify. A real route change, device problem or game exit is not exempt.
    $startup = [Diagnostics.Stopwatch]::StartNew()
    $lateRetryUsed = $false
    $verifyRetry = $false
    $nativeSamples = 0
    $startupSeconds = 30
    $startupPending = $true
    $startupModeLogged = ''
    $loadingMode = @(1280,1024,[int]$Target[2],[int]$Target[3])
    while (-not (Test-Stop)) {
        if (Test-Game) { $gone = $null }
        elseif ($null -eq $gone) { $gone = [Diagnostics.Stopwatch]::StartNew() }
        elseif ($gone.Elapsed.TotalSeconds -ge $ExitGraceSeconds) { Log 'Game closed; restoring.'; return }
        if ($check.ElapsedMilliseconds -ge 2000 -and $null -eq $gone) {
            $route = [StretchV51FocusDisplay]::ActivePanel($null)
            if ($route -ne $script:SessionRoute) { throw 'Active display adapter changed; restoring.' }
            $actual = [StretchV51FocusDisplay]::Current()
            $problem = Get-PanelProblem
            if ($problem -notin @(0,22)) { throw "Unexpected panel problem code $problem; restoring." }
            $isTarget = (($actual -join ',') -eq ($Target -join ','))
            $isNative = (($actual -join ',') -eq ($native -join ','))
            $isLoading = (($actual -join ',') -eq ($loadingMode -join ','))
            $nativeSamples = if ($isNative -and $problem -eq 22 -and [StretchV51FocusDisplay]::GameForeground($SessionId) -eq 1) { $nativeSamples + 1 } else { 0 }
            if ($startupPending) {
                $inGrace = ($startup.Elapsed.TotalSeconds -lt $startupSeconds)
                $knownStartupMismatch = ($problem -eq 22 -and -not $isTarget -and ($isNative -or $isLoading))
                if ($knownStartupMismatch -and $inGrace -and [StretchV51FocusDisplay]::GameForeground($SessionId) -eq 1) {
                    Assert-Continue
                    if (-not (Test-Game)) { $gone = [Diagnostics.Stopwatch]::StartNew(); $check.Restart(); continue }
                    $modeKey = $actual -join 'x'
                    if ($startupModeLogged -ne $modeKey) {
                        Log "Startup grace: allowing temporary foreground loading mode $modeKey; elapsed $([math]::Round($startup.Elapsed.TotalSeconds,1))/${startupSeconds}s. Monitor remains disabled."
                        $startupModeLogged = $modeKey
                    }
                    $mismatches = 0
                    $check.Restart()
                    continue
                }
                if (-not $inGrace) {
                    # Exactly one opportunity at the first eligible check after the window.
                    # No monitor/brightness changes, no new journal and no repeated startup retry.
                    $startupPending = $false
                    Log 'Startup grace ended; normal focus-aware safety monitoring resumes.'
                    if ($knownStartupMismatch -and [StretchV51FocusDisplay]::GameForeground($SessionId) -eq 1) {
                        Assert-Continue
                        if (-not (Test-Game)) { $gone = [Diagnostics.Stopwatch]::StartNew(); $check.Restart(); continue }
                        if ([StretchV51FocusDisplay]::ActivePanel($null) -ne $script:SessionRoute -or (Get-PanelProblem) -ne 22) { throw 'Display route or monitor state changed before startup recovery.' }
                        if ([StretchV51FocusDisplay]::GameForeground($SessionId) -ne 1) { $mismatches = 0; $check.Restart(); continue }
                        $now = [StretchV51FocusDisplay]::Current()
                        $nowKey = $now -join ','
                        if ($nowKey -eq ($Target -join ',')) { $mismatches = 0; $check.Restart(); continue }
                        if ($nowKey -notin @(($native -join ','),($loadingMode -join ','))) { throw 'Unexpected mode before startup recovery.' }
                        Assert-Continue
                        if (-not (Test-Game)) { $gone = [Diagnostics.Stopwatch]::StartNew(); $check.Restart(); continue }
                        $r = [StretchV51FocusDisplay]::Change([int]$Target[0],[int]$Target[1],[int]$Target[2],[int]$Target[3],$false)
                        Log "Startup recovery: one resolution-only reapply result: $r"
                        if ($r -ne 0) { throw "Startup recovery mode rejected ($r); restoring." }
                        $mismatches = 0
                        $nativeSamples = 0
                        $verifyRetry = $true
                        $resumeAttempted = $true
                        $check.Restart()
                        continue
                    }
                }
            }
            if ($isTarget -and $problem -eq 22) {
                if ($verifyRetry) { Log 'Windows target mode verified after startup retry.'; $verifyRetry = $false }
                if ($focusBreak) { Log 'Target mode verified again after focus change; stretch session retained.' }
                elseif ($mismatches -gt 0) { Log 'Transient mismatch cleared; stretch retained.' }
                $mismatches = 0; $focusBreak = $false; $resumeAttempted = $false; $returnLogged = $false
            } else {
                if (-not (Test-Game)) { $gone = [Diagnostics.Stopwatch]::StartNew(); $check.Restart(); continue }
                $foreground = [StretchV51FocusDisplay]::GameForeground($SessionId)
                if ($isNative -and $problem -eq 22 -and $foreground -eq 0) {
                    if (-not $focusBreak -or $returnLogged) { Log 'Game unfocused; native desktop mode allowed. Keeping monitor and recovery session unchanged.' }
                    $focusBreak = $true; $returnLogged = $false; $mismatches = 0
                } else {
                    # Unknown focus, other modes, and a re-enabled panel are not exempt.
                    if (-not ($isNative -and $problem -eq 22 -and $foreground -eq 1)) {
                        $focusBreak = $false; $returnLogged = $false
                    } elseif ($focusBreak -and -not $returnLogged) {
                        Log 'Game foreground again; waiting for the target mode to resume.'
                        $returnLogged = $true; $mismatches = 0
                    }
                    $mismatches++
                    Log "Display mismatch ${mismatches}/${MismatchChecks}: expected $($Target -join 'x'), actual $($actual -join 'x'), panel problem=$problem (expected 22), foreground=$foreground."
                    if ($mismatches -ge $MismatchChecks) {
                        # At most one guarded resolution-only retry per unresolved focus break.
                        # Never toggle the monitor or brightness, or repeatedly fight fullscreen.
                        $lateRetry = Test-LateRetry $focusBreak $lateRetryUsed $startupPending $startup.Elapsed.TotalSeconds $nativeSamples $MismatchChecks
                        if ((($focusBreak -and !$resumeAttempted) -or $lateRetry) -and $isNative -and $problem -eq 22 -and $foreground -eq 1) {
                            Assert-Continue
                            if (-not (Test-Game)) { $gone = [Diagnostics.Stopwatch]::StartNew(); $check.Restart(); continue }
                            if ([StretchV51FocusDisplay]::ActivePanel($null) -ne $script:SessionRoute -or (Get-PanelProblem) -ne 22) { throw 'Display route or monitor state changed before focus recovery.' }
                            if ([StretchV51FocusDisplay]::GameForeground($SessionId) -ne 1) { $mismatches = 0; $check.Restart(); continue }
                            $now = [StretchV51FocusDisplay]::Current()
                            if (($now -join ',') -eq ($Target -join ',')) { $mismatches = 0; $check.Restart(); continue }
                            if (($now -join ',') -ne ($native -join ',')) { throw 'Unexpected mode before focus recovery.' }
                            Assert-Continue
                            if (!(Test-Game) -or [StretchV51FocusDisplay]::GameForeground($SessionId) -ne 1) { $check.Restart(); continue }
                            if ($lateRetry) {
                                $lateRetryUsed = $true
                                $verifyRetry = $true
                                Log 'Late startup reset detected. Trying one final resolution change.'
                            }
                            $resumeAttempted = $true
                            $r = [StretchV51FocusDisplay]::Change([int]$Target[0],[int]$Target[1],[int]$Target[2],[int]$Target[3],$false)
                            Log "Guarded resolution reapply result: $r"
                            if ($r -ne 0) { throw "Focus recovery mode rejected ($r); restoring." }
                            $mismatches = 0
                        } else { throw 'Persistent display mode or monitor-state mismatch; restoring.' }
                    }
                }
            }
            $check.Restart()
        }
        Start-Sleep -Milliseconds $PollMs
    }
}

# A session-local WMI event subscription, not a persistent scheduled WMI consumer.
# Filter to the two actual game executable names AND the interactive session.
# Wait-Event when Riot is closed; fast polling while Riot is open avoids WMI delivery latency.
# EventOnly is optional for comparison. If registration fails, fail closed.
$EventSource = "ValorantStretchV5.Start.$PID"
$subscribed = $false
$script:gate=$null
function Enable-LegacyEvents {
    Register-WmiEvent -Namespace 'root\cimv2' -Query $query -SourceIdentifier $EventSource -ErrorAction Stop | Out-Null
    $script:subscribed=$true
}
function Wait-PilotSignal {
    try{$signalResult=$script:gate.Wait($script:StopSignal)}catch{$signalResult=2}
    if($signalResult -eq 0){
        $script:Stopping=$true
        Log 'Stop requested. Restoring if needed.'
        return $false
    }
    if($signalResult -eq 2){
        Log 'Event listener unavailable. Switching to fallback detection.'
        try{$script:gate.Dispose()}catch{Log 'Listener cleanup failed.'}
        $script:gate=$null
        if(!$StandardGame){Enable-LegacyEvents}
    }
    return $true
}
function Wait-GameStartEvent {
    if($script:gate){
        while($script:gate){
            if(!(Wait-PilotSignal)){return $false}
            if(Test-Stop){return $false}
            if(Test-Game){Log 'Detected VALORANT via event listener.';return $true}
        }
    }
    $riotCheck = [Diagnostics.Stopwatch]::StartNew()
    $riotOpen = (-not $EventOnly) -and [StretchV51FocusDisplay]::RiotRunning($SessionId)
    while (-not (Test-Stop)) {
        if (-not $EventOnly -and $riotCheck.ElapsedMilliseconds -ge 1000) {
            $riotOpen = [StretchV51FocusDisplay]::RiotRunning($SessionId)
            $riotCheck.Restart()
        }
        if ($riotOpen) {
            $game = Get-Game
            if ($game) { Log "Detected $game via fast Riot-active polling."; return $true }
            $ev = Get-Event -SourceIdentifier $EventSource -ErrorAction SilentlyContinue | Select-Object -First 1
            if ($null -eq $ev) { Start-Sleep -Milliseconds $LaunchPollMs; continue }
        } else { $ev = Wait-Event -SourceIdentifier $EventSource -Timeout 1 }
        if ($null -eq $ev) { continue }
        try {
            Assert-Continue
            $data = $ev.SourceEventArgs.NewEvent
            $gamePid = [int]$data.ProcessID
            $eventName = [string]$data.ProcessName
            if ([int]$data.SessionID -ne $SessionId -or $eventName -notin @('VALORANT.exe','VALORANT-Win64-Shipping.exe')) { continue }
            $age = $null
            try { $age = ([DateTime]::UtcNow - [DateTime]::FromFileTimeUtc([long]$data.TIME_CREATED)).TotalMilliseconds } catch { }
            # A queued stale event from a previous session must never activate a new stretch.
            if ($null -ne $age -and $age -gt 15000) { Log "Discarded stale process-start event: $eventName PID=$gamePid"; continue }
            $proc = Get-Process -Id $gamePid -ErrorAction SilentlyContinue
            if ($null -eq $proc) { Start-Sleep -Milliseconds 50; $proc = Get-Process -Id $gamePid -ErrorAction SilentlyContinue }
            if ($null -eq $proc) { continue }
            try {
                if ($proc.SessionId -ne $SessionId -or ($proc.ProcessName + '.exe') -ine $eventName -or $proc.HasExited) { continue }
            } catch { continue }
            finally { $proc.Dispose() }
            if ($null -ne $age) { Log "Detected $eventName PID=$gamePid via WMI event; event age $([math]::Round($age)) ms." }
            else { Log "Detected $eventName PID=$gamePid via WMI event." }
            return $true
        } finally {
            Remove-Event -EventIdentifier $ev.EventIdentifier -ErrorAction SilentlyContinue
        }
    }
    return $false
}

function Start-Standard([switch]$Once) {
    if ($AllowPanel -or $ObserveOnly -or $GameBrightness -ne -1) { throw 'Invalid resolution-only options.' }
    Assert-Panel
    if(!$Once){
        if (Test-Game) { throw 'Close the game and press Start again.' }
        Log 'Resolution-only service ready. Launch the selected game.'
    }
    while (!(Test-Stop)) {
        if(!$Once -and $script:gate){
            if(!(Wait-PilotSignal) -or (Test-Stop)){break}
        }elseif(!$Once){Start-Sleep -Milliseconds 850}
        if (!(Test-Game)) { if($Once){return}; continue }
        try {
            Assert-Panel
            $original=[StretchV51FocusDisplay]::Current()
            $hz=$original[2]
            $depth=$original[3]
            if (!(Test-RestorableMode $original) -or $original[0] -ne $BaseW -or $original[1] -ne $BaseH -or $BaseW -gt 8192 -or $BaseH -gt 8192 -or
                $GameW -gt $BaseW -or $GameH -gt $BaseH -or $hz -lt 24 -or $hz -gt 500 -or $depth -notin @(16,24,32) -or
                [StretchV51FocusDisplay]::Change($GameW,$GameH,$hz,$depth,$true) -ne 0) { throw 'Display preflight failed.' }
            Assert-Continue
            if (!(Test-Game) -or !(Test-Mode $original)) { throw 'Game or desktop changed.' }
            @{monitorId=$MonitorId;mode=$original;disableMonitor=$false;brightness=$null;game=$StandardGame;version=60} |
                ConvertTo-Json | Set-Content -LiteralPath ($StateFile+'.tmp') -Encoding UTF8
            Move-Item -LiteralPath ($StateFile+'.tmp') -Destination $StateFile
            Assert-Continue
            Set-Mode @($GameW,$GameH,$hz,$depth)
            Log "Resolution only applied: ${GameW}x${GameH}x${hz}x$depth"
            $warned=$false
            while (!(Test-Stop) -and (Test-Game)) {
                Start-Sleep -Milliseconds 1000
                Assert-Panel
                if (!$warned -and !(Test-Mode @($GameW,$GameH,$hz,$depth))) {
                    Log 'Game changed resolution. Check in-game settings.'
                    $warned=$true
                }
            }
        } catch { Log "Session skipped/aborted: $_" }
        finally { if (Test-Path -LiteralPath $StateFile) { Recover } }
        if($Once){return}
        while (!(Test-Stop) -and (Test-Game)) { Start-Sleep -Milliseconds 850 }
        if (!(Test-Stop)) { Log 'Ready for the next game.' }
    }
}
function Read-ExtraGames([string]$spec,[string]$primary) {
    $parts=$spec.Split(',')
    if($parts.Count -gt 12){throw 'Choose up to 12 additional games.'}
    $seen=@{}
    foreach($part in $parts){
        if($part -notmatch '^([A-Za-z0-9_][A-Za-z0-9_.-]{0,79}):([1-9][0-9]{2,3})x([1-9][0-9]{2,3})\z'){throw 'Invalid extra profile.'}
        $key=$Matches[1];$width=[int]$Matches[2];$height=[int]$Matches[3]
        if($key -in @('VALORANT','VALORANT-Win64-Shipping',$primary) -or $key -match '\.exe$' -or $seen.ContainsKey($key) -or
           $width -lt 640 -or $height -lt 480 -or $width -gt 8192 -or $height -gt 8192){throw 'Duplicate or unsupported profile.'}
        $seen[$key]=$true
        [pscustomobject]@{Name=$key;Width=$width;Height=$height}
    }
}
function Test-ExtraRunning([string]$key) {
    return [StretchV51FocusDisplay]::RunningGame($key,$SessionId)
}
function Get-LiveProfiles($extras) {
    if(Test-Game){[pscustomobject]@{Name=$StandardGame;Width=$GameW;Height=$GameH}}
    foreach($entry in $extras){
        if(Test-ExtraRunning $entry.Name){$entry}
    }
}
function Invoke-ResolutionProfile($entry) {
    # Local scope keeps additional games away from panel and brightness controls.
    $StandardGame=$entry.Name
    $GameW=$entry.Width
    $GameH=$entry.Height
    $AllowPanel=$false
    $GameBrightness=-1
    Start-Standard -Once
}
function Start-ProfileGroup {
    $extras=@(Read-ExtraGames $ExtraGames $StandardGame)
    $script:gate=[PilotLaunchGate]::new($SessionId,[string]$StandardGame,[string[]]$extras.Name)
    if(Get-LiveProfiles $extras){throw 'Close all monitored games before starting.'}
    while(!(Test-Stop)){
        Log "Multi-game ready. Monitoring $($extras.Count+1) profiles."
        $signal=$script:gate.Wait($script:StopSignal)
        if($signal -eq 0){$script:Stopping=$true;return}
        if($signal -ne 1){throw 'Game listener stopped. Restart detection.'}
        $live=@(Get-LiveProfiles $extras)
        if(!$live.Count){continue}
        if($live.Count -gt 1){Log 'Multiple games detected. Close them before restarting play.'}
        elseif($live[0].Name){
            Log "Active profile: $($live[0].Name) / resolution only"
            Invoke-ResolutionProfile $live[0]
        }else{
            Log 'Active profile: VALORANT / laptop stretch'
            try{$target=Begin-Session;Watch-Session $target}
            catch{Log "Session skipped/aborted: $_"}
            finally{if(Test-Path -LiteralPath $StateFile){Recover}}
        }
        if(Test-Path -LiteralPath $StateFile){throw 'Recovery pending. Detection paused.'}
        if(!(Test-Stop) -and (Get-LiveProfiles $extras)){
            Log 'Waiting for monitored games to close before rearming.'
            while(!(Test-Stop) -and (Get-LiveProfiles $extras)){Start-Sleep -Milliseconds 850}
        }
    }
}
if ($Inspect) { return }
if (!$Restore -and ((!$AllowPanel -and !$StandardGame) -or $GameW -lt 640 -or $GameH -lt 480)) { throw 'Use the dashboard.' }
try{$MonitorId=Resolve-ActiveMonitor}catch{Log 'Use one active display.';exit 1}
$mutex = [System.Threading.Mutex]::new($false,'Local\ValorantStretchV2')
$locked = $false
$resident=$null
try {
    try { $locked = $mutex.WaitOne(0) } catch [System.Threading.AbandonedMutexException] { $locked = $true }
    if (-not $locked) { throw 'Another V2/V3/V4/V5 instance is running. Use -Stop before recovery.' }
    if ($Restore) { if (Test-Game) { throw 'Close Valorant before manual recovery.' }; Recover; return }
    $script:StopSignal = [System.Threading.EventWaitHandle]::new($false,[System.Threading.EventResetMode]::ManualReset,$StopName)
    [void]$script:StopSignal.Reset()
    if (-not $ObserveOnly) {
        $script:HotkeyArmed = [StretchV51FocusDisplay]::ArmHotkey()
        if (-not $script:HotkeyArmed) { throw 'Emergency hotkey Ctrl+Alt+F10 unavailable. No display changes made.' }
    }
    if (Test-Path -LiteralPath $StateFile) {
        if ($ObserveOnly) { throw 'Recovery journal exists; run -Restore before observe mode.' }
        if (Test-Game) {
            Log 'Unfinished journal with game open; waiting until it closes before recovery.'
            Wait-ForGameExit
            if (Test-Stop) { Log 'Recovery pending; close Valorant and run -Restore.'; return }
        }
        Recover
    }
    if(!$ObserveOnly){
        try {$resident=[StretchPilot.ResidentTray]::new($PSScriptRoot,$script:StopSignal,[bool]$AllowPanel)}
        catch {Log 'Tray handoff unavailable. Dashboard will remain loaded.'}
    }
    if($ExtraGames -and !$ObserveOnly){Start-ProfileGroup;return}
    if(($StandardGame -or $EventOnly) -and !$ObserveOnly){
        try{
            $script:gate=[PilotLaunchGate]::new($SessionId,[string]$StandardGame)
            Log 'Event listener active. Idle process polling off.'
        }
        catch{Log 'Event listener unavailable. Using previous detection.'}
    }
    if ($StandardGame) { Start-Standard; return }
    # Register before checking for an already-running game to close the subscription gap.
    $query = "SELECT * FROM Win32_ProcessStartTrace WHERE SessionID = $SessionId AND (ProcessName = 'VALORANT.exe' OR ProcessName = 'VALORANT-Win64-Shipping.exe')"
    if(!$script:gate){Enable-LegacyEvents}
    # Never alter a game already initialized when the watcher starts.
    if (Test-Game) { throw 'Close VALORANT and press Start again.' }
    Log 'Laptop stretch service ready. Press Play in Riot Client.'
    while (-not (Test-Stop)) {
        if (-not (Wait-GameStartEvent)) { break }
        if ($ObserveOnly) {
            Log 'Observe only: no display changes.'
            Wait-ForGameExit
        } else {
            try {
                $target = Begin-Session
                Watch-Session $target
            } catch { Log "Session skipped/aborted: $_" }
            finally { if (Test-Path -LiteralPath $StateFile) { Recover } }
        }
        # Never try twice during one launch, including after a safety-triggered rollback.
        if (-not (Test-Stop) -and (Test-Game)) { Log 'Waiting for this game to close before rearming; no second attempt this launch.'; Wait-ForGameExit }
        if (-not (Test-Stop)) { Log 'Ready for the next Valorant launch; hybrid standby.' }
    }
} catch { Log "ERROR: $_"; throw }
finally {
    try {
        if($script:gate){try{$script:gate.Dispose()}catch{Log 'Event cleanup failed.'}}
        if ($subscribed) {
            Unregister-Event -SourceIdentifier $EventSource -ErrorAction SilentlyContinue
            Get-Event -SourceIdentifier $EventSource -ErrorAction SilentlyContinue | Remove-Event -ErrorAction SilentlyContinue
        }
        # Recover only if we own the lock and have not exhausted a previous recovery attempt.
        if ($locked -and -not $ObserveOnly -and -not $script:RecoveryFailed -and (Test-Path -LiteralPath $StateFile) -and -not (Test-Game)) { Recover }
    } finally {
        if ($script:HotkeyArmed) { [StretchV51FocusDisplay]::ReleaseHotkey() }
        if ($resident) {
            try {$resident.Dispose()} catch {}
            if([IO.File]::Exists($StateFile)){
                try {
                    Start-Process "$PSHOME\powershell.exe" -WindowStyle Hidden -ArgumentList "-NoProfile -STA -File `"$PSScriptRoot\Dashboard.ps1`" -Reopen"
                } catch {Log 'Open the dashboard to review pending recovery.'}
            }
        }
        if ($script:StopSignal) { $script:StopSignal.Dispose() }
        if ($locked) { $mutex.ReleaseMutex() }
        $mutex.Dispose()
    }
}