# Updates the installed release from inside the app, as a user would, while this PC plays GitHub. It changes the
# hosts file and the trusted certificates, and puts both back. It only runs on a GitHub runner.
param(
  [string]$Setup,
  # Hash of the released program
  [string]$Tested,
  # Folder with the source of version 99.0.0, its setup and its program in installer\stage
  [string]$Newer,
  # Only put the hosts file and the certificates back
  [switch]$Restore
)
$ErrorActionPreference='Stop'
if ($env:GITHUB_ACTIONS -ne 'true' -or $env:RUNNER_ENVIRONMENT -ne 'github-hosted') { throw 'This rehearsal only runs on a GitHub runner.' }

$hosts=Join-Path $env:SystemRoot 'System32\drivers\etc\hosts'
$original=Join-Path $env:RUNNER_TEMP 'hosts-before-rehearsal'
$subject='CN=StretchPilot update rehearsal'
function Open-Roots {
  # Of the computer. Adding to those of the user would open a question.
  $store=[Security.Cryptography.X509Certificates.X509Store]::new('Root','LocalMachine')
  $store.Open('ReadWrite')
  return $store
}
function Restore-GitHub {
  $left=@()
  try {
    if (Test-Path $original) {
      for ($i=0; $i -lt 20; $i++) {
        try { [IO.File]::WriteAllBytes($hosts,[IO.File]::ReadAllBytes($original)); break } catch { Start-Sleep -Milliseconds 250 }
      }
      if ((Get-FileHash $hosts).Hash -ne (Get-FileHash $original).Hash) { $left+='the hosts file' }
    }
  } catch { $left+='the hosts file' }
  try {
    $store=Open-Roots
    try {
      foreach ($one in @($store.Certificates | Where-Object { $_.Subject -eq $subject })) { $store.Remove($one) }
      if (@($store.Certificates | Where-Object { $_.Subject -eq $subject })) { $left+='the certificate' }
    } finally { $store.Dispose() }
  } catch { $left+='the certificate' }
  ipconfig /flushdns | Out-Null
  $global:LASTEXITCODE=0
  if ($left) { throw "Could not put back $($left -join ' and ')" }
  Write-Host 'OK the hosts file and the certificates are as before'
}
if ($Restore) { Restore-GitHub; exit 0 }

$app=Join-Path $env:ProgramFiles 'StretchPilot'
$exe=Join-Path $app 'StretchPilot.exe'
$data=Join-Path $env:LOCALAPPDATA 'StretchPilot'
$record=Join-Path $data 'recovery.json'
$new="$Newer\StretchPilot-Setup.exe"
$newProgram="$Newer\installer\stage\StretchPilot.exe"
$task='StretchPilot-Login-'+[Security.Principal.WindowsIdentity]::GetCurrent().User.Value
$offer='v99.0.0'
$pictures=(New-Item -ItemType Directory "$env:RUNNER_TEMP\pictures" -Force).FullName
. "$PSScriptRoot\github-stand-in.ps1"

