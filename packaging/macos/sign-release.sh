#!/usr/bin/env bash
# Only run on disposable GitHub-hosted release runners.
set -euo pipefail
umask 077
: "${APPLE_P12:?}" "${APPLE_P12_PASSWORD:?}" "${APPLE_API_KEY:?}" "${APPLE_KEY_ID:?}" "${APPLE_ISSUER_ID:?}"
app="dist/Jb Assist.app"
case "$(uname -m)" in
  arm64) arch=arm64 ;;
  x86_64) arch=x64 ;;
  *) exit 1 ;;
esac
dmg="dist/Jb Assist ${GITHUB_REF_NAME#v} macos-$arch.dmg"
work="$(mktemp -d)"
chain="$work/release.keychain-db"
trap 'security delete-keychain "$chain" || true; rm -rf "$work"' EXIT
password="$(openssl rand -hex 32)"
security create-keychain -p "$password" "$chain"
security unlock-keychain -p "$password" "$chain"
security set-keychain-settings -lut 7200 "$chain"
security list-keychains -d user -s "$chain" "$HOME/Library/Keychains/login.keychain-db"
printf '%s' "$APPLE_P12" | base64 -D > "$work/identity.p12"
printf '%s' "$APPLE_API_KEY" > "$work/key.p8"
security import "$work/identity.p12" -k "$chain" -P "$APPLE_P12_PASSWORD" -T /usr/bin/codesign
unset APPLE_P12 APPLE_P12_PASSWORD APPLE_API_KEY
security set-key-partition-list -S apple-tool:,apple:,codesign: -s -k "$password" "$chain" >/dev/null
identity="$(security find-identity -v -p codesigning "$chain" | awk '/Developer ID Application: .*[(]P76B3BN93D[)]/ {print $2}')"
[[ "$identity" =~ ^[0-9A-F]{40}$ ]] || { echo "Expected one Developer ID Application identity" >&2; exit 1; }

# Preserve the vendor signatures on OpenCode and Deadbolt.
for item in "$app/Contents/MacOS/browse" "$app"; do
  codesign --force --options runtime --timestamp --sign "$identity" "$item"
done
codesign --verify --deep --strict "$app"
umask 022
bash packaging/macos/dmg.sh "$app" "$dmg"
codesign --timestamp --sign "$identity" "$dmg"
xcrun notarytool submit "$dmg" --key "$work/key.p8" --key-id "$APPLE_KEY_ID" \
  --issuer "$APPLE_ISSUER_ID" --wait --output-format json > "$work/result.json"
cat "$work/result.json"
jq -e '.status == "Accepted"' "$work/result.json"
xcrun stapler staple "$dmg"
xcrun stapler validate "$dmg"
spctl --assess --type open --context context:primary-signature "$dmg"
