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
  Add-Type -TypeDefinition @'
using System;
using System.ComponentModel;
using System.Runtime.InteropServices;
using System.Text;
using Microsoft.Win32.SafeHandles;
public static class Drive {
  [DllImport("kernel32.dll", CharSet = CharSet.Unicode, SetLastError = true)]
  static extern uint QueryDosDeviceW(string name, StringBuilder target, uint size);
  [DllImport("kernel32.dll", CharSet = CharSet.Unicode, SetLastError = true)]
  static extern bool DefineDosDeviceW(uint flags, string name, string target);
  [DllImport("kernel32.dll", CharSet = CharSet.Unicode, SetLastError = true)]
  static extern SafeFileHandle CreateFileW(string name, uint access, uint share, IntPtr security, uint disposition, uint flags, IntPtr template);
  [DllImport("kernel32.dll", SetLastError = true)]
  static extern bool DeviceIoControl(SafeFileHandle device, uint code, byte[] input, int inputSize, byte[] output, int outputSize, out int returned, IntPtr overlapped);
  [DllImport("kernel32.dll", CharSet = CharSet.Unicode, SetLastError = true)]
  static extern uint GetFinalPathNameByHandleW(SafeFileHandle file, StringBuilder path, uint size, uint flags);
  static Win32Exception Last(string what) { int e = Marshal.GetLastWin32Error(); return new Win32Exception(e, what + ": " + new Win32Exception(e).Message + " (os error " + e + ")"); }

  public static string Device(string letter) {
    var target = new StringBuilder(1024);
    if (QueryDosDeviceW(letter, target, 1024) == 0) throw Last("no device for " + letter);
    return target.ToString();
  }
  // A bare link from the letter to the volume (1 = the target is taken as it is).
  public static void Link(string letter, string device) {
    if (!DefineDosDeviceW(1, letter, device)) throw Last("the letter was not put back");
  }
  // Every name the mount manager has for the volume goes: its letter and its
  // volume ID (IOCTL_MOUNTMGR_DELETE_POINTS, asked by device name).
  public static void Forget(string device) {
    var name = Encoding.Unicode.GetBytes(device);
    var ask = new byte[24 + name.Length];
    BitConverter.GetBytes(24).CopyTo(ask, 16);
    BitConverter.GetBytes((ushort)name.Length).CopyTo(ask, 20);
    name.CopyTo(ask, 24);
    using (var manager = CreateFileW(@"\\.\MountPointManager", 0xC0000000, 3, IntPtr.Zero, 3, 0x80, IntPtr.Zero)) {
      if (manager.IsInvalid) throw Last("the mount manager did not open");
      int returned;
      if (!DeviceIoControl(manager, 0x6DC004, ask, ask.Length, new byte[65536], 65536, out returned, IntPtr.Zero)) throw Last("the names were not deleted");
    }
  }
  // What Rust's `canonicalize` asks for.
  public static string FinalPath(string file) {
    using (var h = CreateFileW(file, 0, 7, IntPtr.Zero, 3, 0x02000000, IntPtr.Zero)) {
      if (h.IsInvalid) throw Last("the file did not open");
      var path = new StringBuilder(1024);
      return GetFinalPathNameByHandleW(h, path, 1024, 0) == 0 ? Last("no final path").Message : path.ToString();
    }
  }
}
'@
  $drive = "${letter}:"
  Set-Content "$drive\opens.txt" 'files open here'
  $device = [Drive]::Device($drive)
  "the drive is $device"
  "listed:   $((mountvol $drive /L) -join ' ') | final path: $([Drive]::FinalPath("$drive\opens.txt"))"
  [Drive]::Forget($device)
  [Drive]::Link($drive, $device)
  $said = (mountvol $drive /L) -join ' '
  $final = [Drive]::FinalPath("$drive\opens.txt")
  "unlisted: $said | final path: $final"
  if ($said -match 'Volume\{') { throw 'the drive is still listed' }
  if ($final -notmatch 'os error') { throw 'the final path is still found' }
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
