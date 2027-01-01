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
# Without the used setup file, which the new version deletes in its own time.
function Get-Files([string]$folder) {
  if (!(Test-Path $folder)) { return '' }
  return (Get-ChildItem $folder -Recurse -File -Exclude 'update-*.exe' | Sort-Object FullName | ForEach-Object { "$($_.FullName) $((Get-FileHash $_.FullName).Hash)" }) -join "`n"
}
function Assert-Refused([string]$what,[string[]]$arguments=$quiet) {
  $before=Get-Files $app
  $code=Invoke-Program $Setup $arguments
  Assert ($code -ne 0 -and (Get-Files $app) -eq $before) "setup refuses and changes nothing: $what (exit $code)"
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
function Uninstall {
  $code=Invoke-Program (Join-Path $app 'unins000.exe') $quiet
  if ($code -eq 0) { Wait-Until { !(Test-Path $app) } 'the program folder to go' }
  return $code
}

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
if (!$running.HasExited) { $running.Kill() } else { throw 'The stand-in for VALORANT ended too early' }

# An update as the app starts it: from its own folder, while the app is still closing.
$package=Join-Path $app 'update-1f.exe'
Copy-Item $Setup $package
$hold="`$m=[Threading.Mutex]::new(`$false,'Local\StretchPilotAlpha3Dashboard');Start-Sleep 8;`$m.Dispose()"
$closing=Start-Process pwsh -ArgumentList '-NoProfile','-Command',$hold -PassThru
Wait-Until { Test-Mutex 'StretchPilotAlpha3Dashboard' } 'the stand-in for the app'
$code=Invoke-Program $package @('/SILENT','/NORESTART',"/UPDATE=$($closing.Id)")
Assert ($code -eq 0 -and $closing.HasExited) 'the update waited for the app to close'
Assert ((Get-FileHash $exe).Hash -eq (Get-FileHash "$PSScriptRoot\stage\StretchPilot.exe").Hash) 'new program in place'
foreach ($name in 'Dashboard.ps1','Engine.ps1','View.xaml','DisplayBridge.dll','StretchPilot.cmd','Pilot.ico','RELEASE.md') {
  Assert (!(Test-Path (Join-Path $app $name))) "$name of 1.3.0 removed"
}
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
Copy-Item $Setup $package -Force
Assert ((Uninstall) -eq 0) 'uninstall finished, program folder removed with the used setup file'
Wait-Until { !(Test-Task $ownTask) } 'its own sign-in task to go'
Assert (!(Test-Path "$env:ProgramData\Microsoft\Windows\Start Menu\Programs\StretchPilot.lnk")) 'shortcut removed'
Assert (!(Test-Task $ownTask) -and (Test-Task $otherTask)) 'only its own sign-in task removed'
Assert ($null -eq (Get-ItemProperty $runKey).$runName) 'its own sign-in entry removed'
Assert-Kept 'after uninstalling'

# A PC without StretchPilot, but with an open recovery. Installing is the way out.
Set-Content $record '{}'
Assert ((Invoke-Program $Setup $quiet) -eq 0) 'installing again is possible while a recovery is pending'
Assert ((Get-Content $record -Raw).Trim() -eq '{}') 'the recovery record is untouched'
Remove-Item $record
$other="`"$env:ProgramFiles\Another copy\StretchPilot.exe`" --login"
Set-ItemProperty $runKey $runName $other
Assert ((Uninstall) -eq 0) 'second uninstall finished'
Assert ((Get-ItemProperty $runKey).$runName -eq $other) 'the sign-in entry of another copy is kept'
Assert-Kept 'at the end'
Write-Host 'All installer checks passed'
