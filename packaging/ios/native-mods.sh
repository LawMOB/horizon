#!/usr/bin/env bash
# Copy the checked source packages of compiled native mods beside the iOS executable.
set -euo pipefail
if [[ $# -ne 2 ]]; then
  echo "usage: native-mods.sh NATIVE_DATA_DIR APP_DIR" >&2
  exit 2
fi
packages=$1
app=$2
[[ -d "$packages" && -d "$app" ]] || { echo "Native package input or app directory is missing" >&2; exit 1; }
for package in "$packages"/*; do
  [[ -d "$package" && -f "$package/horizon-mod.toml" ]] || continue
  mod_id=${package##*/}
  [[ "$mod_id" =~ ^[a-z0-9_]{1,64}$ ]] || { echo "Invalid native package folder: $mod_id" >&2; exit 1; }
  for required in horizon-mod.toml Cargo.toml src/lib.rs; do
    [[ -f "$package/$required" ]] || { echo "$mod_id: missing native package file $required" >&2; exit 1; }
  done
  if [[ -L "$package" || -n "$(find "$package" -type l -print -quit)" ]]; then
    echo "$mod_id: symbolic links are not supported in native packages" >&2
    exit 1
  fi
  destination="$app/horizon-native-mods/$mod_id"
  mkdir -p "$destination"
  cp -R "$package/." "$destination/"
  echo "Embedded native package: $mod_id"
done
