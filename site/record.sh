#!/bin/sh
# Makes the screenshots and the recorded lights of the website anew, from the real app.
# Needed after changes to the look of the app or to the demo rigs in crates/app/src/shots.rs.
# Needs cwebp (brew install webp).
set -eu
cd "$(dirname "$0")/.."
export LICHTWERK_SITE="$PWD/target/site"
mkdir -p "$LICHTWERK_SITE"
cargo test -p lichtwerk-app shots::
for name in patch design live; do
  # The test window has a black edge of 16 pixels.
  cwebp -quiet -q 86 -crop 16 16 2728 1688 "$LICHTWERK_SITE/$name.png" -o "site/src/static/shots/$name.webp"
  cwebp -quiet -q 80 -crop 16 16 2728 1688 -resize 1364 0 "$LICHTWERK_SITE/$name.png" -o "site/src/static/shots/$name-small.webp"
done
node site/pack.mjs "$LICHTWERK_SITE" site/src/static/rigs
