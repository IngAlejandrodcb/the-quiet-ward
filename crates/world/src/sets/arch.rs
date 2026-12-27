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

/// A wall of a `Room`, named as seen from the entrance (which is the near wall, z = 0).
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Side {
    Left,
    Right,
    Far,
    Near,
}
/// Box room: x0..x1, z 0..-len, floor at y = 0.
#[derive(Clone, Copy, Debug)]
pub struct Room {
    pub x0: f32,
    pub x1: f32,
    pub len: f32,
    pub h: f32,
}
use std::f32::consts::{FRAC_PI_2, PI};

impl Room {
    pub fn new(half: f32, len: f32, h: f32) -> Self {
        Room { x0: -half, x1: half, len, h }
    }
    /// Frame on a wall: local +Z into the room, x along the wall. `c` is the world coordinate along
    /// the wall (z on left and right walls, x on the others), `off` the distance off the wall.
    pub fn on(&self, side: Side, c: f32, y: f32, off: f32) -> Affine3A {
        match side {
            Side::Left => at_yaw(self.x0 + off, y, c, FRAC_PI_2),
            Side::Right => at_yaw(self.x1 - off, y, c, -FRAC_PI_2),
            Side::Far => at_yaw(c, y, -self.len + off, 0.0),
            Side::Near => at_yaw(c, y, -off, PI),
        }
    }
    fn ends(&self, side: Side) -> (Vec3, Vec3) {
        let (n, f) = (0.0, -self.len);
        match side {
            Side::Left => (vec3(self.x0, 0.0, f), vec3(self.x0, 0.0, n)),
            Side::Right => (vec3(self.x1, 0.0, n), vec3(self.x1, 0.0, f)),
            Side::Far => (vec3(self.x1, 0.0, f), vec3(self.x0, 0.0, f)),
            Side::Near => (vec3(self.x0, 0.0, n), vec3(self.x1, 0.0, n)),
        }
    }
    /// Openings given with `Hole::x` as a world coordinate, turned into distances along the wall.
    fn local(&self, side: Side, holes: &[Hole]) -> Vec<Hole> {
        holes
            .iter()
            .map(|h| Hole { x: match side { Side::Left => h.x + self.len, Side::Right => -h.x, Side::Far => self.x1 - h.x, Side::Near => h.x - self.x0 }, ..*h })
            .collect()
    }
    /// One wall with openings (world coordinates), and its collision.
    pub fn wall(&self, s: &mut Set, m: &mut Mesh, side: Side, bands: &[(f32, M)], holes: &[Hole], depth: f32) {
        let (a, b) = self.ends(side);
        let l = self.local(side, holes);
        wall(m, a, b, bands, &l, depth, bands.last().map_or(M::Plaster, |b| b.1));
        wall_solid(s, a, b, self.h, &l, 0.3);
    }
    /// Slabs over the ceiling and under the floor, out to the outer face of the walls. Nobody sees them; they keep
    /// the moon from shining through the joints, which matters to shadow maps.
    pub fn slabs(&self, m: &mut Mesh) {
        let o = 0.34;
        for (y0, y1) in [(self.h + 0.03, self.h + 0.3), (-0.35, -0.05)] {
            m.cuboid(vec3(self.x0 - o, y0, -self.len - o), vec3(self.x1 + o, y1, o), M::Concrete);
        }
    }
    /// Stretches of wall between doorways: (centre in world coordinates, length).
    pub fn runs(&self, side: Side, holes: &[Hole]) -> Vec<(f32, f32)> {
        let (lo, hi) = if matches!(side, Side::Left | Side::Right) { (-self.len, 0.0) } else { (self.x0, self.x1) };
        let mut g: Vec<(f32, f32)> = holes.iter().filter(|h| h.y < 0.3).map(|h| (h.x - h.w * 0.5 - 0.12, h.x + h.w * 0.5 + 0.12)).collect();
        g.sort_by(|a, b| a.0.total_cmp(&b.0));
        let (mut x, mut o) = (lo, vec![]);
        for (a, b) in g.into_iter().chain([(hi, hi)]) {
            if a - x > 0.15 {
                o.push(((a + x) * 0.5, a - x));
            }
            x = b;
        }
        o
    }
    /// Skirting board, optional dado rail at `dado`, and drifts of grit along the foot of a wall.
    pub fn trim(&self, m: &mut Mesh, side: Side, holes: &[Hole], dado: Option<f32>, seed: u32) {
        for (i, (c, l)) in self.runs(side, holes).into_iter().enumerate() {
            m.add(&fittings::skirting(l), self.on(side, c, 0.0, 0.0));
            if let Some(y) = dado {
                m.add(&fittings::dado_rail(l), self.on(side, c, y, 0.0));
            }
            m.add(&debris::dust_drift(l, seed + i as u32), self.on(side, c, 0.0, 0.0));
        }
    }
    /// Attached paint curls over a stretch of wall between heights y0 and y1, lined up with the painted peeling.
    #[allow(clippy::too_many_arguments)]
    pub fn curls(&self, m: &mut Mesh, side: Side, c: f32, w: f32, y0: f32, y1: f32, density: f32, mat: M, seed: u32) {
        let x = self.on(side, c, y0, 0.0);
        m.add(&debris::wall_flakes_on(w, y1 - y0, density, mat, seed, x), x);
    }
}
use crate::props::*;

