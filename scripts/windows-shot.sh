#!/bin/sh
# Run the editor on a Windows host's desktop (the logged-in user's session) and fetch a
# screenshot. SSH runs in session 0, which has no desktop, so the editor is started by a
# one-off interactive scheduled task.
#
#   scripts/windows-shot.sh <ssh-host> <user> <out.png> [project.json] [seconds]
#
# Uses target/x86_64-pc-windows-gnu/debug/hata.exe, or $HATA_EXE (cross-build it first).
# Arguments after the project go to the program (e.g. --bench 300); its output is printed.
# The task, the program and the copied files are removed afterwards.
set -eu
host=$1 user=$2 out=$3 project=${4:-} wait_s=${5:-8}
shift 3; [ $# -gt 0 ] && shift; [ $# -gt 0 ] && shift
extra="$*"
root=$(cd "$(dirname "$0")/.." && pwd)
exe="${HATA_EXE:-$root/target/x86_64-pc-windows-gnu/debug/hata.exe}"
[ -f "$exe" ] || { echo "build $exe first" >&2; exit 1; }
ssh "$host" 'New-Item -ItemType Directory -Force hata-run | Out-Null; Remove-Item hata-run\* -ErrorAction SilentlyContinue' >/dev/null
scp -q "$exe" "$host:hata-run/hata.exe"
arg="$extra"
if [ -n "$project" ]; then scp -q "$project" "$host:hata-run/project.json"; arg="project.json $extra"; fi
args_ps=""
[ -n "$arg" ] && args_ps="-ArgumentList \"$arg\""
ps1=$(mktemp)
cat > "$ps1" <<PS1
\$ErrorActionPreference = "Stop"
Add-Type -AssemblyName System.Windows.Forms, System.Drawing
Add-Type -Name U -Namespace W -MemberDefinition '[DllImport("user32.dll")] public static extern bool SetProcessDPIAware();'
[W.U]::SetProcessDPIAware() | Out-Null
Set-Location \$PSScriptRoot
\$p = Start-Process -FilePath .\hata.exe $args_ps -PassThru -RedirectStandardError stderr.txt -RedirectStandardOutput stdout.txt
Start-Sleep -Seconds $wait_s
\$b = [System.Windows.Forms.SystemInformation]::VirtualScreen
\$bmp = New-Object System.Drawing.Bitmap \$b.Width, \$b.Height
[System.Drawing.Graphics]::FromImage(\$bmp).CopyFromScreen(\$b.Left, \$b.Top, 0, 0, \$bmp.Size)
\$bmp.Save("\$PSScriptRoot\shot.png", [System.Drawing.Imaging.ImageFormat]::Png)
\$alive = -not \$p.HasExited
if (\$alive) { Stop-Process -Id \$p.Id -Force }
"alive=\$alive" | Out-File -Encoding ascii done.txt
PS1
scp -q "$ps1" "$host:hata-run/shot.ps1"
rm -f "$ps1"
ssh "$host" "
  \$dir = (Resolve-Path hata-run).Path
  # schtasks makes tasks that wait for mains power: on battery they stay Queued.
  \$action = New-ScheduledTaskAction -Execute powershell -Argument \"-NoProfile -ExecutionPolicy Bypass -WindowStyle Hidden -File \$dir\\shot.ps1\"
  \$principal = New-ScheduledTaskPrincipal -UserId $user -LogonType Interactive
  \$settings = New-ScheduledTaskSettingsSet -AllowStartIfOnBatteries -DontStopIfGoingOnBatteries
  Register-ScheduledTask -TaskName HataShot -Action \$action -Principal \$principal -Settings \$settings -Force | Out-Null
  Start-ScheduledTask -TaskName HataShot
  \$t = 0; while (-not (Test-Path hata-run\\done.txt) -and \$t -lt $((wait_s + 30))) { Start-Sleep 1; \$t++ }
  if (-not (Test-Path hata-run\\done.txt)) { Get-ScheduledTask -TaskName HataShot | Select-Object State; Get-ScheduledTaskInfo -TaskName HataShot | Select-Object LastTaskResult }
  Unregister-ScheduledTask -TaskName HataShot -Confirm:\$false
  if (Test-Path hata-run\\done.txt) { Get-Content hata-run\\done.txt } else { 'no shot: the task did not finish' }
  if ((Test-Path hata-run\\stdout.txt) -and (Get-Item hata-run\\stdout.txt).Length -gt 0) { Get-Content hata-run\\stdout.txt }
  if ((Test-Path hata-run\\stderr.txt) -and (Get-Item hata-run\\stderr.txt).Length -gt 0) { 'stderr:'; Get-Content hata-run\\stderr.txt -Tail 20 }
"
scp -q "$host:hata-run/shot.png" "$out" && echo "shot: $out"
ssh "$host" 'Remove-Item -Recurse -Force hata-run' >/dev/null
