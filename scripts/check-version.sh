#!/bin/sh
# The release tag must be "v" + the one version declared in Cargo.toml ([workspace.package]).
#   scripts/check-version.sh <tag>        e.g. v0.1.0-alpha.1
set -eu
tag=$1
root=$(cd "$(dirname "$0")/.." && pwd)
version=$(awk '/^\[workspace.package\]/ { inside = 1; next } /^\[/ { inside = 0 }
  inside && /^version *=/ { gsub(/version *= *|"/, ""); print; exit }' "$root/Cargo.toml")
[ -n "$version" ] || { echo "no version in [workspace.package]" >&2; exit 1; }
if [ "$tag" != "v$version" ]; then
  echo "tag $tag does not match Cargo.toml version $version (expected v$version)" >&2
  exit 1
fi
echo "$version"
