# Checks the files of a release, and the workflow that publishes them, before anything leaves the runner.
# It only reads, so it runs on any PC.
param(
  [string]$Folder=(Split-Path $PSScriptRoot),
  # Hash of the program right after it passed its own checks
  [Parameter(Mandatory)][string]$Tested,
  # Set on GitHub for a tag
  [string]$Tag=$(if ($env:GITHUB_REF_TYPE -eq 'tag') { $env:GITHUB_REF_NAME })
)
$ErrorActionPreference='Stop'
Set-StrictMode -Version 2
$root=Split-Path $Folder
$problems=New-Object Collections.Generic.List[string]
function Assert([bool]$ok,[string]$what) {
  if ($ok) { Write-Host "OK $what" } else { Write-Host "FAILED $what"; $problems.Add($what) }
}
function Read-Text([string]$path) { return [IO.File]::ReadAllText($path).Replace("`r`n","`n") }
function Get-Sha([string]$path) { return (Get-FileHash $path -Algorithm SHA256).Hash }

$version=[regex]::Match((Read-Text "$Folder\Cargo.toml"),'(?m)^version = "(.+)"$').Groups[1].Value
Assert ($version -match '^\d+\.\d+\.\d+(-beta\.\d+)?$') "version $version"
$title='StretchPilot '+($version -replace '-beta\.',' Beta ')
$program,$setup,$zip="$Folder\StretchPilot-Beta.exe","$Folder\StretchPilot-Setup.exe","$Folder\StretchPilot-$version-win64.zip"

# One version everywhere
if ($Tag) { Assert ($Tag -ceq "v$version") "tag $Tag belongs to $version" }
Assert ((Read-Text "$Folder\Cargo.lock").Contains("name = `"stretchpilot-alpha`"`nversion = `"$version`"")) 'Cargo.lock has the version'
foreach ($file in $program,$setup) {
  $shown=([Diagnostics.FileVersionInfo]::GetVersionInfo($file).ProductVersion+'').Trim()
  Assert ($shown -ceq $version) "$(Split-Path $file -Leaf) says $shown"
}
$guide=Read-Text "$Folder\README.md"
Assert ($guide.StartsWith("# StretchPilot $version`n") -and $guide.Contains("StretchPilot-$version-win64.zip")) 'README.md names the version and the ZIP'

