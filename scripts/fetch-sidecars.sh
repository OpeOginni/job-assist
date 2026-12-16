#!/usr/bin/env bash
# Downloads the pinned helper programs the app ships with and checks their SHA-256.
#   scripts/fetch-sidecars.sh [aarch64-apple-darwin | x86_64-apple-darwin | x86_64-pc-windows-msvc]
# Writes sidecars/<target>/opencode[.exe] and browse[.exe], and on macOS deadbolt and deadbolt-enclave (Deadbolt has
# no Windows build yet). Runs on macOS and in Git Bash on Windows.
set -euo pipefail

OPENCODE_VERSION=2.4.5
BROWSE_VERSION=0.3.1
# Deadbolt has no stable release yet: a dev build, pinned by its SHA-256 from Anomaly's release manifest
# (https://anoma.ly/release/deadbolt/cli/dev.json).
DEADBOLT_VERSION=0.0.0-dev-358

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
    opencode_sha=97077ee772f5ec5f6a5ab9c8365b1022c3fe83368f4aec83d38eb544dfb3400e
    browse_pkg=browse-darwin-arm64
    browse_sha=f0c1fd235248db78f601cf52c1a9d49fdd59ac5f2a80c27a2c84b98e1df02ad8
    deadbolt_sha=2ecdb65743dc33e132af271704ef1a2af448ff280d1bf584542dda3f110d29c4
    deadbolt_asset=deadbolt-$DEADBOLT_VERSION-darwin-arm64.tar.gz
    exe= ;;
  x86_64-apple-darwin)
    opencode_asset=opencode-darwin-x64-baseline.zip
    opencode_sha=c57a442a1ccc2a3e0a5c841710bbf056c2a1ded2478736a275b557cc71e29a9b
    browse_pkg=browse-darwin-x64
    browse_sha=c3f094d29ff6494e91f4bfcefa358e912a71bb5ff7ca61ff204d6b8a75a992dd
    deadbolt_sha=54486240c26e103bba89b9cf95a1aa7c868416588b3e21ffac7b5c3dc1e51051
    deadbolt_asset=deadbolt-$DEADBOLT_VERSION-darwin-x64.tar.gz
    exe= ;;
  x86_64-pc-windows-msvc)
    opencode_asset=opencode-windows-x64-baseline.zip
    opencode_sha=ed2ae9dc00d7f268bc96f456eb4d61297a0001a12d3eeaf87dd115bffc9bb0a8
    browse_pkg=browse-windows-x64
    browse_sha=abbb885a3da379f37cc60f6f679e7334505e057c64f93797bde8c3ed3ebfbd9d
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
