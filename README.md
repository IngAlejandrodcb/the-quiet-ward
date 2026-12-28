# The Quiet Ward

A three-minute first-person horror film and a playable game, both made by one Rust program from the same rooms.
Someone with a torch goes into Greyhollow Psychiatric Hospital, closed since 1974. Somebody left a lamp on.

Everything is made by code: rooms, furniture, figures, textures, sounds and music. There are no downloaded models,
photographs or samples. The only outside art is the typefaces on the signs, papers, titles and menus:
they are free fonts under the SIL Open Font License, and each licence lies beside its font in `assets/fonts` and `crates/game/assets`.

| Crate | What it does |
| --- | --- |
| `crates/world` | The hospital: sets, props, materials, textures, and the film's camera, light and sound cues |
| `crates/tracer` | Path tracer that renders the film; it cleans the picture with Intel Open Image Denoise |
| `crates/audio` | Synthesises every sound, and mixes the soundtrack |
| `crates/game` | The game, on wgpu: Windows, Linux, macOS and browsers with WebGPU |

`DESIGN.md` has the story, the floor plans and the conventions. Rust 1.101 or later is needed.

## Play

```sh
cargo run --release -p game
```

On Linux this first needs a C++ compiler, the ALSA headers and a Vulkan driver. On Debian, Ubuntu and Mint:

```sh
sudo apt install build-essential pkg-config libasound2-dev libxkbcommon-x11-0 mesa-vulkan-drivers
```

W A S D walks, the mouse looks, Shift runs, F is the torch, E reads and takes, Esc pauses. On a touch screen the left
thumb walks and the right thumb looks. The first start builds all the textures and takes a while; `scripts/pack.sh`
writes them, and the rooms, to a `data` folder that the program uses when it lies beside it.

`scripts/web.sh` makes the browser version in `out/web`; `scripts/windows.sh` makes the Windows zip and
`scripts/linux.sh` the Linux package.

`game bot` plays the whole story by itself and fails if a scene does not happen; `game shot` renders one picture.

## Render the film

The denoiser is not in this repository: put `libOpenImageDenoise` (2.x) into `vendor/lib`. ffmpeg must be installed.

```sh
cargo build --release -p tracer -p audio
target/release/film render w=1280 h=720 spp=4 gi=1 out=out/segments
target/release/soundtrack out=out/film.wav
target/release/film mux dir=out/segments wav=out/film.wav out=out/the-quiet-ward.mp4
```

`film render` writes two-second segments and skips the ones that exist, so it can be stopped and started again.
`film sheet` draws a contact sheet and `film still t=15` a single frame. `film cut` and `soundtrack cut=` make a
shorter version from a list of time ranges.

## Tests

```sh
cargo test --release --workspace
```
