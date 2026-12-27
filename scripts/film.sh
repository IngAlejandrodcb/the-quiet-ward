#!/bin/sh
# Render whatever is missing of the film, then put together the 3:00 version and the 2:20 cut (the longest video a
# free X account may post).
set -e
cd "$(dirname "$0")/.."
bin=target/fast
[ -x $bin/film ] && [ -x $bin/soundtrack ] || cargo build --profile fast -p tracer -p audio
CUT=0.8-6,9.5-22,22-26.5,33-42,42-44.5,50-62,66-68.5,74.5-90,95.5-112,112-115.5,120.5-134,134-136.5,140-156,156-179.9
[ "$1" = join ] || nice -n 10 $bin/film render w=1280 h=720 spp=4 gi=1 out=out/segments
[ -f out/film.wav ] || $bin/soundtrack out=out/film.wav
[ -f out/cut.wav ] || $bin/soundtrack out=out/cut.wav cut=$CUT
$bin/film mux dir=out/segments wav=out/film.wav crf=22 out=out/the-quiet-ward.mp4
$bin/film cut list=$CUT wav=out/cut.wav crf=22 out=out/the-quiet-ward-2m20.mp4
