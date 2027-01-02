# Installs, updates and removes StretchPilot for real, including user data, sign-in
# tasks and refusals. It changes the PC it runs on, so it only runs on a GitHub runner.
param([Parameter(Mandatory)][string]$Setup,[Parameter(Mandatory)][string]$Previous)
$ErrorActionPreference='Stop'
if ($env:GITHUB_ACTIONS -ne 'true' -or $env:RUNNER_ENVIRONMENT -ne 'github-hosted') { throw 'This test only runs on a GitHub runner.' }

$app=Join-Path $env:ProgramFiles 'StretchPilot'
$exe=Join-Path $app 'StretchPilot.exe'
$data=Join-Path $env:LOCALAPPDATA 'StretchPilot'
$record=Join-Path $data 'recovery.json'
$runKey='HKCU:\Software\Microsoft\Windows\CurrentVersion\Run'
$runName='StretchPilotRustAlpha3'
$sid=[Security.Principal.WindowsIdentity]::GetCurrent().User.Value
$quiet='/VERYSILENT','/SUPPRESSMSGBOXES','/NORESTART'
$stage=Join-Path $PSScriptRoot 'stage'
$version=(Select-String -Path "$PSScriptRoot\..\Cargo.toml" -Pattern '^version = "(.+)"$').Matches[0].Groups[1].Value
$uninstallKeys='HKLM:\Software\Microsoft\Windows\CurrentVersion\Uninstall','HKLM:\Software\WOW6432Node\Microsoft\Windows\CurrentVersion\Uninstall','HKCU:\Software\Microsoft\Windows\CurrentVersion\Uninstall'
$shortcut="$env:ProgramData\Microsoft\Windows\Start Menu\Programs\StretchPilot.lnk"
if ((Test-Path $app) -or (Test-Path $data)) { throw 'StretchPilot is already on this PC.' }

