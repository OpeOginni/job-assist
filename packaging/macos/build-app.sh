#!/usr/bin/env bash
# Builds an ad-hoc signed app and disk image for the host Mac architecture.
set -euo pipefail

root="$(cd "$(dirname "$0")/../.." && pwd)"
name="Jb Assist"
display_name="J*b Assist"
case "$(uname -m)" in
  arm64) target=aarch64-apple-darwin; arch=arm64 ;;
  x86_64) target=x86_64-apple-darwin; arch=x64 ;;
  *) echo "Unsupported Mac architecture" >&2; exit 1 ;;
esac
version="$(cd "$root" && cargo pkgid -p job-search-assistant | sed 's/.*[@#]//')"
dist="$root/dist"
app="$dist/$name.app"
dmg="$dist/$name $version macos-$arch.dmg"

# MACOS_MIN=12.0 makes a trial build for Monterey (OpenCode declares 13.0 but runs on 12.7).
export MACOSX_DEPLOYMENT_TARGET="${MACOS_MIN:-13.0}"
(cd "$root" && cargo build --release --target "$target" -p job-search-assistant)
# Always fetched: helpers left from an older version would otherwise ship.
"$root/scripts/fetch-sidecars.sh" "$target"

rm -rf "$app"
mkdir -p "$app/Contents/MacOS" "$app/Contents/Resources/en.lproj"
cp "$root/target/$target/release/job-search-assistant" "$app/Contents/MacOS/"
cp "$root/sidecars/$target/opencode" "$root/sidecars/$target/browse" "$root/sidecars/$target/deadbolt" \
  "$root/sidecars/$target/deadbolt-enclave" "$app/Contents/MacOS/"
cp "$root/packaging/macos/Info.plist" "$app/Contents/Info.plist"
cat > "$app/Contents/Resources/en.lproj/InfoPlist.strings" <<EOF
"CFBundleDisplayName" = "$display_name";
"CFBundleName" = "$display_name";
EOF
cp "$root/assets/icon.icns" "$app/Contents/Resources/AppIcon.icns"
cp "$root/LICENSE" "$root/THIRD_PARTY_NOTICES.md" "$app/Contents/Resources/"
plist() { /usr/libexec/PlistBuddy -c "Set :$1 $2" "$app/Contents/Info.plist"; }
plist CFBundleShortVersionString "$version"
plist CFBundleVersion "$version"
plist LSMinimumSystemVersion "$MACOSX_DEPLOYMENT_TARGET"

# Sign inside-out. OpenCode and Deadbolt keep their makers' Developer ID signatures (Deadbolt checks its helper's
# signed bytes by hash); the rest is signed ad hoc.
codesign --force --sign - "$app/Contents/MacOS/browse"
codesign --force --sign - "$app/Contents/MacOS/job-search-assistant"
codesign --force --sign - "$app"
codesign --verify --deep --strict "$app"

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
