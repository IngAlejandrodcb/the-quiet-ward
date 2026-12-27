//! The day room: a full house, watching television.
use super::arch::*;
use crate::geom::*;
use crate::noise::*;
use crate::props::*;
use crate::signs::Sign;
use crate::*;
use std::f32::consts::{FRAC_PI_2, PI};

/// Upright piano, 1.45 m wide, back on z = 0, keys to +Z.
fn piano() -> Mesh {
    let mut m = Mesh::new();
    let w = 0.72;
    m.bevel_box(vec3(-w, 0.08, 0.0), vec3(w, 1.22, 0.30), 0.008, M::WoodDark);
    m.bevel_box(vec3(-w - 0.03, 1.22, -0.01), vec3(w + 0.03, 1.26, 0.36), 0.012, M::WoodDark);
    m.bevel_box(vec3(-w, 0.60, 0.28), vec3(w, 0.68, 0.60), 0.01, M::WoodDark);
    for x in [-w + 0.03, w - 0.03] {
        m.bevel_box(vec3(x - 0.035, 0.0, 0.0), vec3(x + 0.035, 0.92, 0.34), 0.008, M::WoodDark);
        m.bevel_box(vec3(x - 0.035, 0.64, 0.30), vec3(x + 0.035, 0.84, 0.62), 0.03, M::WoodDark);
        m.bevel_box(vec3(x - 0.04, 0.0, 0.48), vec3(x + 0.04, 0.62, 0.57), 0.015, M::WoodDark);
    }
    let mut r = Rng::new(12);
    let n = 49;
    for i in 0..n {
        let x = -w + 0.075 + i as f32 * (2.0 * w - 0.15) / n as f32;
        if r.chance(0.08) {
            continue;
        }
        let d = if r.chance(0.12) { r.range(-0.014, -0.006) } else { 0.0 };
        m.bevel_box(vec3(x + 0.001, 0.68 + d, 0.42), vec3(x + 0.0265, 0.70 + d, 0.565), 0.0015, M::WoodPainted);
        if [0, 1, 3, 4, 5].contains(&(i % 7)) && !r.chance(0.05) {
            m.bevel_box(vec3(x + 0.019, 0.69, 0.40), vec3(x + 0.032, 0.714, 0.505), 0.002, M::Bakelite);
        }
    }
    m
}
/// Folding card table, a hand of cards never finished.
fn card_table() -> Mesh {
    let mut m = Mesh::new();
    m.bevel_box(vec3(-0.42, 0.70, -0.42), vec3(0.42, 0.735, 0.42), 0.008, M::WoodDark);
    m.quad(vec3(-0.38, 0.7365, 0.38), vec3(0.76, 0.0, 0.0), vec3(0.0, 0.0, -0.76), 0.2, M::ClothDark);
    for (x, z) in [(-0.36f32, -0.36f32), (0.36, -0.36), (-0.36, 0.36), (0.36, 0.36)] {
        m.tube(&[vec3(x, 0.70, z), vec3(x * 1.08, 0.0, z * 1.08)], 0.016, 8, M::WoodDark);
    }
    let mut r = Rng::new(8);
    for i in 0..22 {
        let a = i as f32 * 0.9;
        let mut c = Mesh::new();
        c.cuboid(vec3(-0.031, 0.0, -0.044), vec3(0.031, 0.0006, 0.044), M::Paper);
        m.add(&c, at_yaw(0.24 * a.cos() * r.f().sqrt(), 0.737 + 0.0007 * i as f32, 0.24 * a.sin() * r.f().sqrt(), r.range(0.0, 6.0)));
    }
    m
}
/// Wallpaper coming off the wall in a strip `w` wide: attached at the top `h`, bellied and rolled at the bottom.
fn strip(w: f32, h: f32, seed: u32) -> Mesh {
    let mut m = Mesh::new();
    let (nx, ny) = (14u32, 60u32);
    let mut r = Rng::new(seed);
    let (belly, curl, lean) = (r.range(0.10, 0.34), r.range(0.05, 0.10), r.range(-0.12, 0.12));
    for side in [1.0f32, -1.0] {
        let base = m.v.len() as u32;
        for j in 0..=ny {
            let v = j as f32 / ny as f32;
            for i in 0..=nx {
                let u = i as f32 / nx as f32 - 0.5;
                let s = v * (1.0 + 0.25 * (u * 5.0 + seed as f32).sin());
                let (mut y, mut z) = (h - s * h * 0.8, 0.006 + belly * smoothstep(0.1, 0.9, s).powi(2));
                if s > 0.8 {
                    let a = (s - 0.8) * h / curl;
                    y = h - 0.64 * h - curl * a.sin();
                    z += curl * (1.0 - a.cos());
                }
                let p = vec3(u * w + lean * s * s, y, z + 0.02 * (u * 9.0 + v * 7.0).sin() * v);
                m.vert(p, vec3(0.0, 0.0, side), vec2(u * w, y));
            }
        }
        for j in 0..ny {
            for i in 0..nx {
                let a = base + j * (nx + 1) + i;
                let (b, c, d) = (a + 1, a + nx + 1, a + nx + 2);
                if side > 0.0 {
                    m.tri(a, c, b, M::FlakeCream);
                    m.tri(b, c, d, M::FlakeCream);
                } else {
                    m.tri(a, b, c, M::Paper);
                    m.tri(b, d, c, M::Paper);
                }
            }
        }
    }
    m.smooth(180.0);
    m
}