function Assert([bool]$ok,[string]$what) {
  if (!$ok) { throw "FAILED $what" }
  Write-Host "OK $what"
}
# An error box would wait forever, so every program gets a time limit.
function Invoke-Program([string]$file,[string[]]$arguments) {
  $process=Start-Process $file -ArgumentList $arguments -PassThru
  $null=$process.Handle
  if (!$process.WaitForExit(180000)) { $process.Kill(); throw "$file did not finish" }
  return $process.ExitCode
}
function Wait-Until([scriptblock]$test,[string]$what) {
  for ($i=0; $i -lt 60; $i++) { if (& $test) { return }; Start-Sleep -Milliseconds 500 }
  throw "FAILED waiting for $what"
}
function Test-Mutex([string]$name) {
  $found=$null
  if (![Threading.Mutex]::TryOpenExisting("Local\$name",[ref]$found)) { return $false }
  $found.Dispose()
  return $true
}
# Without used setup files, which the new version deletes in its own time.
function Get-Files([string]$folder) {
  if (!(Test-Path $folder)) { return '' }
  return (Get-ChildItem $folder -Recurse -File | Where-Object { $_.Name -cnotmatch '^update-([0-9a-f]{16}|[0-9a-f]{32})\.exe$' } | Sort-Object FullName | ForEach-Object { "$($_.FullName) $((Get-FileHash $_.FullName).Hash)" }) -join "`n"
}
function Get-Entries { return @(Get-ChildItem $uninstallKeys -ErrorAction SilentlyContinue | Where-Object { $_.PSChildName -like '*StretchPilot*' } | Get-ItemProperty) }
function Get-State { return "$(Get-Files $app)`n$(Get-Entries | ForEach-Object { "$($_.PSPath) $($_.DisplayName) $($_.DisplayVersion)" })`n$(Test-Path $shortcut)" }
# Exit 7: stopped before anything was replaced. Exit 3: the new program was tried in its folder and taken back.
function Assert-Refused([string]$what,[string[]]$arguments=$quiet,[string]$file=$Setup,[int]$expected=7) {
  $before=Get-State
  $code=Invoke-Program $file $arguments
  Assert ($code -eq $expected -and (Get-State) -eq $before) "setup refuses and changes nothing: $what (exit $code)"
}
# Exactly the files, the shortcut and the entry in Windows Settings that belong to this version.
function Assert-Installed([string]$when) {
  foreach ($name in 'StretchPilot.exe','README.md','LICENSE') {
    Assert ((Get-FileHash (Join-Path $app $name)).Hash -eq (Get-FileHash (Join-Path $stage $name)).Hash) "$name in place $when"
  }
  $names=@(Get-ChildItem $app -Force | Where-Object { $_.Name -cnotmatch '^update-([0-9a-f]{16}|[0-9a-f]{32})\.exe$' } | ForEach-Object { $_.Name } | Sort-Object)
  Assert (($names -join ' ') -eq 'LICENSE README.md StretchPilot.exe unins000.dat unins000.exe') "nothing else in the folder $when ($($names -join ' '))"
  $entries=@(Get-Entries)
  Assert ($entries.Count -eq 1) "one entry in Windows Settings $when"
  $entry=$entries[0]
  Assert ($entry.PSChildName -eq 'StretchPilotPreview_is1' -and $entry.DisplayName -eq "StretchPilot $version" -and $entry.DisplayVersion -eq $version -and $entry.Publisher -eq 'Abid Qayyum') "its name, version and publisher $when"
  Assert ($entry.DisplayIcon -eq $exe -and $entry.InstallLocation -eq "$app\" -and $entry.UninstallString -eq "`"$app\unins000.exe`"") "its icon, folder and uninstaller $when"
  $link=(New-Object -ComObject WScript.Shell).CreateShortcut($shortcut)
  $id=(New-Object -ComObject Shell.Application).NameSpace((Split-Path $shortcut)).ParseName((Split-Path $shortcut -Leaf)).ExtendedProperty('System.AppUserModel.ID')
  Assert ($link.TargetPath -eq $exe -and !$link.Arguments -and $link.WorkingDirectory -eq $app -and $id -eq 'StretchPilot.Desktop') "the shortcut in the Start menu $when"
}
# A setup like the real one, made from the same script, with a small program instead of
# StretchPilot: 'works', 'never' runs, fails once it is 'installed', or is 'stuck' there.
function New-Setup([string]$kind,[string]$number) {
  $root=Join-Path $env:RUNNER_TEMP "setup-$kind"
  $folder="$root\rust\installer"
  New-Item -ItemType Directory "$folder\stage" -Force | Out-Null
  Copy-Item "$PSScriptRoot\..\..\Pilot.ico" $root
  Copy-Item "$PSScriptRoot\Setup.iss" $folder
  Copy-Item "$stage\README.md","$stage\LICENSE" "$folder\stage"
  Add-Content "$folder\stage\README.md" $kind
  Set-Content "$root\program.rs" @'
fn main(){
    let installed=std::env::current_exe().unwrap().to_string_lossy().to_lowercase().contains("program files");
    if cfg!(stuck) && installed{std::thread::sleep(std::time::Duration::from_secs(150));}
    std::process::exit(i32::from(cfg!(never) || cfg!(installed) && installed))
}
'@
  rustc --cfg $kind -o "$folder\stage\StretchPilot.exe" "$root\program.rs" | Out-Host
  if ($LASTEXITCODE) { throw "The program of the setup '$kind' could not be made" }
  & $compiler /Q "/DAppVersion=$number" "$folder\Setup.iss" | Out-Host
  if ($LASTEXITCODE) { throw "The setup '$kind' could not be made" }
  return "$root\rust\StretchPilot-Setup.exe"
}
function Assert-Kept([string]$when) {
  foreach ($name in $userFiles.Keys) {
    Assert ((Get-FileHash (Join-Path $data $name)).Hash -eq $userFiles[$name]) "$name kept $when"
  }
}
function Add-Task([string]$name,[string]$program) {
  $action=New-ScheduledTaskAction -Execute $program -Argument '--login'
  Register-ScheduledTask -TaskName $name -Description 'StretchPilot interactive sign-in v1' -Action $action | Out-Null
}
function Test-Task([string]$name) { return $null -ne (Get-ScheduledTask -TaskName $name -ErrorAction SilentlyContinue) }
# The same script, folder and way of running it as in startup.rs.
function Invoke-SignIn([string]$operation) {
  $PSNativeCommandUseErrorActionPreference=$false
  $env:STRETCHPILOT_OPERATION=$operation
  Push-Location $app
  try { & "$env:SystemRoot\System32\WindowsPowerShell\v1.0\powershell.exe" -NoProfile -NonInteractive -Command $signIn | Out-Host } finally { Pop-Location }
  $answer=$LASTEXITCODE
  $global:LASTEXITCODE=0 # GitHub would take the last answer for a failed step
  return $answer
}
function Get-Sid([string]$user) {
  if ($user -like 'S-1-*') { return $user }
  return [Security.Principal.NTAccount]::new($user).Translate([Security.Principal.SecurityIdentifier]).Value
}
# The uninstaller continues from a temporary copy after the started program has ended.
function Uninstall([string]$gone=$app) {
  $code=Invoke-Program (Join-Path $app 'unins000.exe') $quiet
  if ($code -eq 0) { Wait-Until { !(Test-Path $gone) } "$gone to go" }
  return $code
}

