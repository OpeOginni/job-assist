#!/usr/bin/env bash
# Downloads the pinned helper programs the app ships with and checks their SHA-256.
#   scripts/fetch-sidecars.sh [aarch64-apple-darwin | x86_64-apple-darwin | x86_64-pc-windows-msvc]
# Writes sidecars/<target>/opencode[.exe] and browse[.exe], and on macOS deadbolt and deadbolt-enclave (Deadbolt has
# no Windows build yet). Runs on macOS and in Git Bash on Windows.
set -euo pipefail

OPENCODE_VERSION=2.6.7
BROWSE_VERSION=0.5.1
# Deadbolt has no stable release yet: a dev build, pinned by its SHA-256 from Anomaly's release manifest
# (https://anoma.ly/release/deadbolt/cli/dev.json).
DEADBOLT_VERSION=0.0.0-dev-369

root="$(cd "$(dirname "$0")/.." && pwd)"
target="${1:-}"
if [ -z "$target" ]; then
  case "$(uname -s)" in
    Darwin) case "$(uname -m)" in arm64) target=aarch64-apple-darwin ;; x86_64) target=x86_64-apple-darwin ;; esac ;;
    MINGW*|MSYS*|CYGWIN*) target=x86_64-pc-windows-msvc ;;
    *) echo "Pass a supported target" >&2; exit 1 ;;
  esac
fi

# OpenCode's Windows build uses the "baseline" variant: it runs on every x64 CPU, including the
# older and budget ones without AVX2, and the engine is network-bound, so the faster build gains nothing.
# Both programs' hashes are pinned here, so a changed download fails the build. OpenCode's match its
# release's SHA256SUMS. Browse's native builds are on npm, not in its GitHub release; theirs match npm's
# published sha512 integrity for the same files.
case "$target" in
  aarch64-apple-darwin)
    opencode_asset=opencode-darwin-arm64.zip
    opencode_sha=d9e33dc8611784f98bfdf290a43fa3cd08c6c3da81e241bea583fe09c728ce51
    browse_pkg=browse-darwin-arm64
    browse_sha=510e1d7d482449b806d17fb4340ce02db1c8964fc1bdb9dca70f57598096345e
    deadbolt_sha=cf9b4c9ef393e7836ab5f3025d5c5b1ed9a1001670b7ff538f86ca652febb74e
    deadbolt_asset=deadbolt-$DEADBOLT_VERSION-darwin-arm64.tar.gz
    exe= ;;
  x86_64-apple-darwin)
    opencode_asset=opencode-darwin-x64-baseline.zip
    opencode_sha=f903b6fc3554c1531b8425da925681b14f29a489ca35858851731ed85d7754f1
    browse_pkg=browse-darwin-x64
    browse_sha=3f71c7bbe2547a0305d479a003f82c6fd7f353ae58e87911457260a9d4d26176
    deadbolt_sha=0ed2255923ad01ab139556ed56796d2a04755f24b0cf702982ec950c138d660c
    deadbolt_asset=deadbolt-$DEADBOLT_VERSION-darwin-x64.tar.gz
    exe= ;;
  x86_64-pc-windows-msvc)
    opencode_asset=opencode-windows-x64-baseline.zip
    opencode_sha=3c983d26dba540fd984ba5c49af219ac5dc59067ee45ed3b293e500b6dbd3ea6
    browse_pkg=browse-windows-x64
    browse_sha=17ebbe9c7127dae208d20a015cd2e9cb651a42c827805a94d9831cffb66707e9
    deadbolt_sha=
    exe=.exe ;;
  *) echo "Unknown target: $target" >&2; exit 1 ;;
esac

sha256() {
  if command -v sha256sum >/dev/null; then sha256sum "$1" | cut -d' ' -f1; else shasum -a 256 "$1" | cut -d' ' -f1; fi
}
check() { # file expected-sha
  local got; got="$(sha256 "$1")"
  [ "$got" = "$2" ] || { echo "Checksum mismatch for $1: expected $2, got $got" >&2; exit 1; }
  echo "verified $(basename "$1")"
}

out="$root/sidecars/$target"
work="$(mktemp -d)"
trap 'rm -rf "$work"' EXIT
mkdir -p "$out"

# OpenCode: the archive from its GitHub release.
curl -fsSL -o "$work/$opencode_asset" "https://github.com/anomalyco/opencode/releases/download/v$OPENCODE_VERSION/$opencode_asset"
check "$work/$opencode_asset" "$opencode_sha"
mkdir "$work/opencode"
if command -v unzip >/dev/null; then unzip -q "$work/$opencode_asset" -d "$work/opencode"
else (cd "$work/opencode" && /c/Windows/System32/tar.exe -xf "../$opencode_asset"); fi  # Windows' own tar reads zip
cp "$work/opencode/opencode$exe" "$out/opencode$exe"

# Browse: the native build from npm.
curl -fsSL -o "$work/browse.tgz" "https://registry.npmjs.org/@opencode/$browse_pkg/-/$browse_pkg-$BROWSE_VERSION.tgz"
check "$work/browse.tgz" "$browse_sha"
mkdir "$work/browse"
tar -xzf "$work/browse.tgz" -C "$work/browse"
cp "$work/browse/package/bin/browse$exe" "$out/browse$exe"

chmod +x "$out/opencode$exe" "$out/browse$exe"

# Deadbolt, for the job site logins: the CLI and its Touch ID helper, which it checks by hash, so both keep their
# maker's signature.
if [ -n "$deadbolt_sha" ]; then
  curl -fsSL -o "$work/$deadbolt_asset" "https://anoma.ly/release/deadbolt/files/$deadbolt_sha/$deadbolt_asset"
  check "$work/$deadbolt_asset" "$deadbolt_sha"
  mkdir "$work/deadbolt"
  tar -xzf "$work/$deadbolt_asset" -C "$work/deadbolt"
  cp "$work/deadbolt/deadbolt" "$work/deadbolt/deadbolt-enclave" "$out/"
  chmod +x "$out/deadbolt" "$out/deadbolt-enclave"
fi
echo "sidecars ready in $out"
