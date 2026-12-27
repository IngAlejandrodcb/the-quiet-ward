//! The hospital from its drive, in the rain.
use super::arch::*;
use crate::geom::*;
use crate::noise::*;
use crate::props::*;
use crate::signs::Sign;
use crate::*;
use std::f32::consts::{FRAC_PI_2, PI};

const W: f32 = 22.0;
const TOP: f32 = 13.6;
/// Sill height, height and width of the windows of each storey.
const STOREY: [(f32, f32, f32); 3] = [(1.35, 2.5, 1.35), (5.0, 2.3, 1.3), (9.5, 2.0, 1.2)];

/// Height of the drive and the grass.
fn ground(x: f32, z: f32) -> f32 {
    let p = vec2(x, z);
    let rut = |c: f32| (-((x - c) / 0.24).powi(2)).exp();
    let path = 1.0 - smoothstep(1.1, 2.0, x.abs());
    let n = fbm2(p * 0.9, 0, 4, 3) - 0.5;
    let fine = fbm2(p * 5.0, 0, 3, 5) - 0.5;
    let near = 1.0 - smoothstep(1.6, 3.2, z.max(0.0));
    let y = path * (-0.035 - 0.045 * (rut(-0.75) + rut(0.75)) + n * 0.11 + fine * 0.02) + (1.0 - path) * (0.10 + n * 0.35 + fine * 0.04);
    lerp(y, 0.0, near * path)
}

