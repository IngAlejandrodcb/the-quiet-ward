#!/bin/sh
# The Linux version, out/the-quiet-ward-linux.tar.gz. It runs on any x86-64 desktop whose C library is not older than
# the one it was built with.
set -e
cd "$(dirname "$0")/.."
# not `target-cpu=native`, which .cargo/config.toml asks for: this one has to run on other people's processors
RUSTFLAGS="-C target-cpu=x86-64-v2" cargo build --release --no-default-features --target x86_64-unknown-linux-gnu -p game
[ -d out/web/data ] || scripts/pack.sh out/web/data 0.004 82
n=the-quiet-ward d=out/linux/the-quiet-ward
rm -rf "$d" "out/$n-linux.tar.gz"
mkdir -p "$d/data"
strip -o "$d/$n" target/x86_64-unknown-linux-gnu/release/game
chmod 755 "$d/$n"
# the desktop makes its own sounds
cp -r out/web/data/*.ward out/web/data/tex "$d/data/"
cat > "$d/README.txt" <<'T'
THE QUIET WARD

Unpack everything first, and keep the "data" folder beside the program.
Then open a terminal in this folder and run

    ./the-quiet-ward

W A S D  walk          Mouse  look
Shift    run           F      torch
E        read, take    Esc    pause and settings
F11      window or full screen

Needs a 64-bit PC, a desktop with X11 or XWayland, and a graphics card with
a Vulkan driver (packages: mesa-vulkan-drivers, or NVIDIA's own driver).
If it is slow, choose a lower quality in Settings.
T
tar -C out/linux --owner=0 --group=0 -czf "out/$n-linux.tar.gz" "$n" && ls -la "out/$n-linux.tar.gz"
