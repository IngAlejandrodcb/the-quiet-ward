#!/bin/sh
# The Windows version as a zip, out/the-quiet-ward-windows.zip. Needs mingw-w64 and zip.
set -e
cd "$(dirname "$0")/.."
cargo build --release --no-default-features --target x86_64-pc-windows-gnu -p game
[ -d out/web/data ] || scripts/pack.sh out/web/data 0.004 82
d="out/The Quiet Ward"
rm -rf "$d" out/the-quiet-ward-windows.zip
mkdir -p "$d/data"
x86_64-w64-mingw32-strip -o "$d/The Quiet Ward.exe" target/x86_64-pc-windows-gnu/release/game.exe
# the desktop makes its own sounds
cp -r out/web/data/*.ward out/web/data/tex "$d/data/"
cat > "$d/Read me.txt" <<'T'
THE QUIET WARD

Unzip everything first. Then double-click "The Quiet Ward", and keep the
"data" folder beside it.

W A S D  walk          Mouse  look
Shift    run           F      torch
E        read, take    Esc    pause and settings
F11      window or full screen

Needs Windows 10 or later and a graphics card with DirectX 12 or Vulkan.
If it is slow, choose a lower quality in Settings.
Windows may warn about an unknown publisher, because the program is not signed.
T
sed -i 's/$/\r/' "$d/Read me.txt"
cd out && zip -qr -9 the-quiet-ward-windows.zip "The Quiet Ward" && ls -la the-quiet-ward-windows.zip
