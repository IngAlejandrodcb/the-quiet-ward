//! Ward 9: two rows of beds under moonlight, and the same again on the ceiling.
use super::arch::*;
use crate::geom::*;
use crate::noise::*;
use crate::props::*;
use crate::signs::Sign;
use crate::*;
use std::f32::consts::{FRAC_PI_2, PI};

const H: f32 = 5.4;
const BEDS: usize = 7;
fn bed_z(i: usize) -> f32 {
    -3.0 - 3.4 * i as f32
}
/// Bed frame of reference: head to the side wall. `right` row or left.
fn bed_at(right: bool, i: usize) -> Affine3A {
    if right { at_yaw(3.82, 0.0, bed_z(i), -FRAC_PI_2) } else { at_yaw(-3.82, 0.0, bed_z(i), FRAC_PI_2) }
}
/// Made beds, bare beds and stripped frames, shared by floor and ceiling.
fn bed(v: u32) -> Mesh {
    match v {
        0..=2 => cache::mesh(&format!("made bed {v}"), || furniture::made_bed(v)),
        3 => cache::mesh("bare bed", || {
            let mut b = furniture::ward_bed(1);
            b.add(&furniture::mattress(1), at(0.0, 0.45, 0.0));
            b
        }),
        4 => cache::mesh("folded bed", || {
            let mut b = furniture::ward_bed(0);
            b.add(&furniture::mattress(3), at(0.0, 0.45, 0.0));
            b
        }),
        _ => cache::mesh("frame bed", || furniture::ward_bed(3)),
    }
}