# The workflow. Only the exact tag may publish, and only the last job may write.
$flow=Read-Text "$root\.github\workflows\rust-alpha.yml"
Assert ($flow.Contains("`non:`n  push:`n    branches: [rust-alpha31]`n    tags: ['v$version']`npermissions:`n  contents: read`njobs:`n")) 'runs for the branch and the exact tag, and may only read'
$jobs=@([regex]::Matches($flow.Substring($flow.IndexOf("`njobs:`n")),'(?m)^  (\w[\w-]*):$') | ForEach-Object { $_.Groups[1].Value })
Assert (($jobs -join ' ') -ceq 'test publish') "jobs: $($jobs -join ', ')"
$cut=$flow.IndexOf("`n  publish:`n")
if ($cut -lt 0) { $cut=$flow.Length }
$before,$publish=$flow.Substring(0,$cut),$flow.Substring($cut)
Assert ($publish.StartsWith("`n  publish:`n    needs: test`n    if: github.ref == 'refs/tags/v$version'`n")) 'publishing needs the checks and the exact tag'
Assert ($before -cnotmatch '[\w-]+:[ \t]*write|gh release|github\.token|secrets\.') 'nothing before that can write to GitHub'
Assert ([regex]::Matches($publish,':\s*write').Count -eq 1 -and $publish.Contains("gh release create v$version StretchPilot-Setup.exe StretchPilot-$version-win64.zip SHA256.txt --verify-tag --title `"$title`" ")) 'publishes these three files under the right tag and title'
Assert ($publish.Contains('--latest=false') -and $publish.Contains('--prerelease') -or $version -notmatch 'beta') 'a beta stays a pre-release'
$named=@([regex]::Matches($flow,'\d+\.\d+\.\d+-beta\.\d+') | ForEach-Object { $_.Value } | Sort-Object -Unique)
Assert (!@($named -cne $version)) "no other beta is named: $($named -join ', ')"
Assert ([regex]::Matches($flow,"name: StretchPilot-$([regex]::Escape($version))-win64\n").Count -eq 2) 'artifact name'
$cargo=@($flow -split "`n" -match 'cargo (test|build)')
Assert ($cargo.Count -ge 3 -and !@($cargo -notmatch '--locked')) 'every cargo call uses --locked'
Assert (!$flow.Contains('continue-on-error')) 'no step may fail silently'
Assert (!@([regex]::Matches($flow,'uses: (\S+)') | Where-Object { $_.Groups[1].Value -notmatch '@[0-9a-f]{40}$' })) 'every action is pinned to a commit'
# The workflow of 1.3.0, as it is at the tag v1.3.0.
Assert ((git -C $root rev-parse HEAD:.github/workflows/release.yml) -ceq '4f8c630ea44f565691bfff9f13aea8170e15f27b') 'the workflow of 1.3.0 is untouched'

# The files
Assert ((Get-Sha $program) -eq $Tested) 'the program is the tested one'
Assert ((Get-Sha "$Folder\installer\stage\StretchPilot.exe") -eq $Tested) 'the setup was made from the tested program'
Add-Type -AssemblyName System.IO.Compression.FileSystem
$sources=@{'StretchPilot-Beta.exe'=$program;'README.md'="$Folder\README.md";'LICENSE'="$root\LICENSE"}
$archive=[IO.Compression.ZipFile]::OpenRead($zip)
try {
  $names=@($archive.Entries | ForEach-Object { $_.FullName } | Sort-Object)
  Assert (($names -join ' ') -ceq 'LICENSE README.md StretchPilot-Beta.exe') "ZIP contains $($names -join ', ')"
  foreach ($entry in $archive.Entries) {
    if (!$sources.ContainsKey($entry.FullName)) { continue }
    $stream=$entry.Open()
    try { $hash=(Get-FileHash -InputStream $stream -Algorithm SHA256).Hash } finally { $stream.Dispose() }
    Assert ($hash -eq (Get-Sha $sources[$entry.FullName])) "$($entry.FullName) in the ZIP is the original"
  }
} finally { $archive.Dispose() }

# As updater.rs reads it: at most 4 KB of plain text, 64 digits, two spaces, name.
$bytes=[IO.File]::ReadAllBytes("$Folder\SHA256.txt")
Assert ($bytes.Length -le 4096 -and !@($bytes -gt 126) -and $bytes[0] -ne 0) 'SHA256.txt is short plain text'
$lines=@([Text.Encoding]::ASCII.GetString($bytes).TrimEnd() -split '\r?\n')
$wanted=@($program,$setup,$zip | ForEach-Object { "$(Get-Sha $_)  $(Split-Path $_ -Leaf)" })
Assert (!(Compare-Object $wanted $lines -CaseSensitive)) 'SHA256.txt lists exactly the three files with their hashes'

# Nothing private. A path below Users may only belong to the account that built it here.
# Programs hold text with one or two bytes for each letter, and two can start at any byte.
$own=Split-Path $env:USERPROFILE -Leaf
if ($env:GITHUB_ACTIONS -ne 'true') { $own='runneradmin' }
foreach ($file in $program,$setup,"$Folder\README.md","$Folder\RELEASE.md","$root\LICENSE","$Folder\SHA256.txt") {
  $bytes=[IO.File]::ReadAllBytes($file)
  $name=Split-Path $file -Leaf
  $texts=@([Text.Encoding]::GetEncoding(28591).GetString($bytes),[Text.Encoding]::Unicode.GetString($bytes),[Text.Encoding]::Unicode.GetString($bytes,1,$bytes.Length-1))
  $users=@($texts | ForEach-Object { [regex]::Matches($_,'(?i)[\\/]Users[\\/]+([\w.~ -]{2,40})[\\/]') } | ForEach-Object { $_.Groups[1].Value } | Sort-Object -Unique)
  $mail=@($texts | ForEach-Object { [regex]::Matches($_,'(?i)@(?<=[\w.+-]{2}@)[a-z0-9-]{2,}\.(com|net|org|edu|gov|io|dev|me|my|de|uk)\b') } | ForEach-Object { $_.Value } | Sort-Object -Unique)
  # The log is public for everyone who is signed in, so it says what kind, not what.
  Assert (!@($users -ne $own)) "$name holds no path of another Windows account"
  if ($mail.Count) {
    # Report only the byte location and encoding. Never print a possible address.
    for ($i=0; $i -lt $texts.Count; $i++) {
      foreach ($hit in [regex]::Matches($texts[$i],'(?i)@(?<=[\w.+-]{2}@)[a-z0-9-]{2,}\.(com|net|org|edu|gov|io|dev|me|my|de|uk)\b')) {
        $offset=if ($i -eq 0) { $hit.Index } else { 2*$hit.Index+$i-1 }
        $section='unknown'
        if ($name -eq 'StretchPilot-Beta.exe') {
          $pe=[BitConverter]::ToInt32($bytes,60)
          $start=$pe+24+[BitConverter]::ToUInt16($bytes,$pe+20)
          for ($n=0; $n -lt [BitConverter]::ToUInt16($bytes,$pe+6); $n++) {
            $at=$start+40*$n
            $ptr=[BitConverter]::ToUInt32($bytes,$at+20)
            if ($offset -ge $ptr -and $offset -lt $ptr+[BitConverter]::ToUInt32($bytes,$at+16)) {
              $section=$n
            }
          }
        }
        Write-Host "Possible mail in $name at byte $offset, encoding $i, section $section, length $($hit.Length)"
      }
    }
  }
  Assert (!$mail.Count) "$name holds no mail address"
}

if ($problems.Count) { throw "$($problems.Count) release checks failed: $($problems -join '; ')" }
Write-Host 'All release checks passed'
