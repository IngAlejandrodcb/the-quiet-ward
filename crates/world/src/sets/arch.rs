//! Building shell helpers: walls with openings, uneven plaster, floors and ceilings.
use crate::geom::*;
use crate::noise::*;
use crate::*;

/// Rectangular opening in a wall: `x` is the centre measured along the wall from its start, `y` the sill height.
#[derive(Clone, Copy, Debug)]
pub struct Hole {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}
pub fn hole(x: f32, y: f32, w: f32, h: f32) -> Hole {
    Hole { x, y, w, h }
}
/// Doorway standing on the floor.
pub fn doorway(x: f32, w: f32, h: f32) -> Hole {
    hole(x, -0.01, w, h + 0.01)
}

/// Largest wall cell, metres: fine enough for `uneven` to bend it.
const CELL: f32 = 0.3;

/// Wall from `a` to `b` (both at floor level), facing the left-hand side when walking from a to b.
/// `bands` are (top height, material) from the floor up, the last top being the wall height.
/// Openings get reveals `depth` metres deep, painted `reveal`.
pub fn wall(m: &mut Mesh, a: Vec3, b: Vec3, bands: &[(f32, M)], holes: &[Hole], depth: f32, reveal: M) {
    let len = a.distance(b);
    let u = (b - a) / len;
    let n = Vec3::Y.cross(u);
    let top = bands.last().map_or(0.0, |b| b.0);
    let cuts = |mut v: Vec<f32>, hi: f32| {
        v.extend([0.0, hi]);
        v.retain(|x| (0.0..=hi).contains(x));
        v.sort_by(f32::total_cmp);
        v.dedup_by(|a, b| (*a - *b).abs() < 1e-4);
        v
    };
    let xs = cuts(holes.iter().flat_map(|h| [h.x - h.w * 0.5, h.x + h.w * 0.5]).collect(), len);
    let ys = cuts(holes.iter().flat_map(|h| [h.y, h.y + h.h]).chain(bands.iter().map(|b| b.0)).collect(), top);
    for y in ys.windows(2) {
        for x in xs.windows(2) {
            let (cx, cy) = ((x[0] + x[1]) * 0.5, (y[0] + y[1]) * 0.5);
            if holes.iter().any(|h| (cx - h.x).abs() < h.w * 0.5 && cy > h.y && cy < h.y + h.h) {
                continue;
            }
            let mat = bands.iter().find(|b| cy < b.0).map_or(M::Plaster, |b| b.1);
            m.quad(a + u * x[1] + Vec3::Y * y[0], u * (x[0] - x[1]), Vec3::Y * (y[1] - y[0]), CELL, mat);
        }
    }
    for h in holes {
        let (x0, x1) = ((h.x - h.w * 0.5).max(0.0), (h.x + h.w * 0.5).min(len));
        let (y0, y1) = (h.y.max(0.0), (h.y + h.h).min(top));
        let p = |x: f32, y: f32| a + u * x + Vec3::Y * y;
        let (back, up, along) = (-n * depth, Vec3::Y * (y1 - y0), u * (x1 - x0));
        m.quad(p(x0, y0) + back, -back, up, CELL, reveal);
        m.quad(p(x1, y0), back, up, CELL, reveal);
        m.quad(p(x0, y1), along, back, CELL, reveal);
        if h.y > 0.0 {
            m.quad(p(x0, y0) + back, along, -back, CELL, reveal);
        }
    }
}

/// Floor rectangle, facing up.
pub fn floor(m: &mut Mesh, x: (f32, f32), z: (f32, f32), y: f32, mat: M) {
    let (z0, z1) = (z.0.min(z.1), z.0.max(z.1));
    m.quad(vec3(x.0, y, z1), vec3(x.1 - x.0, 0.0, 0.0), vec3(0.0, 0.0, z0 - z1), CELL, mat);
}
/// Ceiling rectangle, facing down, with an optional ragged opening left out as whole cells.
pub fn ceiling(m: &mut Mesh, x: (f32, f32), z: (f32, f32), y: f32, mat: M) {
    let (z0, z1) = (z.0.min(z.1), z.0.max(z.1));
    m.quad(vec3(x.0, y, z0), vec3(x.1 - x.0, 0.0, 0.0), vec3(0.0, 0.0, z1 - z0), CELL, mat);
}

/// Nothing in an old building is flat: push surfaces about by up to `amp` metres, continuously
/// in space so that joints stay closed. Normals follow.
pub fn uneven(m: &mut Mesh, amp: f32, seed: u32) {
    let d = |p: Vec3, s: u32| (fbm3(p * 1.1, 3, seed + s) - 0.5) * 2.0 * amp;
    m.deform(|p| p + vec3(d(p, 0), d(p, 17), d(p, 34)));
}

/// Collision for a wall segment, with doorways left open.
pub fn wall_solid(s: &mut Set, a: Vec3, b: Vec3, height: f32, holes: &[Hole], thick: f32) {
    let len = a.distance(b);
    let u = (b - a) / len;
    let n = Vec3::Y.cross(u);
    let mut gaps: Vec<(f32, f32)> = holes.iter().filter(|h| h.y < 0.3 && h.h > 1.5).map(|h| (h.x - h.w * 0.5, h.x + h.w * 0.5)).collect();
    gaps.sort_by(|a, b| a.0.total_cmp(&b.0));
    let mut x = 0.0;
    for (g0, g1) in gaps.into_iter().chain([(len, len)]) {
        if g0 > x {
            s.solid(a + u * x, a + u * g0 - n * thick + Vec3::Y * height);
        }
        x = g1;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn wall_faces_left_and_leaves_the_hole() {
        let mut m = Mesh::new();
        // walking towards -Z, left is -X
        wall(&mut m, Vec3::ZERO, vec3(0.0, 0.0, -4.0), &[(1.3, M::PaintGreen), (3.0, M::PaintCream)], &[doorway(2.0, 1.0, 2.0)], 0.2, M::WoodDark);
        let area = |f: &dyn Fn(M) -> bool| -> f32 {
            m.t.iter().zip(&m.m).filter(|x| f(*x.1)).map(|(t, _)| { let [a, b, c] = t.map(|i| m.v[i as usize].p); (b - a).cross(c - a).length() * 0.5 }).sum()
        };
        assert!((area(&|m| m != M::WoodDark) - 10.0).abs() < 0.02);
        for (t, k) in m.t.iter().zip(&m.m) {
            let [a, b, c] = t.map(|i| m.v[i as usize].p);
            let g = (b - a).cross(c - a).normalize();
            assert!(g.dot(m.v[t[0] as usize].n) > 0.99);
            if *k != M::WoodDark {
                assert!(g.x < -0.99);
            }
        }
    }
}