# The program and the setup that people download
Add-Type -Namespace Test -Name Icons -MemberDefinition '[DllImport("shell32.dll",CharSet=CharSet.Unicode)] public static extern uint ExtractIconEx(string file,int index,IntPtr large,IntPtr small,uint count);'
foreach ($file in (Join-Path $stage 'StretchPilot.exe'),$Setup) {
  $info=[Diagnostics.FileVersionInfo]::GetVersionInfo($file)
  Assert ("$($info.FileVersion)".Trim() -eq $version -and "$($info.ProductVersion)".Trim() -eq $version) "$(Split-Path $file -Leaf) has the version $version"
  Assert ("$($info.FileDescription)".Trim() -like 'StretchPilot*' -and [Test.Icons]::ExtractIconEx($file,-1,[IntPtr]::Zero,[IntPtr]::Zero,0) -ge 1) "$(Split-Path $file -Leaf) has a description and an icon"
}
$compiler=Join-Path ${env:ProgramFiles(x86)} 'Inno Setup 6\ISCC.exe'
$works=New-Setup 'works' '2.0.0-beta.1'
$never=New-Setup 'never' '2.0.0-beta.1'
$late=New-Setup 'installed' '2.0.0-beta.1'
$stuck=New-Setup 'stuck' '2.0.0-beta.1'

# A PC that never had StretchPilot
Assert-Refused 'nothing installed and the program does not run' $quiet $never
Assert-Refused 'nothing installed and the program does not run in its folder' $quiet $late 3
Assert (!(Test-Path $app) -and !(Get-Entries) -and !(Test-Path $shortcut)) 'a failed first installation leaves nothing behind'
Assert ((Invoke-Program $Setup $quiet) -eq 0) 'first installation'
Assert-Installed 'after the first installation'
Assert (!(Test-Path $data)) 'the setup creates no user data'
Assert ((Uninstall) -eq 0) 'removed again'
Assert (!(Get-Entries) -and !(Test-Path $shortcut)) 'with its entry and shortcut'

# A PC with 1.3.0, its sign-in task, and data of both versions.
Assert ((Invoke-Program $Previous $quiet) -eq 0) '1.3.0 installed'
Assert (Test-Path "$app\Dashboard.ps1") '1.3.0 files present'
New-Item -ItemType Directory "$data\ModeBackups" -Force | Out-Null
Set-Content "$data\preferences.json" '{"sample":"1.3.0 settings"}'
Set-Content "$data\alpha3.json" '{"preset":1,"brightness":75,"detect":false,"hidden":false,"login":false,"updates":false}'
Set-Content "$data\ModeBackups\sample.json" '{"sample":"AMD backup"}'
$userFiles=@{}
foreach ($name in 'preferences.json','alpha3.json','ModeBackups\sample.json') { $userFiles[$name]=(Get-FileHash (Join-Path $data $name)).Hash }
$ownTask="StretchPilot-Login-$sid"
$otherTask='StretchPilot-Login-S-1-0-0'
Add-Task $ownTask $exe
Add-Task $otherTask (Join-Path $env:SystemRoot 'System32\where.exe')