pub fn build() -> Set {
    let mut s = Set::new(Env { fog: 0.026, dust: 1.0, ..Env::default() });
    let r = Room::new(5.0, 26.0, H);
    use Side::*;
    let mut m = Mesh::new();
    let bands = [(1.45, M::PaintBlue), (H, M::PaintCream)];
    let wins: Vec<Hole> = (0..6).map(|i| hole(-4.7 - 3.4 * i as f32, 1.15, 1.5, 3.1)).collect();
    let far = [ward_door_hole(0.0)];
    r.wall(&mut s, &mut m, Left, &bands, &wins, fittings::REVEAL);
    r.wall(&mut s, &mut m, Right, &bands, &[], 0.24);
    r.wall(&mut s, &mut m, Far, &bands, &far, 0.24);
    r.wall(&mut s, &mut m, Near, &bands, &far, 0.24);
    floor(&mut m, (r.x0, r.x1), (0.0, -r.len), 0.0, M::Lino);
    ceiling(&mut m, (r.x0, r.x1), (0.0, -r.len), H, M::Ceiling);
    uneven(&mut m, 0.008, 21);
    r.slabs(&mut m);
    for (i, w) in wins.iter().enumerate() {
        hang_window(&mut s, &mut m, &r, Left, *w, if i % 3 == 1 { 0 } else { 2 }, true);
    }
    for (side, holes, k) in [(Left, vec![], 1u32), (Right, vec![], 2), (Far, far.to_vec(), 3), (Near, far.to_vec(), 4)] {
        r.trim(&mut m, side, &holes, Some(1.45), 60 * k);
        for (i, (c, l)) in r.runs(side, &holes).into_iter().enumerate() {
            let n = (l / 4.4).ceil();
            for j in 0..n as u32 {
                let q = c - l * 0.5 + l * (j as f32 + 0.5) / n;
                r.curls(&mut m, side, q, l / n, 0.12, if side == Left { 1.05 } else { 1.43 }, 0.8, M::PaintBlue, 90 * k + 10 * i as u32 + j);
                if side != Left {
                    r.curls(&mut m, side, q, l / n, 1.5, 4.6, 0.6, M::PaintCream, 90 * k + 45 + 10 * i as u32 + j);
                }
            }
        }
    }
    hang_door(&mut s, &mut m, &r, Far, 0.0, 0.24, 0, Some(9), 0.0);
    hang_door(&mut s, &mut m, &r, Near, 0.0, 0.24, 0, None, 0.0);
    for i in 0..4 {
        let z = -3.3 - 6.5 * i as f32;
        for x in [-2.5f32, 2.5] {
            let y = at(x, H, z);
            m.add(&debris::ceiling_flakes_on(5.0, 6.5, 0.4, M::Ceiling, 11 * i + (x > 0.0) as u32, y), y);
            m.add(&debris::floor_flakes(5.0, 6.5, 0.4, M::FlakeCream, 400 + 11 * i + (x > 0.0) as u32), at(x, 0.0, z));
        }
    }
    let kinds = [[0u32, 1, 3, 2, 0, 5, 1], [2, 4, 0, 0, 1, 3, 2]];
    for (row, right) in [(0, false), (1, true)] {
        for i in 0..BEDS {
            let x = bed_at(right, i);
            if right && i == 3 {
                let mut b = furniture::ward_bed(0);
                b.add(&furniture::mattress(0), at(0.0, 0.45, 0.0));
                m.add(&b, x);
            } else {
                let mut q = Rng::new(7 + i as u32 * 3 + row as u32);
                m.add(&bed(kinds[row][i]), x * at_yaw(q.range(-0.06, 0.06), 0.0, q.range(-0.08, 0.12), q.range(-0.05, 0.05)));
            }
            let sx = if right { 1.0 } else { -1.0 };
            block(&mut s, 3.82 * sx, bed_z(i), 1.05, 0.5, 1.0);
            if i < BEDS - 1 {
                m.add(&furniture::bedside_locker((i + row) as u32 % 4), at_yaw(4.72 * sx, 0.0, bed_z(i) - 0.85, -FRAC_PI_2 * sx));
            }
        }
    }
    for (x, z, k) in [(-4.3f32, -5.0f32, 0.3f32), (4.35, -11.95, 1.1), (4.3, -18.7, 2.0)] {
        m.add(&furniture::drip_stand(), at_yaw(x, 0.0, z, k));
    }
    // curtains between beds, on sagging wires
    for (i, (x, z)) in [(-3.6f32, -8.15f32), (-3.7, -14.95), (3.6, -8.1), (3.65, -21.7)].into_iter().enumerate() {
        m.add(&cache::mesh(&format!("curtain {}", i % 3), || figures::hanging_sheet(1.9, 2.1, i as u32 % 3 + 1)), at(x, 0.0, z));
        let w = curve(&[vec3(x - 1.4, 2.16, z), vec3(x, 2.10, z), vec3(x + 1.4, 2.16, z)], 6);
        m.tube(&w, 0.004, 6, M::Steel);
    }
    m.add(&fittings::sign_plate(Sign::Silence), r.on(Far, 0.0, 2.7, 0.002));
    m.add(&fittings::notice(Sign::Rounds), r.on(Far, 1.0, 1.65, 0.004));
    m.add(&fittings::wall_clock(), r.on(Far, 0.0, 3.4, 0.0));
    glass(&mut s, fittings::wall_clock_glass(), r.on(Far, 0.0, 3.4, 0.0));
    m.add(&furniture::desk(), at_yaw(-0.2, 0.0, -24.3, PI));
    m.add(&furniture::dayroom_chair(0), at_yaw(-0.1, 0.0, -25.1, 0.3));
    block(&mut s, -0.2, -24.3, 0.75, 0.45, 0.8);
    m.add(&debris::papers(2.2, 7.0, 26, 41), at(0.0, 0.0, -7.0));
    m.add(&debris::papers(2.4, 8.0, 18, 42), at(0.0, 0.0, -18.0));
    m.add(&debris::pill_bottles(4), at_yaw(4.72, 0.83, -12.4, 0.6));
    m.add(&debris::child_shoe(), at_yaw(2.45, 0.0, -13.9, -1.2));
    m.add(&cache::mesh("rags 2", || debris::rags(2)), at(-1.7, 0.0, -11.5));
    m.add(&plants::fallen_leaves(2.0, 20.0, 260, 9), at(-3.9, 0.0, -12.0));
    for (i, z) in [-4.7f32, -11.5, -18.3].into_iter().enumerate() {
        m.add(&fittings::radiator(14), r.on(Left, z, 0.0, 0.16));
        glass(&mut s, debris::broken_glass(1.3, 1.0, 46, i as u32 + 20), r.on(Left, z, 0.004, 0.55));
    }
    m.add(&fittings::cable_run(8.0), r.on(Right, -9.0, 3.2, 0.0));
    s.place(m, Affine3A::IDENTITY);

    // the shape in the fourth bed
    let x = bed_at(true, 3);
    let id = s.mesh(cache::mesh("lying", figures::sheeted_lying).transformed(x));
    s.actor("cover_body", id, Affine3A::IDENTITY);
    let id = s.mesh(cache::mesh("flat", figures::sheet_flat).transformed(x));
    s.actor("cover_flat", id, Affine3A::IDENTITY).vis = vis::HIDDEN;

    // the ward above
    let up = Affine3A::from_rotation_translation(Quat::from_rotation_z(PI), vec3(0.0, H, 0.0));
    let mut c = Mesh::new();
    let above = [[9u32, 0, 9, 1, 9, 9, 0], [1, 9, 0, 9, 9, 2, 9]];
    for (row, right) in [(0, false), (1, true)] {
        for i in 0..BEDS {
            let x = bed_at(right, i);
            if above[row][i] == 9 {
                c.add(&furniture::ward_bed(0), x);
                c.add(&cache::mesh("mattress 0", || furniture::mattress(0)), x * at(0.0, 0.45, 0.0));
                c.add(&cache::mesh("hanging", figures::sheeted_hanging), x);
            } else {
                c.add(&bed(above[row][i]), x);
            }
            if i < BEDS - 1 {
                let sx = if right { 1.0 } else { -1.0 };
                c.add(&furniture::bedside_locker((i + 1) as u32 % 4), at_yaw(4.72 * sx, 0.0, bed_z(i) - 0.85, -FRAC_PI_2 * sx));
            }
        }
    }
    c.add(&furniture::dayroom_chair(0), at_yaw(0.7, 0.0, -14.2, 0.6));
    c.add(&cache::mesh("wheelchair", furniture::wheelchair), at_yaw(-0.6, 0.0, -17.6, 0.2));
    c.add(&furniture::drip_stand(), at(-2.4, 0.0, -13.9));
    let id = s.mesh(c.transformed(up));
    s.actor("ceiling_ward", id, Affine3A::IDENTITY);

    s.light("moon", LightKind::Sun { spread: 0.007 }, Vec3::ZERO, vec3(0.70, -0.62, -0.30), vec3(0.62, 0.80, 1.10), 1.0);
    // the ward above has a moon of its own, under our feet
    s.light("moon_above", LightKind::Sun { spread: 0.007 }, Vec3::ZERO, vec3(0.80, 0.46, -0.28), vec3(0.70, 0.88, 1.15), 0.0);
    s.mark("spawn", vec3(0.0, 0.0, -0.9), 0.0);
    s.mark("exit", vec3(0.0, 0.0, -25.4), 0.0);
    s
}
