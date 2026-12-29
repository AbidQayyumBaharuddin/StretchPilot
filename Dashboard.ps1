#Requires -RunAsAdministrator
param([switch]$SmokeTest,[switch]$LoginLaunch)
Add-Type -AssemblyName PresentationFramework
$folder = $PSScriptRoot
. "$folder\Engine.ps1" -Inspect
$view = [Windows.Markup.XamlReader]::Parse([IO.File]::ReadAllText("$folder\View.xaml"))
$view.Add_SourceInitialized({
    try {
        $handle=([Windows.Interop.WindowInteropHelper]::new($view)).Handle
        [int]$dark=1
        [int]$colour=0x0B0B0B
        [void][PilotCaption]::DwmSetWindowAttribute($handle,20,[ref]$dark,4)
        [void][PilotCaption]::DwmSetWindowAttribute($handle,35,[ref]$colour,4)
    } catch { Log 'System title bar retained.' }
})
foreach ($n in 'RatioHint','Detailed','SystemAccent','CustomAccent','ColourCode','Pick','Measure','Result','Eco','Wide','Classic','SquareMode','Backup','BrowseBackup','AutoWatch','TrayBtn','Nav','TitleText','Status','Hint','Start','StopBtn','Check','Scroll','HomePanel','Desktop','Target','Edit','Consent','Latest','ProfilePage','Modes','Bright','Level','Light','Save','Back','ActivityPage','Warnings','Feed','Copy','Recovery','Dismiss','SettingsPage','MinTray','Login','HiddenStart','ApplyPrefs','AboutPage'){
    $controlRef=$view.FindName($n)
    if(!$controlRef){throw "Missing control $n"}
    Set-Variable -Name $n -Value $controlRef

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
$iconPath=Join-Path $folder 'Pilot.ico'
$tray.Icon=[Drawing.Icon]::new($iconPath,32,32)
$view.Icon=[Windows.Media.Imaging.BitmapFrame]::Create([uri]$iconPath)
$uiFile=Join-Path $Root 'window.json'
$link=Join-Path ([Environment]::GetFolderPath('Startup')) 'StretchPilot.lnk'
$exe=Join-Path $folder 'StretchPilot.exe'
$themePath=Join-Path $Root 'appearance.json'
$script:hex='#FFC56A'
$script:systemTheme=$true
if(!$SmokeTest -and (Test-Path $themePath)){
    try {
        $theme=Get-Content -LiteralPath $themePath -Raw | ConvertFrom-Json
        if($theme.hex -match '^#[A-Fa-f0-9]{6}$'){$script:hex=$theme.hex}
        if($theme.windows -is [bool]){$script:systemTheme=$theme.windows}
        $Detailed.IsChecked=($theme.details -eq $true)
    }catch{}
}
function Save-Appearance {
    if($SmokeTest){return}
    try {
        @{windows=$script:systemTheme;hex=$script:hex;details=[bool]$Detailed.IsChecked}|ConvertTo-Json|Set-Content -LiteralPath $themePath -Encoding UTF8
    }catch{$Hint.Text='Appearance could not be saved.'}
}
function Set-Accent {
    $code=$script:hex
    if($script:systemTheme){
        try {
            $ui=[Windows.UI.ViewManagement.UISettings,Windows.UI.ViewManagement,ContentType=WindowsRuntime]::new()
            $ac=$ui.GetColorValue([Windows.UI.ViewManagement.UIColorType,Windows.UI.ViewManagement,ContentType=WindowsRuntime]::Accent)
        } catch {$ac=[Windows.SystemParameters]::WindowGlassColor}
        $code='#{0:X2}{1:X2}{2:X2}' -f $ac.R,$ac.G,$ac.B
    }
    if($ColourCode.Text -eq $code){return}
    $c=[Windows.Media.ColorConverter]::ConvertFromString($code)
    $lum=0.0
    foreach($pair in @(@($c.R,0.2126),@($c.G,0.7152),@($c.B,0.0722))){
        $ch=$pair[0]/255.0
        if($ch -le 0.04045){$ch=$ch/12.92}else{$ch=[math]::Pow(($ch+0.055)/1.055,2.4)}
        $lum+=$ch*$pair[1]
    }
    $brush=[Windows.Media.SolidColorBrush]::new($c)
    $brush.Freeze()
    $view.Resources['Accent']=$brush
    $view.Resources['Ink']=if($lum -gt 0.179){[Windows.Media.Brushes]::Black}else{[Windows.Media.Brushes]::White}
    $view.Resources['LabelAccent']=if($lum -gt 0.34){$brush}else{[Windows.Media.Brushes]::WhiteSmoke}
    $ColourCode.Text=$code
}
$SystemAccent.IsChecked=$script:systemTheme
$CustomAccent.IsChecked=!$script:systemTheme
Set-Accent
$SystemAccent.Add_Click({$script:systemTheme=$true;Set-Accent;Save-Appearance})
$CustomAccent.Add_Click({$script:systemTheme=$false;Set-Accent;Save-Appearance})
$view.Add_Activated({if($script:systemTheme){Set-Accent}})
$Pick.Add_Click({
    $dialog=[Windows.Forms.ColorDialog]::new()
    try {
        $dialog.FullOpen=$true
        $dialog.Color=[Drawing.ColorTranslator]::FromHtml($script:hex)
        if($dialog.ShowDialog() -eq [Windows.Forms.DialogResult]::OK){
            $script:hex='#{0:X2}{1:X2}{2:X2}' -f $dialog.Color.R,$dialog.Color.G,$dialog.Color.B
            $script:systemTheme=$false
            $CustomAccent.IsChecked=$true
            Set-Accent
            Save-Appearance
        }
    }finally{$dialog.Dispose()}
})
$pages=@($HomePanel,$ProfilePage,$ActivityPage,$Recovery,$SettingsPage,$AboutPage)
function Switch-Page {
    for($i=0;$i -lt $pages.Count;$i++){
        $pages[$i].Visibility=if($i -eq $Nav.SelectedIndex){'Visible'}else{'Collapsed'}
    }
    $Scroll.Visibility=if($Nav.SelectedIndex -eq 2){'Collapsed'}else{'Visible'}
    $TitleText.Text=@('Your game display','Game profile','Activity log','Display recovery','Startup and tray','About StretchPilot')[$Nav.SelectedIndex]
    if($Nav.SelectedIndex -eq 2 -and $script:raw){Render-Activity}
    $Scroll.ScrollToTop()
}
$Nav.Add_SelectionChanged({Switch-Page})
$Nav.SelectedIndex=0
Switch-Page
function Find-Ratio($items,[int]$x,[int]$y){
    $best=0
    $result=''
    foreach($mode in $items){
        if($mode -match '^([0-9]+)x([0-9]+)$'){
            $mw=[int]$Matches[1]; $mh=[int]$Matches[2]
            if($mw -ge 640 -and $mh -ge 480 -and $mw*$y -eq $mh*$x -and $mw -gt $best){
                $best=$mw
                $result=$mode
            }
        }
    }
    return $result
}
function Choose-Ratio($x,$y){
    if(Running){return}
    if(!$script:d){Notice 'Check profile first.';return}
    $nativeMode="$($script:d[0])x$($script:d[1])"
    $choice=Find-Ratio ($Modes.ItemsSource -ne $nativeMode) $x $y
    if(!$choice){Notice "No smaller $x : $y mode listed. Check profile or choose Custom.";return}
    $Modes.Text=$choice
    Update-Options
    [void](Validate-Profile)
}
$Wide.Add_Click({Choose-Ratio 16 9})
$Classic.Add_Click({Choose-Ratio 3 2})
$SquareMode.Add_Click({Choose-Ratio 29 20})
$Edit.Add_Click({$Nav.SelectedIndex=1})
$Back.Add_Click({$Nav.SelectedIndex=0})
$Dismiss.Add_Click({$Nav.SelectedIndex=0})
$script:raw=''
$script:sampleClock=$null
function Simple-Event([string]$message){
    switch -Regex ($message){
        'preflight failed|unavailable at' {return 'This resolution is unavailable. Open Recovery to check it.'}
        'Recovery incomplete' {return 'The display still needs attention. Close the game and select Stop and restore.'}
        'Session skipped|aborted' {return 'The game profile stopped. Check Detailed for the reason.'}
        'Display mismatch' {return 'The resolution changed. Checking whether it returns.'}
        'watcher started|Ready for the next' {return 'Ready. Press Play in Riot Client.'}
        '^Detected ' {return 'VALORANT opened.'}
        'Brightness verified: (\d+)' {return "Brightness is now $($Matches[1])%."}
        'Stretch verified.*: (\d+)x(\d+)x(\d+)' {return "Display set to $($Matches[1]) x $($Matches[2]) at $($Matches[3]) Hz."}
        'Game unfocused' {return 'Switched to the desktop. Your game profile is still active.'}
        'Target mode verified' {return 'Game resolution restored.'}
        'Game closed' {return 'Game closed. Restoring your desktop.'}
        'Recovery complete' {return 'Your desktop settings are restored.'}
        'Below 1.45' {return 'This resolution may be too narrow for VALORANT.'}
        'Profile passed' {return 'Windows supports the selected resolution.'}
        'stop requested' {return 'Monitoring is stopping.'}
        'error|failed|unavailable|pending|unsupported|incomplete' {return 'Something needs attention. Turn on Detailed for the full message.'}
        'startup grace:|startup recovery|Late startup' {return 'Adjusting the display while the game loads.'}
        'driver version changed' {return 'Graphics driver changed. Check your profile.'}
        default {return ''}
    }
}
function Render-Activity {
    $Feed.Document.Blocks.Clear()
    foreach($line in ($script:raw -split '\r?\n')){
        if(!$line){continue}
        $bad=$line -match 'error|aborted|failed|unavailable|mismatch|incomplete|pending|unsupported|Below 1.45'
        if($Warnings.IsChecked -and !$bad){continue}
        $row=[Windows.Documents.Paragraph]::new()
        $message=$line
        if($line -match '^\d{4}-\d\d-\d\d (\d\d:\d\d:\d\d)\.\d+\s+(.*)$'){
            $message=$Matches[2]
            $timeRun=[Windows.Documents.Run]::new($Matches[1]+'   ')
            $timeRun.Foreground='#999999'
            $row.Inlines.Add($timeRun)
        }
        if(!$Detailed.IsChecked){
            $message=Simple-Event $message
            if(!$message){continue}
        }else{$row.Inlines.Clear();$message=$line}
        $row.Inlines.Add([Windows.Documents.Run]::new($message))
        $row.Margin='6,3,6,3'
        if($bad){$row.Foreground='#FFAA8F'}
        elseif($line -match 'verified|Recovery complete|Profile passed'){$row.Foreground='#67DEC3'}
        $Feed.Document.Blocks.Add($row)
    }
    if(!$Feed.Document.Blocks.Count){
        $Feed.Document.Blocks.Add([Windows.Documents.Paragraph]::new([Windows.Documents.Run]::new('No matching events.')))
    }
    $Feed.ScrollToEnd()
}
$Detailed.Add_Click({Save-Appearance;Render-Activity;$Latest.Text='';$script:lastStamp=$null})
$Warnings.Add_Click({Render-Activity})
$backupDir=Join-Path $Root 'SRE'
$Backup.Add_Click({
    try {
        $dialog=New-Object Microsoft.Win32.OpenFileDialog
        $dialog.Filter='SRE export (*.txt)|*.txt'
        if($dialog.ShowDialog($view) -ne $true){return}
        $file=Get-Item -LiteralPath $dialog.FileName
        if($file.Extension -ne '.txt' -or !$file.Length -or $file.Length -gt 1MB){throw 'Select a nonempty SRE text export under 1 MiB.'}
        [void][IO.Directory]::CreateDirectory($backupDir)
        $dest=Join-Path $backupDir ("SRE-{0:yyyyMMdd-HHmmss-fff}.txt" -f (Get-Date))
        [IO.File]::Copy($file.FullName,$dest,$false)
        if((Get-FileHash -LiteralPath $dest).Hash -ne (Get-FileHash -LiteralPath $file.FullName).Hash){throw 'Backup verification failed.'}
        Notice 'Export copied and verified. Use Show backup to find it for manual import in SRE.'
    }catch{Notice "Backup failed. $_"}
})
$BrowseBackup.Add_Click({
    if(Test-Path $backupDir){Start-Process "$env:WINDIR\explorer.exe" -ArgumentList ('"'+$backupDir+'"')}
    else{Notice 'Back up a text export from SRE first.'}
})
function Profile-Key {
    $driver=@(Get-CimInstance Win32_VideoController | Where-Object {$_.CurrentHorizontalResolution} | ForEach-Object {$_.DriverVersion})
    if($driver.Count -ne 1 -or !$driver[0] -or !$script:panelKey){throw 'Cannot identify one display driver.'}
    $value=@($folder,$script:panelKey,$driver[0],($d -join ','),$w,$h,$Bright.IsChecked,[int]$Light.Value) -join '|'
    $hash=[Security.Cryptography.SHA256]::Create()
    try {return [Convert]::ToBase64String($hash.ComputeHash([Text.Encoding]::UTF8.GetBytes($value)))} finally {$hash.Dispose()}
}
$script:approved=''
$script:lightMode=$true
$script:useTray=$false
$script:hideLogin=$false
if(!$SmokeTest){
    if((Test-Path $LogFile) -and (Get-Item $LogFile).Length -ge 1MB){
        try {Move-Item -LiteralPath $LogFile -Destination "$LogFile.old" -Force}catch{}
    }
    try {
        if(Test-Path $uiFile){
            $prefs=Get-Content $uiFile -Raw | ConvertFrom-Json
            if($prefs.eco -is [bool]){$script:lightMode=$prefs.eco}
            if($prefs.approved -is [string]){$script:approved=$prefs.approved}
            $script:useTray=($prefs.tray -eq $true)
            $script:hideLogin=($prefs.hidden -eq $true)
        }
    }catch{Log 'Window preferences unreadable.'}
    $Login.IsChecked=Test-Path $link
}
$Eco.IsChecked=$script:lightMode
$MinTray.IsChecked=$script:useTray
$HiddenStart.IsChecked=$script:hideLogin
$AutoWatch.IsChecked=[bool]$script:approved
$ApplyPrefs.Add_Click({
    try {
        $approval=''
        if($AutoWatch.IsChecked){
            if(Running){Notice 'Stop watching before changing automatic permissions.';return}
            if(!(Validate-Profile)){return}
            if([Windows.MessageBox]::Show($view,'Allow automatic watching on future launches? During play this can disable your monitor device and change resolution and brightness.','Remember this profile','YesNo','Warning','No') -ne 'Yes'){return}
            $approval=Profile-Key
            Save-Options
        }
        $shell=New-Object -ComObject WScript.Shell
        $shortcut=$shell.CreateShortcut($link)
        if((Test-Path $link) -and ($shortcut.Description -ne 'StretchPilot dashboard startup')){throw 'Existing shortcut belongs to another installation.'}
        if($Login.IsChecked){
            if(!(Test-Path $exe)){throw 'Build the launcher first or use the Windows artifact.'}
            $shortcut.TargetPath=$exe
            $shortcut.Description='StretchPilot dashboard startup'
            $shortcut.Arguments='--login'
            $shortcut.WorkingDirectory=$folder
            $shortcut.Save()
        }elseif(Test-Path $link){Remove-Item -LiteralPath $link}
        $script:useTray=[bool]$MinTray.IsChecked
        $script:hideLogin=[bool]$HiddenStart.IsChecked
        $script:lightMode=[bool]$Eco.IsChecked
        @{eco=$script:lightMode;tray=$script:useTray;hidden=$script:hideLogin;approved=$approval}|ConvertTo-Json|Set-Content -LiteralPath $uiFile -Encoding UTF8
        $script:approved=$approval
        $Hint.Text='Window settings saved.'
        $Hint.Foreground='#67DEC3'
    }catch{Notice "Settings failed. $_"}
})
$tray.Text='StretchPilot | Click to open'
function Show-Dashboard {
    $view.Show()
    $view.WindowState='Normal'
    [void]$view.Activate()
}
$tray.Add_MouseClick({if($_.Button -eq 'Left'){Show-Dashboard}})
$menu=New-Object Windows.Forms.ContextMenuStrip
$openItem=$menu.Items.Add('Open StretchPilot')
$openItem.Add_Click({Show-Dashboard})
$restoreItem=$menu.Items.Add('Stop and restore')
$restoreItem.Add_Click({Show-Dashboard; if($StopBtn.IsEnabled){$StopBtn.RaiseEvent([Windows.RoutedEventArgs]::new([Windows.Controls.Button]::ClickEvent))}})
$quitItem=$menu.Items.Add('Exit')
$quitItem.Add_Click({Show-Dashboard;$view.Close()})
$tray.ContextMenuStrip=$menu
$view.Add_StateChanged({if($script:useTray -and $view.WindowState -eq 'Minimized'){Hide-Dashboard}})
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
    try {if(!(Running) -and (Validate-Profile)){Save-Options;$Hint.Text='Profile saved locally. Review auto-watch in Settings.'}}
    catch {Notice 'Could not save the profile. Check local folder access.'}
})
$Copy.Add_Click({
    try {
        $summary=@('StretchPilot alpha 5.1','Recent activity (no raw logs)')
        foreach($test in 'preflight failed','Stretch verified','Game unfocused','Recovery complete','Recovery incomplete','Session skipped/aborted'){
            $count=@($script:raw -split "\n" | Where-Object {$_ -match $test}).Count
            $summary+="$test = $count"
        }
        [Windows.Clipboard]::SetText(($summary -join [Environment]::NewLine))
        $Hint.Text='Copied event counts from the last 80 entries. Review before sharing.'
    } catch {$Hint.Text='Clipboard unavailable. Try again.'}
})
function Running { return ($null -ne $script:worker -and !$script:worker.HasExited) }
function Notice([string]$message){
    $Hint.Text=$message
    if ($message -like 'Profile passed*') { $Hint.Foreground='#67DEC3' }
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
        $script:panelKey=$MonitorId
        $script:d=[StretchV51FocusDisplay]::Current()
        $Desktop.Text="$($d[0]) x $($d[1])   /   $($d[2]) Hz"
        $choice=$Modes.Text.Trim().ToLowerInvariant() -replace '\s',''
        $Modes.ItemsSource=@([StretchV51FocusDisplay]::Modes() | Sort-Object -Unique)
        $Modes.Text=$choice
        if(!$choice){$Hint.Text="Choose a resolution, then click Check profile.";$Hint.Foreground="#CCCCCC";return $false}
        if($choice -notmatch '^([1-9][0-9]{2,3})x([1-9][0-9]{2,3})$'){Notice 'Pick a game resolution or type width x height without spaces.';return $false}
        $script:w=[int]$Matches[1]
        $script:h=[int]$Matches[2]
        if($w -lt 640 -or $h -lt 480 -or $w -gt $d[0] -or $h -gt $d[1] -or ($w -eq $d[0] -and $h -eq $d[1])){Notice 'Choose a smaller mode of at least 640x480.';return $false}
        if([StretchV51FocusDisplay]::Change($w,$h,$d[2],$d[3],$true) -ne 0){
            Notice "$choice unavailable at $($d[2]) Hz. See Recovery or choose another mode. Display unchanged."
            return $false
        }
        if($w*20 -lt $h*29){Notice 'Below 1.45:1. Windows accepts this mode, but VALORANT may reset it.';return $true}
        Notice "Profile passed. Windows supports $choice at $($d[2]) Hz."
        return $true
    } catch {Notice "Check failed. Use one healthy internal display. $_";return $false}
}
function Launch-Engine($options){
    $script:worker=Start-Process "$PSHOME\powershell.exe" -WindowStyle Hidden -PassThru -ArgumentList "-NoProfile -File `"$folder\Engine.ps1`" $options"
    $Hint.Foreground='#CCCCCC'
    foreach($item in $Wide,$Classic,$SquareMode,$Consent,$Modes,$Save,$Check,$Bright,$Start){$item.IsEnabled=$false}
    $StopBtn.IsEnabled=$true
    $Hint.Text='Starting display service. Check Activity for confirmation.'
}
$Check.Add_Click({[void](Validate-Profile)})
$Start.Add_Click({
    try {
        if((Running) -or !(Validate-Profile)){return}
        if(!$Consent.IsChecked){Notice 'Monitor access is required for this preview. Leave unchecked for diagnostics only.';return}
        $b=if($Bright.IsChecked){[int]$Light.Value}else{-1}
        Save-Options
        $detect=if($script:lightMode){'-EventOnly'}else{''}
        Launch-Engine "$detect -AllowPanel -BaseW $($d[0]) -BaseH $($d[1]) -GameW $w -GameH $h -GameBrightness $b"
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
function Read-Resources {
    $self=[Diagnostics.Process]::GetCurrentProcess()
    try {
        $cpu=$self.TotalProcessorTime.TotalSeconds
        $bytes=$self.PrivateMemorySize64
        $idKey=0
        if(Running){
            $worker.Refresh()
            $cpu+=$worker.TotalProcessorTime.TotalSeconds
            $bytes+=$worker.PrivateMemorySize64
            $idKey=$worker.Id
        }
        return @{seconds=$cpu;memory=$bytes;workerId=$idKey}
    } finally {$self.Dispose()}
}
$Measure.Add_Click({
    try {
        $script:baseline=Read-Resources
        $script:sampleClock=[Diagnostics.Stopwatch]::StartNew()
        $Measure.IsEnabled=$false
        $Result.Text='Sampling... You can minimize now.'
    } catch {$Result.Text='Close or start the watcher, then retry.'}
})
function Complete-Sample {
    try {
        $end=Read-Resources
        if($end.workerId -ne $script:baseline.workerId){throw 'Worker changed'}
        $percent=100*($end.seconds-$script:baseline.seconds)/$script:sampleClock.Elapsed.TotalSeconds/[Environment]::ProcessorCount
        $Result.Text=('Avg CPU {0:N2}%   /   Private memory now {1:N1} MiB' -f $percent,($end.memory/1MB))
    } catch {$Result.Text='Session changed. Try again.'}
    finally {$script:sampleClock=$null;$Measure.IsEnabled=$true}
}
function Show-Recovery {$Nav.SelectedIndex=3}
function Update-RatioHint {
    $RatioHint.Visibility='Collapsed'
    if($Modes.Text -match '^\s*(\d{3,4})\s*x\s*(\d{3,4})\s*$' -and ([int]$Matches[1]*20 -lt [int]$Matches[2]*29)){
        $RatioHint.Text='Below 1.45:1. VALORANT may reset this resolution. Try a wider mode.'
        $RatioHint.Visibility='Visible'
    }
}
function Update-Options {
    Update-RatioHint
    $Target.Text=if($Modes.Text){"Game profile   /   $($Modes.Text)"}else{'Select a game resolution in Profile'}
    $Start.IsEnabled=$Consent.IsChecked -and !(Running) -and ![IO.File]::Exists($StateFile)
    $Light.IsHitTestVisible=!(Running)
    $Light.Focusable=!(Running)
    $Level.Text=if($Bright.IsChecked){"$([int]$Light.Value)%"}else{'Off'}
}
$Bright.Add_Click({Update-Options})
$Light.Add_ValueChanged({Update-Options})
$Consent.Add_Click({Update-Options})
$Modes.AddHandler([Windows.Controls.Primitives.TextBoxBase]::TextChangedEvent,[Windows.Controls.TextChangedEventHandler]{
    $Hint.Foreground='#CCCCCC'
    $Hint.Text='Click Check profile to verify the selected mode.'
    Update-RatioHint
})
Update-Options
$timer=New-Object Windows.Threading.DispatcherTimer
$timer.Interval=[TimeSpan]::FromSeconds(1)
$timer.Add_Tick({
    if($script:sampleClock -and $script:sampleClock.Elapsed.TotalSeconds -ge 30){Complete-Sample}
    if($showSignal.WaitOne(0)){Show-Dashboard}
    $busy=Running
    if(!$view.IsVisible -or $view.WindowState -eq 'Minimized'){
        if($busy -or $null -eq $script:worker){return}
    }
    foreach($control in $Wide,$Classic,$SquareMode,$Save,$Check,$Consent,$Modes,$Bright){$control.IsEnabled=!$busy}
    $Status.Text=if($busy){'SERVICE ACTIVE'}elseif(Test-Path $StateFile){'RECOVERY PENDING'}else{'STANDBY'}
    $StopBtn.IsEnabled=$busy -or (Test-Path $StateFile)
    Update-Options
    try {
        $stamp=[IO.File]::GetLastWriteTimeUtc($LogFile)
        if($stamp -ne $script:lastStamp -and [IO.File]::Exists($LogFile)){
            $lines=Get-Content $LogFile -Tail 80
            $script:raw=$lines -join [Environment]::NewLine
            if($Nav.SelectedIndex -eq 2){Render-Activity}
            $lastMessage=($lines | Select-Object -Last 1) -replace '^.{25}',''
            if($Detailed.IsChecked){$Latest.Text=$lastMessage}
            else{$simple=Simple-Event $lastMessage;if($simple){$Latest.Text=$simple}}
            $script:lastStamp=$stamp
            if($busy){$Hint.Text='Service running. Press Play in Riot Client. See Activity for session details.'}
            if($busy -and ($script:raw -split 'watcher started|Detected VALORANT')[-1] -match 'preflight failed'){$Hint.Foreground='#FFD698';$Hint.Text='Mode unavailable. Stop watching and open Recovery.'}
        }
    }catch{}
    if($tray.Text -ne "StretchPilot | $($Status.Text)"){$tray.Text="StretchPilot | $($Status.Text)"}
    if(!$busy -and $null -ne $script:worker){
        if(!$view.IsVisible){Show-Dashboard}
        $Hint.Text='Service stopped. Check Activity for errors or recovery details.'
        $script:worker=$null
    }
})
$view.Add_Closing({if(Running){$_.Cancel=$true;$Hint.Text='Click Stop and restore before closing, or minimize to keep watching.'}})
try {
    if($SmokeTest){
        if((Read-Resources).memory -le 0){throw 'Resource counters unavailable'}
        $samples=@('2320x1600','1920x1280','1440x1080','1920x1080')
        if((Find-Ratio $samples 3 2) -ne '1920x1280'){throw '3:2 preset failed'}
        if((Find-Ratio $samples 29 20) -ne '2320x1600'){throw '1.45 preset failed'}
        if((Find-Ratio $samples 16 9) -ne '1920x1080'){throw '16:9 preset failed'}
        if(Find-Ratio $samples 21 9){throw 'Unsupported preset selected'}
        if(!(Test-LateRetry $false $false $false 55 3 3)){throw 'Late reset missed'}
        if(Test-LateRetry $false $true $false 60 3 3){throw 'Repeat retry allowed'}
        if(Test-LateRetry $false $false $false 91 3 3){throw 'Retry after deadline'}
        if(Test-LateRetry $true $false $false 55 3 3){throw 'Focus break retry'}
        if(Test-LateRetry $false $false $false 55 1 3){throw 'Transient mismatch retry'}
        if(Test-LateRetry $false $false $true 15 3 3){throw 'Premature retry'}
        $Modes.Text='1440x1080'
        $Light.Value=75
        Update-Options
        if($Start.IsEnabled -or $Level.Text -ne 'Off'){throw 'Invalid default controls'}
        $Bright.IsChecked=$true
        Update-Options
        if($Level.Text -ne '75%'){throw 'Brightness display failed'}
        foreach($index in 0..5){
            $Nav.SelectedIndex=$index
            if(($index -eq 2) -ne ($Scroll.Visibility -eq "Collapsed")){throw "Activity scroll isolation failed"}
            if($pages[$index].Visibility -ne 'Visible'){throw 'Navigation failed'}
        }
        if($RatioHint.Visibility -ne 'Visible'){throw 'Narrow ratio warning missing'}
        $Modes.Text='2320x1600'
        Update-RatioHint
        if($RatioHint.Visibility -ne 'Collapsed'){throw 'Ratio boundary failed'}
        $script:raw="Profile passed`npreflight failed"
        Render-Activity
        if($Feed.Document.Blocks.Count -ne 2){throw 'Activity rendering failed'}
        $Detailed.IsChecked=$true
        $script:raw="Timing: display preflight 40 ms"
        Render-Activity
        if(!$Feed.Document.Blocks.FirstBlock.Inlines.FirstInline.Text.StartsWith('Timing:')){throw 'Detailed view failed'}
        if((Simple-Event 'Brightness verified: 100') -ne 'Brightness is now 100%.'){throw 'Simple activity failed'}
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
    $passed=Validate-Profile
    try {
        $driverFile=Join-Path $Root 'driver-state.txt'
        $drivers=@(Get-CimInstance Win32_VideoController | Where-Object {$_.CurrentHorizontalResolution} | ForEach-Object {$_.DriverVersion} | Sort-Object)
        if($drivers.Count){
            $version=$drivers -join ','
            if((Test-Path $driverFile) -and (Get-Content $driverFile -First 1) -ne $version){
                Log 'Display driver version changed. Check the saved profile and review Recovery if missing.'
                if(!$passed){$Nav.SelectedIndex=3}
            }
            Set-Content -LiteralPath $driverFile -Value $version
        }
    }catch{Log 'Display driver comparison unavailable.'}
    Update-Options
    $review=$false
    if($script:approved){
        try {
            if(!$passed -or (Profile-Key) -cne $script:approved){throw 'Review display or profile changes in Settings.'}
            $Consent.IsChecked=$true
            Update-Options
            $Start.RaiseEvent([Windows.RoutedEventArgs]::new([Windows.Controls.Button]::ClickEvent))
            if(!(Running)){throw 'Watcher did not start.'}
        }catch{$review=$true;$Consent.IsChecked=$false;Notice "Auto-watch paused. $_"}
    }
    $timer.Start()
    $tray.Visible=$true
    if($review -or !$passed -or !$LoginLaunch -or !$script:hideLogin -or (Test-Path $StateFile)){$view.Show()}
    [Windows.Threading.Dispatcher]::PushFrame($frame)
} finally {
    $timer.Stop()
    $tray.Visible=$false
    $menu.Dispose()
    $tray.Dispose()
    $showSignal.Dispose()
    $guard.ReleaseMutex()
    $guard.Dispose()
}