foreach ($name in 'StretchPilotAlpha3Dashboard','StretchPilotDashboard','ValorantStretchV2') {
  $mutex=[Threading.Mutex]::new($false,"Local\$name")
  Assert-Refused "$name exists"
  $mutex.Dispose()
}
Set-Content $record '{}'
Assert-Refused 'a recovery is pending'
Remove-Item $record
Assert-Refused 'another folder' ($quiet+"/DIR=`"$env:RUNNER_TEMP\Elsewhere`"")
Assert (!(Test-Path "$env:RUNNER_TEMP\Elsewhere")) 'nothing in the other folder'
$game=Join-Path $env:RUNNER_TEMP 'VALORANT.exe'
Copy-Item "$env:SystemRoot\System32\ping.exe" $game
$running=Start-Process $game -ArgumentList '-n','600','127.0.0.1' -PassThru
Assert-Refused 'VALORANT is open'
if (!$running.HasExited) { $running.Kill(); $running.WaitForExit() } else { throw 'The stand-in for VALORANT ended too early' }
# The new program fails its check before, or only after it took the place of 1.3.0. Both times 1.3.0 is whole again.
Assert-Refused 'the new program does not run' $quiet $never
Assert-Refused 'the new program does not run in its folder, over 1.3.0' $quiet $late 3
Assert-Refused 'the same in an update from inside the app' ($quiet+'/UPDATE=1') $late 3
Assert (@(Get-Process StretchPilot -ErrorAction SilentlyContinue).Count -eq 0) 'a program that failed its check is not opened'

# An update as the app starts it: from its own folder, while the app is still closing.
$package=Join-Path $app 'update-18a6f0c2b3d4e5f6.exe'
Copy-Item $Setup $package
$hold="`$m=[Threading.Mutex]::new(`$false,'Local\StretchPilotAlpha3Dashboard');Start-Sleep 8;`$m.Dispose()"
$closing=Start-Process pwsh -ArgumentList '-NoProfile','-Command',$hold -PassThru
Wait-Until { Test-Mutex 'StretchPilotAlpha3Dashboard' } 'the stand-in for the app'
$code=Invoke-Program $package @('/SILENT','/NORESTART',"/UPDATE=$($closing.Id)")
Assert ($code -eq 0 -and $closing.HasExited) 'the update waited for the app to close'
Assert-Installed 'after the update from 1.3.0'
Wait-Until { Test-Mutex 'StretchPilotAlpha3Dashboard' } 'the new version to open'
Start-Sleep 3
$opened=@(Get-Process StretchPilot -ErrorAction SilentlyContinue)
Assert ($opened.Count -eq 1 -and $opened[0].Path -eq $exe) 'the new version opened once'
Assert-Refused 'the new version is open'
$opened | Stop-Process -Force
Wait-Until { !(Test-Mutex 'StretchPilotAlpha3Dashboard') } 'the new version to end'
Assert-Kept 'after the update'
Assert ((Test-Task $ownTask) -and (Test-Task $otherTask)) 'sign-in tasks kept after the update'
Assert ((Invoke-Program $Setup $quiet) -eq 0) 'installing the same version again works'
Assert (@(Get-Process StretchPilot -ErrorAction SilentlyContinue).Count -eq 0) 'a quiet install opens nothing'
Assert-Installed 'after installing again'

# The first sign-in after the update from 1.3.0, with its task and without settings of 2.0.
# The app has to open, not end without a word. Without the task it still ends.
Move-Item "$data\alpha3.json" "$env:RUNNER_TEMP\alpha3.json"
$signedIn=Start-Process $exe -ArgumentList '--login' -PassThru
Wait-Until { Test-Mutex 'StretchPilotAlpha3Dashboard' } 'the app to open at the first sign-in'
Start-Sleep 3
Assert (!$signedIn.HasExited -and (Test-Task $ownTask)) 'the sign-in choice of 1.3.0 still counts'
$signedIn | Stop-Process -Force
Wait-Until { !(Test-Mutex 'StretchPilotAlpha3Dashboard') } 'that app to end'
$kept=Export-ScheduledTask -TaskName $ownTask
Unregister-ScheduledTask -TaskName $ownTask -Confirm:$false
$code=Invoke-Program $exe @('--login')
Assert ($code -eq 0) 'without a task a start at sign-in still ends at once'
Register-ScheduledTask -TaskName $ownTask -Xml $kept | Out-Null
Assert (!(Test-Path "$data\alpha3.json")) 'neither start saved any settings'
Move-Item "$env:RUNNER_TEMP\alpha3.json" "$data\alpha3.json"

# Repair: a damaged program, a missing file and leftovers of 1.3.0
Set-Content $exe 'damaged'
Remove-Item "$app\README.md"
Set-Content "$app\Dashboard.ps1" 'left over'
Assert ((Invoke-Program $Setup $quiet) -eq 0) 'installing over a damaged copy'
Assert-Installed 'after the repair'
# The program is gone, and only it could finish a recovery. So this must not be refused.
Remove-Item $exe
Set-Content $record '{}'
Assert ((Invoke-Program $Setup $quiet) -eq 0 -and (Get-Content $record -Raw).Trim() -eq '{}') 'a missing program can be put back during a recovery'
Remove-Item $record
Assert-Installed 'after putting it back'

# An earlier 2.0, and an installation over it that ends in the middle as in a power cut:
# the program is replaced, nothing else is.
Assert ((Invoke-Program $works $quiet) -eq 0 -and (Get-Entries)[0].DisplayVersion -eq '2.0.0-beta.1') 'an earlier version installed'
Assert-Refused 'the new program does not run in its folder, over an earlier 2.0' $quiet $late 3
$half=(Get-FileHash "$env:RUNNER_TEMP\setup-stuck\rust\installer\stage\StretchPilot.exe").Hash
$cut=Start-Process $stuck -ArgumentList $quiet -PassThru
Wait-Until { @(Get-Process StretchPilot -ErrorAction SilentlyContinue | Where-Object { $_.Path -eq $exe }).Count -eq 1 } 'the check of the installed program'
taskkill /F /T /PID $cut.Id | Out-Host
Get-Process StretchPilot -ErrorAction SilentlyContinue | Stop-Process -Force
Wait-Until { @(Get-Process StretchPilot,'StretchPilot-Setup*' -ErrorAction SilentlyContinue).Count -eq 0 } 'the interrupted setup to end'
Assert ((Get-FileHash $exe).Hash -eq $half -and (Get-Entries)[0].DisplayVersion -eq '2.0.0-beta.1') 'the installation was interrupted halfway'
Assert ((Invoke-Program $Setup $quiet) -eq 0) 'installing again after an interruption'
Assert-Installed 'after the interrupted installation'
Assert-Kept 'after every repair'
Assert ((Test-Task $ownTask) -and (Test-Task $otherTask)) 'sign-in tasks kept after every repair'

foreach ($argument in '--self-test','--ui-test') {
  $old=$env:LOCALAPPDATA
  $env:LOCALAPPDATA=Join-Path $env:RUNNER_TEMP 'Isolated'
  New-Item -ItemType Directory $env:LOCALAPPDATA -Force | Out-Null
  try { $code=Invoke-Program $exe @($argument) } finally { $env:LOCALAPPDATA=$old }
  Assert ($code -eq 0) "installed program passes $argument"
}

# Starting at sign-in. So far this is the task of 1.3.0, which has to be accepted.
$signIn=Get-Content "$PSScriptRoot\..\src\login.ps1" -Raw
$on,$off=10,11
Assert ((Invoke-SignIn 'read') -eq $on) 'the sign-in task of 1.3.0 is recognised'
Assert ((Invoke-SignIn 'remove') -eq $off -and !(Test-Task $ownTask)) 'sign-in turned off'
foreach ($operation in 'read','remove') { Assert ((Invoke-SignIn $operation) -eq $off) "$operation without a task" }
foreach ($operation in '','READ','delete') {
  Assert ((Invoke-SignIn $operation) -notin $on,$off -and !(Test-Task $ownTask)) "unknown operation '$operation' refused"
}
foreach ($time in 'once','twice') { Assert ((Invoke-SignIn 'add') -eq $on) "sign-in turned on $time" }
$task=Get-ScheduledTask -TaskName $ownTask
$action,$start,$options=$task.Actions[0],$task.Triggers[0],$task.Settings
Assert (@($task.Actions).Count -eq 1 -and $action.Execute -eq $exe -and $action.Arguments -eq '--login' -and $action.WorkingDirectory -eq $app) 'the task opens the installed program'
Assert ($task.Principal.LogonType -eq 'Interactive' -and $task.Principal.RunLevel -eq 'Highest' -and (Get-Sid $task.Principal.UserId) -eq $sid) 'as this user, with administrator rights'
Assert (@($task.Triggers).Count -eq 1 -and $start.CimClass.CimClassName -eq 'MSFT_TaskLogonTrigger' -and $start.Delay -eq 'PT12S' -and (Get-Sid $start.UserId) -eq $sid) 'twelve seconds after this user signs in'
Assert (!$options.DisallowStartIfOnBatteries -and !$options.StopIfGoingOnBatteries -and $options.ExecutionTimeLimit -eq 'PT0S' -and $options.MultipleInstances -eq 'IgnoreNew' -and $options.Priority -eq 5) 'also on battery, once, without a time limit'
Disable-ScheduledTask -TaskName $ownTask | Out-Null
Assert ((Invoke-SignIn 'read') -eq $off) 'a disabled task counts as off'
Assert ((Invoke-SignIn 'add') -eq $on -and (Get-ScheduledTask -TaskName $ownTask).Settings.Enabled) 'and is turned on again'
Unregister-ScheduledTask -TaskName $ownTask -Confirm:$false
Add-Task $ownTask (Join-Path $env:SystemRoot 'System32\where.exe')
$foreign=Export-ScheduledTask -TaskName $ownTask
foreach ($operation in 'read','add','remove') {
  Assert ((Invoke-SignIn $operation) -notin $on,$off -and (Export-ScheduledTask -TaskName $ownTask) -eq $foreign) "a task of another program is left alone: $operation"
}
Unregister-ScheduledTask -TaskName $ownTask -Confirm:$false
Assert ((Invoke-SignIn 'add') -eq $on) 'sign-in is on, for the removal below'

# Removing it is refused while the display may still need it.
Set-Content $record '{}'
$code=Uninstall
Assert ($code -ne 0 -and (Test-Path $exe) -and (Test-Path $record)) "uninstall refuses while a recovery is pending (exit $code)"
Remove-Item $record
$mutex=[Threading.Mutex]::new($false,'Local\ValorantStretchV2')
$code=Uninstall
Assert ($code -ne 0 -and (Test-Path $exe)) "uninstall refuses during a session (exit $code)"
$mutex.Dispose()
Assert ((Test-Task $ownTask)) 'refused uninstall keeps the sign-in task'

if (!(Test-Path $runKey)) { New-Item $runKey | Out-Null }
Set-ItemProperty $runKey $runName "`"$exe`" --login"
# Used setups go. Everything else that somebody put there stays, and the folder with it.
Copy-Item $Setup $package -Force
Set-Content "$app\update-0123456789abcdef0123456789abcdef.exe" 'used by 1.3.0'
$foreignFiles='notes.txt','update-notes.exe','update-1f.exe','update-28A6F0C2B3D4E5F6.exe','update-38a6f0c2b3d4e5f67.exe','update-48a6f0c2b3d4e5f6.exe.bak','update-58a6f0c2b3d4e5f6.exe\inside.txt'
New-Item -ItemType Directory "$app\update-58a6f0c2b3d4e5f6.exe" | Out-Null
foreach ($name in $foreignFiles) { Set-Content "$app\$name" $name }
New-Item -ItemType SymbolicLink "$app\update-68a6f0c2b3d4e5f6.exe" -Target "$app\notes.txt" | Out-Null
Assert ((Uninstall "$app\unins000.exe") -eq 0) 'uninstall finished'
Start-Sleep 2
$left=@(Get-ChildItem $app -Recurse -Force | Where-Object { $_.Name -ne 'update-58a6f0c2b3d4e5f6.exe' } | ForEach-Object { $_.FullName.Substring($app.Length+1) } | Sort-Object)
Assert (!(Compare-Object $left ($foreignFiles+'update-68a6f0c2b3d4e5f6.exe'))) "used setups removed, other files kept: $($left -join ', ')"
foreach ($name in $foreignFiles) { Assert ((Get-Content "$app\$name") -eq $name) "$name unchanged" }
Remove-Item $app -Recurse -Force
Assert (!(Get-Entries)) 'the entry in Windows Settings is gone'
Wait-Until { !(Test-Task $ownTask) } 'its own sign-in task to go'
Assert (!(Test-Path "$env:ProgramData\Microsoft\Windows\Start Menu\Programs\StretchPilot.lnk")) 'shortcut removed'
Assert (!(Test-Task $ownTask) -and (Test-Task $otherTask)) 'only its own sign-in task removed'
Assert ($null -eq (Get-ItemProperty $runKey).$runName) 'its own sign-in entry removed'
Assert-Kept 'after uninstalling'

# A PC without StretchPilot, but with an open recovery. Installing is the way out.
Set-Content $record '{}'
Assert ((Invoke-Program $Setup $quiet) -eq 0) 'installing again is possible while a recovery is pending'
Assert-Installed 'while a recovery is pending'
Assert ((Get-Content $record -Raw).Trim() -eq '{}') 'the recovery record is untouched'
Remove-Item $record
$other="`"$env:ProgramFiles\Another copy\StretchPilot.exe`" --login"
Set-ItemProperty $runKey $runName $other
Copy-Item $Setup $package
Assert ((Uninstall) -eq 0) 'second uninstall finished, program folder removed with the used setup file'
Assert ((Get-ItemProperty $runKey).$runName -eq $other) 'the sign-in entry of another copy is kept'
Assert-Kept 'at the end'
Write-Host 'All installer checks passed'
