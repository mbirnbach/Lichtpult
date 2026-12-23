#!/bin/sh
# Makes the pictures of the README anew, from the real app with a demo show
# (crates/app/src/shots.rs). Needs cwebp and img2webp (brew install webp).
set -eu
cd "$(dirname "$0")/../.."
out=$PWD/docs/pictures
export LICHTWERK_README="$PWD/target/readme" LICHTWERK_SITE="$PWD/target/readme/stills"
rm -rf "$LICHTWERK_README"
mkdir -p "$LICHTWERK_SITE"
cargo test -q -p lichtwerk-app shots:: -- --skip website_room --skip website_club --skip website_hall --skip website_tabs_german
for film in live colour; do
    # shellcheck disable=SC2046
    (cd "$LICHTWERK_README/$film" && img2webp -loop 0 -lossy -q 60 -m 3 $(cat list.txt) -o "$out/$film.webp") &
done
wait
for still in patch; do
    cwebp -quiet -q 82 -crop 16 16 2728 1688 -resize 1840 0 "$LICHTWERK_SITE/en/$still.png" -o "$out/$still.webp"
done
ls -lh "$out"
