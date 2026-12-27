//! Hydrotherapy: tubs of black water that remember the room differently.
use super::arch::*;
use crate::geom::*;
use crate::noise::*;
use crate::props::*;
use crate::signs::Sign;
use crate::*;
use std::f32::consts::PI;

pub const TUB: Vec3 = vec3(0.0, 0.0, -6.0);
/// Where the way out is, along the far wall.
const OUT: f32 = 1.6;

pub fn build() -> Set {
    let mut s = Set::new(Env { fog: 0.030, dust: 0.4, fog_tint: vec3(0.8, 0.95, 0.9), ..Env::default() });
    let r = Room::new(5.0, 11.0, 3.4);
    use Side::*;
    let mut m = Mesh::new();
    let bands = [(2.1, M::TileWhite), (r.h, M::PaintGreen)];
    let door = [ward_door_hole(0.0)];
    let wins = [hole(-3.2, 2.05, 1.3, 0.9), hole(0.0, 2.05, 1.3, 0.9), hole(3.2, 2.05, 1.3, 0.9)];
    r.wall(&mut s, &mut m, Left, &bands, &[], 0.24);
    r.wall(&mut s, &mut m, Right, &bands, &[], 0.24);
    r.wall(&mut s, &mut m, Far, &bands, &[wins[0], wins[1], ward_door_hole(OUT), wins[2]], fittings::REVEAL);
    r.wall(&mut s, &mut m, Near, &bands, &door, 0.24);
    floor(&mut m, (r.x0, r.x1), (0.0, -r.len), 0.0, M::FloorTile);
    ceiling(&mut m, (r.x0, r.x1), (0.0, -r.len), r.h, M::Ceiling);
    uneven(&mut m, 0.005, 31);
    r.slabs(&mut m);
    hang_door(&mut s, &mut m, &r, Near, 0.0, 0.24, 0, None, 0.0);
    for w in wins {
        hang_window(&mut s, &mut m, &r, Far, w, 2, true);
    }
    // the way out: hung like any other door, but its leaf can move
    let (w, h) = DOOR;
    let f = r.on(Far, OUT, 0.0, -fittings::REVEAL * 0.5);
    m.add(&fittings::door_frame(w, h, fittings::REVEAL), f);
    void_behind(&mut m, r.on(Far, OUT, 0.0, 0.0), w, h, fittings::REVEAL - 0.02, 0.9);
    let leaf = f * Affine3A::from_translation(fittings::door_hang(w, fittings::REVEAL));
    let id = s.mesh(cache::mesh("ward door 0", || fittings::ward_door(0)));
    s.actor("door_out", id, leaf);
    let id = s.mesh(fittings::ward_door_glass(0));
    s.actor("door_out_glass", id, leaf).vis = vis::NO_SHADOW;
    let p = f.transform_point3(Vec3::ZERO);
    s.solid(p - vec3(0.6, 0.0, 0.2), p + vec3(0.6, 2.2, 0.2));
    // tile cap and floor channel
    for side in [Left, Right, Far, Near] {
        let (c, l) = if matches!(side, Left | Right) { (-r.len * 0.5, r.len) } else { (0.0, 10.0) };
        if side != Far && side != Near {
            let mut b = Mesh::new();
            b.bevel_box(vec3(-l * 0.5, -0.03, 0.0), vec3(l * 0.5, 0.03, 0.022), 0.01, M::TileGreen);
            m.add(&b, r.on(side, c, 2.1, 0.0));
        }
        if side != Near {
            for (i, k) in [-0.25f32, 0.25].into_iter().enumerate() {
                r.curls(&mut m, side, c + k * l, l * 0.5, if side == Far { 2.98 } else { 2.15 }, 3.38, 1.1, M::PaintGreen, 5 * side as u32 + i as u32);
            }
        }
        m.add(&debris::dust_drift(l - 0.4, 80 + side as u32), r.on(side, c, 0.0, 0.0));
    }
    for z in [-2.75f32, -8.25] {
        let y = at(0.0, r.h, z);
        m.add(&debris::ceiling_flakes_on(10.0, 5.5, 0.7, M::Ceiling, 55 + (-z) as u32, y), y);
        m.add(&debris::floor_flakes(10.0, 5.5, 0.25, M::FlakeGreen, 57 + (-z) as u32), at(0.0, 0.0, z));
    }
    let tub = cache::mesh("bathtub", furniture::bathtub);
    let water = cache::mesh("tub water", furniture::tub_water);
    let canvas = cache::mesh("tub canvas", furniture::tub_canvas);
    for (i, (x, z)) in [(-3.1f32, -6.0f32), (0.0, -6.0), (3.1, -6.0), (-3.1, -9.2), (0.0, -9.2), (3.1, -9.2)].into_iter().enumerate() {
        let p = at_yaw(x, 0.0, z, if i == 1 { 0.0 } else { [0.03, 0.0, -0.04, 0.02, -0.03, 0.05][i] });
        m.add(&tub, p);
        block(&mut s, x, z, 0.45, 1.05, 0.7);
        match i {
            1 => {
                let id = s.mesh(water.clone());
                s.actor("tub_water", id, p);
            }
            0 | 4 => {
                m.add(&canvas, p);
            }
            2 => {
                let id = s.mesh(water.clone());
                s.put(id, p);
            }
            _ => {}
        }
    }
    // services: supply pipes over the tubs, valves, hoses
    for x in [-3.1f32, 0.0, 3.1] {
        fittings::pipe(&mut m, &[vec3(x + 0.12, 3.05, 0.0 - 0.3), vec3(x + 0.12, 3.05, -10.8)], 0.032, M::Rust);
        for z in [-4.86f32, -8.06] {
            fittings::pipe(&mut m, &[vec3(x + 0.12, 3.05, z), vec3(x + 0.12, 0.95, z)], 0.018, M::MetalPaint);
        }
    }
    m.add(&fittings::wall_pipes(9.0), r.on(Left, -5.6, 0.32, 0.0));
    m.add(&fittings::wall_pipes(9.0), r.on(Right, -5.6, 2.45, 0.0));
    let hose = curve(&[vec3(4.96, 1.5, -3.2), vec3(4.8, 1.0, -3.3), vec3(4.72, 0.3, -3.6), vec3(4.3, 0.03, -3.9), vec3(3.8, 0.02, -3.6), vec3(3.5, 0.02, -4.1), vec3(3.9, 0.03, -4.4)], 12);
    m.tube(&hose, 0.017, 10, M::Rubber);
    m.add(&fittings::sign_plate(Sign::Hydrotherapy), r.on(Near, 0.0, 2.55, 0.002));
    m.add(&fittings::wall_clock(), r.on(Left, -3.0, 2.6, 0.0));
    m.add(&fittings::notice(Sign::Orders), r.on(Right, -3.0, 1.6, 0.004));
    m.add(&furniture::stool(), at_yaw(-1.15, 0.0, -3.9, 0.4));
    m.add(&furniture::instrument_trolley(), at_yaw(-4.3, 0.0, -2.6, 0.5));
    block(&mut s, -4.3, -2.6, 0.35, 0.35, 0.9);
    m.add(&cache::mesh("wheelchair", furniture::wheelchair), at_yaw(4.1, 0.0, -1.6, -2.2));
    block(&mut s, 4.1, -1.6, 0.45, 0.45, 1.1);
    m.add(&cache::mesh("rags 1", || debris::rags(1)), at(-1.6, 0.0, -7.6));
    m.add(&debris::broken_tiles(2.0, 1.4, 34, 3), at(-3.9, 0.0, -4.0));
    m.add(&debris::broken_tiles(1.6, 1.2, 22, 6), at(3.8, 0.0, -7.6));
    m.add(&debris::plaster_rubble(0.6, 17), at(-1.6, 0.0, -10.2));
    m.add(&debris::ceiling_hole(0.8, 17), at(-1.6, r.h, -9.9));
    for x in [-2.6f32, 2.6] {
        m.add(&cache::mesh("ceiling lamp", fittings::ceiling_lamp), at(x, r.h, -3.2));
    }
    s.place(m, Affine3A::IDENTITY);

    // what the water shows: the room lit, and company
    let mut f = Mesh::new();
    // bent over the far side so that the water, seen from this side, holds their heads
    let look_at = |x: f32, z: f32| (TUB.x + 0.1 - x).atan2(-5.95 - z);
    for (x, z, tall, v, k, lean) in [
        (-1.46f32, -5.30f32, true, 0u32, 0.80f32, 0.36f32), (-1.52, -6.02, true, 2, 0.84, 0.26), (-1.44, -6.74, true, 0, 0.78, 0.38),
        (-1.75, -4.62, false, 3, 0.98, 0.24), (-1.80, -7.35, false, 1, 0.98, 0.22), (-0.45, -7.95, false, 2, 1.0, 0.22), (0.95, -7.70, false, 0, 1.0, 0.2),
    ] {
        let mesh = if tall { cache::mesh(&format!("tall {v}"), || figures::tall_figure(v)) } else { cache::mesh(&format!("standing {v}"), || figures::sheeted_standing(v)) };
        let q = Quat::from_rotation_y(look_at(x, z)) * Quat::from_rotation_x(lean);
        f.add(&mesh, Affine3A::from_scale_rotation_translation(Vec3::splat(k), q, vec3(x, 0.0, z)));
    }
    let id = s.mesh(f);
    s.actor("mirror_figures", id, Affine3A::IDENTITY).vis = vis::MIRROR_ONLY;
    let (mut a, mut b) = (Mesh::new(), Mesh::new());
    for x in [-1.9f32, 0.0, 1.9] {
        a.add(&cache::mesh("ceiling lamp", fittings::ceiling_lamp), at(x, r.h, -6.0));
        b.add(&fittings::ceiling_lamp_bulb(), at(x, r.h, -6.0));
        s.light("mirror_lamp", LightKind::Point { radius: 0.03 }, vec3(x, r.h, -6.0) + fittings::LAMP_BULB, Vec3::NEG_Y, WARM * 0.8, 0.0);
    }
    let id = s.mesh(a);
    s.actor("mirror_room", id, Affine3A::IDENTITY).vis = vis::MIRROR_ONLY;
    let id = s.mesh(b);
    let o = s.actor("mirror_bulbs", id, Affine3A::IDENTITY);
    (o.vis, o.glow) = (vis::MIRROR_ONLY, "mirror_lamp".into());
    s.light("moon", LightKind::Sun { spread: 0.007 }, Vec3::ZERO, vec3(0.25, -0.72, 0.65), vec3(0.20, 0.27, 0.36), 1.0);
    s.mark("spawn", vec3(0.0, 0.0, -0.9), 0.0);
    s.mark("exit", vec3(1.6, 0.0, -10.4), PI);
    s
}