fn facade(s: &mut Set, m: &mut Mesh) {
    let mut q = Rng::new(77);
    let cols: Vec<f32> = [4.2f32, 7.4, 10.6, 13.8, 17.0, 20.1].iter().flat_map(|x| [-x, *x]).collect();
    let mut holes = vec![hole(W, 0.45, 2.0 + 2.0 * fittings::LINING, 2.4 + fittings::LINING)];
    let mut wins = vec![];
    for (f, (y, h, w)) in STOREY.into_iter().enumerate() {
        for &x in cols.iter().chain((f > 0).then_some(&0.0)) {
            wins.push((x, y, w, h, f));
            holes.push(hole(W - x, y, w, h));
        }
    }
    let mut brick = Mesh::new();
    wall(&mut brick, vec3(W, 0.0, 0.0), vec3(-W, 0.0, 0.0), &[(TOP, M::Brick)], &holes, 0.34, M::Brick);
    uneven(&mut brick, 0.012, 3);
    m.add(&brick, Affine3A::IDENTITY);
    // sides, so that the building has a depth
    for x in [-W, W] {
        let (a, b) = if x > 0.0 { (vec3(x, 0.0, -14.0), vec3(x, 0.0, 0.0)) } else { (vec3(x, 0.0, 0.0), vec3(x, 0.0, -14.0)) };
        wall(m, a, b, &[(TOP, M::Brick)], &[], 0.3, M::Brick);
    }
    let stone = |lo: Vec3, hi: Vec3, r: f32, m: &mut Mesh| {
        m.bevel_box(lo, hi, r, M::Stone);
    };
    stone(vec3(-W - 0.1, -0.3, -0.1), vec3(-1.75, 0.55, 0.14), 0.03, m);
    stone(vec3(1.75, -0.3, -0.1), vec3(W + 0.1, 0.55, 0.14), 0.03, m);
    for (y, h, d) in [(4.42, 0.2, 0.10), (8.9, 0.2, 0.10), (12.5, 0.28, 0.14), (12.95, 0.3, 0.34), (13.25, 0.35, 0.5)] {
        stone(vec3(-W - d, y, -0.2), vec3(W + d, y + h, d), 0.03, m);
    }
    for k in 0..52 {
        let y = 0.6 + k as f32 * 0.25;
        if y > 12.4 {
            break;
        }
        let l = if k % 2 == 0 { 0.5 } else { 0.3 };
        for x in [-1.0f32, 1.0] {
            let (a, b) = (x * (W - l), x * (W + 0.03));
            stone(vec3(a.min(b), y, -0.2), vec3(a.max(b), y + 0.24, 0.035), 0.012, m);
        }
    }
    let kinds: Vec<(Mesh, Mesh)> = STOREY.iter().enumerate().map(|(f, (_, h, w))| (cache::mesh(&format!("ext window {f}"), || fittings::window(*w, *h, 0)), fittings::window_glass(*w, *h, 0))).collect();
    let bars: Vec<Mesh> = STOREY.iter().map(|(_, h, w)| fittings::window_bars(*w, *h)).collect();
    let mut panes = Mesh::new();
    for &(x, y, w, h, f) in &wins {
        // lintel with a keystone, sill
        stone(vec3(x - w * 0.5 - 0.18, y + h, -0.1), vec3(x + w * 0.5 + 0.18, y + h + 0.26, 0.045), 0.015, m);
        stone(vec3(x - 0.13, y + h - 0.02, -0.1), vec3(x + 0.13, y + h + 0.32, 0.08), 0.015, m);
        stone(vec3(x - w * 0.5 - 0.12, y - 0.13, -0.3), vec3(x + w * 0.5 + 0.12, y, 0.09), 0.02, m);
        let lit = f == 1 && x == -4.2;
        let e = at_yaw(x, y, -fittings::REVEAL, PI);
        if f == 0 && q.chance(0.62) {
            boards(m, at(x, y, -0.05), w, h, 200 + (x * 7.0 + 200.0) as u32);
        } else {
            m.add(&kinds[f].0, e);
            panes.add(&kinds[f].1, e);
            if !lit && q.chance(0.6) {
                m.add(&bars[f], at(x, y, -0.05));
            }
        }
        if !lit {
            void_behind(m, at(x, y, 0.0), w, h, fittings::REVEAL + 0.05, 1.2);
            if q.chance(0.35) {
                m.add(&cache::mesh(&format!("ext curtain {f}"), || figures::hanging_sheet(1.3, 2.3, 30 + f as u32)), at(x + q.range(-0.3, 0.3), y - 0.1, -fittings::REVEAL - 0.35));
            }
        }
    }
    glass(s, panes, Affine3A::IDENTITY);
    // roof: courses of slates, some gone, on a hipped slope
    let (eave, ridge, rise) = (0.55f32, -7.0f32, 5.4f32);
    let slope = vec3(0.0, rise, ridge - eave);
    let l = slope.length();
    let (u, n) = (slope / l, vec3(0.0, eave - ridge, rise).normalize());
    let base = vec3(0.0, TOP, eave);
    let mut r = Rng::new(5);
    let rows = (l / 0.32) as usize;
    let (e0, e1) = (vec3(-W - 0.6, TOP, eave) - n * 0.05, vec3(W + 0.6, TOP, eave) - n * 0.05);
    m.quad(e0, e1 - e0, slope, 4.0, M::Void);
    for k in 0..rows {
        let d = k as f32 * 0.32;
        let hw = W + 0.6 - 6.0 * d / l;
        let c = base + u * d;
        let mut x = -hw + if k % 2 == 0 { 0.0 } else { 0.2 };
        while x < hw {
            if !r.chance(0.02) {
                let mut t = Mesh::new();
                t.cuboid(vec3(0.006, 0.0, 0.0), vec3(0.394, 0.40, 0.012), M::Slate);
                let tilt = r.range(-0.02, 0.02) + if r.chance(0.02) { r.range(-0.3, 0.3) } else { 0.0 };
                let rot = Quat::from_mat3(&Mat3::from_cols(Vec3::X, u, n)) * Quat::from_euler(EulerRot::XYZ, 0.045, 0.0, tilt);
                m.add(&t, Affine3A::from_rotation_translation(rot, c + vec3(x, 0.0, 0.0) + n * r.range(0.0, 0.01)));
            }
            x += 0.4;
        }
    }
    for x in [-15.5f32, -5.5, 5.5, 15.5] {
        m.cuboid_cells(vec3(x - 0.9, TOP + 2.0, -6.2), vec3(x + 0.9, TOP + 7.6, -5.2), 0.5, M::Brick);
        stone(vec3(x - 1.05, TOP + 7.4, -6.35), vec3(x + 1.05, TOP + 7.7, -5.05), 0.04, m);
        for k in 0..3 {
            let p = vec3(x - 0.55 + 0.55 * k as f32, TOP + 7.7, -5.7);
            if (k + (x as i32 & 3)) % 4 != 1 {
                m.lathe_at(&[(0.0, 0.0), (0.17, 0.0), (0.14, 0.6), (0.17, 0.62), (0.17, 0.7), (0.1, 0.7), (0.1, 0.0)], 14, M::Brick, p);
            }
        }
    }
    // central gable
    let g = |x: f32, y: f32| vec3(x, TOP + y, 0.1);
    let tri = |a: Vec3, b: Vec3, c: Vec3, mat: M, m: &mut Mesh| {
        let n = (b - a).cross(c - a).normalize();
        let k = [a, b, c].map(|p| m.vert(p, n, vec2(p.x, p.y)));
        m.tri(k[0], k[1], k[2], mat);
    };
    tri(g(-3.6, 0.3), g(3.6, 0.3), g(0.0, 3.6), M::Brick, m);
    for sx in [-1.0f32, 1.0] {
        let mut b = Mesh::new();
        b.bevel_box(vec3(-0.2, -0.14, -0.5), vec3(5.1, 0.14, 0.24), 0.03, M::Stone);
        let a = (3.3f32 / 3.6).atan();
        let x = Affine3A::from_translation(g(3.7 * sx, 0.3)) * Affine3A::from_rotation_y(if sx > 0.0 { PI } else { 0.0 }) * Affine3A::from_rotation_z(a) * if sx > 0.0 { Affine3A::from_translation(vec3(0.0, 0.0, -0.26)) } else { Affine3A::IDENTITY };
        m.add(&b, x);
        // slates behind the gable
        let (p, q2) = (g(3.8 * sx, 0.25), g(0.0, 3.75));
        let back = vec3(0.0, 0.0, -6.0);
        if sx > 0.0 { m.quad(p, back, q2 - p, 1.0, M::Slate); } else { m.quad(p + back, -back, q2 - p, 1.0, M::Slate); }
    }
    // downpipes
    for x in [-12.2f32, -2.6, 12.2] {
        fittings::pipe(m, &[vec3(x, 12.9, 0.2), vec3(x, 9.6, 0.16), vec3(x, 5.0, 0.16), vec3(x, 0.4, 0.16)], 0.05, M::Rust);
    }
}

