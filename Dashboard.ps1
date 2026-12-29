#Requires -RunAsAdministrator
param([switch]$SmokeTest,[switch]$LoginLaunch,[switch]$Reopen)
# Load OS modules from the system PowerShell installation in this process only.
$env:PSModulePath=Join-Path $PSHOME 'Modules'
Add-Type -AssemblyName PresentationFramework
$folder = $PSScriptRoot
. "$folder\Engine.ps1" -Inspect
if(!$SmokeTest){[void][PilotCaption]::SetCurrentProcessExplicitAppUserModelID('StretchPilot.Desktop')}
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
foreach ($n in 'IncludeGame','GroupInfo','SwitchPanel','DeviceInfo','ProbeScreen','UseMatch','Credit','Games','Scan','Rates','RateInfo','LaptopOptions','Other','ExeBox','Palette','Swatches','ToneRed','ToneGreen','ToneBlue','HexBox','PreviewChip','UseColour','RatioHint','Detailed','SystemAccent','CustomAccent','ColourCode','Pick','Measure','Result','Eco','Wide','Classic','SquareMode','OpenEditor','NewMode','ModeResult','SmallMode','ThreeTwo','AddMode','UndoMode','AutoWatch','TrayBtn','Nav','TitleText','Status','Hint','Start','StopBtn','Check','Scroll','HomePanel','Desktop','Target','Edit','Consent','Latest','ProfilePage','Modes','Bright','Level','Light','Save','Back','ActivityPage','Warnings','Feed','Copy','Recovery','Dismiss','SettingsPage','MinTray','Login','HiddenStart','ApplyPrefs','AboutPage'){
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
function Set-Chip([string]$code){
    $script:syncColour=$true
    try {
        $rgb=[Windows.Media.ColorConverter]::ConvertFromString($code)
        $ToneRed.Value=$rgb.R
        $ToneGreen.Value=$rgb.G
        $ToneBlue.Value=$rgb.B
        $HexBox.Text=$code
        $PreviewChip.Background=[Windows.Media.SolidColorBrush]::new($rgb)
    }finally{$script:syncColour=$false}
}
foreach($tone in $ToneRed,$ToneGreen,$ToneBlue){
    $tone.Add_ValueChanged({
        if(!$script:syncColour){Set-Chip ('#{0:X2}{1:X2}{2:X2}' -f [int]$ToneRed.Value,[int]$ToneGreen.Value,[int]$ToneBlue.Value)}
    })
}
$HexBox.Add_TextChanged({
    $UseColour.IsEnabled=$HexBox.Text -match '^#[0-9a-f]{6}$'
    if(!$script:syncColour -and $UseColour.IsEnabled){Set-Chip $HexBox.Text}
})
foreach($swatch in '#FFBC09','#FF865A','#FA6388','#BF91FF','#7D98FF','#5AD8EB','#60DCAB','#E5E5E5'){
    $dot=[Windows.Controls.Button]::new()
    $dot.Width=36
    $dot.Height=34
    $dot.Padding=[Windows.Thickness]::new(0)
    $dot.Background=[Windows.Media.SolidColorBrush]::new([Windows.Media.ColorConverter]::ConvertFromString($swatch))
    $dot.ToolTip=$swatch
    $dot.Add_Click({Set-Chip $this.ToolTip})
    [void]$Swatches.Children.Add($dot)
}
$Pick.Add_Click({
    if($Palette.Visibility -eq 'Visible'){$Palette.Visibility='Collapsed'}
    else{Set-Chip $ColourCode.Text;$Palette.Visibility='Visible'}
})
$UseColour.Add_Click({
    if($HexBox.Text -match '^#[0-9a-f]{6}$'){
        $script:hex=$HexBox.Text.ToUpperInvariant()
        $script:systemTheme=$false
        $CustomAccent.IsChecked=$true
        Set-Accent
        Save-Appearance
        $Palette.Visibility='Collapsed'
    }
})
$Credit.Add_Click({try{Start-Process 'https://github.com/AbidQayyumBaharuddin'}catch{Notice 'Open github.com/AbidQayyumBaharuddin in your browser.'}})
$script:catalog=@{}
function Register-Game([string]$key) {
    if($key -eq 'VALORANT-Win64-Shipping'){$key='VALORANT'}
    if($key -notmatch '^[A-Za-z0-9_][A-Za-z0-9_.-]{0,79}\z' -or $key -match '\.exe$'){return}
    foreach($entry in $Games.Items){if($entry.Tag -eq $key){return $entry}}
    $entry=[Windows.Controls.ListBoxItem]::new()
    $entry.Tag=$key
    $entry.ToolTip=$key+'.exe'
    $caption=[Windows.Controls.TextBlock]::new()
    $caption.Text=switch($key){'cs2'{'Counter-Strike 2'} 'r5apex'{'Apex Legends'} 'FortniteClient-Win64-Shipping'{'Fortnite'} default{$key}}
    $caption.TextTrimming='CharacterEllipsis'
    $entry.Content=$caption
    [void]$Games.Items.Add($entry)
    return $entry
}
function Select-Game([string]$key){
    $entry=Register-Game $key
    if(!$entry){Notice 'Choose a game executable with a short name and no spaces.';return}
    $Games.SelectedItem=$entry
    $Games.ScrollIntoView($entry)
}
function Get-LaptopChoice([string]$game,$saved,[bool]$internal){
    if($game -ne 'VALORANT' -or !$internal){return $false}
    if($null -ne $saved -and $saved.laptop -is [bool]){return $saved.laptop}
    return $true
}
function Test-InternalScreen {
    try{
        $panel=Resolve-ActiveMonitor
        [void][StretchV51FocusDisplay]::VerifyDisplay($panel,$true)
        return $true
    }catch{return $false}
}
$script:internalScreen=$false
$Games.Add_SelectionChanged({
    if(!$Games.SelectedItem -or (Running)){return}
    $key=$Games.SelectedItem.Tag
    $ExeBox.Text=$key
    $saved=$script:catalog[$key]
    $IncludeGame.IsChecked=($saved -and $saved.extra -eq $true)
    $Consent.IsChecked=Get-LaptopChoice $key $saved $script:internalScreen
    $Modes.Text=if($saved){$saved.mode}else{''}
    $Light.Value=if($saved){$saved.level}else{100}
    $Bright.IsChecked=$saved -and $saved.brightness -and $key -eq 'VALORANT'
    Update-Options
    $Hint.Text='Save changes before switching games. Start monitors the selected game.'
})
$Other.Add_Click({
    $dialog=[Microsoft.Win32.OpenFileDialog]::new()
    $dialog.Filter='Game executable (*.exe)|*.exe'
    $dialog.Title='Choose the game itself, not the launcher'
    if($dialog.ShowDialog($view)){Select-Game ([IO.Path]::GetFileNameWithoutExtension($dialog.FileName))}
})
$Scan.Add_Click({
    if(Running){return}
    try {
        $found=@{}
        $roots=@{}
        foreach($disk in [IO.DriveInfo]::GetDrives()){
            if($disk.DriveType -ne 'Fixed' -or !$disk.IsReady){continue}
            $rootDir=$disk.RootDirectory.FullName
            foreach($sub in 'SteamLibrary','Steam','Program Files (x86)\Steam','Games\SteamLibrary'){
                $roots[(Join-Path $rootDir $sub)]=$true
            }
            foreach($sub in 'Riot Games','Games\Riot Games'){
                if([IO.File]::Exists((Join-Path $rootDir "$sub\VALORANT\live\VALORANT.exe"))){$found['VALORANT']=$true}
            }
        }
        $steam=(Get-ItemProperty 'HKCU:\Software\Valve\Steam' -ErrorAction SilentlyContinue).SteamPath
        if($steam -match '^[a-z]:[\\/]'){
            $roots[$steam]=$true
            $manifest=Join-Path $steam 'steamapps\libraryfolders.vdf'
            if([IO.File]::Exists($manifest)){
                foreach($row in (Get-Content -LiteralPath $manifest -TotalCount 2000)){
                    if($row -match '^\s*"path"\s+"([a-z]:[^"]+)"'){$roots[$Matches[1].Replace('\\','\')]=$true}
                }
            }
        }
        $known=@{
            'Counter-Strike Global Offensive\game\bin\win64\cs2.exe'='cs2'
            'Apex Legends\r5apex.exe'='r5apex'
            'Dota 2 beta\game\bin\win64\dota2.exe'='dota2'
            'PUBG\TslGame\Binaries\Win64\TslGame.exe'='TslGame'
            'ELDEN RING\Game\eldenring.exe'='eldenring'
            'Cyberpunk 2077\bin\x64\Cyberpunk2077.exe'='Cyberpunk2077'
            'Team Fortress 2\tf_win64.exe'='tf_win64'
        }
        foreach($base in $roots.Keys){
            foreach($rel in $known.Keys){
                if([IO.File]::Exists("$base\steamapps\common\$rel")){$found[$known[$rel]]=$true}
            }
        }
        $epic=Join-Path $env:ProgramData 'Epic\EpicGamesLauncher\Data\Manifests'
        foreach($meta in (Get-ChildItem -LiteralPath $epic -Filter '*.item' -File -ErrorAction SilentlyContinue | Select-Object -First 200)){
            try{
                $data=Get-Content -LiteralPath $meta.FullName -Raw -Encoding UTF8 | ConvertFrom-Json
                if($data.InstallLocation -notmatch '^[a-z]:[\\/]' -or $data.LaunchExecutable -notmatch '\.exe$'){continue}
                $file=Join-Path $data.InstallLocation $data.LaunchExecutable
                if([IO.File]::Exists($file)){$found[[IO.Path]::GetFileNameWithoutExtension($file)]=$true}
            }catch{continue}
        }
        $count=0
        foreach($key in ($found.Keys | Sort-Object)){if((Register-Game $key)){$count++}}
        $Hint.Text="Detected $count games. VALORANT and CS2 are presets. Use + Add for missing games."
    }catch{$Hint.Text='Scan incomplete. Use + Add to select the game.'}
})
function Rank-Sizes($sizes,$desktop,[string]$choice) {
    $aspect=1.45
    $area=$desktop[0]*$desktop[1]
    if($choice -match '^([1-9][0-9]{2,3})x([1-9][0-9]{2,3})$'){
        $aspect=[int]$Matches[1]/[double]$Matches[2]
        $area=[int]$Matches[1]*[int]$Matches[2]
    }
    $ranked=foreach($size in $sizes){
        if($size -notmatch '^([0-9]{3,4})x([0-9]{3,4})$'){continue}
        $x=[int]$Matches[1];$y=[int]$Matches[2]
        if($x -lt 640 -or $y -lt 480 -or $x -gt $desktop[0] -or $y -gt $desktop[1]){continue}
        if($x -eq $desktop[0] -and $y -eq $desktop[1]){continue}
        [pscustomobject]@{Size=$size;Width=$x;Height=$y;RatioGap=[math]::Abs($x/[double]$y-$aspect);AreaGap=[math]::Abs($x*$y-$area)}
    }
    $ranked | Sort-Object RatioGap,AreaGap,Size
}
function Read-Compatibility {
    $UseMatch.Visibility='Collapsed'
    $script:suggestion=$null
    if((Running) -or (Test-Path $StateFile)){Show-StopHelp;return}
    try {
        $MonitorId=Resolve-ActiveMonitor
        [void][StretchV51FocusDisplay]::VerifyDisplay($MonitorId,$false)
        if((Get-PanelProblem) -ne 0){throw 'Display unavailable'}
        $desktop=[StretchV51FocusDisplay]::Current()
        if(!(Test-RestorableMode $desktop)){throw 'Unsupported desktop'}
        $internal=$false
        try{[void][StretchV51FocusDisplay]::VerifyDisplay($MonitorId,$true);$internal=$true}catch{}
        $script:internalScreen=$internal
        $kind=if($internal){'Internal screen. VALORANT laptop mode available.'}else{'External or unidentified panel. Turn off laptop stretch on Display.'}
        $brightness='Brightness control unavailable.'
        if($internal){try{$level=Get-Brightness;if($null -ne $level){$brightness='Brightness reading available.'}}catch{}}
        $adapter='Windows display modes only. Adapter could not be identified uniquely.'
        try{
            $controllers=@(Get-CimInstance Win32_VideoController | Where-Object {$_.CurrentHorizontalResolution})
            if($controllers.Count -eq 1){
                $adapter=switch -Wildcard ($controllers[0].PNPDeviceID){
                    'PCI\VEN_1002*' {'AMD. The optional editor checks driver support before writing.'}
                    'PCI\VEN_10DE*' {'NVIDIA. Choose a Windows mode or configure a missing mode in NVIDIA settings if available.'}
                    'PCI\VEN_8086*' {'Intel. Choose a Windows mode or check Intel display settings for other sizes.'}
                    default {'Use Windows display modes.'}
                }
            }
        }catch{}
        $choice=$Modes.Text.Trim()
        $rows=Rank-Sizes @([StretchV51FocusDisplay]::Modes()) $desktop $choice
        $match='No smaller mode passed the Windows test.'
        foreach($row in $rows){
            if([StretchV51FocusDisplay]::Change($row.Width,$row.Height,$desktop[2],$desktop[3],$true) -ne 0){continue}
            $script:suggestion=$row.Size
            $UseMatch.Content="Select $($row.Size)"
            $UseMatch.Visibility='Visible'
            $match="Closest tested size to the requested ratio at $($desktop[2]) Hz. Check gameplay for black bars."
            break
        }
        $DeviceInfo.Text="$kind $brightness`n$adapter`n$match"
    } catch {$DeviceInfo.Text='Check one active, healthy display. Disconnect extra or virtual displays and verify your desktop mode.'}
}
$ProbeScreen.Add_Click({Read-Compatibility})
$UseMatch.Add_Click({
    if((Running) -or (Test-Path $StateFile)){Show-StopHelp;return}
    if(!$script:suggestion){return}
    $Modes.Text=$script:suggestion
    $Nav.SelectedIndex=0
    [void](Validate-Profile)
})
function Show-Rates {
    if($Modes.Text.Trim() -notmatch '^(\d{3,4})x(\d{3,4})$'){$RateInfo.Text='Enter a resolution such as 2400x1600.';return}
    try{
        $available=[StretchV51FocusDisplay]::Rates([int]$Matches[1],[int]$Matches[2])
        $RateInfo.Text=if($available){"Windows lists $($available -join ', ') Hz. Check profile tests the current rate."}else{'No mode found. Choose Recovery > Check hardware.'}
    }catch{$RateInfo.Text='Could not read refresh rates. Try Check profile.'}
}
$Rates.Add_Click({Show-Rates})
function Game-Name {return ($ExeBox.Text.Trim() -replace '\.exe$','')}
$ExeBox.Add_TextChanged({$Consent.IsChecked=$false;Update-Options})
$pages=@($HomePanel,$ProfilePage,$ActivityPage,$Recovery,$SettingsPage,$AboutPage)
function Switch-Page {
    for($i=0;$i -lt $pages.Count;$i++){
        $pages[$i].Visibility=if($i -eq $Nav.SelectedIndex){'Visible'}else{'Collapsed'}
    }
    $Scroll.Visibility=if($Nav.SelectedIndex -eq 2){'Collapsed'}else{'Visible'}
    $TitleText.Text=@('Your game display','How to play','Activity log','Display recovery','Startup and detection','About StretchPilot')[$Nav.SelectedIndex]
    if($Nav.SelectedIndex -eq 2 -and $script:raw){Render-Activity}
    $Scroll.ScrollToTop()
}
$Nav.Add_SelectionChanged({Switch-Page})
$Nav.SelectedIndex=0
Switch-Page
# Scroll the popup in physical units, independent of Windows lines-per-notch.
function Get-ModeScrollStep([int]$delta){
    return -34.0 * [Math]::Max(-1.0,[Math]::Min(1.0,($delta / 120.0)))
}
$script:modeWheel=[Windows.Input.MouseWheelEventHandler]{
    param($scroller,$wheel)
    $wheel.Handled=$true
    $scroller.ScrollToVerticalOffset($scroller.VerticalOffset + (Get-ModeScrollStep $wheel.Delta))
}
$Modes.Add_DropDownOpened({
    $scroller=$Modes.Template.FindName('ModeScroll',$Modes)
    if($scroller -and $scroller -ne $script:boundModeScroll){
        $scroller.AddHandler([Windows.Input.Mouse]::PreviewMouseWheelEvent,$script:modeWheel,$true)
        $script:boundModeScroll=$scroller
    }
})
function Set-ResolutionGroups([string[]]$sizes){
    $rows=[PilotResolution]::Ordered($sizes)
    $groups=[Windows.Data.ListCollectionView]::new($rows)
    [void]$groups.GroupDescriptions.Add([Windows.Data.PropertyGroupDescription]::new('Ratio'))
    $Modes.ItemsSource=$groups
}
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
    $choice=Find-Ratio (@($Modes.ItemsSource | ForEach-Object {$_.Mode}) -ne $nativeMode) $x $y
    if(!$choice){
        $units=[math]::Floor([math]::Min($script:d[0]/$x,$script:d[1]/$y))
        if($units*$x -eq $script:d[0] -and $units*$y -eq $script:d[1]){$units--}
        if($units % 2){$units--}
        $choice="$($units*$x)x$($units*$y)"
    }
    $Modes.Text=$choice
    Update-Options
    [void](Validate-Profile)
}
$Wide.Add_Click({Choose-Ratio 16 9})
$Classic.Add_Click({Choose-Ratio 3 2})
$SquareMode.Add_Click({Choose-Ratio 29 20})
$Edit.Add_Click({Choose-Ratio 4 3})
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
        'Resolution-only service ready' {return 'Ready for resolution only. Laptop stretch is off.'}
        '^Multi-game ready|^Active profile:|^Waiting for monitored games|^Multiple games detected' {return $message}
        'Laptop stretch service ready' {return 'Laptop stretch ready. Press Play in Riot Client.'}
        'Resolution only applied' {return 'Windows resolution changed. Laptop stretch is off.'}
        'Laptop mode applied' {return 'Laptop mode applied. Check the picture in game.'}
        'service ready|watcher started|Ready for the next' {return 'Ready. Launch the selected game.'}
        'Game changed resolution' {return 'The game switched resolution. Check its display options.'}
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
    [string[]]$recent=$script:raw -split '\r?\n'
    [array]::Reverse($recent)
    foreach($line in $recent){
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
    $Feed.ScrollToVerticalOffset(0)
}
$Detailed.Add_Click({Save-Appearance;Render-Activity;$Latest.Text='';$script:lastStamp=$null})
$Warnings.Add_Click({Render-Activity})
# AMD scaled modes only. Do not create a driver table or infer timings.
function Get-ModeCode([string]$text){
    if($text.Trim() -notmatch '^([1-9][0-9]{2,3})x([1-9][0-9]{2,3})$'){throw 'Enter dimensions like 1740x1200.'}
    return ('{0:D4}{1:D4}' -f [int]$Matches[1],[int]$Matches[2])
}
function Get-ScaledRecord([string]$table,[string]$reference,[string]$requested,[int]$hz){
    if($table -notmatch '^(?:[0-9]{16}){1,255}\z'){throw 'Unrecognized AMD table. No change.'}
    $rows=@([regex]::Matches($table,'.{16}') | ForEach-Object {$_.Value})
    if($rows -like "$requested*"){throw 'Already in the driver list. Restart Windows and check available Hz.'}
    $templates=@($rows | Where-Object {$_.StartsWith($reference) -and $_.Substring(8) -in @('00000000',('0000{0:D4}' -f $hz))})
    if($templates.Count -ne 1){throw 'Choose one working scaled mode already in this AMD table.'}
    return $requested+$templates[0].Substring(8)
}
function New-PilotDialog {
    $markup=@'
<Window xmlns="http://schemas.microsoft.com/winfx/2006/xaml/presentation"
    Width="430" SizeToContent="Height" WindowStyle="None" ResizeMode="NoResize"
    ShowInTaskbar="False" WindowStartupLocation="CenterOwner" Background="#171717"
    Foreground="#F8F8F8" FontFamily="Segoe UI" FontSize="14" Title="StretchPilot">
 <Border BorderBrush="#444444" BorderThickness="1" Padding="24">
  <StackPanel>
   <TextBlock Name="Kicker" Text="STRETCHPILOT" FontWeight="SemiBold" FontSize="12"/>
   <TextBlock Name="Heading" TextWrapping="Wrap" FontWeight="SemiBold" FontSize="21" Margin="0,8,0,10"/>
   <TextBlock Name="Detail" Foreground="#D0D0D0" TextWrapping="Wrap" LineHeight="21"/>
   <StackPanel Orientation="Horizontal" HorizontalAlignment="Right" Margin="0,22,0,0">
    <Button Name="CancelAction" IsCancel="True" Content="Cancel" Padding="16,9"/>
    <Button Name="ConfirmAction" Margin="0" Padding="16,9"/>
   </StackPanel>
  </StackPanel>
 </Border>
</Window>
'@
    return [Windows.Markup.XamlReader]::Parse($markup)
}
function Show-PilotDialog([string]$heading,[string]$detail,[string]$action=''){
    $box=New-PilotDialog
    $box.Owner=$view
    $box.FindName('Heading').Text=$heading
    $box.FindName('Detail').Text=$detail
    $box.FindName('Kicker').Foreground=$view.Resources['LabelAccent']
    $cancel=$box.FindName('CancelAction')
    $confirm=$box.FindName('ConfirmAction')
    $cancel.Style=$view.FindResource([Windows.Controls.Button])
    $confirm.Style=$cancel.Style
    $confirm.Background=$view.Resources['Accent']
    $confirm.Foreground=$view.Resources['Ink']
    $confirm.Content=$action
    if(!$action){$confirm.Visibility='Collapsed';$cancel.Content='Got it';$cancel.Margin='0'}
    $confirm.Add_Click({$box.DialogResult=$true})
    $box.Add_ContentRendered({[void]$cancel.Focus()})
    $result=$box.ShowDialog()
    if($action){return ($result -eq $true)}
}
function Show-StopHelp {
    Show-PilotDialog 'Pause before editing' 'Close the game, then choose Stop and restore at the bottom of StretchPilot. Once Standby appears, edit your profile and press Start again.'
}
# Disabled WPF children do not receive Click. Check their visible bounds at the window.
$view.Add_PreviewMouseDown({
    param($sender,$mouse)
    if($mouse.ChangedButton -ne 'Left'){return}
    foreach($widget in $IncludeGame,$Games,$Scan,$Rates,$Other,$Edit,$Wide,$Classic,$SquareMode,$Consent,$Modes,$Bright,$Light,$Save,$Check,$Start,$StopBtn,$UseColour,$Measure,$AutoWatch,$OpenEditor,$AddMode,$UndoMode){
        if(!$widget.IsVisible){continue}
        $blocked=$widget -in @($AutoWatch,$OpenEditor,$AddMode,$UndoMode) -and (Running)
        if($widget.IsEnabled -and !$blocked){continue}
        $point=$mouse.GetPosition($widget)
        if($point.X -lt 0 -or $point.Y -lt 0 -or $point.X -ge $widget.ActualWidth -or $point.Y -ge $widget.ActualHeight){continue}
        $mouse.Handled=$true
        if($widget -eq $UseColour){Show-PilotDialog 'Enter a colour' 'Use # followed by six hexadecimal digits, for example #FFBC09.'}
        elseif($widget -eq $Measure){Show-PilotDialog 'Measurement in progress' 'The result appears after 30 seconds.'}
        elseif($widget -eq $StopBtn){Show-PilotDialog 'Already stopped' 'You can edit your profile now.'}
        elseif((Running) -or (Test-Path $StateFile)){Show-StopHelp}
        elseif($widget -in @($Bright,$Light)){
            if(!$Consent.IsChecked){Show-PilotDialog 'Brightness is off' 'Turn on VALORANT laptop stretch to use game brightness on the built-in screen.'}
            else{Show-PilotDialog 'Enable game brightness' 'Turn on Game brightness first, then move the slider.'}
        }else{Show-PilotDialog 'Choose a game' 'Select a game on Display, then check your profile.'}
        return
    }
})
function Find-ModeRecord([string]$table,[string]$requested,$desktopMode,$listed,[switch]$Fixture){
    if($table -notmatch '^(?:[0-9]{16}){1,255}\z'){throw 'This AMD resolution list is not supported.'}
    $rows=@([regex]::Matches($table,'.{16}') | ForEach-Object {$_.Value})
    if($rows -like "$requested*"){throw 'Already saved. Restart Windows, then select Check Hz.'}
    $available=@{}
    foreach($mode in $listed){
        if($mode -match '^[1-9][0-9]{2,3}x[1-9][0-9]{2,3}$'){$available[(Get-ModeCode $mode)]=$true}
    }
    foreach($row in ($rows | Sort-Object -Descending)){
        $refCode=$row.Substring(0,8)
        if(!$available.ContainsKey($refCode)){continue}
        $rw=[int]$refCode.Substring(0,4)
        $rh=[int]$refCode.Substring(4)
        if($rw -lt 640 -or $rh -lt 480 -or $rw -gt $desktopMode[0] -or $rh -gt $desktopMode[1] -or ($rw -eq $desktopMode[0] -and $rh -eq $desktopMode[1])){continue}
        try{$candidate=Get-ScaledRecord $table $refCode $requested $desktopMode[2]}catch{continue}
        if($Fixture -or [StretchV51FocusDisplay]::Change($rw,$rh,$desktopMode[2],$desktopMode[3],$true) -eq 0){return $candidate}
    }
    throw 'No compatible AMD mode found at this refresh rate. Choose an existing resolution on Display.'
}
function Get-AmdTable {
    if((Running) -or (Test-Game) -or (Test-Path $StateFile) -or [StretchV51FocusDisplay]::RunningGame((Game-Name),$SessionId)){throw 'Exit the game and Stop and restore first.'}
    $panels=@(Get-PnpDevice -Class Monitor -PresentOnly)
    if($panels.Count -ne 1 -or $panels[0].Status -ne 'OK'){throw 'Use one healthy display.'}
    [void][StretchV51FocusDisplay]::VerifyDisplay($panels[0].InstanceId,$false)
    $gpu=@(Get-CimInstance Win32_VideoController | Where-Object {$_.CurrentHorizontalResolution})
    if($gpu.Count -ne 1 -or $gpu[0].PNPDeviceID -notlike 'PCI\VEN_1002*' -or !$gpu[0].DriverVersion){throw 'Requires one active AMD display adapter.'}
    $id=$gpu[0].PNPDeviceID
    $driver=[Microsoft.Win32.Registry]::GetValue("HKEY_LOCAL_MACHINE\SYSTEM\CurrentControlSet\Enum\$id",'Driver',$null)
    if($driver -notmatch '^\{4d36e968-e325-11ce-bfc1-08002be10318\}\\[0-9]{4}\z'){throw 'Cannot verify display driver.'}
    $path="SYSTEM\CurrentControlSet\Control\Class\$driver"
    $reg=[Microsoft.Win32.Registry]::LocalMachine.OpenSubKey($path)
    try{
        $value='DALNonStandardModesBCD1'
        $bytes=$reg.GetValue($value)
        if($bytes -isnot [byte[]] -or !$bytes.Length -or $bytes.Length%8 -or $bytes.Length -gt 2048){throw 'Compatible AMD scaled mode list not found.'}
        $hex=[BitConverter]::ToString($bytes).Replace('-','')
        return @{path=$path;value=$value;hex=$hex;identity="$id|$driver|$($gpu[0].DriverVersion)";label=$gpu[0].Name;desktop=[StretchV51FocusDisplay]::Current()}
    }finally{if($reg){$reg.Dispose()}}
}
function Edit-ScaledMode([bool]$undo){
    if((Running) -or (Test-Path $StateFile)){Show-StopHelp;return}
    try{
        $t=Get-AmdTable
        $desktopMode=$t.desktop
        $folderPath=Join-Path $Root 'ModeBackups'
        if($undo){
            $backup=Get-ChildItem -LiteralPath $folderPath -Filter '*.json' -File -ErrorAction SilentlyContinue | Sort-Object Name -Descending | Where-Object {
                $prior=Get-Content -LiteralPath $_.FullName -Raw | ConvertFrom-Json
                $prior.identity -eq $t.identity -and ($prior.before+$prior.record) -ceq $t.hex -and $prior.before -cmatch '^(?:[0-9]{16}){1,255}\z' -and $prior.record -cmatch '^[0-9]{16}\z'
            } | Select-Object -First 1
            if(!$backup){throw 'No matching backup. Undo requires the same driver and unchanged list.'}
            $after=$t.hex.Substring(0,$t.hex.Length-16)
        }else{
            $code=Get-ModeCode $NewMode.Text
            $mw=[int]$code.Substring(0,4)
            $mh=[int]$code.Substring(4)
            if($mw -lt 640 -or $mh -lt 480 -or $mw -gt $desktopMode[0] -or $mh -gt $desktopMode[1] -or $mw%2 -or $mh%2){throw 'Use even dimensions from 640x480 up to your desktop size.'}
            if([StretchV51FocusDisplay]::Change($mw,$mh,$desktopMode[2],$desktopMode[3],$true) -eq 0){throw 'Already available. Use this mode on Display.'}
            $record=Find-ModeRecord $t.hex $code $desktopMode ([StretchV51FocusDisplay]::Modes())
            $after=$t.hex+$record
        }
        $title=if($undo){'Undo your last resolution?'}else{"Add ${mw} x ${mh}?"}
        $action=if($undo){'Undo'}else{'Add resolution'}
        $note=if($undo){'This restores the previous resolution list.'}else{"A backup will be saved first. Availability at $($desktopMode[2]) Hz depends on the driver."}
        $prompt="$note`n`nThis updates the $($t.label) driver settings for everyone on this PC. Restart Windows to see the change."
        if(!(Show-PilotDialog $title $prompt $action)){return}
        $again=Get-AmdTable
        if($again.identity -ne $t.identity -or $again.hex -cne $t.hex -or ($again.desktop -join ',') -ne ($desktopMode -join ',')){throw 'Display changed. Try again.'}
        if(!$undo){
            [void][IO.Directory]::CreateDirectory($folderPath)
            $dest=Join-Path $folderPath ("{0:yyyyMMdd-HHmmss-fffffff}.json" -f (Get-Date))
            @{identity=$t.identity;before=$t.hex;record=$record} | ConvertTo-Json | Set-Content -LiteralPath $dest -Encoding UTF8
            $saved=Get-Content -LiteralPath $dest -Raw | ConvertFrom-Json
            if($saved.before -cne $t.hex -or $saved.record -cne $record -or $saved.identity -ne $t.identity){throw 'Backup verification failed.'}
        }
        [byte[]]$payload=for($i=0;$i -lt $after.Length;$i+=2){[Convert]::ToByte($after.Substring($i,2),16)}
        $key=[Microsoft.Win32.Registry]::LocalMachine.OpenSubKey($t.path,$true)
        try{
            $old=$key.GetValue($t.value)
            if([BitConverter]::ToString($old).Replace('-','') -cne $t.hex){throw 'Driver list changed.'}
            $key.SetValue($t.value,$payload,[Microsoft.Win32.RegistryValueKind]::Binary)
            $key.Flush()
            if([BitConverter]::ToString($key.GetValue($t.value)).Replace('-','') -cne $after){throw 'Write could not be verified. Inspect the driver list before retrying.'}
        }finally{if($key){$key.Dispose()}}
        $ModeResult.Text='Driver list saved. Restart Windows, then use Check Hz and Check profile.'
        Notice $ModeResult.Text
    }catch{$ModeResult.Text=$_.Exception.Message;Notice 'Resolution change stopped. See Recovery.';Show-PilotDialog 'Resolution update' $ModeResult.Text}
}
$OpenEditor.Add_Click({if(Running){Show-StopHelp;return};$NewMode.Text=$Modes.Text;$ModeResult.Text='A backup is saved before adding a resolution.';$Nav.SelectedIndex=3})
$SmallMode.Add_Click({$NewMode.Text='1740x1200'})
$ThreeTwo.Add_Click({$NewMode.Text='2400x1600'})
$AddMode.Add_Click({Edit-ScaledMode $false})
$UndoMode.Add_Click({Edit-ScaledMode $true})
function Test-AutoRoute([string]$game,[bool]$laptop){
    return (!$laptop -or $game -eq 'VALORANT')
}
function Get-ExtraSpec {
    $main=Game-Name
    $entries=@(foreach($key in ($script:catalog.Keys | Sort-Object)){
        $p=$script:catalog[$key]
        if($key -ne $main -and $key -ne 'VALORANT' -and $p.extra -eq $true){"${key}:$($p.mode)"}
    })
    if(!$entries.Count){return ''}
    $spec=$entries -join ','
    [void](Read-ExtraGames $spec $main)
    return $spec
}
function Profile-Key([bool]$laptop) {
    $driver=@(Get-CimInstance Win32_VideoController | Where-Object {$_.CurrentHorizontalResolution -and $_.DriverVersion} | ForEach-Object { $_.PNPDeviceID+'|'+$_.DriverVersion } | Sort-Object -Unique)
    if(!$driver.Count -or !$script:panelKey){throw 'Cannot verify the active graphics driver.'}
    $value=@((Game-Name),$laptop,$folder, $script:panelKey,($driver -join ' ; '),($d -join ','),$w,$h,$Bright.IsChecked,[int]$Light.Value) -join '|'
    if(!$laptop -and (Game-Name) -eq 'VALORANT'){$value+='|resolution-only-v11'}
    $extraSpec=Get-ExtraSpec
    if($extraSpec){$value+='|group-v12|'+$extraSpec}
    $hash=[Security.Cryptography.SHA256]::Create()
    try {return [Convert]::ToBase64String($hash.ComputeHash([Text.Encoding]::UTF8.GetBytes($value)))} finally {$hash.Dispose()}
}
$script:approved=''
$script:approvedLaptop=$false
$script:lightMode=$true
$script:useTray=$false
# One opt-in task per interactive administrator. Portable copies cannot register.
$loginSid=[Security.Principal.WindowsIdentity]::GetCurrent().User.Value
$taskName="StretchPilot-Login-$loginSid"
$taskMarker='StretchPilot interactive sign-in v1'
$installRoot=Join-Path ([Environment]::GetFolderPath('ProgramFiles')) 'StretchPilot'
function Test-Installed {
    if($folder -ine $installRoot -or ![Environment]::Is64BitProcess){return $false}
    foreach($file in @($installRoot,$exe,"$folder\Engine.ps1","$folder\View.xaml","$folder\Dashboard.ps1","$folder\DisplayBridge.dll","$folder\Pilot.ico")){
        if(!(Test-Path -LiteralPath $file) -or ((Get-Item -LiteralPath $file -Force).Attributes -band [IO.FileAttributes]::ReparsePoint)){return $false}
    }
    return $true
}
function Get-LoginTask {
    $task=Get-ScheduledTask -TaskPath '\' -TaskName $taskName -ErrorAction SilentlyContinue
    if($task -and ($task.Description -ne $taskMarker -or @($task.Actions).Count -ne 1 -or $task.Actions[0].Execute -ine "$installRoot\StretchPilot.exe" -or $task.Actions[0].Arguments -ne '--login')){
        throw 'The startup task belongs to another configuration. Check Task Scheduler.'
    }
    return $task
}
function Set-LoginTask([bool]$enable){
    $old=Get-LoginTask
    $legacy=$false
    if(Test-Path -LiteralPath $link){
        $shortcut=(New-Object -ComObject WScript.Shell).CreateShortcut($link)
        $legacy=$shortcut.Description -eq 'StretchPilot dashboard startup' -and $shortcut.TargetPath -ieq $exe -and $shortcut.Arguments -eq '--login'
        if(!$legacy){throw 'A different startup shortcut exists. Review it before changing sign-in.'}
    }
    if($enable){
        if(!(Test-Installed)){throw 'Use the installer in Program Files to enable sign-in.'}
        if(!$old){
            if(!(Show-PilotDialog 'Start when you sign in?' 'Windows will run the installed StretchPilot as administrator at your sign-in using Task Scheduler. You can turn this off here. Your game profile still needs separate approval.' 'Enable')){return $false}
            $action=New-ScheduledTaskAction -Execute $exe -Argument '--login' -WorkingDirectory $folder
            $trigger=New-ScheduledTaskTrigger -AtLogOn -User $loginSid
            $trigger.Delay='PT12S'
            $principal=New-ScheduledTaskPrincipal -UserId $loginSid -LogonType Interactive -RunLevel Highest
            $options=New-ScheduledTaskSettingsSet -AllowStartIfOnBatteries -DontStopIfGoingOnBatteries -ExecutionTimeLimit ([TimeSpan]::Zero) -MultipleInstances IgnoreNew
            Register-ScheduledTask -TaskName $taskName -TaskPath '\' -Description $taskMarker -Action $action -Trigger $trigger -Settings $options -Principal $principal -ErrorAction Stop | Out-Null
        }elseif($old.State -eq 'Disabled'){Enable-ScheduledTask -InputObject $old -ErrorAction Stop | Out-Null}
        if(!(Get-LoginTask)){throw 'Windows did not register startup.'}
    }elseif($old){
        Unregister-ScheduledTask -TaskName $taskName -TaskPath '\' -Confirm:$false -ErrorAction Stop
    }
    if($legacy){Remove-Item -LiteralPath $link}
    return $true
}
$script:hideLogin=$true
if(!$SmokeTest){
    $resumeProcess=$null
    foreach($candidate in [Diagnostics.Process]::GetProcessesByName('powershell')){
        try {
            if($candidate.Id -eq $PID -or $candidate.SessionId -ne $SessionId){continue}
            $panelRoute=[StretchPilot.ResidentTray]::Ready($candidate.Id,$true)
            if($panelRoute -or [StretchPilot.ResidentTray]::Ready($candidate.Id,$false)){
                $resumeProcess=$candidate
                $resumePanel=$panelRoute
                break
            }
        } catch {} finally {if($null -eq $resumeProcess){$candidate.Dispose()}}
    }
    if(!$resumeProcess -and (Test-Path $LogFile) -and (Get-Item $LogFile).Length -ge 1MB){
        try {Move-Item -LiteralPath $LogFile -Destination "$LogFile.old" -Force}catch{}
    }
    try {
        if(Test-Path $uiFile){
            $prefs=Get-Content $uiFile -Raw | ConvertFrom-Json
            if($prefs.eco -is [bool]){$script:lightMode=$prefs.eco}
            if($prefs.approved -is [string]){
                $script:approved=$prefs.approved
                $script:approvedLaptop=($prefs.laptop -is [bool] -and $prefs.laptop)
            }
            $script:useTray=($prefs.tray -eq $true)
            if($prefs.trayVersion -eq 1 -and $prefs.hidden -is [bool]){$script:hideLogin=$prefs.hidden}
        }
    }catch{Log 'Window preferences unreadable.'}
    try{
        # Read task status without importing ScheduledTasks on every sign-in.
        $scheduler=New-Object -ComObject Schedule.Service
        $scheduler.Connect()
        $existing=$null
        try{$existing=$scheduler.GetFolder('\').GetTask($taskName)}catch{
            if($_.Exception.HResult -ne -2147024894){Log 'Sign-in task status unavailable.'}
        }
        $Login.IsChecked=($existing -and $existing.Enabled) -or (Test-Path -LiteralPath $link)
        if(!$existing -and (Test-Path -LiteralPath $link)){$Login.Content='Start at sign-in (Apply to upgrade startup)'}
    }catch{Log 'Startup status unavailable.'}finally{$existing=$null;$scheduler=$null}
}
$Eco.IsChecked=$script:lightMode
$MinTray.IsChecked=$script:useTray
$HiddenStart.IsChecked=$script:hideLogin
$AutoWatch.IsChecked=[bool]$script:approved
$Login.Add_Click({
    if($Login.IsChecked){$HiddenStart.IsChecked=$true;$AutoWatch.IsChecked=$true}
})
$ApplyPrefs.Add_Click({
    try {
        $approval=''
        if($AutoWatch.IsChecked){
            if(Running){Show-StopHelp;return}
            if(!(Validate-Profile)){return}
            $laptop=[bool]$Consent.IsChecked -and (Game-Name) -eq 'VALORANT'
            if(!(Test-AutoRoute (Game-Name) $laptop)){
                Show-PilotDialog 'Check game profile' 'Laptop stretch requires VALORANT. Select resolution only for other games.'
                $Nav.SelectedIndex=0
                return
            }
            $approval=Profile-Key $laptop
            if($approval -cne $script:approved){
                $scope=if($laptop){'Laptop stretch temporarily disables the monitor entry and can change brightness.'}else{'Resolution only. This will not disable your monitor or adjust brightness. The game may keep black bars.'}
                $extraSpec=Get-ExtraSpec
                if($extraSpec){$scope+=" Additional resolution-only games: $extraSpec"}
                if(!(Show-PilotDialog 'Start game detection automatically?' "When StretchPilot opens it will wait for $(Game-Name). $scope" 'Remember')){return}
            }
            Save-Options
        }else{$laptop=$false}
        if(!(Set-LoginTask ([bool]$Login.IsChecked))){return}
        $Login.Content='Start StretchPilot when I sign in'
        $script:useTray=[bool]$MinTray.IsChecked
        $script:hideLogin=[bool]$HiddenStart.IsChecked
        $script:lightMode=[bool]$Eco.IsChecked
        @{trayVersion=1;eco=$script:lightMode;tray=$script:useTray;hidden=$script:hideLogin;approved=$approval;laptop=$laptop}|ConvertTo-Json|Set-Content -LiteralPath $uiFile -Encoding UTF8
        $script:approved=$approval
        $script:approvedLaptop=$laptop
        $Hint.Text=if($Login.IsChecked -and $script:hideLogin -and $approval){'Ready for sign-in. Game detection will start in the tray.'}elseif($Login.IsChecked){'Startup enabled. StretchPilot will open after sign-in.'}else{'Settings saved. Sign-in startup is off.'}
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
    $obj=@{game=(Game-Name);extra=([bool]$IncludeGame.IsChecked -and (Game-Name) -ne 'VALORANT');laptop=([bool]$Consent.IsChecked -and (Game-Name) -eq 'VALORANT');mode="${w}x$h";brightness=[bool]$Bright.IsChecked;level=[int]$Light.Value}
    $script:catalog[$obj.game]=$obj
    @{active=$obj.game;profiles=@($script:catalog.Values)} | ConvertTo-Json -Depth 4 | Set-Content -LiteralPath "$settings.tmp" -Encoding UTF8
    Move-Item -LiteralPath "$settings.tmp" -Destination $settings -Force
}
$Save.Add_Click({
    try {if(!(Running) -and (Validate-Profile)){Save-Options;$Hint.Text='Profile saved locally. Review automatic start in Settings.'}}
    catch {Notice 'Could not save the profile. Check local folder access.'}
})
$Copy.Add_Click({
    try {
        $summary=@('StretchPilot alpha 5.1','Recent activity (no raw logs)')
        foreach($test in 'preflight failed','Laptop mode applied','Game unfocused','Recovery complete','Recovery incomplete','Session skipped/aborted'){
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
    $name=Game-Name
    if($name -match '\.exe$' -or $name -notmatch '^[A-Za-z0-9_][A-Za-z0-9_.-]{0,79}\z'){Notice 'Enter a game executable name without spaces or folders.';return $false}
    $StandardGame=if($name -ne 'VALORANT'){$name}elseif(!$Consent.IsChecked){'VALORANT-Win64-Shipping'}
    if((Test-Game) -or ($name -eq 'VALORANT' -and (Get-Game))){Notice 'Close the game first. Start StretchPilot before pressing Play.';return $false}
    try {
        $MonitorId=Resolve-ActiveMonitor
        Assert-Panel
        $script:panelKey=$MonitorId
        $script:d=[StretchV51FocusDisplay]::Current()
        if(!(Test-RestorableMode $d)){Notice 'Desktop mode outside recovery limits. Use 640x480 to 8192x8192 at 24-500 Hz and 16, 24 or 32 bits.';return $false}
        $Desktop.Text="$($d[0]) x $($d[1])   /   $($d[2]) Hz"
        $choice=$Modes.Text.Trim().ToLowerInvariant() -replace '\s',''
        Set-ResolutionGroups @([StretchV51FocusDisplay]::Modes())
        $Modes.Text=$choice
        if(!$choice){$Hint.Text="Choose a resolution, then click Check profile.";$Hint.Foreground="#CCCCCC";return $false}
        if($choice -notmatch '^([1-9][0-9]{2,3})x([1-9][0-9]{2,3})$'){Notice 'Pick a game resolution or type width x height without spaces.';return $false}
        $script:w=[int]$Matches[1]
        $script:h=[int]$Matches[2]
        if($w -lt 640 -or $h -lt 480 -or $w -gt $d[0] -or $h -gt $d[1] -or ($w -eq $d[0] -and $h -eq $d[1])){Notice 'Choose a smaller mode of at least 640x480.';return $false}
        if([StretchV51FocusDisplay]::Change($w,$h,$d[2],$d[3],$true) -ne 0){
            Show-Rates
            Notice "$choice unavailable at $($d[2]) Hz. Use Recovery > Check hardware for alternatives."
            return $false
        }
        if($name -eq 'VALORANT' -and $w*20 -lt $h*29){Notice 'Below 1.45:1. Windows accepts this mode, but VALORANT may reset it.';return $true}
        Notice "Profile passed. Windows supports $choice at $($d[2]) Hz."
        return $true
    } catch {Notice "Check failed. Use one healthy display. Turn off laptop stretch on external monitors. $_";return $false}
}
function Launch-Engine($options){
    $script:lastBusy=$null
    $script:worker=Start-Process "$PSHOME\powershell.exe" -WindowStyle Hidden -PassThru -ArgumentList "-NoProfile -File `"$folder\Engine.ps1`" $options"
    $Hint.Foreground='#CCCCCC'
    foreach($item in $IncludeGame,$ExeBox,$Games,$Scan,$Rates,$Other,$Edit,$Wide,$Classic,$SquareMode,$Consent,$Modes,$Save,$Check,$Bright,$Start){$item.IsEnabled=$false}
    $StopBtn.IsEnabled=$true
    $Hint.Text='Starting display service. Check Activity for confirmation.'
}
$Check.Add_Click({[void](Validate-Profile)})
$Start.Add_Click({
    try {
        if((Running) -or !(Validate-Profile)){return}
        $extraSpec=Get-ExtraSpec
        $groupArgs=''
        if($extraSpec){
            if(!$script:autoStarting -and !(Show-PilotDialog 'Start automatic switching?' "Main game: $(Game-Name). Extra games change resolution only: $extraSpec. Close all monitored games first." 'Start')){return}
            $groupArgs=" -ExtraGames $extraSpec"
        }
        if(!$Consent.IsChecked -or (Game-Name) -ne 'VALORANT'){
            $processName=Game-Name
            if($processName -eq 'VALORANT'){
                if(!$script:approvedResolutionStart -and !(Show-PilotDialog 'Start without laptop stretch?' 'This changes only the Windows resolution. For stretched gameplay on a laptop, cancel and enable VALORANT laptop stretch first.' 'Resolution only')){return}
                $processName='VALORANT-Win64-Shipping'
            }
            Save-Options
            Launch-Engine "-StandardGame $processName -BaseW $($d[0]) -BaseH $($d[1]) -GameW $w -GameH $h$groupArgs"
            return
        }
        $b=if($Bright.IsChecked){[int]$Light.Value}else{-1}
        Save-Options
        $detect=if($script:lightMode){'-EventOnly'}else{''}
        Launch-Engine "$detect -AllowPanel -BaseW $($d[0]) -BaseH $($d[1]) -GameW $w -GameH $h -GameBrightness $b$groupArgs"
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
        $dashboardBytes=$self.PrivateMemorySize64
        $bytes=$dashboardBytes
        $idKey=0
        if(Running){
            $worker.Refresh()
            $cpu+=$worker.TotalProcessorTime.TotalSeconds
            $bytes+=$worker.PrivateMemorySize64
            $idKey=$worker.Id
        }
        return @{seconds=$cpu;memory=$bytes;dashboard=$dashboardBytes;workerId=$idKey}
    } finally {$self.Dispose()}
}
$Measure.Add_Click({
    try {
        $script:baseline=Read-Resources
        $script:sampleClock=[Diagnostics.Stopwatch]::StartNew()
        $Measure.IsEnabled=$false
        $Result.Text='Sampling... You can minimize now.'
    } catch {$Result.Text='Close or start the service, then retry.'}
})
function Complete-Sample {
    try {
        $end=Read-Resources
        if($end.workerId -ne $script:baseline.workerId){throw 'Worker changed'}
        $percent=100*($end.seconds-$script:baseline.seconds)/$script:sampleClock.Elapsed.TotalSeconds/[Environment]::ProcessorCount
        $Result.Text=("Avg CPU {0:N2}%   /   Private memory {1:N1} MiB`nDashboard {2:N1} MiB   /   Service {3:N1} MiB" -f $percent,($end.memory/1MB),($end.dashboard/1MB),(($end.memory-$end.dashboard)/1MB))
    } catch {$Result.Text='Session changed. Try again.'}
    finally {$script:sampleClock=$null;$Measure.IsEnabled=$true}
}
function Show-Recovery {$Nav.SelectedIndex=3}
function Update-RatioHint {
    $RatioHint.Visibility='Collapsed'
    if((Game-Name) -eq 'VALORANT' -and $Modes.Text -match '^\s*(\d{3,4})\s*x\s*(\d{3,4})\s*$' -and ([int]$Matches[1]*20 -lt [int]$Matches[2]*29)){
        $RatioHint.Text=if([int]$Matches[1]*3 -eq [int]$Matches[2]*4){'4:3 may show black bars above and below gameplay. Try 1.45:1.'}else{'Narrow modes may reset during loading.'}
        $RatioHint.Visibility='Visible'
    }
}
function Update-Options {
    $idle=!(Running)
    Update-RatioHint
    $SwitchPanel.Visibility=if((Game-Name) -and (Game-Name) -ne 'VALORANT'){'Visible'}else{'Collapsed'}
    $IncludeGame.IsEnabled=$idle
    $extraCount=@($script:catalog.Keys | Where-Object {$_ -ne (Game-Name) -and $_ -ne 'VALORANT' -and $script:catalog[$_].extra}).Count
    $GroupInfo.Visibility=if($extraCount){'Visible'}else{'Collapsed'}
    $GroupInfo.Text="Automatic switching   /   $extraCount additional game(s)"
    $LaptopOptions.Visibility=if((Game-Name) -eq 'VALORANT'){'Visible'}else{'Collapsed'}
    $kind=if($Consent.IsChecked){'Laptop stretch'}else{'Resolution only'}
    $Target.Text=(Game-Name)+'   /   '+$kind
    $Consent.IsEnabled= $idle -and (Game-Name) -eq 'VALORANT'
    $Bright.IsEnabled= $idle -and $Consent.IsChecked
    $Light.IsEnabled=$Bright.IsEnabled -and $Bright.IsChecked
    $Start.IsEnabled=[bool](Game-Name) -and $idle -and ![IO.File]::Exists($StateFile)
    $Light.IsHitTestVisible= $idle
    $Light.Focusable=$idle
    $Level.Text=if($Bright.IsChecked -and $Consent.IsChecked){"$([int]$Light.Value)%"}else{'Off'}
}
$Bright.Add_Click({Update-Options})
$Light.Add_ValueChanged({Update-Options})
$Consent.Add_Click({Update-Options})
$Modes.AddHandler([Windows.Controls.Primitives.TextBoxBase]::TextChangedEvent,[Windows.Controls.TextChangedEventHandler]{
    $Hint.Foreground='#CCCCCC'
    $RateInfo.Text='Select Check Hz for available refresh rates.'
    $Hint.Text='Click Check profile to verify the selected mode.'
    Update-RatioHint
})
Update-Options
$timer=New-Object Windows.Threading.DispatcherTimer
$timer.Interval=[TimeSpan]::FromSeconds(1)
$timer.Add_Tick({
    if($script:sampleClock -and $script:sampleClock.Elapsed.TotalSeconds -ge 30){Complete-Sample}
    if($showSignal.WaitOne(0)){Show-Dashboard}
    $busy=$null -ne $script:worker -and !$script:worker.HasExited
    if(!$view.IsVisible -or $view.WindowState -eq 'Minimized'){
        # Leave a normal taskbar minimize alone. Release WPF only with a live tray host.
        if(!$view.IsVisible -and $busy -and !$script:sampleClock){
            try {
                $id=$script:worker.Id
                if([StretchPilot.ResidentTray]::Ready($id,$true) -or [StretchPilot.ResidentTray]::Ready($id,$false)){
                    $frame.Continue=$false
                    return
                }
            } catch {}
        }
        if($busy -or $null -eq $script:worker){return}
    }
    $pending=!$busy -and [IO.File]::Exists($StateFile)
    if($script:lastBusy -ne $busy -or $script:lastPending -ne $pending){
        $script:lastBusy=$busy
        $script:lastPending=$pending
        foreach($control in $ExeBox,$Games,$Scan,$Rates,$Other,$Edit,$Wide,$Classic,$SquareMode,$Save,$Check,$Consent,$Modes,$Bright){$control.IsEnabled=!$busy}
        $Status.Text=if($busy){'SERVICE ACTIVE'}elseif($pending){'RECOVERY PENDING'}else{'STANDBY'}
        $StopBtn.IsEnabled=$busy -or $pending
        Update-Options
    }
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
            if($busy){
                $Hint.Text=if($lastMessage -match '^Multi-game ready|^Active profile:|^Waiting for monitored games|^Multiple games detected'){$lastMessage}
                elseif($lastMessage -match 'service ready|Ready for the next'){
                    if($Consent.IsChecked){'Laptop stretch ready. Press Play in Riot Client.'}else{'Resolution only ready. Laptop stretch is off.'}
                }else{'Service running. See Activity for details.'}
            }
            if($busy -and ($script:raw -split 'service ready|Multi-game ready|watcher started|Detected VALORANT')[-1] -match 'preflight failed'){$Hint.Foreground='#FFD698';$Hint.Text='Mode unavailable. Stop detection and open Recovery.'}
        }
    }catch{}
    if($tray.Text -ne "StretchPilot | $($Status.Text)"){$tray.Text="StretchPilot | $($Status.Text)"}
    if(!$busy -and $null -ne $script:worker){
        if(!$view.IsVisible){Show-Dashboard}
        $Hint.Text='Service stopped. Check Activity for errors or recovery details.'
        $script:worker.Dispose()
        $script:worker=$null
        if($resumeProcess -and !$pending){
            $script:resumeProcess=$null
            $script:internalScreen=Test-InternalScreen
            [void](Validate-Profile)
        }
    }
})
$view.Add_Closing({if(Running){$_.Cancel=$true;$Hint.Text='Click Stop and restore before closing, or minimize to continue detection.'}})
try {
    if($SmokeTest){
        foreach($case in '640,480,24,16','2560,1600,165,32','8192,8192,500,24'){
            if(!(Test-RestorableMode ([int[]]($case.Split(','))))){throw 'Valid desktop rejected'}
        }
        foreach($case in '639,480,60,32','640,479,60,32','8193,1080,60,32','1920,1080,501,32','1920,1080,23,32','1920,1080,60,8','1920,1080,60'){
            if(Test-RestorableMode ([int[]]($case.Split(',')))){throw 'Invalid desktop accepted'}
        }
        $demo=@(Read-ExtraGames 'cs2:1280x960,r5apex:1920x1080' 'VALORANT')
        if($demo.Count -ne 2 -or $demo[1].Width -ne 1920 -or $demo[0].Height -ne 960){throw 'Profile parsing failed'}
        foreach($bad in 'cs2:1280x960,CS2:1280x960','VALORANT:1280x960','bad name:1280x960','cs2:300x240','VALORANT-Win64-Shipping:1280x960'){
            $rejected=$false
            try{[void](Read-ExtraGames $bad 'game')}catch{$rejected=$true}
            if(!$rejected){throw 'Invalid profile accepted'}
        }
        & {
            $StandardGame=''
            $GameW=2320
            $GameH=1600
            $AllowPanel=$true
            $GameBrightness=100
            $primaryActive=$true
            function Test-Game {return $primaryActive}
            function Test-ExtraRunning($key){return $key -eq 'cs2'}
            function Start-Standard([switch]$Once){
                if(!$Once -or $AllowPanel -or $GameBrightness -ne -1 -or $GameW -ne 1280 -or $GameH -ne 960 -or $StandardGame -ne 'cs2'){throw 'Extra game isolation failed'}
                return 'isolated'
            }
            if(@(Get-LiveProfiles $demo).Count -ne 2){throw 'Overlap detection failed'}
            $primaryActive=$false
            $single=@(Get-LiveProfiles $demo)
            if($single.Count -ne 1 -or (Invoke-ResolutionProfile $single[0]) -ne 'isolated'){throw 'Wrong game route'}
            if(!$AllowPanel -or $GameBrightness -ne 100 -or $GameW -ne 2320 -or $StandardGame){throw 'Main profile changed'}
        }
        $rank=@(Rank-Sizes @('2560x1600','1920x1080','2320x1600','1740x1200','320x240','3840x2160') @(2560,1600,165,32) '1856x1280')
        if($rank.Count -ne 3 -or $rank[0].Size -ne '1740x1200'){throw 'Hardware recommendation failed'}
        $probe=[Threading.EventWaitHandle]::new($false,[Threading.EventResetMode]::ManualReset)
        $hostTray=[StretchPilot.ResidentTray]::new($folder,$probe,$true)
        try {
            for($i=0;$i -lt 50 -and ![StretchPilot.ResidentTray]::Ready($PID,$true);$i++){Start-Sleep -Milliseconds 100}
            if(![StretchPilot.ResidentTray]::Ready($PID,$true) -or [StretchPilot.ResidentTray]::Ready($PID,$false)){throw 'Tray route check failed'}
        } finally {$hostTray.Dispose();$probe.Dispose()}
        if([StretchPilot.ResidentTray]::Ready($PID,$true)){throw 'Tray did not exit'}
        if(!(Get-LaptopChoice 'VALORANT' $null $true)){throw 'Laptop default failed'}
        if(Get-LaptopChoice 'VALORANT' @{laptop=$false} $true){throw 'Saved opt-out ignored'}
        if(Get-LaptopChoice 'VALORANT' @{laptop=$true} $false){throw 'External screen inherited laptop mode'}
        if(Get-LaptopChoice 'cs2' @{laptop=$true} $true){throw 'Other game inherited laptop mode'}
        $testStop=[Threading.ManualResetEvent]::new($true)
        $testGate=$null
        try{
            $testGate=[PilotLaunchGate]::new($SessionId,'StretchPilotSmokeTest')
            if($testGate.Wait($testStop) -ne 0){throw 'Idle stop failed'}
            $testGate.Dispose()
            $testGate=$null
            $testGate=[PilotLaunchGate]::new($SessionId,'',[string[]]@('cs2','r5apex'))
            if($testGate.Wait($testStop) -ne 0){throw 'Group stop failed'}
        } finally {
            if($testGate){$testGate.Dispose()}
            $testStop.Dispose()
        }
        $sampleBox=New-PilotDialog
        if(!$sampleBox.FindName('ConfirmAction') -or !$view.FindResource([Windows.Controls.Button])){throw 'Dialog controls missing'}
        $sampleBox.Close()
        $sampleRecord=Find-ModeRecord '24001600000000602320160000000165' '17401200' @(2560,1600,165,32) @('2400x1600','2320x1600') -Fixture
        if($sampleRecord -ne '1740120000000165'){throw 'Automatic reference selection failed'}
        $blocked=$false
        try{[void](Find-ModeRecord '2320160000000165' '17401200' @(2560,1600,165,32) @('1920x1080') -Fixture)}catch{$blocked=$true}
        if(!$blocked){throw 'Unlisted reference accepted'}
        if(!(Test-AutoRoute 'VALORANT' $false) -or !(Test-AutoRoute 'VALORANT' $true) -or (Test-AutoRoute 'cs2' $true) -or !(Test-AutoRoute 'cs2' $false)){throw 'Startup route guard failed'}
        if((Simple-Event 'Resolution-only service ready.') -notmatch 'stretch is off'){throw 'Wrong startup status'}
        $testTrigger=New-ScheduledTaskTrigger -AtLogOn -User $loginSid
        $testTrigger.Delay='PT12S'
        if(!$testTrigger.Delay){throw 'Sign-in trigger failed'}
        if((Read-Resources).memory -le 0){throw 'Resource counters unavailable'}
        Select-Game 'VALORANT'
        $Consent.IsChecked=$true
        $script:catalog['cs2']=@{game='cs2';mode='1280x960';brightness=$false;level=100}
        Select-Game 'cs2'
        if($Consent.IsChecked -or $Modes.Text -ne '1280x960' -or $LaptopOptions.Visibility -ne 'Collapsed'){throw 'Game profile failed'}
        Select-Game 'VALORANT'
        if($Modes.Text -or $Consent.IsChecked){throw 'Profile isolation failed'}
        $sampleCode=Get-ModeCode '1740x1200'
        if((Get-ScaledRecord '2320160000000000' '23201600' $sampleCode 165) -cne '1740120000000000'){throw 'Scaled dimension encoding failed'}
        if((Get-ScaledRecord '2320160000000165' '23201600' '24001600' 165) -cne '2400160000000165'){throw 'Rate preservation failed'}
        foreach($invalid in '2320160000000060','23201600000000001740120000000000','0000','23201600000000002320160000000000'){
            $blocked=$false
            try{[void](Get-ScaledRecord $invalid '23201600' $sampleCode 165)}catch{$blocked=$true}
            if(!$blocked){throw 'Invalid mode table accepted'}
        }
        $samples=@('2320x1600','1920x1280','1440x1080','1920x1080')
        if((Get-ModeScrollStep -120) -ne 34 -or (Get-ModeScrollStep 360) -ne -34 -or (Get-ModeScrollStep 30) -ne -8.5){throw 'Wheel step failed'}
        [void]$Modes.ApplyTemplate()
        $probe=$Modes.Template.FindName('ModeScroll',$Modes)
        if(!$probe -or $probe.CanContentScroll){throw 'Missing pixel scroll viewer'}
        Set-ResolutionGroups ($samples + @('1280x1024','1740x1200','2560x1600','1920x1200','2320x1600','2880x1800'))
        $sections=$Modes.ItemsSource.Groups
        if(($sections.Name -join ',') -ne '5:4,4:3,1.45:1,3:2,16:10,16:9'){throw 'Ratio ordering failed'}
        if(($sections[4].Items.Mode -join ',') -ne '2880x1800,2560x1600,1920x1200'){throw 'Resolution ordering failed'}
        if(($sections[2].Items.Mode -join ',') -ne '2320x1600,1740x1200'){throw 'Custom ratio grouping failed'}
        $Modes.SelectedIndex=2
        if($Modes.Text -ne '2320x1600'){throw 'Grouped choice failed'}
        $Modes.Text='1450x1000'
        if($Modes.Text -ne '1450x1000'){throw 'Manual entry failed'}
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
        if((Find-Ratio $samples 4 3) -ne '1440x1080'){throw '4:3 preset failed'}
        Set-Chip '#128AFF'
        if($ToneGreen.Value -ne 138){throw 'Palette failed'}
        $ExeBox.Text='cs2.exe'
        if((Game-Name) -ne 'cs2' -or $Consent.IsEnabled){throw 'Game selection failed'}
        $ExeBox.Text='VALORANT'
        $Consent.IsChecked=$true
        if($Level.Text -ne 'Off'){throw 'Invalid default controls'}
        $Bright.IsChecked=$true
        Update-Options
        if($Level.Text -ne '75%'){throw 'Brightness display failed'}
        foreach($index in 0..5){
            $Nav.SelectedIndex=$index
            if(($index -eq 2) -ne ($Scroll.Visibility -eq "Collapsed")){throw "Activity scroll isolation failed"}
            if($pages[$index].Visibility -ne 'Visible'){throw 'Navigation failed'}
        }
        if($RatioHint.Text -notmatch 'black bars'){throw '4:3 guidance failed'}
        if($RatioHint.Visibility -ne 'Visible'){throw 'Narrow ratio warning missing'}
        $Modes.Text='2320x1600'
        Update-RatioHint
        if($RatioHint.Visibility -ne 'Collapsed'){throw 'Ratio boundary failed'}
        $script:raw="Profile passed`npreflight failed"
        Render-Activity
        if($Feed.Document.Blocks.Count -ne 2){throw 'Activity rendering failed'}
        $Detailed.IsChecked=$true
        $script:raw="Older message`nTiming: display preflight 40 ms"
        Render-Activity
        if(!$Feed.Document.Blocks.FirstBlock.Inlines.FirstInline.Text.StartsWith('Timing:')){throw 'Detailed view failed'}
        if((Simple-Event 'Brightness verified: 100') -ne 'Brightness is now 100%.'){throw 'Simple activity failed'}
        Show-Recovery
        if($Recovery.Visibility -ne 'Visible'){throw 'Recovery panel failed'}
        return
    }
    [void](Register-Game 'VALORANT')
    [void](Register-Game 'cs2')
    $lastGame='VALORANT'
    if(Test-Path $settings){
        try {
            $store=Get-Content -LiteralPath $settings -Raw | ConvertFrom-Json
            $records=if($store.profiles){$store.profiles}else{$store}
            foreach($pref in $records){
                if($pref.mode -notmatch '^[0-9]{3,4}x[0-9]{3,4}$' -or $pref.brightness -isnot [bool] -or [int]$pref.level -notin (1..100)){continue}
                $key=if($pref.game){[string]$pref.game}else{'VALORANT'}
                $entry=Register-Game $key
                if(!$entry){continue}
                $script:catalog[$entry.Tag]=@{game=$entry.Tag;mode=[string]$pref.mode;brightness=$pref.brightness;level=[int]$pref.level}
                $script:catalog[$entry.Tag].extra=($pref.extra -is [bool] -and $pref.extra -and $entry.Tag -ne 'VALORANT')
                if($pref.laptop -is [bool]){$script:catalog[$entry.Tag].laptop=$pref.laptop}
                $lastGame=$entry.Tag
            }
            if($store.active -and $script:catalog.ContainsKey([string]$store.active)){$lastGame=$store.active}
        } catch {Log 'Saved profile unreadable. Select settings again.'}
    }
    $script:internalScreen=if($resumeProcess){$resumePanel}else{Test-InternalScreen}
    Select-Game $lastGame
    if(!(Test-Path $settings) -and (Test-Path $targetFile)){$Modes.Text=Get-Content $targetFile -First 1}
    if($resumeProcess){
        $script:worker=$resumeProcess
        $Consent.IsChecked=$resumePanel
        $Desktop.Text='Detection active'
        foreach($item in $IncludeGame,$ExeBox,$Games,$Scan,$Rates,$Other,$Edit,$Wide,$Classic,$SquareMode,$Save,$Check,$Consent,$Modes,$Bright){$item.IsEnabled=$false}
        $StopBtn.IsEnabled=$true
        $Status.Text='SERVICE ACTIVE'
        $Hint.Text='Connected to detection. Stop and restore before editing.'
        Update-Options
        $passed=$true
        $review=$false
    }else{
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
        if($script:approved -and !$Reopen){
            try {
                if(!(Test-AutoRoute (Game-Name) $script:approvedLaptop)){
                    throw 'Select your game and verify laptop mode, then apply Settings again.'
                }
                if(!$passed){throw 'Check profile failed. See Activity, then check the display again.'}
                if([bool]$Consent.IsChecked -ne $script:approvedLaptop){throw 'Laptop stretch differs from your approval. Check Display, then apply Settings again.'}
                if((Profile-Key $script:approvedLaptop) -cne $script:approved){
                    throw 'Saved approval no longer matches. Verify the game, resolution, brightness and display. In Settings select Apply settings and confirm the profile.'
                }
                $Consent.IsChecked=$script:approvedLaptop
                Update-Options
                $script:autoStarting=$true
                $script:approvedResolutionStart=!$script:approvedLaptop -and (Game-Name) -eq 'VALORANT'
                try {$Start.RaiseEvent([Windows.RoutedEventArgs]::new([Windows.Controls.Button]::ClickEvent))}
                finally {$script:approvedResolutionStart=$false;$script:autoStarting=$false}
                if(!(Running)){throw 'Service did not start.'}
            }catch{$review=$true;Notice "Automatic start paused. $_"}
        }
    }
    $timer.Start()
    $tray.Visible=$true
    if(!$LoginLaunch -or !$script:hideLogin -or (Test-Path $StateFile)){$view.Show()}
    elseif($review -or !$passed){
        $tray.Text='StretchPilot | Review profile'
        $tray.ShowBalloonTip(8000,'StretchPilot paused','Open StretchPilot from the tray to check the display and approve your profile.',[Windows.Forms.ToolTipIcon]::Info)
    }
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
