#!/bin/sh
# Makes the pictures of the manual anew, in every language, from the real app with a demo show
# (crates/app/src/shots.rs). Needs cwebp (brew install webp). Then: node site/print.mjs
set -eu
cd "$(dirname "$0")/../.."
export LICHTPULT_MANUAL="$PWD/target/manual"
rm -rf "$LICHTPULT_MANUAL"
mkdir -p "$LICHTPULT_MANUAL"
cargo test -q -p lichtpult-app shots::manual
for l in en de; do
    rm -rf "docs/manual/pictures/$l"
    mkdir -p "docs/manual/pictures/$l"
    for f in "$LICHTPULT_MANUAL/$l"/*.png; do
        cwebp -quiet -q 84 "$f" -o "docs/manual/pictures/$l/$(basename "$f" .png).webp"
    done
done
du -sh docs/manual/pictures/*
