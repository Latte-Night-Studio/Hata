#!/bin/sh
# Compile GPUI's Direct3D 11 shaders on a Windows host and fetch them, so that a Windows build
# cross-compiled from Linux or macOS gets real shaders (GPUI's build script needs fxc.exe,
# which only runs on Windows; without it a debug build gets empty placeholders and cannot draw).
#
#   scripts/gpui-shaders.sh <ssh-host>     # a Windows host with the Windows SDK (fxc.exe)
#
# Prints the directory to pass as GPUI_SHADERS_DIR. Same commands as gpui_renderer_d3d11's
# build.rs: profiles vs_4_1 / ps_4_1, entry points <module>_vertex / <module>_fragment.
set -eu
host=$1
root=$(cd "$(dirname "$0")/.." && pwd)
version=$(awk '/^name = "gpui_renderer_d3d11"$/ { getline; gsub(/version = |"/, ""); print }' "$root/Cargo.lock")
[ -n "$version" ] || { echo "gpui_renderer_d3d11 is not in Cargo.lock" >&2; exit 1; }
hlsl=$(ls "${CARGO_HOME:-$HOME/.cargo}"/registry/src/*/"gpui_renderer_d3d11-$version"/src/shaders.hlsl | head -1)
out="$root/target/gpui-shaders/$version"
mkdir -p "$out"
ssh "$host" 'New-Item -ItemType Directory -Force hata-shaders | Out-Null' >/dev/null
scp -q "$hlsl" "$host:hata-shaders/shaders.hlsl"
ssh "$host" '
  $ErrorActionPreference = "Stop"
  $fxc = Get-ChildItem "C:\Program Files (x86)\Windows Kits\10\bin" -Recurse -Filter fxc.exe |
    Where-Object { $_.FullName -match "\\x64\\" } | Sort-Object FullName -Descending | Select-Object -First 1
  if (-not $fxc) { throw "fxc.exe not found (install the Windows SDK)" }
  Set-Location hata-shaders
  Remove-Item *.cso -ErrorAction SilentlyContinue
  foreach ($m in "quad","opaque_quad","shadow","path_tile","underline","monochrome_sprite","subpixel_sprite","polychrome_sprite") {
    foreach ($s in @(@("vertex","vs"), @("fragment","ps"))) {
      & $fxc.FullName /nologo /T "$($s[1])_4_1" /E "$($m)_$($s[0])" /Fo "$($m)_$($s[1]).cso" /O3 shaders.hlsl | Out-Null
      if ($LASTEXITCODE -ne 0) { throw "fxc failed on $($m)_$($s[0])" }
    }
  }
' >/dev/null
scp -q "$host:hata-shaders/*.cso" "$out/"
count=$(ls "$out"/*.cso | wc -l)
[ "$count" -eq 16 ] || { echo "expected 16 shaders, got $count" >&2; exit 1; }
echo "$out"
