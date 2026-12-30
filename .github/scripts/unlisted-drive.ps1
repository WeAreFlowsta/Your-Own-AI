# An install on a Windows drive that has a letter and opens files, but that the
# system's mount manager does not list. `make` makes such a drive on a virtual
# disk; `run` starts the app there and waits for a line in its log.
param([Parameter(Mandatory)][ValidateSet('make', 'run')][string]$do, [string]$exe, [string]$until, [string]$never, [int]$minutes = 6)
$ErrorActionPreference = 'Stop'
$letter = 'X'

if ($do -eq 'make') {
  $disk = Join-Path $env:RUNNER_TEMP 'unlisted.vhdx'
  $steps = Join-Path $env:RUNNER_TEMP 'make-disk.txt'
  @"
create vdisk file="$disk" maximum=6144 type=expandable
select vdisk file="$disk"
attach vdisk
create partition primary
format fs=ntfs quick label=unlisted
assign letter=$letter
"@ | Set-Content -Encoding ascii $steps
  diskpart /s $steps
  if ($LASTEXITCODE -ne 0) { throw "diskpart ended with $LASTEXITCODE" }
  Add-Type -Namespace Dos -Name Device -MemberDefinition @'
[DllImport("kernel32.dll", CharSet = CharSet.Unicode, SetLastError = true)]
public static extern uint QueryDosDeviceW(string name, System.Text.StringBuilder target, uint size);
[DllImport("kernel32.dll", CharSet = CharSet.Unicode, SetLastError = true)]
public static extern bool DefineDosDeviceW(uint flags, string name, string target);
'@
  $target = New-Object System.Text.StringBuilder 1024
  if ([Dos.Device]::QueryDosDeviceW("${letter}:", $target, 1024) -eq 0) { throw 'the new drive has no device' }
  "the drive is $target"
  "listed:   $((mountvol "${letter}:" /L) -join ' ')"
  # The letter goes from the mount manager, and comes back as a bare link to
  # the same volume (1 = the target is given as it is).
  mountvol "${letter}:" /D
  if (-not [Dos.Device]::DefineDosDeviceW(1, "${letter}:", $target.ToString())) { throw "the letter was not put back: $([Runtime.InteropServices.Marshal]::GetLastWin32Error())" }
  $said = (mountvol "${letter}:" /L) -join ' '
  "unlisted: $said"
  if ($said -match 'Volume\{') { throw 'the drive is still listed' }
  Set-Content "${letter}:\opens.txt" 'files open here'
  Get-Content "${letter}:\opens.txt"
  exit 0
}

# The logs of every run so far are out of the way first.
$logs = @("$env:APPDATA\com.solar.yourowai", "$env:LOCALAPPDATA\com.solar.yourowai")
function Said { Get-ChildItem $logs -Recurse -Filter '*.log' -ErrorAction SilentlyContinue | Where-Object Name -like 'Your Own AI*' | ForEach-Object { Get-Content $_.FullName -ErrorAction SilentlyContinue } }
$app = Start-Process $exe -PassThru
$end = (Get-Date).AddMinutes($minutes)
$seen = $null
while (-not $seen) {
  Start-Sleep 5
  $lines = Said
  if ($never) { $bad = $lines | Where-Object { $_ -match $never } | Select-Object -First 1; if ($bad) { $lines | Where-Object { $_ -match '\[update\]|resource_dir|deep-link|starting' }; throw "seen, and must not be: $bad" } }
  $seen = $lines | Where-Object { $_ -match $until } | Select-Object -First 1
  if (-not $seen -and (Get-Date) -gt $end) { $lines | Select-Object -Last 60; throw "not seen in $minutes min: $until" }
}
$lines | Where-Object { $_ -match '\[update\]|resource_dir|deep-link|starting' }
"SEEN: $seen"
