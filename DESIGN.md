# THE QUIET WARD

A three-minute horror short and a playable game, one Rust code base. Night. An urban explorer walks alone,
torch in hand, into Greyhollow Psychiatric Hospital (fictional, closed 1974). First-person throughout. No gore, no
faces: dread comes from light, sheets, water and rooms that disobey. Look: photographic realism (worn, wet, dirty,
physically lit) in which one thing per room is impossible.

## Timeline (24 fps, 180 s)

| t (s) | set | what happens |
|---|---|---|
| 0-6 | black | Rain, far thunder. Text: "Greyhollow Psychiatric Hospital / closed 1974". Torch click at 5.5 |
| 6-22 | `exterior` | Walk through wet grass and fog to the facade. 14.0 a first-floor window lights, a still silhouette in it; 15.2 dark. 20 the double doors creak open |
| 22-42 | `lobby` | Checker floor, reception counter, papers, sign to Ward 9. A wheelchair faces the far wall; 36-40 it turns to face us. 40.5 the doors slam behind |
| 42-66 | `corridor` | Long corridor of ward doors. 52 torch flickers. 55-56.5 far lamp lights itself: tall figure under it. 58 again, much nearer, for 10 frames. 59.5-61 dark. Empty. 62-66 a ward door creaks open |
| 66-90 | `ward` | Moonlit windows, two rows of iron beds, one covered shape that breathes. 80 tilt up: the same ward hangs from the ceiling, beds and all. 88 the covered bed is flat and empty |
| 90-112 | `hydro` | Tiled hydrotherapy room, tubs of black water. 97 a ripple. 102-108 the water reflects the room lit, with figures standing round the tub; the room itself is dark and empty. 111.5 torch dies |
| 112-134 | `twist` | The corridor, but it corkscrews; gravity follows. Chairs and papers hang in the air. 126 the end door recedes |
| 134-156 | `dayroom` | A CRT hisses before rows of seated figures under sheets. The screen shows us, live, from behind, something tall at our back. 146 whip round: nothing. 149 back: every chair now faces us. 151.5 screen dies. 153 they are closer. 154.5 dark |
| 156-167 | `corridor` | Run. Lamps go out one by one behind. White light round the exit doors. 167 burst through |
| 167-175 | `clean` | On our back on a gurney, 1962, spotless, ceiling lights sliding past. 173.5 a sheet is drawn over the lens |
| 175-180 | black | Title: THE QUIET WARD |

## Conventions

* Metres, Y up, right-handed, linear colour. Yaw 0 looks along -Z.
* Props stand on y = 0, centred on x and z, front facing +Z. Beds, tubs and gurneys lie along Z, head at -Z.
* Doors: hinge edge on the Y axis at the origin, leaf extending to +X, thickness centred on z = 0, front +Z.
* Ceiling fittings hang from the origin (ceiling point) downwards.
* `Mesh` UVs are in metres. Bevel edges (`bevel_box`), never use perfectly sharp ones on anything within 3 m.
* Real objects are irregular: vary, dent, tilt, sag. Every prop with a `variant: u32` must visibly differ.
* Everything deterministic: `noise::Rng::new(seed)` only.
* Budgets (triangles): hero prop 20-60k, repeated prop 5-15k, small debris 20-200 each.
* Materials are listed in `material.rs`. Emissive lamp parts go in a separate mesh so the set can give the object a
  `glow` light name and `vis::NO_SHADOW`.

## Look at your work

    cargo run -q --profile fast --bin preview -- prop=<name> out=out/x.png      # studio turntable: add yaw=, dist=, height=
    cargo run -q --profile fast --bin preview -- tex=<Name> out=out/x.png       # texture on a wall panel, torchlit
    cargo run -q --profile fast --bin preview -- set=<name> eye=x,y,z at=x,y,z fov=62 torch=1 out=out/x.png

Options: `w= h= spp=` (default 960x540, 8), `ev=` fixes exposure, `fog=0` disables haze, `level=<light>:<value>` (repeatable), `soft=1` studio fill.
Then open the PNG with the Read tool and judge it as a film still. If it looks like computer graphics, fix it.

## Floor plans (binding: the film and the game address these by name)

Rooms have their entrance wall at z = 0 and extend towards -Z, floor y = 0, centred on x = 0 unless stated.
Every set: `marks` "spawn" and "exit" (plus others named here), `solids` for walls and large furniture, `Env` tuned.
Objects the film moves are `actor`s with the exact names below. Lamp glass is its own object with `glow` = its light.

