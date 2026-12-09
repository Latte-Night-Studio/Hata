#!/bin/sh
# Cross-build every test binary of the workspace for Windows and run them on a Windows host.
#
#   scripts/windows-tests.sh <ssh-host>
#
# Needs the x86_64-pc-windows-gnu target and mingw, and GPUI's shaders from
# scripts/gpui-shaders.sh. Prints one line per test binary and exits non-zero if any failed.
set -eu
host=$1
root=$(cd "$(dirname "$0")/.." && pwd)
cd "$root"
shaders=$(ls -d target/gpui-shaders/*/ 2>/dev/null | tail -1)
[ -n "$shaders" ] || { echo "no GPUI shaders: run scripts/gpui-shaders.sh $host first" >&2; exit 1; }
exes=$(GPUI_SHADERS_DIR="$root/$shaders" cargo test --no-run --workspace \
    --target x86_64-pc-windows-gnu --message-format=json 2>/dev/null |
  python3 -c '
import json, sys
for line in sys.stdin:
    try: m = json.loads(line)
    except ValueError: continue
    if m.get("reason") == "compiler-artifact" and m.get("profile", {}).get("test") and m.get("executable"):
        print(m["executable"])
')
[ -n "$exes" ] || { echo "no test binaries were built" >&2; exit 1; }
ssh "$host" 'New-Item -ItemType Directory -Force hata-tests | Out-Null; Remove-Item hata-tests\*.exe -ErrorAction SilentlyContinue' >/dev/null
# shellcheck disable=SC2086
scp -q $exes "$host:hata-tests/"
ssh "$host" '
  $failed = 0
  foreach ($exe in Get-ChildItem hata-tests\*.exe) {
    $out = & $exe.FullName 2>&1 | Out-String
    $code = $LASTEXITCODE
    $summary = ($out -split "`n" | Where-Object { $_ -match "^test result:" }) -join " "
    if ($code -ne 0) { $failed++; Write-Output "FAIL $($exe.Name) (exit $code)"; Write-Output $out }
    else { Write-Output "ok   $($exe.Name): $summary" }
  }
  exit $failed
'
