#!/bin/sh
# Run the editor on a Windows host's desktop (the logged-in user's session) and fetch a
# screenshot. SSH runs in session 0, which has no desktop, so the editor is started by a
# one-off interactive scheduled task.
#
#   scripts/windows-shot.sh <ssh-host> <user> <out.png> [project.json] [seconds]
#
# Uses target/x86_64-pc-windows-gnu/debug/hata.exe (cross-build it first). The task, the
# editor and the copied files are removed afterwards.
set -eu
host=$1 user=$2 out=$3 project=${4:-} wait_s=${5:-8}
root=$(cd "$(dirname "$0")/.." && pwd)
exe="$root/target/x86_64-pc-windows-gnu/debug/hata.exe"
[ -f "$exe" ] || { echo "build $exe first" >&2; exit 1; }
ssh "$host" 'New-Item -ItemType Directory -Force hata-run | Out-Null; Remove-Item hata-run\* -ErrorAction SilentlyContinue' >/dev/null
scp -q "$exe" "$host:hata-run/hata.exe"
arg=""
if [ -n "$project" ]; then scp -q "$project" "$host:hata-run/project.json"; arg="project.json"; fi
ps1=$(mktemp)
cat > "$ps1" <<PS1
\$ErrorActionPreference = "Stop"
Add-Type -AssemblyName System.Windows.Forms, System.Drawing
Add-Type -Name U -Namespace W -MemberDefinition '[DllImport("user32.dll")] public static extern bool SetProcessDPIAware();'
[W.U]::SetProcessDPIAware() | Out-Null
Set-Location \$PSScriptRoot
\$p = Start-Process -FilePath .\hata.exe -ArgumentList "$arg" -PassThru -RedirectStandardError stderr.txt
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
  schtasks /Create /F /TN HataShot /SC ONCE /ST 23:59 /IT /RU $user /TR \"powershell -NoProfile -ExecutionPolicy Bypass -WindowStyle Hidden -File \$dir\\shot.ps1\" | Out-Null
  schtasks /Run /TN HataShot | Out-Null
  \$t = 0; while (-not (Test-Path hata-run\\done.txt) -and \$t -lt $((wait_s + 30))) { Start-Sleep 1; \$t++ }
  schtasks /Delete /F /TN HataShot | Out-Null
  if (Test-Path hata-run\\done.txt) { Get-Content hata-run\\done.txt } else { 'no shot: the task did not finish' }
  if ((Test-Path hata-run\\stderr.txt) -and (Get-Item hata-run\\stderr.txt).Length -gt 0) { 'stderr:'; Get-Content hata-run\\stderr.txt -Tail 20 }
"
scp -q "$host:hata-run/shot.png" "$out" && echo "shot: $out"
ssh "$host" 'Remove-Item -Recurse -Force hata-run' >/dev/null