$clock=[Diagnostics.Stopwatch]::StartNew()
function Assert([bool]$ok,[string]$what) {
  if (!$ok) { throw "FAILED $what" }
  Write-Host "OK $what"
}
# Every wait ends, and together they end before the time limit of the step in the workflow.
function Wait-Until([scriptblock]$test,[string]$what,[int]$seconds=30) {
  $end=$clock.Elapsed.TotalSeconds+$seconds
  while (!(& $test)) {
    if ($clock.Elapsed.TotalMinutes -gt 9) { throw "FAILED the whole rehearsal took too long, while waiting for $what" }
    if ($clock.Elapsed.TotalSeconds -gt $end) { throw "FAILED waiting $seconds seconds for $what" }
    Start-Sleep -Milliseconds 50
  }
}
function Get-Apps { return @(Get-Process StretchPilot -ErrorAction SilentlyContinue) }
function Get-Used { return @(Get-ChildItem $app -Filter 'update-*' -ErrorAction SilentlyContinue) }
# A setup that the app started. Its second process, which does the work, runs from a temporary folder.
function Get-Setups { return @(Get-Process 'update-*' -ErrorAction SilentlyContinue | Where-Object { $_.Path -like "$app\*" }) }
function Get-State([string]$folder) {
  return (Get-ChildItem $folder -Recurse -File | Sort-Object FullName | ForEach-Object { "$($_.FullName) $((Get-FileHash $_.FullName).Hash)" }) -join "`n"
}
# The windows of the app: the hidden one that takes the number of an action, the dashboard, and a question.
function Find-Window([int]$id,[string]$class,[string]$title) {
  return [StandInWindows]::Of($id) | Where-Object { [StandInWindows]::Class($_) -ceq $class -and [StandInWindows]::Text($_) -clike $title } | Select-Object -First 1
}
function Get-Tray([int]$id) { return Find-Window $id 'StretchPilotAlpha3' 'StretchPilot.Tray.3' }
function Get-Dashboard([int]$id) { return Find-Window $id 'StretchPilotAlpha3' 'StretchPilot * for VALORANT' }
function Get-Question([int]$id) { return Find-Window $id '#32770' '*' }
# 0xFFFF is the text in a message box.
function Get-Words($question) { return [StandInWindows]::Text([StandInWindows]::Item($question,0xFFFF)) }
$about,$check,$install,$quit=15,62,64,74
function Send-Action([int]$number) {
  # WM_APP+2, see ACTION in gui.rs
  if (![StandInWindows]::Post($tray,0x8002,$number)) { throw "FAILED the app does not take action $number" }
}
function Test-Button([int]$number) { return [StandInWindows]::Enabled($dashboard,$number) }
function Save-Picture([string]$name) {
  # To look at the message, which is drawn and not readable from outside. Never a reason to fail.
  try {
    Add-Type -AssemblyName System.Drawing
    $size=[StandInWindows]::Size($dashboard)
    $image=[Drawing.Bitmap]::new($size[0],$size[1])
    $canvas=[Drawing.Graphics]::FromImage($image)
    $place=$canvas.GetHdc()
    $null=[StandInWindows]::PrintWindow($dashboard,$place,2)
    $canvas.ReleaseHdc($place)
    $image.Save("$pictures\update-$name.png",[Drawing.Imaging.ImageFormat]::Png)
    $canvas.Dispose(); $image.Dispose()
  } catch { Write-Host "No picture of $name. $($_.Exception.Message)" }
}
# Presses Install update and answers the question: 6 is Yes, 7 is No.
function Invoke-Install([int]$answer) {
  Wait-Until { Test-Button $install } 'the button Install update'
  Send-Action $install
  Wait-Until { Get-Question $process.Id } 'the question before an update'
  $question=Get-Question $process.Id
  $words=Get-Words $question
  if ($words -notlike "Install $offer`?*") { throw "FAILED unexpected question: $words" }
  $null=[StandInWindows]::Post($question,0x111,$answer)
  Wait-Until { !(Get-Question $process.Id) } 'the question to close'
}
# What the app has to ask for, in this order, until the whole setup has arrived.
$toSums="github.com$releases/latest","github.com$releases/download/$offer/SHA256.txt","$assets/sums?sp=r&sig=rehearsal"
$toSetup="github.com$releases/download/$offer/StretchPilot-Setup.exe","$assets/setup?sp=r&sig=rehearsal"
function Assert-Refused([string]$name,[string]$what,$play,[string[]]$requests,[scriptblock]$during) {
  $before=Get-State $app
  $server.Play($play)
  Invoke-Install 6
  if ($during) {
    Wait-Until { $server.Holding.WaitOne(0) } 'the download to be half done'
    & $during
    $null=$server.Release.Set()
  }
  Wait-Until { $server.Requests().Count -ge $requests.Count } "the requests: $what"
  Start-Sleep -Milliseconds 500 # the buttons are off by now, and come back with the result
  Wait-Until { Test-Button $check } "the end of the attempt: $what"
  Save-Picture $name
  Assert (($server.Requests() -join "`n") -ceq ($requests -join "`n")) "asked as expected: $what"
  Start-Sleep 1
  Assert (!$process.HasExited) "the app stays open: $what"
  Assert (!(Get-Setups)) "no setup runs: $what"
  Assert ((Get-State $app) -ceq $before) "nothing was changed: $what"
}

