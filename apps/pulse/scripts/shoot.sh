#!/bin/sh
# scripts/shoot.sh "<steps>" [size] [place]: runs Pulse off the screen on scratch settings. SHOTS says where pictures go.
cd "$(dirname "$0")/.." || exit 1
D=$(cygpath -m "${SHOTS:-./target/shots}"); mkdir -p "$D" "$D/data"
P=$(printf %s "$1" | sed "s#shot \([a-z0-9-]*\)#shot $D/\1.png#g")
PULSE_DATA="$D/data" PULSE_SIZE="${2:-1240x800}" PULSE_SCRIPT="$P;quit" timeout 120 ./target/release/pulse.exe ${3:-home}
