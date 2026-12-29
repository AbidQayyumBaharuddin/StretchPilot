#Requires -RunAsAdministrator
Add-Type -AssemblyName PresentationFramework
$folder = $PSScriptRoot
. "$folder\Engine.ps1" -Inspect
$view = [Windows.Markup.XamlReader]::Parse([IO.File]::ReadAllText("$folder\View.xaml"))
foreach ($n in 'Status','Desktop','Modes','Bright','Level','Light','Consent','Start','Check','StopBtn','HelpBtn','Hint','Feed'){
    Set-Variable -Name $n -Value $view.FindName($n)
}
$profile = Join-Path $Root 'target.txt'
$worker = $null
function Running { return ($null -ne $script:worker -and !$script:worker.HasExited) }
function Notice([string]$message){ $Hint.Text=$message; Log $message }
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
        $choice=$Modes.Text.Trim()
        $Modes.ItemsSource=@([StretchV51FocusDisplay]::Modes() | Sort-Object -Unique)
        $Modes.Text=$choice
        if($choice -notmatch '^([1-9][0-9]{2,3})x([1-9][0-9]{2,3})$'){Notice 'Pick a game resolution or type width x height without spaces.';return $false}
        $script:w=[int]$Matches[1]
        $script:h=[int]$Matches[2]
        if($w -lt 640 -or $h -lt 480 -or $w -gt $d[0] -or $h -gt $d[1] -or ($w -eq $d[0] -and $h -eq $d[1])){Notice 'Choose a smaller mode of at least 640x480.';return $false}
        if([StretchV51FocusDisplay]::Change($w,$h,$d[2],$d[3],$true) -ne 0){
            Notice "$choice unavailable at $($d[2]) Hz. See SRE help or choose another mode. Display unchanged."
            return $false
        }
        Notice "Windows accepts $choice. Confirm monitor access before starting."
        return $true
    } catch {Notice "Check failed. Use one healthy internal display. $_";return $false}
}
function Launch-Engine($options){
    $script:worker=Start-Process "$PSHOME\powershell.exe" -WindowStyle Hidden -PassThru -ArgumentList "-NoProfile -File `"$folder\Engine.ps1`" $options"
    $Hint.Text='Starting display service. Check Activity for confirmation.'
}
$Check.Add_Click({[void](Validate-Profile)})
$Start.Add_Click({
    try {
        if((Running) -or !(Validate-Profile)){return}
        if(!$Consent.IsChecked){Notice 'Monitor access is required for this preview. Leave unchecked for diagnostics only.';return}
        $b=if($Bright.IsChecked){[int]$Light.Value}else{-1}
        Set-Content $profile "${w}x$h"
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
$HelpBtn.Add_Click({
    [void][Windows.MessageBox]::Show($view,"Close the game and stop watching. Open Scaled Resolution Editor. Select the GPU driving the panel. Import your saved list for that GPU or add $($Modes.Text) if missing. Save with OK and restart Windows. Keep the desktop at its recommended resolution. Check the profile again before playing. If the entry already exists, check the refresh rate. Avoid resetting the entire list.",'Restore a missing mode')
})
$timer=New-Object Windows.Threading.DispatcherTimer
$timer.Interval=[TimeSpan]::FromSeconds(1)
$timer.Add_Tick({
    $busy=Running
    foreach($control in $Start,$Check,$Consent,$Modes,$Bright,$Light){$control.IsEnabled=!$busy}
    $Status.Text=if($busy){'SERVICE ACTIVE'}elseif(Test-Path $StateFile){'RECOVERY PENDING'}else{'STANDBY'}
    $Level.Text="$([int]$Light.Value)%"
    try {
        $stamp=(Get-Item $LogFile).LastWriteTimeUtc
        if($stamp -ne $script:lastStamp){
            $lines=Get-Content $LogFile -Tail 80
            $Feed.Text=$lines -join [Environment]::NewLine
            $Feed.ScrollToEnd()
            $script:lastStamp=$stamp
            if($busy){$Hint.Text='Service running. Press Play in Riot Client. See Activity for session details.'}
            if(($Feed.Text -split 'Detected VALORANT')[-1] -match 'preflight failed'){$Hint.Text='Mode unavailable. Stop watching and open SRE help.'}
        }
    }catch{}
    if(!$busy -and $null -ne $script:worker){
        $Hint.Text='Service stopped. Check Activity for errors or recovery details.'
        $script:worker=$null
    }
})
$view.Add_Closing({if(Running){$_.Cancel=$true;$Hint.Text='Click Stop and restore before closing, or minimize to keep watching.'}})
if(Test-Path $profile){$Modes.Text=Get-Content $profile -First 1}
[void](Validate-Profile)
$timer.Start()
[void]$view.ShowDialog()
$timer.Stop()
