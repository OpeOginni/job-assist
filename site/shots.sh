#!/bin/sh
# Redraws the app screenshots the site uses, from the app's own scenes, in light and dark.
# Run from the repository root after `cargo build -p job-search-assistant`. Needs cwebp.
set -eu
app=target/debug/job-search-assistant
out=site/img
tmp=$(mktemp -d)
for scene in scored-good setup-cv jobs-find-notes documents apply-review assistant-chat; do
  for theme in light dark; do
    JSA_DATA_DIR="$tmp/data" "$app" --scene "$scene" --theme "$theme" --snap "$tmp/$scene-$theme.png" --size 1200x780 2>/dev/null
    cwebp -quiet -q 80 -resize 1400 0 "$tmp/$scene-$theme.png" -o "$out/$scene-$theme.webp"
  done
done
rm -rf "$tmp"
