#!/bin/sh
# Starts a program on a screen that only exists in memory, and takes a picture:
#
#   sh packaging/linux/try.sh picture.png lichtpult-app stage.mvr
set -eu
picture=$1; shift
export PICTURE="$picture"
exec xvfb-run -a -s "-screen 0 1400x900x24" sh -c '
    "$@" & p=$!
    sleep 15
    kill -0 $p || { echo "It stopped by itself."; wait $p; exit 1; }
    import -window root "$PICTURE"
    kill $p
    # An empty screen has one colour.
    colors=$(identify -format %k "$PICTURE")
    echo "$colors colours"
    [ "$colors" -gt 100 ]
' try "$@"