/// Four-column porch, steps and the way in.
fn porch(s: &mut Set, m: &mut Mesh) {
    let mut p = Mesh::new();
    p.bevel_box(vec3(-3.5, -0.4, 0.0), vec3(3.5, 0.45, 2.15), 0.02, M::Stone);
    p.bevel_box(vec3(-3.7, -0.4, 0.0), vec3(3.7, 0.30, 2.5), 0.02, M::Stone);
    p.bevel_box(vec3(-3.9, -0.4, 0.0), vec3(3.9, 0.15, 2.85), 0.02, M::Stone);
    for x in [-3.05f32, -1.75, 1.75, 3.05] {
        p.lathe_at(&[(0.0, 0.0), (0.27, 0.0), (0.27, 0.1), (0.24, 0.14), (0.25, 0.2), (0.20, 0.26), (0.205, 1.2), (0.175, 2.6), (0.18, 2.62), (0.2, 2.66), (0.17, 2.7), (0.25, 2.8), (0.25, 2.9), (0.0, 2.9)], 32, M::Stone, vec3(x, 0.45, 1.75));
        s.solid(vec3(x - 0.25, 0.0, 1.5), vec3(x + 0.25, 3.0, 2.0));
    }
    p.bevel_box(vec3(-3.4, 3.35, 0.0), vec3(3.4, 4.22, 2.05), 0.02, M::Stone);
    p.bevel_box(vec3(-3.65, 4.14, 0.0), vec3(3.65, 4.42, 2.3), 0.04, M::Stone);
    uneven(&mut p, 0.006, 9);
    m.add(&p, Affine3A::IDENTITY);
    m.add(&fittings::sign_plate(Sign::Name), at(0.0, 3.76, 2.06));
    m.add(&fittings::door_frame(2.0, 2.4, 0.34), at(0.0, 0.45, -0.17));
    // blackness, and the first tiles of the hall
    m.quad(vec3(-3.0, 0.45, -0.34), vec3(6.0, 0.0, 0.0), vec3(0.0, 0.0, -7.0), 1.0, M::Checker);
    let b = [(vec3(-3.0, 0.4, -7.3), vec3(6.0, 0.0, 0.0), vec3(0.0, 4.0, 0.0)), (vec3(-3.0, 0.4, -0.35), vec3(0.0, 0.0, -7.0), vec3(0.0, 4.0, 0.0)), (vec3(3.0, 0.4, -7.35), vec3(0.0, 0.0, 7.0), vec3(0.0, 4.0, 0.0)), (vec3(-3.0, 4.3, -7.3), vec3(6.0, 0.0, 0.0), vec3(0.0, 0.0, 7.0))];
    for (o, u, v) in b {
        m.quad(o, u, v, 2.0, M::Void);
    }
    for x in [-1.0f32, 1.0] {
        s.solid(vec3(x * 1.05, 0.0, 0.0), vec3(x * W, 4.0, -0.4));
    }
    m.add(&fittings::ceiling_lamp(), at_yaw(0.0, 3.34, 1.0, 1.0) * Affine3A::from_scale(vec3(1.0, 0.55, 1.0)));
    m.add(&fittings::notice(Sign::Visiting), at(1.36, 1.95, 0.004));
}

