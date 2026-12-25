#!/bin/sh
# scripts/shoot.sh "<steps>" [size] [place]: runs Stow off the screen on scratch settings. SHOTS says where pictures go.
cd "$(dirname "$0")/.." || exit 1
D=$(cygpath -m "${SHOTS:-./target/shots}"); mkdir -p "$D" "$D/data"
P=$(printf %s "$1" | sed "s#shot \([a-z0-9-]*\)#shot $D/\1.png#g")
STOW_DATA="$D/data" STOW_SIZE="${2:-1240x800}" STOW_SCRIPT="$P;quit" timeout 120 ./target/debug/stow.exe "${3:-stow:home}"
