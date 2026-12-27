#!/bin/sh
# The browser version, into out/web. Needs wasm-bindgen-cli (same version as in Cargo.lock) and, if there, wasm-opt.
set -e
cd "$(dirname "$0")/.."
cargo build --target wasm32-unknown-unknown --release --no-default-features -p game
wasm-bindgen --target web --no-typescript --out-dir out/web target/wasm32-unknown-unknown/release/game.wasm
if command -v wasm-opt >/dev/null; then
    wasm-opt -O3 --enable-bulk-memory --enable-reference-types --enable-nontrapping-float-to-int --enable-sign-ext --enable-mutable-globals --enable-multivalue --strip-debug -o out/web/small.wasm out/web/game_bg.wasm && mv out/web/small.wasm out/web/game_bg.wasm
fi
[ -d out/web/data ] || scripts/pack.sh out/web/data 0.004 82
cp crates/game/web/cover.jpg out/web/
sed "s/__SIZE__/$(wc -c < out/web/game_bg.wasm | tr -d ' ')/" crates/game/web/index.html > out/web/index.html
du -sh out/web