/// The room with the lit window.
fn watcher(s: &mut Set, m: &mut Mesh) {
    let (x0, x1, y0, y1, z0, z1) = (-6.4, -2.2, 4.0, 7.7, -0.40, -4.2);
    m.quad(vec3(x0, y0, z1), vec3(x1 - x0, 0.0, 0.0), vec3(0.0, y1 - y0, 0.0), 0.4, M::PaintCream);
    m.quad(vec3(x0, y0, z0), vec3(0.0, 0.0, z1 - z0), vec3(0.0, y1 - y0, 0.0), 0.4, M::PaintCream);
    m.quad(vec3(x1, y0, z1), vec3(0.0, 0.0, z0 - z1), vec3(0.0, y1 - y0, 0.0), 0.4, M::PaintCream);
    m.quad(vec3(x0, y1, z1), vec3(x1 - x0, 0.0, 0.0), vec3(0.0, 0.0, z0 - z1), 0.4, M::Ceiling);
    m.quad(vec3(x0, y0, z0), vec3(x1 - x0, 0.0, 0.0), vec3(0.0, 0.0, z1 - z0), 0.4, M::Floorboards);
    for sx in [-1.0f32, 1.0] {
        m.add(&cache::mesh("window curtain", || figures::hanging_sheet(0.62, 2.9, 41)), at(-4.42 + 0.80 * sx, 4.55, -0.55));
    }
    let id = s.mesh(cache::mesh("tall 0", || figures::tall_figure(0)));
    s.actor("figure_window", id, at_yaw(-4.60, 4.80, -1.05, 0.35));
    let p = vec3(-5.0, 7.35, -3.7);
    s.light("window_lit", LightKind::Point { radius: 0.05 }, p, Vec3::NEG_Y, vec3(34.0, 22.0, 11.0), 0.0);
    let mut b = Mesh::new();
    b.sphere(p, 0.05, 16, M::BulbWarm);
    let id = s.mesh(b);
    let o = s.actor("window_bulb", id, Affine3A::IDENTITY);
    (o.vis, o.glow) = (vis::NO_SHADOW, "window_lit".into());
}

