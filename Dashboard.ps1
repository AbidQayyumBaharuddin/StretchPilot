#Requires -RunAsAdministrator
param([switch]$SmokeTest)
Add-Type -AssemblyName PresentationFramework
$folder = $PSScriptRoot
. "$folder\Engine.ps1" -Inspect
$view = [Windows.Markup.XamlReader]::Parse([IO.File]::ReadAllText("$folder\View.xaml"))
foreach ($n in 'Status','Desktop','Modes','Bright','Level','Light','Consent','Start','Check','StopBtn','HelpBtn','Hint','Feed','Save','Copy','TrayBtn','Recovery','Dismiss'){
    Set-Variable -Name $n -Value $view.FindName($n)
}
$targetFile = Join-Path $Root 'target.txt'
$worker = $null
$settings = Join-Path $Root 'preferences.json'
$created=$false
$guard=[Threading.Mutex]::new($true,'Local\StretchPilotDashboard',[ref]$created)
$showName='Local\StretchPilotShowDashboard'
if(!$created){
    try {
        $request=[Threading.EventWaitHandle]::OpenExisting($showName)
        [void]$request.Set()
        $request.Dispose()
    } catch { [void][Windows.MessageBox]::Show('Another dashboard is starting. Try again in a moment.') }
    $guard.Dispose()
    return
}
$showSignal=[Threading.EventWaitHandle]::new($false,[Threading.EventResetMode]::AutoReset,$showName)
Add-Type -AssemblyName System.Windows.Forms,System.Drawing
$tray=New-Object System.Windows.Forms.NotifyIcon
$tray.Icon=[Drawing.SystemIcons]::Information
$tray.Text='StretchPilot | Click to open'
function Show-Dashboard {
    $view.Show()
    $view.WindowState='Normal'
    [void]$view.Activate()
}
$tray.Add_Click({Show-Dashboard})
function Hide-Dashboard {
    $tray.Visible=$true
    $view.Hide()
}
$TrayBtn.Add_Click({Hide-Dashboard})
# Keep ordinary minimize on the taskbar. Only Hide in tray hides the window.
$frame=New-Object Windows.Threading.DispatcherFrame
$view.Add_Closed({$frame.Continue=$false})
function Save-Options {
    $obj=@{mode="${w}x$h";brightness=[bool]$Bright.IsChecked;level=[int]$Light.Value}
    $obj | ConvertTo-Json | Set-Content -LiteralPath "$settings.tmp" -Encoding UTF8
    Move-Item -LiteralPath "$settings.tmp" -Destination $settings -Force
}
$Save.Add_Click({
    try {if(!(Running) -and (Validate-Profile)){Save-Options;$Hint.Text='Profile saved locally. Monitor permission resets on exit.'}}
    catch {Notice 'Could not save the profile. Check local folder access.'}
})
$Copy.Add_Click({
    try {
        $summary=@('StretchPilot alpha 2','Recent activity (no raw logs)')
        foreach($test in 'preflight failed','Stretch verified','Game unfocused','Recovery complete','Recovery incomplete','Session skipped/aborted'){
            $count=@($Feed.Text -split "\n" | Where-Object {$_ -match $test}).Count
            $summary+="$test = $count"
        }
        [Windows.Clipboard]::SetText(($summary -join [Environment]::NewLine))
        $Hint.Text='Copied event counts from the last 80 entries. Review before sharing.'
    } catch {$Hint.Text='Clipboard unavailable. Try again.'}
})
function Running { return ($null -ne $script:worker -and !$script:worker.HasExited) }
function Notice([string]$message){
    $Hint.Text=$message
    if ($message -like 'Profile passed*') { $Hint.Foreground='#70E6CB' }
    else { $Hint.Foreground='#FFD698' }
    Log $message
}
function Validate-Profile {
    if(Test-Path $StateFile){Notice 'Recovery pending. Close the game and click Stop and restore.';return $false}
    if(Test-Game){Notice 'Close Valorant before checking. Riot Client can stay open.';return $false}
    try {
        $devices=@(Get-PnpDevice -Class Monitor -PresentOnly)
        if($devices.Count -ne 1){throw 'Use one internal display.'}
        $MonitorId=$devices[0].InstanceId
        Assert-Panel
        $script:d=[StretchV51FocusDisplay]::Current()
        $Desktop.Text="$($d[0]) x $($d[1])   /   $($d[2]) Hz"
        $choice=$Modes.Text.Trim().ToLowerInvariant() -replace '\s',''
        $Modes.ItemsSource=@([StretchV51FocusDisplay]::Modes() | Sort-Object -Unique)
        $Modes.Text=$choice
        if(!$choice){$Hint.Text="Choose a resolution, then click Check profile.";$Hint.Foreground="#CED8EF";return $false}
        if($choice -notmatch '^([1-9][0-9]{2,3})x([1-9][0-9]{2,3})$'){Notice 'Pick a game resolution or type width x height without spaces.';return $false}
        $script:w=[int]$Matches[1]
        $script:h=[int]$Matches[2]
        if($w -lt 640 -or $h -lt 480 -or $w -gt $d[0] -or $h -gt $d[1] -or ($w -eq $d[0] -and $h -eq $d[1])){Notice 'Choose a smaller mode of at least 640x480.';return $false}
        if([StretchV51FocusDisplay]::Change($w,$h,$d[2],$d[3],$true) -ne 0){
            Notice "$choice unavailable at $($d[2]) Hz. See SRE help or choose another mode. Display unchanged."
            return $false
        }
        Notice "Profile passed. Windows supports $choice at $($d[2]) Hz."
        return $true
    } catch {Notice "Check failed. Use one healthy internal display. $_";return $false}
}
function Launch-Engine($options){
    $script:worker=Start-Process "$PSHOME\powershell.exe" -WindowStyle Hidden -PassThru -ArgumentList "-NoProfile -File `"$folder\Engine.ps1`" $options"
    $Hint.Foreground='#CED8EF'
    $Hint.Text='Starting display service. Check Activity for confirmation.'
}
$Check.Add_Click({[void](Validate-Profile)})
$Start.Add_Click({
    try {
        if((Running) -or !(Validate-Profile)){return}
        if(!$Consent.IsChecked){Notice 'Monitor access is required for this preview. Leave unchecked for diagnostics only.';return}
        $b=if($Bright.IsChecked){[int]$Light.Value}else{-1}
        Save-Options
        Launch-Engine "-AllowPanel -BaseW $($d[0]) -BaseH $($d[1]) -GameW $w -GameH $h -GameBrightness $b"
    }catch{Notice "Start failed. $_"}
})
$StopBtn.Add_Click({
    try {
        if(Running){
            $signal=[Threading.EventWaitHandle]::OpenExisting('Local\StretchPilotStop')
            [void]$signal.Set()
            $signal.Dispose()
            $Hint.Text='Stopping. Wait for recovery before closing.'
        }elseif(Test-Game){Notice 'Close the game before manual recovery.'}
        elseif(Test-Path $StateFile){Launch-Engine '-Restore'}
        else{Notice 'No saved session needs recovery.'}
    }catch{Notice 'Service is starting or finishing. Retry in a few seconds.'}
})
function Show-Recovery {
    $Recovery.Visibility='Visible'
    $view.UpdateLayout()
    $Recovery.BringIntoView()
}
$HelpBtn.Add_Click({Show-Recovery})
$Dismiss.Add_Click({$Recovery.Visibility='Collapsed'})
function Update-Options {
    $Start.IsEnabled=$Consent.IsChecked -and !(Running) -and !(Test-Path $StateFile)
    $Light.IsHitTestVisible=!(Running)
    $Light.Focusable=!(Running)
    $Level.Text=if($Bright.IsChecked){"$([int]$Light.Value)%"}else{'Off'}
}
$Bright.Add_Click({Update-Options})
$Light.Add_ValueChanged({Update-Options})
$Consent.Add_Click({Update-Options})
$Modes.AddHandler([Windows.Controls.Primitives.TextBoxBase]::TextChangedEvent,[Windows.Controls.TextChangedEventHandler]{
    $Hint.Foreground='#CED8EF'
    $Hint.Text='Click Check profile to verify the selected mode.'
})
Update-Options
$timer=New-Object Windows.Threading.DispatcherTimer
$timer.Interval=[TimeSpan]::FromSeconds(1)
$timer.Add_Tick({
    if($showSignal.WaitOne(0)){Show-Dashboard}
    $busy=Running
    foreach($control in $Save,$Check,$Consent,$Modes,$Bright){$control.IsEnabled=!$busy}
    $Status.Text=if($busy){'SERVICE ACTIVE'}elseif(Test-Path $StateFile){'RECOVERY PENDING'}else{'STANDBY'}
    $StopBtn.IsEnabled=$busy -or (Test-Path $StateFile)
    Update-Options
    try {
        $stamp=(Get-Item $LogFile).LastWriteTimeUtc
        if($stamp -ne $script:lastStamp){
            $lines=Get-Content $LogFile -Tail 80
            $Feed.Text=$lines -join [Environment]::NewLine
            $Feed.ScrollToEnd()
            $script:lastStamp=$stamp
            if($busy){$Hint.Text='Service running. Press Play in Riot Client. See Activity for session details.'}
            if($busy -and ($Feed.Text -split 'watcher started|Detected VALORANT')[-1] -match 'preflight failed'){$Hint.Foreground='#FFD698';$Hint.Text='Mode unavailable. Stop watching and open Recovery.'}
        }
    }catch{}
    $tray.Text="StretchPilot | $($Status.Text)"
    if(!$busy -and $null -ne $script:worker){
        $Hint.Text='Service stopped. Check Activity for errors or recovery details.'
        $script:worker=$null
    }
})
$view.Add_Closing({if(Running){$_.Cancel=$true;$Hint.Text='Click Stop and restore before closing, or minimize to keep watching.'}})
try {
    if($SmokeTest){
        $Modes.Text='1440x1080'
        $Light.Value=75
        Update-Options
        if($Start.IsEnabled -or $Level.Text -ne 'Off'){throw 'Invalid default controls'}
        $Bright.IsChecked=$true
        Update-Options
        if($Level.Text -ne '75%'){throw 'Brightness display failed'}
        Show-Recovery
        if($Recovery.Visibility -ne 'Visible'){throw 'Recovery panel failed'}
        return
    }
    if(Test-Path $settings){
        try {
            $pref=Get-Content -LiteralPath $settings -Raw | ConvertFrom-Json
            if($pref.mode -notmatch '^[0-9]{3,4}x[0-9]{3,4}$' -or $pref.brightness -isnot [bool] -or [int]$pref.level -notin (1..100)){throw 'invalid'}
            $Modes.Text=$pref.mode
            $Light.Value=[int]$pref.level
            $Bright.IsChecked=$pref.brightness
        } catch {Log 'Saved profile unreadable. Select settings again.'}
    } elseif(Test-Path $targetFile){$Modes.Text=Get-Content $targetFile -First 1}
    [void](Validate-Profile)
    Update-Options
    $timer.Start()
    $tray.Visible=$true
    $view.Show()
    [Windows.Threading.Dispatcher]::PushFrame($frame)
} finally {
    $timer.Stop()
    $tray.Visible=$false
    $tray.Dispose()
    $showSignal.Dispose()
    $guard.ReleaseMutex()
    $guard.Dispose()
}
