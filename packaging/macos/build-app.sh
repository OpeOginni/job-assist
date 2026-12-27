#!/usr/bin/env bash
# Builds the app for the host Mac. Release jobs sign it in a separate step.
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

if [ "${GITHUB_REF_TYPE:-}" = tag ]; then
  exit 0
fi
bash "$root/packaging/macos/dmg.sh" "$app" "$dmg"