fn grounds(s: &mut Set, m: &mut Mesh) {
    // land
    let (nx, nz) = (300usize, 200usize);
    let mut g = Mesh::new();
    let px = |i: usize| { let k = i as f32 / nx as f32 * 2.0 - 1.0; k * (6.0 + 26.0 * k * k) };
    let pz = |j: usize| -0.2 + 34.0 * j as f32 / nz as f32;
    for j in 0..=nz {
        for i in 0..=nx {
            let (x, z) = (px(i), pz(j));
            let e = 0.05;
            let n = vec3(ground(x - e, z) - ground(x + e, z), 2.0 * e, ground(x, z - e) - ground(x, z + e)).normalize();
            g.vert(vec3(x, ground(x, z), z), n, vec2(x, z));
        }
    }
    let w = nx as u32 + 1;
    for j in 0..nz as u32 {
        for i in 0..nx as u32 {
            let a = j * w + i;
            g.tri(a, a + w, a + 1, M::Ground);
            g.tri(a + 1, a + w, a + w + 1, M::Ground);
        }
    }
    m.add(&g, Affine3A::IDENTITY);
    m.quad(vec3(-90.0, -0.4, 90.0), vec3(180.0, 0.0, 0.0), vec3(0.0, 0.0, -90.0), 20.0, M::Ground);
    // standing water in the ruts
    m.quad(vec3(-1.9, -0.082, 32.0), vec3(3.8, 0.0, 0.0), vec3(0.0, 0.0, -29.0), 4.0, M::Water);
    // grass, thick by the path
    let thick: Vec<usize> = (0..5).map(|k| s.mesh(cache::mesh(&format!("grass {k}"), || plants::grass_patch(2.2, 2.2, 1.0, k)))).collect();
    let thin: Vec<usize> = (0..3).map(|k| s.mesh(cache::mesh(&format!("thin grass {k}"), || plants::grass_patch(3.4, 3.4, 0.45, 20 + k)))).collect();
    let mut q = Rng::new(31);
    for sx in [-1.0f32, 1.0] {
        for j in 0..14 {
            for i in 0..3 {
                let (x, z) = (sx * (2.45 + 2.0 * i as f32 + q.range(-0.15, 0.15)), 3.6 + 2.0 * j as f32 + q.range(-0.2, 0.2));
                if x.abs() < 4.6 && z < 4.2 { continue; }
                s.put(thick[q.below(5)], at_yaw(x, ground(x, z) - 0.05, z, q.range(0.0, 6.28)));
            }
        }
        for j in 0..9 {
            for i in 0..4 {
                let (x, z) = (sx * (8.7 + 3.1 * i as f32), 2.4 + 3.1 * j as f32);
                s.put(thin[q.below(3)], at_yaw(x, ground(x, z) - 0.05, z, q.range(0.0, 6.28)));
            }
        }
        for j in 0..14 {
            let (x, z) = (sx * q.range(1.25, 1.6), 3.8 + 1.9 * j as f32);
            s.put(thick[q.below(5)], at_yaw(x, ground(x, z) - 0.16, z, q.range(0.0, 6.28)) * Affine3A::from_scale(vec3(0.35, 0.55, 0.6)));
        }
    }
    // trees and scrub
    let trees: Vec<usize> = (0..3).map(|k| s.mesh(cache::mesh(&format!("tree {k}"), || plants::bare_tree(k + 1, 11.0)))).collect();
    for (k, x, z, h, a) in [(0usize, -8.6f32, 14.6f32, 1.0f32, 0.3f32), (1, 8.8, 17.2, 1.1, 2.0), (2, -13.5, 6.4, 0.9, 1.2), (0, 14.0, 7.2, 0.95, 4.0), (1, -6.4, 23.0, 1.15, 5.1), (2, 6.2, 24.6, 1.05, 3.3), (1, 19.0, 13.0, 1.2, 0.9), (0, -19.5, 13.5, 1.25, 2.6)] {
        s.put(trees[k], at_yaw(x, -0.1, z, a) * Affine3A::from_scale(Vec3::splat(h)));
        s.solid(vec3(x - 0.3, 0.0, z - 0.3), vec3(x + 0.3, 4.0, z + 0.3));
    }
    let bushes: Vec<usize> = (0..3).map(|k| s.mesh(cache::mesh(&format!("bush {k}"), || plants::bush(k)))).collect();
    for _ in 0..16 {
        let x = q.range(4.6, 21.0) * if q.chance(0.5) { 1.0 } else { -1.0 };
        s.put(bushes[q.below(3)], at_yaw(x, 0.0, q.range(0.7, 1.5), q.range(0.0, 6.0)) * Affine3A::from_scale(Vec3::splat(q.range(0.8, 1.5))));
    }
    for (x, w, h, k) in [(-9.6f32, 5.0f32, 9.4f32, 1u32), (9.0, 6.5, 7.0, 2), (18.6, 6.0, 11.0, 3), (-18.8, 5.0, 6.0, 4)] {
        let id = s.mesh(cache::mesh(&format!("ivy {k}"), || plants::ivy(w, h, k)));
        s.put(id, at(x, 0.0, 0.03));
    }
    m.add(&plants::fallen_leaves(3.4, 12.0, 700, 5), at(0.0, 0.0, 8.5));
    m.add(&plants::fallen_leaves(5.5, 2.0, 220, 6), at(0.0, 0.455, 1.1));
    // gate
    for sx in [-1.0f32, 1.0] {
        let x = 2.15 * sx;
        m.cuboid_cells(vec3(x - 0.3, -0.2, 23.7), vec3(x + 0.3, 2.5, 24.3), 0.4, M::Brick);
        m.bevel_box(vec3(x - 0.4, 2.5, 23.6), vec3(x + 0.4, 2.68, 24.4), 0.03, M::Stone);
        m.sphere(vec3(x, 2.9, 24.0), 0.24, 24, M::Stone);
        let (a, b) = (x + 0.3 * sx, x + 20.0 * sx);
        m.cuboid_cells(vec3(a.min(b), -0.3, 23.85), vec3(a.max(b), 1.5, 24.15), 0.4, M::Brick);
        s.solid(vec3(x - 0.3 * sx, 0.0, 23.7), vec3(b, 3.0, 24.3));
    }
    let mut leaf = Mesh::new();
    for y in [0.15f32, 1.0, 1.95] {
        leaf.tube(&[vec3(0.0, y, 0.0), vec3(1.7, y, 0.0)], 0.017, 8, M::Rust);
    }
    for i in 0..13 {
        let x = 0.02 + i as f32 * 0.14;
        let h = 2.0 + 0.45 * (i as f32 / 12.0 * FRAC_PI_2).cos();
        leaf.tube(&[vec3(x, 0.1, 0.0), vec3(x, h, 0.0)], 0.009, 7, M::Rust);
        leaf.lathe_at(&[(0.0, 0.0), (0.022, 0.03), (0.0, 0.14)], 8, M::Rust, vec3(x, h, 0.0));
    }
    m.add(&leaf, Affine3A::from_translation(vec3(-1.85, 0.0, 24.0)) * Affine3A::from_rotation_y(1.15) * Affine3A::from_rotation_z(-0.07));
    m.add(&leaf, Affine3A::from_translation(vec3(2.6, 0.12, 21.6)) * Affine3A::from_rotation_y(0.5) * Affine3A::from_rotation_x(-FRAC_PI_2 + 0.12));
    let id = s.mesh(cache::mesh("wheelchair", furniture::wheelchair));
    s.put(id, Affine3A::from_translation(vec3(-2.9, 0.33, 12.0)) * Affine3A::from_rotation_y(0.7) * Affine3A::from_rotation_z(1.45));
    // broken drive lamp
    m.add(&fittings::sign_plate(Sign::NoExit), Affine3A::from_translation(vec3(2.2, 1.5, 23.68)) * Affine3A::from_rotation_y(PI) * Affine3A::from_rotation_z(0.1));
}