$server=$null
$trusted=$null
$process=$null
try {
  # Everything that can be wrong with the surroundings, before anything is changed
  if ((Get-Process -Id $PID).SessionId -eq 0) { throw 'This runner has no interactive session. The app refuses to look for updates there.' }
  foreach ($file in $Setup,$new,$newProgram) { if (!$file -or !(Test-Path $file)) { throw "Missing file: $file" } }
  if ((Get-FileHash $newProgram).Hash -eq $Tested) { throw 'The newer version is the same program' }
  if ((Test-Path $app) -or (Get-Apps)) { throw 'StretchPilot is still on this PC' }

  # The released program, with settings, an AMD backup and the sign-in task
  if (Test-Path $data) { Remove-Item $data -Recurse -Force }
  New-Item -ItemType Directory "$data\ModeBackups" -Force | Out-Null
  Set-Content "$data\alpha3.json" '{"preset":1,"brightness":75,"detect":false,"hidden":false,"login":false,"updates":false}'
  Set-Content "$data\preferences.json" '{"sample":"1.3.0 settings"}'
  Set-Content "$data\ModeBackups\sample.json" '{"sample":"AMD backup"}'
  $kept=@{}
  foreach ($name in 'alpha3.json','preferences.json','ModeBackups\sample.json') { $kept[$name]=(Get-FileHash "$data\$name").Hash }
  $first=Start-Process $Setup -ArgumentList '/VERYSILENT','/SUPPRESSMSGBOXES','/NORESTART' -PassThru
  $null=$first.Handle
  if (!$first.WaitForExit(120000)) { $first.Kill(); throw 'FAILED the first setup did not finish' }
  Assert ($first.ExitCode -eq 0 -and (Get-FileHash $exe).Hash -eq $Tested) 'the released program is installed'
  $action=New-ScheduledTaskAction -Execute $exe -Argument '--login' -WorkingDirectory $app
  Register-ScheduledTask -TaskName $task -Description 'StretchPilot interactive sign-in v1' -Action $action -Force | Out-Null
  $signIn=Export-ScheduledTask -TaskName $task

  # From here on this PC is GitHub.
  $certificate=New-StandInCertificate 'github.com','*.githubusercontent.com',$elsewhere
  try { $server=[StandInServer]::new($certificate,443) }
  catch { throw "FAILED port 443 is taken: $(Get-NetTCPConnection -LocalPort 443 -State Listen -ErrorAction SilentlyContinue | ForEach-Object { (Get-Process -Id $_.OwningProcess).Name }). $($_.Exception.Message)" }
  [IO.File]::WriteAllBytes($original,[IO.File]::ReadAllBytes($hosts))
  $trusted=[Security.Cryptography.X509Certificates.X509Certificate2]::new($certificate.RawData) # without the key
  $store=Open-Roots
  try { $store.Add($trusted) } finally { $store.Dispose() }
  [IO.File]::AppendAllText($hosts,"`r`n"+(($('github.com',$assets,$elsewhere) | ForEach-Object { "127.0.0.1 $_" }) -join "`r`n")+"`r`n")
  ipconfig /flushdns | Out-Null
  foreach ($name in 'github.com',$assets,$elsewhere) {
    Wait-Until { try { "$([Net.Dns]::GetHostAddresses($name))" -ceq '127.0.0.1' } catch { $false } } "$name to lead to this PC"
  }
  $setupBytes=[IO.File]::ReadAllBytes($new)
  function New-Play { return ,(New-Release $offer $setupBytes) }

  $process=Start-Process $exe -WorkingDirectory $app -PassThru
  $null=$process.Handle
  Wait-Until { (Get-Tray $process.Id) -and (Get-Dashboard $process.Id) } 'the app to open'
  $tray=Get-Tray $process.Id
  Send-Action $about
  $dashboard=Get-Dashboard $process.Id
  Assert (!(Test-Button $install)) 'nothing to install before checking'
  $server.Play((New-Play))
  Send-Action $check
  Wait-Until { Test-Button $install } 'the newer version to be offered'
  Assert (($server.Requests() -join ' ') -ceq $toSums[0]) 'looking for an update asks for one page'
  Save-Picture 'offered'
  $server.Play((New-Play))
  Invoke-Install 7
  Start-Sleep 2
  Assert (!$server.Requests() -and !(Get-Used)) 'after No, nothing is downloaded'

  # The refusals. Each differs in one thing from the update that works below.
  $play=New-Play
  $play[$toSums[0]].Location="https://github.com$releases/tag/v99.0.1"
  Assert-Refused 'other-version' 'another version than the one agreed to' $play $toSums[0]

  $play=New-Play
  $null=$play.Remove($toSums[1])
  Assert-Refused 'no-checksums' 'a release without checksums' $play $toSums[0,1]

  $play=New-Play
  $play[$toSums[2]].Body=[Text.Encoding]::ASCII.GetBytes("$(Get-Sum $setupBytes)  StretchPilot-99.0.0-win64.zip`r`n")
  Assert-Refused 'setup-not-listed' 'checksums that do not name the setup' $play $toSums

  $play=New-Play
  $play[$toSums[2]].Body=[Text.Encoding]::ASCII.GetBytes("$('0'*64)  StretchPilot-Setup.exe`r`n")
  Assert-Refused 'wrong-checksum' 'a wrong checksum' $play ($toSums+$toSetup)

  $changed=[byte[]]$setupBytes.Clone()
  $changed[$changed.Length-1000]=$changed[$changed.Length-1000] -bxor 1
  $play=New-Play
  $play[$toSetup[1]].Body=$changed
  Assert-Refused 'changed-download' 'one changed bit in the download' $play ($toSums+$toSetup)

  $play=New-Play
  $play[$toSetup[1]].Send=$setupBytes.Length-1000
  Assert-Refused 'short-download' 'a download that breaks off' $play ($toSums+$toSetup)

  # The right file with the right checksum, from a server that Windows trusts
  $play=New-Play
  $play[$toSetup[0]].Location="https://$elsewhere/setup"
  $play["$elsewhere/setup"]=New-Answer @{Body=$setupBytes}
  Assert-Refused 'other-host' 'a download from another address' $play ($toSums+$toSetup[0]+"$elsewhere/setup")

  $play=New-Play
  $play[$toSetup[1]].Hold=$true
  Assert-Refused 'recovery' 'a recovery that is pending after the download' $play ($toSums+$toSetup+$toSums[0]) { Set-Content $record '{}' }
  Assert ((Get-Content $record -Raw).Trim() -eq '{}') 'the recovery record is untouched'
  Remove-Item $record

  # The update that works
  $server.Play((New-Play))
  Invoke-Install 6
  Wait-Until { Get-Setups } 'the new setup to start' 60
  $running=@(Get-Setups)[0]
  $null=$running.Handle
  Assert (!$process.HasExited) 'the setup starts while the app is still open'
  Assert (($server.Requests() -join "`n") -ceq (($toSums+$toSetup+$toSums[0]) -join "`n")) 'asked as expected: the update that works'
  $used=Get-Used
  Assert ($used.Count -eq 1 -and $used[0].Name -cmatch '^update-([0-9a-f]{16}|[0-9a-f]{32})\.exe$') "saved under a name that is cleaned up later: $($used.Name)"
  Assert ((Get-FileHash $used[0].FullName).Hash -eq (Get-FileHash $new).Hash) 'the setup that runs is the published one'
  Wait-Until { $process.HasExited } 'the app to close for the setup'
  Wait-Until { $running.HasExited } 'the setup to finish' 120
  Assert ($running.ExitCode -eq 0) "the setup succeeded (exit $($running.ExitCode))"
  Assert ((Get-FileHash $exe).Hash -eq (Get-FileHash $newProgram).Hash) 'the newer program is in place'
  Wait-Until { (Get-Apps) -and (Get-Dashboard (Get-Apps)[0].Id) } 'the new version to open'
  Wait-Until { !(Get-Used) } 'the new version to delete the used setup'
  $opened=Get-Apps
  Assert ($opened.Count -eq 1 -and $opened[0].Path -eq $exe -and $opened[0].Id -ne $process.Id) 'the new version opened once'
  Assert ((Get-Content "$data\alpha3.log" -Raw) -cmatch 'StretchPilot Rust 99\.0\.0\r?\n') 'and wrote its version into the log'
  foreach ($name in $kept.Keys) { Assert ((Get-FileHash "$data\$name").Hash -eq $kept[$name]) "$name kept" }
  Assert ((Export-ScheduledTask -TaskName $task) -ceq $signIn) 'the sign-in choice is kept'
  Assert (!(Test-Path $record)) 'no recovery is pending'
  $tray=Get-Tray $opened[0].Id
  $null=$opened[0].Handle
  Send-Action $quit
  Wait-Until { $opened[0].HasExited } 'the new version to quit'
  Write-Host "The whole update was rehearsed in $([int]$clock.Elapsed.TotalSeconds) seconds"
} catch {
  # The end of the log is public on the page of the run, so this is short and the reason comes last.
  $reason=$_
  try {
    if ($server) {
      Write-Host "Asked: $($server.Requests() -join ' | ')"
      Write-Host "Server: $(@($server.Problems() | Select-Object -Last 5) -join ' | ')"
    }
    foreach ($one in Get-Process StretchPilot,'update-*','StretchPilot-Setup*' -ErrorAction SilentlyContinue) {
      Write-Host "Running: $($one.ProcessName) $($one.Id)"
      foreach ($window in [StandInWindows]::Of($one.Id)) {
        if ([StandInWindows]::Class($window) -eq '#32770') { Write-Host "  Question: $(Get-Words $window)" }
      }
    }
    Write-Host "In the folder: $((Get-ChildItem $app -ErrorAction SilentlyContinue).Name -join ' ')"
    if (Test-Path "$data\alpha3.log") { Get-Content "$data\alpha3.log" -Tail 5 | Out-Host }
  } catch { Write-Host "No more details. $($_.Exception.Message)" }
  # Said here as well, because putting things back below may fail with a reason of its own.
  Write-Host "Reason: $reason"
  throw $reason
} finally {
  if ($server) { $server.Stop() }
  # Nothing of this rehearsal may run on.
  Get-Process StretchPilot,'update-*' -ErrorAction SilentlyContinue | Stop-Process -Force -ErrorAction SilentlyContinue
  Restore-GitHub
  if ($certificate) { $certificate.Dispose() }
}