/// Lightless box behind an opening `w` x `h` (sill at y = 0 of the frame `x`), starting `off` behind the wall face.
pub fn void_behind(m: &mut Mesh, x: Affine3A, w: f32, h: f32, off: f32, deep: f32) {
    let mut b = Mesh::new();
    let (hw, z0, z1) = (w * 0.5 + 0.15, -off, -off - deep);
    let (lo, hi) = (-0.15, h + 0.15);
    b.quad(vec3(-hw, lo, z1), vec3(2.0 * hw, 0.0, 0.0), vec3(0.0, hi - lo, 0.0), 9.0, M::Void);
    b.quad(vec3(-hw, lo, z0), vec3(0.0, 0.0, z1 - z0), vec3(0.0, hi - lo, 0.0), 9.0, M::Void);
    b.quad(vec3(hw, lo, z1), vec3(0.0, 0.0, z0 - z1), vec3(0.0, hi - lo, 0.0), 9.0, M::Void);
    b.quad(vec3(-hw, hi, z1), vec3(2.0 * hw, 0.0, 0.0), vec3(0.0, 0.0, z0 - z1), 9.0, M::Void);
    b.quad(vec3(-hw, lo, z0), vec3(2.0 * hw, 0.0, 0.0), vec3(0.0, 0.0, z1 - z0), 9.0, M::Void);
    m.add(&b, x);
}

/// Clear opening of a ward door, and the hole its frame needs.
pub const DOOR: (f32, f32) = (0.92, 2.1);
pub fn ward_door_hole(c: f32) -> Hole {
    doorway(c, DOOR.0 + 2.0 * fittings::LINING, DOOR.1 + fittings::LINING)
}
/// Frame and closed (or `ajar` radians open, into the room) ward door at world coordinate `c`, dark behind.
#[allow(clippy::too_many_arguments)]
pub fn hang_door(s: &mut Set, m: &mut Mesh, r: &Room, side: Side, c: f32, depth: f32, variant: u32, number: Option<u8>, ajar: f32) {
    let f = r.on(side, c, 0.0, -depth * 0.5);
    m.add(&fittings::door_frame(DOOR.0, DOOR.1, depth), f);
    let leaf = f * Affine3A::from_translation(fittings::door_hang(DOOR.0, depth)) * Affine3A::from_rotation_y(-ajar);
    m.add(&fittings::ward_door(variant), leaf);
    if let Some(n) = number {
        m.add(&fittings::sign_plate(signs::Sign::Door(n)), leaf * Affine3A::from_translation(fittings::door_number_at(variant)));
    }
    let g = s.mesh(fittings::ward_door_glass(variant));
    s.objects.push(Object { name: String::new(), mesh: g, xf: leaf, vis: vis::NO_SHADOW, dynamic: false, glow: String::new() });
    void_behind(m, r.on(side, c, 0.0, 0.0), DOOR.0, DOOR.1, depth - 0.02, 0.9);
    let p = f.transform_point3(Vec3::ZERO);
    let d = f.transform_vector3(Vec3::X) * 0.55 + f.transform_vector3(Vec3::Z) * depth * 0.6;
    s.solid(p - d, p + d + Vec3::Y * 2.2);
}

/// Put a glass mesh in the set: seen, reflecting, casting no shadow.
pub fn glass(s: &mut Set, m: Mesh, xf: Affine3A) {
    let mesh = s.mesh(m);
    s.objects.push(Object { name: String::new(), mesh, xf, vis: vis::NO_SHADOW, dynamic: false, glow: String::new() });
}
/// Window (frame, panes) in a hole cut at `hole` on a side of the room.
pub fn hang_window(s: &mut Set, m: &mut Mesh, r: &Room, side: Side, h: Hole, variant: u32, bars: bool) {
    let x = r.on(side, h.x, h.y, 0.0);
    m.add(&fittings::window(h.w, h.h, variant), x);
    glass(s, fittings::window_glass(h.w, h.h, variant), x);
    if bars {
        m.add(&fittings::window_bars(h.w, h.h), x * at(0.0, 0.0, -0.30));
    }
}
/// Planks nailed over an opening, with gaps that let blades of light through.
pub fn boards(m: &mut Mesh, x: Affine3A, w: f32, h: f32, seed: u32) {
    let mut r = Rng::new(seed);
    let mut y = r.range(0.0, 0.05);
    while y < h - 0.1 {
        let k = r.range(0.14, 0.21);
        if !r.chance(0.12) {
            let mut b = Mesh::new();
            let l = w * 0.5 + r.range(0.08, 0.2);
            b.bevel_box(vec3(-l, 0.0, 0.0), vec3(l + r.range(-0.1, 0.1), k, 0.024), 0.004, M::Floorboards);
            // grain along the plank
            b.v.iter_mut().for_each(|v| v.uv = vec2(v.uv.y + y, v.uv.x));
            m.add(&b, x * Affine3A::from_rotation_translation(Quat::from_rotation_z(r.range(-0.045, 0.045)) * Quat::from_rotation_y(r.range(-0.01, 0.01)), vec3(0.0, y, r.range(0.01, 0.045))));
        }
        y += k + r.range(0.012, 0.06);
    }
}

/// Hanging lamp with a named light. The bulb glows with the light.
pub fn lamp(s: &mut Set, m: &mut Mesh, name: &str, x: Affine3A, color: Vec3, level: f32) {
    m.add(&cache::mesh("ceiling lamp", fittings::ceiling_lamp), x);
    let b = s.mesh(fittings::ceiling_lamp_bulb());
    let o = s.actor(name, b, x);
    (o.vis, o.glow, o.dynamic) = (vis::NO_SHADOW, name.into(), true);
    s.light(name, LightKind::Point { radius: 0.03 }, x.transform_point3(fittings::LAMP_BULB), Vec3::NEG_Y, color, level);
}
pub const WARM: Vec3 = vec3(9.0, 5.4, 2.5);

/// Collision box round something placed on the floor.
pub fn block(s: &mut Set, x: f32, z: f32, hx: f32, hz: f32, h: f32) {
    s.solid(vec3(x - hx, 0.0, z - hz), vec3(x + hx, h, z + hz));
}
