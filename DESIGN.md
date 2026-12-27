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