pub fn build() -> Set {
    let mut s = Set::new(Env { horizon: vec3(0.050, 0.062, 0.080), zenith: vec3(0.012, 0.017, 0.026), fog: 0.030, fog_tint: vec3(0.80, 0.90, 1.0), ambient: vec3(0.004, 0.005, 0.0065), rain: 1.0, dust: 0.0 });
    let mut m = Mesh::new();
    facade(&mut s, &mut m);
    porch(&mut s, &mut m);
    watcher(&mut s, &mut m);
    grounds(&mut s, &mut m);
    s.place(m, Affine3A::IDENTITY);
    for (n, left, x) in [("door_front_l", true, -1.0f32), ("door_front_r", false, 1.0)] {
        let id = s.mesh(cache::mesh(if left { "front leaf l" } else { "front leaf r" }, || fittings::double_door_leaf(left)));
        s.actor(n, id, at(x, 0.45, 0.0));
    }
    s.light("moon", LightKind::Sun { spread: 0.03 }, Vec3::ZERO, vec3(0.62, -0.62, -0.30), vec3(0.20, 0.27, 0.38), 1.0);
    s.solid(vec3(-24.0, 0.0, 26.8), vec3(24.0, 3.0, 27.0));
    s.mark("spawn", vec3(0.5, 0.0, 25.5), 0.0);
    s.mark("exit", vec3(0.0, 0.45, 0.3), 0.0);
    s
}
