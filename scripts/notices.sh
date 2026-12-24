#!/usr/bin/env bash
# Rewrites the Rust crate part of THIRD_PARTY_NOTICES.md: the crates compiled into the app for the targets the
# installers ship (about.toml), each licence text once (about.hbs), then the NOTICE files those crates carry.
# Everything above the marker line is written by hand and kept as it is.
#   cargo install cargo-about --locked --features cli
#   scripts/notices.sh
set -euo pipefail

root="$(cd "$(dirname "$0")/.." && pwd)"
notices="$root/THIRD_PARTY_NOTICES.md"
marker='<!-- Everything below this line is made by scripts/notices.sh. Edit about.toml or about.hbs instead. -->'
grep -qxF "$marker" "$notices" || { echo "The marker line is missing from $notices" >&2; exit 1; }

work="$(mktemp -d)"
trap 'rm -rf "$work"' EXIT
cd "$root"

cargo about generate --locked --fail about.hbs -o "$work/crates.md"
# The same crates, one per line: name, version and manifest path.
printf '{{#each crates}}{{{package.name}}}\t{{{package.version}}}\t{{{package.manifest_path}}}\n{{/each}}' \
  > "$work/list.hbs"
cargo about generate --locked "$work/list.hbs" -o "$work/crates.tsv"

{
  awk -v marker="$marker" '{ print } $0 == marker { exit }' "$notices"
  echo
  cat "$work/crates.md"
  echo
  echo '## NOTICE files of those crates'
  while IFS=$'\t' read -r name version manifest; do
    for file in "$(dirname "$manifest")"/NOTICE*; do
      [ -f "$file" ] || continue
      printf '\n### %s %s: %s\n\n````text\n' "$name" "$version" "$(basename "$file")"
      cat "$file"
      printf '\n````\n'
    done
  done < "$work/crates.tsv"
} > "$work/notices.md"
mv "$work/notices.md" "$notices"
echo "wrote $notices"
