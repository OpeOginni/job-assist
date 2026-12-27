#!/usr/bin/env bash
set -euo pipefail
app="$1"
dmg="$2"
name="Jb Assist"
# The disk image: the app beside a link to Applications, so it can be dragged across.
staging="$(mktemp -d)"
trap 'rm -rf "$staging"' EXIT
ditto "$app" "$staging/$name.app"
ln -s /Applications "$staging/Applications"
rm -f "$dmg"
for attempt in 1 2 3 4 5; do  # hdiutil sometimes reports "resource busy" on CI machines
  hdiutil create -quiet -fs APFS -format ULFO -volname "$name" -srcfolder "$staging" "$dmg" && break
  [ "$attempt" -lt 5 ] || exit 1
  sleep 5
done
echo "$dmg"
