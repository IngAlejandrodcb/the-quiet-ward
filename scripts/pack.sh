#!/bin/sh
# Rooms, textures and sounds as files: scripts/pack.sh <folder> [largest error in metres] [jpeg quality]
# Needs ffmpeg (for the sounds). Set WARD_CACHE to keep synthesised textures between runs.
set -e
cd "$(dirname "$0")/.."
out=${1:?folder} err=${2:-0.0015} q=${3:-90}
[ -x target/fast/game ] || cargo build --profile fast -p game
g=target/fast/game
$g pack out="$out" err="$err" jpeg="$q" only=exterior,lobby,corridor,ward &
$g pack out="$out" err="$err" jpeg="$q" only=hydro,twist,dayroom,clean &
$g pack out="$out" jpeg="$q" only=tex &
wait
$g pack out="$out" only=sound
mkdir -p "$out/snd"
for f in "$out"/raw/*.s16; do
    ffmpeg -y -loglevel error -f s16le -ar 48000 -ac 2 -i "$f" -c:a libmp3lame -b:a 128k "$out/snd/$(basename "$f" .s16).mp3"
done
rm -r "$out/raw"