* **exterior** - facade plane z = 0 facing +Z, three storeys, brick with stone dressings, x -22..22, hipped roof and
  chimneys against the sky. Entrance at x = 0: three stone steps (top y = 0.45, z 0..1.8), stone porch, hospital name over it.
  `door_front_l` hinge (-1.0, 0.45, 0), `door_front_r` hinge (1.0, 0.45, 0), opening inwards (-Z), blackness behind plus a hint
  of checker floor. First-floor window centred (-4.2, 6.1, 0): curtains, `figure_window` silhouette 0.8 m behind it, light
  `window_lit` (level 0 by default). Path from (0, 0, 28) to the steps: gravel, puddles, wet grass both sides, bare trees, an iron
  gate with one leaf hanging at z = 24, a toppled wheelchair in the grass at (-3, 0, 12). Light `moon`. Env: rain 1, fog 0.03.
* **lobby** - x -6..6, z 0..-14, h 4.2. `door_front_l/r` at z = 0 (closed by default, hinges x = -1/+1). Checker floor. Two square
  columns at (+-2.6, -7). Reception counter along the left, x = -3.9, z -5..-8.6, customers' side +X; pigeonholes, clock at 3:07. Sign to
  Ward 9 and an open archway in the right wall at z = -11 (dark corridor stub behind it, mark "exit"). `wheelchair` at (0.9, 0, -11.6)
  facing the far wall (yaw pi). Tall boarded windows either side of the entrance letting blades of moonlight in. Suitcases, papers, fallen ceiling.
* **corridor** - x -1.4..1.4, z 0..-44, h 3.2. Green dado to 1.35 m, cream above, ward doors both sides every 4 m (first at z = -4,
  staggered 2 m between sides), pipes along the right cornice, radiators, debris. Lamps `lamp_0`..`lamp_9` at z = -4 - 4i, x = 0
  (level 0 by default; colour warm). `figure` (tall_figure) at (0, 0, -40), hidden by default. `door_ajar` left wall, hinge at
  (-1.4, 0, -16.5), leaf along -Z when closed, opens into the corridor. `door_exit_l/r` at z = -44 (hinges x = -1/+1), light `exit_glow`
  behind them (white, level 0) leaking round their edges.
* **ward** - x -5..5, z 0..-26, h 5.4. Six tall windows on the left wall, light `moon` through them (shafts across the aisle).
  Beds in two rows of seven, heads to the side walls, pitch 3.4 m from z = -3, aisle |x| < 1.3. The fourth on the right (z = -13.2) is the
  covered one: actors `cover_body` (visible) and `cover_flat` (hidden) on the same bed. A full mirrored row of beds, lockers and lying
  sheeted shapes hangs from the ceiling directly above, in one actor `ceiling_ward` (visible by default). Drip stands, hanging sheets between some beds.
* **hydro** - x -5..5, z 0..-11, h 3.4. White tile to 2.1 m, green above, mosaic floor with drains and standing water. Tubs in two rows
  of three; the hero tub at (0, 0, -6), head at -Z, with `tub_water` (y = 0.47). `mirror_figures`: seven standing sheeted figures round the
  hero tub leaning over it, `vis::MIRROR_ONLY`. `mirror_room`: three lit lamps above, `vis::MIRROR_ONLY`, light `mirror_lamp` at (0, 2.6, -6).
  Lights whose name starts with `mirror_` only act on what is seen in reflections. Hoses, valves, pipes, canvas covers, a stool.
* **twist** - the corridor lengthened to z = -70 and wound about the axis (x = 0, y = 1.6): `pub fn angle(z: f32) -> f32` (0 at z > -6,
  smoothly growing to 2 pi at z = -62) and `pub fn warp(p: Vec3) -> Vec3`. Doors, pipes and lamps wind with it. Lamps `lamp_0`.. every 8 m, dim, level 0.35.
  Weightless in the middle: actors `float_0`..`float_11` (chairs, papers, a shoe, a bed, a wheelchair) at given poses; mark each one's rest
  position. `end_door` at z = -66 in warped space (a single lit door, light `end_light`).
* **dayroom** - x -6..6, z 0..-13, h 3.6. `tv` set on a trolley at (0, 0, -11.8) facing +Z; actor `tv_screen` with glow `tv`, light `tv` (rect, cold,
  level 1) in front of it. Sitters `sitter_0`..`sitter_23` (each: chair + sheeted figure) in four rows of six facing the television, rows at
  z = -9.6, -8.0, -6.4, -4.8, three either side of a 1.5 m aisle at x = 0. Boarded windows, piano, card table, wallpaper peeling in sheets.
  `figure` (tall_figure) and `explorer`, hidden by default. Mark "monitor" at (0.9, 2.5, -0.3) looking down the room to -Z.
* **clean** - 1962: x -1.5..1.5, z 0..-44, h 2.8, spotless. Fluorescent fittings on the ceiling every 2.6 m (light `tubes`, one rect per fitting is
  too many: use one long rect plus emissive tubes), swing doors, clocks, ward signs seen from below. `lens_sheet` hidden by default. Empty but for `porter` (tall_figure, stooped), who pushes the gurney and is seen only at the very end.