pub fn build() -> Set {
    let mut s = Set::new(Env { fog: 0.030, dust: 0.8, ..Env::default() });
    let r = Room::new(6.0, 13.0, 3.6);
    use Side::*;
    let mut m = Mesh::new();
    let bands = [(1.0, M::PaintGreen), (r.h, M::PaintCream)];
    let door = [ward_door_hole(0.0)];
    let lw = [hole(-3.4, 1.0, 1.6, 2.1), hole(-9.2, 1.0, 1.6, 2.1)];
    r.wall(&mut s, &mut m, Left, &bands, &lw, fittings::REVEAL);
    r.wall(&mut s, &mut m, Right, &bands, &[], 0.24);
    r.wall(&mut s, &mut m, Far, &bands, &[], 0.24);
    r.wall(&mut s, &mut m, Near, &bands, &door, 0.24);
    floor(&mut m, (r.x0, r.x1), (0.0, -r.len), 0.0, M::Checker);
    ceiling(&mut m, (r.x0, r.x1), (0.0, -r.len), r.h, M::Ceiling);
    uneven(&mut m, 0.007, 41);
    r.slabs(&mut m);
    hang_door(&mut s, &mut m, &r, Near, 0.0, 0.24, 1, None, 0.0);
    for (i, w) in lw.iter().enumerate() {
        hang_window(&mut s, &mut m, &r, Left, *w, 0, false);
        boards(&mut m, r.on(Left, w.x, w.y, 0.0), w.w, w.h, 90 + i as u32);
    }
    for (side, holes, k) in [(Left, vec![], 1u32), (Right, vec![], 2), (Far, vec![], 3), (Near, door.to_vec(), 4)] {
        r.trim(&mut m, side, &holes, Some(1.0), 70 * k);
        for (i, (c, l)) in r.runs(side, &holes).into_iter().enumerate() {
            let n = (l / 4.0).ceil();
            for j in 0..n as u32 {
                let q = c - l * 0.5 + l * (j as f32 + 0.5) / n;
                r.curls(&mut m, side, q, l / n, 0.12, 0.98, 0.7, M::PaintGreen, 31 * k + 7 * i as u32 + j);
                if side != Left {
                    r.curls(&mut m, side, q, l / n, 1.05, 3.4, 0.7, M::PaintCream, 33 * k + 19 + 7 * i as u32 + j);
                }
            }
        }
    }
    for (i, (side, c)) in [(Far, -4.4f32), (Far, 3.2), (Far, 4.1), (Right, -4.0), (Right, -10.3), (Left, -6.4), (Near, -3.2), (Near, 3.9)].into_iter().enumerate() {
        m.add(&strip(0.52, 2.2 + 0.1 * (i % 3) as f32, 3 + i as u32), r.on(side, c, 1.25, 0.004));
    }
    for z in [-3.25f32, -9.75] {
        for x in [-3.0f32, 3.0] {
            let y = at(x, r.h, z);
            m.add(&debris::ceiling_flakes_on(6.0, 6.5, 0.5, M::Ceiling, (z * 3.0 + x + 60.0) as u32, y), y);
            m.add(&debris::floor_flakes(6.0, 6.5, 0.4, M::FlakeCream, (z * 5.0 + x + 90.0) as u32), at(x, 0.0, z));
        }
    }
    m.add(&piano(), r.on(Right, -2.6, 0.0, 0.05));
    block(&mut s, 5.6, -2.6, 0.4, 0.75, 1.2);
    m.add(&furniture::stool(), at_yaw(4.8, 0.0, -2.5, 0.3));
    m.add(&card_table(), at_yaw(-4.6, 0.0, -1.9, 0.3));
    block(&mut s, -4.6, -1.9, 0.45, 0.45, 0.75);
    m.add(&furniture::dayroom_chair(1), at_yaw(-3.95, 0.0, -1.6, -1.8));
    m.add(&furniture::dayroom_chair(3), at_yaw(-5.2, 0.0, -2.4, 0.9));
    m.add(&furniture::filing_cabinet(1), at(-5.3, 0.0, -12.6));
    m.add(&debris::books(6), at_yaw(4.9, 0.0, -12.2, 0.4));
    m.add(&debris::ceiling_hole(0.9, 21), at(3.4, r.h, -3.2));
    m.add(&debris::plaster_rubble(0.6, 21), at(3.3, 0.0, -2.2));
    m.add(&debris::papers(1.2, 9.0, 16, 51), at(0.0, 0.0, -6.0));
    m.add(&debris::papers(9.0, 2.6, 22, 52), at(0.0, 0.0, -2.2));
    m.add(&fittings::sign_plate(Sign::DayRoom), r.on(Near, 0.0, 2.55, 0.002));
    m.add(&fittings::sign_plate(Sign::Silence), r.on(Far, 0.0, 2.6, 0.002));
    m.add(&fittings::wall_clock(), r.on(Far, 1.8, 2.7, 0.0));
    glass(&mut s, fittings::wall_clock_glass(), r.on(Far, 1.8, 2.7, 0.0));
    m.add(&fittings::radiator(16), r.on(Left, -6.3, 0.0, 0.16));
    m.add(&fittings::radiator(16), r.on(Right, -7.0, 0.0, 0.16));
    for x in [-2.6f32, 2.6] {
        m.add(&cache::mesh("ceiling lamp", fittings::ceiling_lamp), at(x, r.h, -6.5));
    }
    let tv = at(0.0, 0.0, -11.8);
    m.add(&cache::mesh("crt tv", fittings::crt_tv), tv);
    block(&mut s, 0.0, -11.8, 0.42, 0.35, 1.3);
    s.place(m, Affine3A::IDENTITY);
    let id = s.mesh(fittings::crt_screen());
    s.actor("tv_screen", id, tv).glow = "tv".into();
    let c = tv.transform_point3(fittings::TV_SCREEN);
    s.light("tv", LightKind::Rect { u: vec3(fittings::TV_HALF.x, 0.0, 0.0), v: vec3(0.0, fittings::TV_HALF.y, 0.0) }, c + vec3(0.0, 0.0, 0.012), Vec3::Z, vec3(11.0, 14.0, 17.0), 1.0);
    // the audience: one mesh for each of four people and three chairs, at two levels of detail
    let people: Vec<usize> = (0..12)
        .map(|k| {
            let (v, near, chair) = (k % 4, k >= 4, [0u32, 1, 2][k % 3]);
            let mut p = cache::mesh(&format!("sitting {v} {near}"), || figures::sheeted_sitting_lod(v as u32, if near { 0 } else { 1 }));
            // the back of the chair would come through the cloth
            let mut c = furniture::dayroom_chair(chair);
            let keep: Vec<bool> = c.t.iter().map(|t| t.iter().all(|&i| c.v[i as usize].p.y < 0.47)).collect();
            let mut k = keep.iter();
            c.t.retain(|_| *k.next().unwrap());
            let mut k = keep.iter();
            c.m.retain(|_| *k.next().unwrap());
            p.add(&c, Affine3A::IDENTITY);
            s.mesh(p)
        })
        .collect();
    for i in 0..24 {
        let h = film::sitter_home(i);
        let k = hash(i as u32 * 7 + 3) as usize;
        let near = i % 3 == 0;
        s.actor(&format!("sitter_{i}"), people[if near { 4 + k % 8 } else { k % 4 }], at_yaw(h.x, 0.0, h.z, PI));
    }
    let id = s.mesh(cache::mesh("tall 1", || figures::tall_figure(1)));
    s.actor("figure", id, at(0.0, 0.0, -2.0)).vis = vis::HIDDEN;
    let id = s.mesh(cache::mesh("explorer", figures::explorer));
    s.actor("explorer", id, at(0.0, 0.0, -4.0)).vis = vis::HIDDEN;
    s.light("moon", LightKind::Sun { spread: 0.007 }, Vec3::ZERO, vec3(0.74, -0.52, -0.25), vec3(0.42, 0.56, 0.78), 1.0);
    s.mark("spawn", vec3(0.0, 0.0, -0.9), 0.0);
    s.mark("exit", vec3(0.0, 0.0, -0.6), PI);
    s.mark("monitor", vec3(0.9, 2.5, -0.3), 0.0);
    let _ = FRAC_PI_2;
    s
}
