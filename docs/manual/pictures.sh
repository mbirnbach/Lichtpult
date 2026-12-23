#!/bin/sh
# Makes the pictures of the manual anew, in every language, from the real app with a demo show
# (crates/app/src/shots.rs). Needs cwebp (brew install webp). Then: node site/print.mjs
set -eu
cd "$(dirname "$0")/../.."
export LICHTWERK_MANUAL="$PWD/target/manual"
rm -rf "$LICHTWERK_MANUAL"
mkdir -p "$LICHTWERK_MANUAL"
cargo test -q -p lichtwerk-app shots::manual
for l in en de; do
    rm -rf "docs/manual/pictures/$l"
    mkdir -p "docs/manual/pictures/$l"
    for f in "$LICHTWERK_MANUAL/$l"/*.png; do
        cwebp -quiet -q 84 "$f" -o "docs/manual/pictures/$l/$(basename "$f" .png).webp"
    done
done
du -sh docs/manual/pictures/*
