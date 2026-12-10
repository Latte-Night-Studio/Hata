#!/bin/sh
# Drive the editor on a Windows host's desktop (the logged-in user's session): start it, carry
# out steps from a file, fetch the screenshots. SSH runs in session 0, which has no desktop, so
# the steps run in a one-off interactive scheduled task; the desktop must be unlocked.
#
#   scripts/windows-drive.sh <ssh-host> <user> <steps-file> <out-dir> [editor arguments]
#
# Steps, one a line: `sleep SECONDS`, `click X Y` (physical screen pixels), `shot NAME` (saved
# as <out-dir>/NAME.png). The editor is $HATA_EXE or the cross-built debug hata.exe. Every
# hata.exe started in the user's session during the run is stopped at the end (an update
# restarts into another one), and the task and copied files are removed.
set -eu
host=$1 user=$2 steps=$3 outdir=$4
shift 4
args="$*"
root=$(cd "$(dirname "$0")/.." && pwd)
exe="${HATA_EXE:-$root/target/x86_64-pc-windows-gnu/debug/hata.exe}"
[ -f "$exe" ] || { echo "no $exe" >&2; exit 1; }
mkdir -p "$outdir"
total=0
while read -r verb a b; do [ "$verb" = sleep ] && total=$(awk "BEGIN { print $total + $a }"); done < "$steps"
ssh "$host" 'New-Item -ItemType Directory -Force hata-drive | Out-Null; Remove-Item hata-drive\* -Recurse -ErrorAction SilentlyContinue' >/dev/null
scp -q "$exe" "$host:hata-drive/hata.exe"
ps1=$(mktemp)
{
  cat <<'PS1'
$ErrorActionPreference = "Stop"
Add-Type -AssemblyName System.Windows.Forms, System.Drawing
Add-Type -Name U -Namespace W -MemberDefinition @'
[DllImport("user32.dll")] public static extern bool SetProcessDPIAware();
[DllImport("user32.dll")] public static extern bool SetCursorPos(int x, int y);
[DllImport("user32.dll")] public static extern void mouse_event(uint f, uint x, uint y, uint d, System.UIntPtr e);
'@
[W.U]::SetProcessDPIAware() | Out-Null
Set-Location $PSScriptRoot
$started = Get-Date
function Shot($name) {
  $b = [System.Windows.Forms.SystemInformation]::VirtualScreen
  $bmp = New-Object System.Drawing.Bitmap $b.Width, $b.Height
  [System.Drawing.Graphics]::FromImage($bmp).CopyFromScreen($b.Left, $b.Top, 0, 0, $bmp.Size)
  $bmp.Save("$PSScriptRoot\$name.png", [System.Drawing.Imaging.ImageFormat]::Png)
  "shot $name" | Out-File -Append -Encoding utf8 log.txt
}
function Click($x, $y) {
  [W.U]::SetCursorPos($x, $y) | Out-Null; Start-Sleep -Milliseconds 200
  [W.U]::mouse_event(2, 0, 0, 0, [System.UIntPtr]::Zero); Start-Sleep -Milliseconds 80
  [W.U]::mouse_event(4, 0, 0, 0, [System.UIntPtr]::Zero)
  "click $x $y" | Out-File -Append -Encoding utf8 log.txt
}
try {
PS1
  if [ -n "$args" ]; then
    echo "\$p = Start-Process -FilePath .\\hata.exe -ArgumentList \"$args\" -PassThru -RedirectStandardError stderr.txt -RedirectStandardOutput stdout.txt"
  else
    echo "\$p = Start-Process -FilePath .\\hata.exe -PassThru -RedirectStandardError stderr.txt -RedirectStandardOutput stdout.txt"
  fi
  while read -r verb a b; do
    case "$verb" in
      sleep) echo "Start-Sleep -Milliseconds $(awk "BEGIN { print int($a * 1000) }")" ;;
      click) echo "Click $a $b" ;;
      shot) echo "Shot '$a'" ;;
      ""|"#"*) ;;
      *) echo "unknown step: $verb" >&2; exit 1 ;;
    esac
  done < "$steps"
  cat <<'PS1'
} catch { "error: $_" | Out-File -Append -Encoding utf8 log.txt }
finally {
  $mine = (Get-Process -Id $PID).SessionId
  Get-Process hata -ErrorAction SilentlyContinue |
    Where-Object { $_.SessionId -eq $mine -and $_.StartTime -ge $started } | Stop-Process -Force
  "done" | Out-File -Encoding ascii done.txt
}
PS1
} > "$ps1"
scp -q "$ps1" "$host:hata-drive/drive.ps1"
rm -f "$ps1"
limit=$(awk "BEGIN { print int($total) + 60 }")
ssh "$host" "
  \$dir = (Resolve-Path hata-drive).Path
  # schtasks makes tasks that wait for mains power: on battery they stay Queued.
  \$action = New-ScheduledTaskAction -Execute powershell -Argument \"-NoProfile -ExecutionPolicy Bypass -WindowStyle Hidden -File \$dir\\drive.ps1\"
  \$principal = New-ScheduledTaskPrincipal -UserId $user -LogonType Interactive
  \$settings = New-ScheduledTaskSettingsSet -AllowStartIfOnBatteries -DontStopIfGoingOnBatteries
  Register-ScheduledTask -TaskName HataDrive -Action \$action -Principal \$principal -Settings \$settings -Force | Out-Null
  Start-ScheduledTask -TaskName HataDrive
  \$t = 0; while (-not (Test-Path hata-drive\\done.txt) -and \$t -lt $limit) { Start-Sleep 1; \$t++ }
  if (-not (Test-Path hata-drive\\done.txt)) { 'the task did not finish'; Get-ScheduledTask -TaskName HataDrive | Select-Object State; Get-ScheduledTaskInfo -TaskName HataDrive | Select-Object LastTaskResult }
  Unregister-ScheduledTask -TaskName HataDrive -Confirm:\$false
  if (Test-Path hata-drive\\log.txt) { Get-Content hata-drive\\log.txt }
  if ((Test-Path hata-drive\\stderr.txt) -and (Get-Item hata-drive\\stderr.txt).Length -gt 0) { 'stderr:'; Get-Content hata-drive\\stderr.txt -Tail 20 }
"
for f in $(ssh "$host" 'Get-ChildItem hata-drive\*.png | ForEach-Object Name' | tr -d '\r'); do
  scp -q "$host:hata-drive/$f" "$outdir/$f" && echo "fetched $outdir/$f"
done
ssh "$host" 'Remove-Item -Recurse -Force hata-drive' >/dev/null
