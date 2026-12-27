//! Tiling texture sets, synthesised at build time from noise (or loaded from `assets/tex` when a
//! photoscanned replacement exists there). One set = albedo, normal, roughness, height, metalness mask.
use crate::noise::*;
use glam::{Vec2, Vec2Swizzles, Vec3, vec2, vec3};
use std::{
    f32::consts::{PI, TAU},
    path::PathBuf,
    sync::LazyLock,
};

macro_rules! texs { ($($id:ident),* $(,)?) => {
    #[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
    #[repr(u16)]
    pub enum T { $($id,)* }
    impl T {
        pub const ALL: &'static [T] = &[$(T::$id,)*];
        pub fn name(self) -> &'static str { match self { $(T::$id => stringify!($id),)* } }
    }
}}
texs!(Flat, Paint, Plaster, Brick, WallTile, Concrete, Checker, Lino, Mosaic, Wood, Dirt, Rust, Enamel, Steel, Cloth, Ticking, Leather, Paper, Signs);

/// One texel before packing. `h` is height 0..1 scaled by `relief` metres-per-tile-ish when deriving normals.
#[derive(Clone, Copy)]
pub struct Px {
    pub c: Vec3,
    pub r: f32,
    pub h: f32,
}

/// Mip-mapped texture. `a`: sRGB albedo + roughness, `b`: normal xy + height + spare.
#[derive(Clone)]
pub struct TexSet {
    pub size: usize,
    pub mips: Vec<Mip>,
}
#[derive(Clone)]
pub struct Mip {
    pub n: usize,
    pub a: Vec<[u8; 4]>,
    pub b: Vec<[u8; 4]>,
}

pub fn to_srgb(x: f32) -> f32 {
    if x <= 0.0031308 { x * 12.92 } else { 1.055 * x.max(0.0).powf(1.0 / 2.4) - 0.055 }
}
pub fn to_linear(x: f32) -> f32 {
    if x <= 0.04045 { x / 12.92 } else { ((x + 0.055) / 1.055).powf(2.4) }
}

/// Texture size and relief: how strongly height turns into slope (height range as a fraction of tile width).
pub fn spec(t: T) -> (usize, f32) {
    match t {
        T::Flat => (4, 0.0),
        T::Paint => (2048, 0.004),
        T::Plaster => (2048, 0.010),
        T::Brick => (1024, 0.012),
        T::WallTile => (1024, 0.006),
        T::Concrete => (1024, 0.006),
        T::Checker => (1024, 0.004),
        T::Lino => (2048, 0.002),
        T::Mosaic => (1024, 0.004),
        T::Wood => (2048, 0.002),
        T::Dirt => (1024, 0.020),
        T::Rust => (1024, 0.008),
        T::Enamel => (1024, 0.002),
        T::Steel => (1024, 0.0012),
        T::Cloth => (2048, 0.006),
        T::Ticking => (1024, 0.006),
        T::Leather => (1024, 0.006),
        T::Paper => (1024, 0.003),
        T::Signs => (1024, 0.002),
    }
}
/// Dirt settled in hollows: (blur radius in texels, strength) for the cavity pass.
fn cavity(t: T) -> (usize, f32) {
    match t {
        T::Flat | T::Signs | T::Steel | T::Cloth | T::Paper => (0, 0.0),
        T::Paint | T::Enamel | T::Lino => (5, 1.2),
        T::Plaster => (7, 2.2),
        T::Brick | T::Dirt => (6, 1.4),
        _ => (4, 1.2),
    }
}

// ---- noise helpers: everything takes uv 0..1 and a cell count per axis, and tiles

/// White noise by table: hashing four corners for every octave would be half the build time.
static WHITE: LazyLock<Vec<f32>> = LazyLock::new(|| (0..0x8000).map(|i| unit(hash(i ^ 0x3c6ef372))).collect());

/// One octave of value noise at `p` (already wrapped to 0..1).
#[inline(always)]
fn octave(w: &[f32; 0x8000], p: Vec2, n: (i32, i32), s: u32) -> f32 {
    let (x, y) = (p.x * n.0 as f32, p.y * n.1 as f32);
    let (xi, yi) = (x as i32, y as i32);
    let (fx, fy) = (smooth(x - xi as f32), smooth(y - yi as f32));
    let wrap = |v: i32, n: i32| if v >= n { v - n } else { v } as u32;
    let base = s.wrapping_mul(0x9e3779b9) >> 7;
    let (x0, x1) = (wrap(xi, n.0).wrapping_mul(0x1ef3), wrap(xi + 1, n.0).wrapping_mul(0x1ef3));
    let (y0, y1) = (wrap(yi, n.1).wrapping_mul(0x552b).wrapping_add(base), wrap(yi + 1, n.1).wrapping_mul(0x552b).wrapping_add(base));
    let g = |a: u32, b: u32| w[(a.wrapping_add(b) & 0x7fff) as usize];
    lerp(lerp(g(x0, y0), g(x1, y0), fx), lerp(g(x0, y1), g(x1, y1), fx), fy)
}
/// The same on a lattice turned 26.6 degrees (slope 1:2, so it still tiles): square noise betrays itself in
/// anything thresholded. `m` cells make about 2.24 `m` per tile.
#[inline(always)]
fn tilted(w: &[f32; 0x8000], p: Vec2, m: i32, s: u32) -> f32 {
    let (x, y) = ((2.0 * p.x + p.y) * m as f32, (2.0 * p.y - p.x + 1.0) * m as f32);
    let (xi, yi) = (x as i32, y as i32);
    let (fx, fy) = (smooth(x - xi as f32), smooth(y - yi as f32));
    let base = s.wrapping_mul(0x9e3779b9) >> 7;
    let g = |mut x: i32, mut y: i32| {
        // back into the tile, whose sides on this lattice are (2, -1) and (1, 2)
        let k = (2 * x - y >= 5 * m) as i32 - (2 * x - y < 0) as i32;
        (x, y) = (x - 2 * m * k, y + m * k);
        let k = (x + 2 * y >= 5 * m) as i32 - (x + 2 * y < 0) as i32;
        (x, y) = (x - m * k, y - 2 * m * k);
        w[((x as u32).wrapping_mul(0x1ef3).wrapping_add((y as u32).wrapping_mul(0x552b)).wrapping_add(base) & 0x7fff) as usize]
    };
    let y = yi - m;
    lerp(lerp(g(xi, y), g(xi + 1, y), fx), lerp(g(xi, y + 1), g(xi + 1, y + 1), fx), fy)
}
fn white() -> &'static [f32; 0x8000] {
    WHITE.first_chunk().unwrap_or(&[0.5; 0x8000])
}
fn vn(p: Vec2, n: (i32, i32), s: u32) -> f32 {
    octave(white(), p - p.floor(), n, s)
}
/// Fractal noise 0..1 (mostly 0.25..0.75) with `n` cells per tile in the first octave.
fn fb(p: Vec2, n: (i32, i32), oct: u32, s: u32) -> f32 {
    let (w, q) = (white(), p - p.floor());
    let (mut a, mut v, mut t) = (0.5, 0.0, 0.0);
    for i in 0..oct {
        let s = s.wrapping_mul(97).wrapping_add(i * 131);
        v += a * if n.0 == n.1 {
            let m = (((n.0 << i) as f32 * 0.4472 + 0.5) as i32).max(1);
            tilted(w, if i & 1 == 0 { q } else { q.yx() }, m, s)
        } else {
            octave(w, q, (n.0 << i, n.1 << i), s)
        };
        t += a;
        a *= 0.5;
    }
    v / t
}
/// Zero-mean displacement for bending other patterns.
fn warp(p: Vec2, n: i32, oct: u32, s: u32) -> Vec2 {
    vec2(fb(p, (n, n), oct, s) - 0.5, fb(p, (n, n), oct, s + 1) - 0.5)
}
fn sq(n: i32) -> (i32, i32) {
    (n, n)
}
/// `b > a`: rises, `b < a`: falls.
fn st(a: f32, b: f32, x: f32) -> f32 {
    smoothstep(a, b, x)
}
fn rnd(id: u32, k: u32) -> f32 {
    unit(hash(id ^ k.wrapping_mul(0x9e3779b9)))
}

/// Nearest feature point: offset to it, distance, its hash, and true distance to the cell border (all in cells).
struct Cell {
    o: Vec2,
    d: f32,
    id: u32,
    edge: f32,
}
fn cells(p: Vec2, n: (i32, i32), jit: f32, s: u32) -> Cell {
    let w = white();
    let p = p - p.floor();
    let q = vec2(p.x * n.0 as f32, p.y * n.1 as f32);
    let (cx, cy) = (q.x as i32, q.y as i32);
    let f = q - vec2(cx as f32, cy as f32);
    let base = s.wrapping_mul(0x9e3779b9) >> 7;
    let wrap = |v: i32, n: i32| if v < 0 { v + n } else if v >= n { v - n } else { v } as u32;
    let (mut a, mut b) = ((9.0f32, Vec2::ZERO, 0u32), (9.0f32, Vec2::ZERO));
    for dy in -1..=1 {
        let row = wrap(cy + dy, n.1).wrapping_mul(0x552b).wrapping_add(base);
        for dx in -1..=1 {
            let i = wrap(cx + dx, n.0).wrapping_mul(0x1ef3).wrapping_add(row);
            let at = |k: u32| w[(i.wrapping_add(k) & 0x7fff) as usize] - 0.5;
            let o = vec2(dx as f32 + 0.5 + at(0) * jit, dy as f32 + 0.5 + at(0x2f35) * jit) - f;
            let d = o.length_squared();
            if d < a.0 {
                b = (a.0, a.1);
                a = (d, o, i);
            } else if d < b.0 {
                b = (d, o);
            }
        }
    }
    Cell { o: a.1, d: a.0.sqrt(), id: hash(a.2), edge: (b.0 - a.0) / (2.0 * a.1.distance(b.1).max(1e-3)) }
}
/// Crack network: 1 in the crack. `w` is the half-width in cells, varied and interrupted along its length.
fn cracks(p: Vec2, n: (i32, i32), w: f32, keep: f32, s: u32) -> (f32, Cell) {
    let c = cells(p, n, 0.95, s);
    let m = n.0.max(n.1);
    let v = st(0.2, 0.8, fb(p, sq(m), 1, s + 50));
    let on = st(1.0 - keep - 0.12, 1.0 - keep + 0.12, fb(p, sq(m / 2 + 1), 1, s + 51));
    (st(w * (0.75 + 0.8 * v), 0.0, c.edge) * on * (0.35 + 0.65 * v), c)
}
/// Craquelure as it really grows: old cracks first, then each piece splits across, then each half again, the young
/// ones finer and stopping dead against the old. Returns the crack and the piece it bounds.
fn craze(p: Vec2, n: (i32, i32), w: f32, keep: f32, s: u32) -> (f32, Cell) {
    let mut c = cells(p, n, 1.0, s);
    let m = n.0.max(n.1);
    let v = st(0.25, 0.75, fb(p, sq(m), 2, s + 50));
    let on = fb(p, sq(m / 3 + 1), 2, s + 51);
    let on = |late: f32| st(1.0 - keep - 0.10, 1.0 - keep + 0.10, on - late);
    let line = |d: f32, w: f32| st(w * (0.7 + 0.9 * v), 0.0, d) * (0.35 + 0.65 * v);
    let mut g = line(c.edge, w) * on(0.0);
    let u = Vec2::from_angle(rnd(c.id, 31) * TAU);
    let mut split = |c: &mut Cell, across: Vec2, off: f32, odds: f32, w: f32, k: f32, late: f32| {
        if rnd(c.id, 32) < odds {
            let d = c.o.dot(across) + (rnd(c.id, 33) - 0.5) * off;
            g = g.max(k * line(d.abs(), w) * on(late));
            c.edge = c.edge.min(d.abs());
            c.id = hash(c.id ^ (0x51 + (d > 0.0) as u32));
        }
    };
    split(&mut c, u, 0.4, 0.85, 0.8 * w, 0.80, 0.03);
    let lean = Vec2::from_angle((rnd(c.id, 34) - 0.5) * 0.9);
    split(&mut c, u.perp().rotate(lean), 0.7, 0.65, 0.65 * w, 0.60, 0.07);
    (g, c)
}

// ---- marks: things drawn stroke by stroke before shading

/// Four wrapping byte channels the size of the texture: scratches, drips, stones, type.
struct Marks {
    n: usize,
    d: Vec<[u8; 4]>,
}
impl Marks {
    fn new(n: usize) -> Self {
        Marks { n, d: vec![[0; 4]; n * n] }
    }
    #[inline]
    fn at(&self, p: Vec2) -> [f32; 4] {
        if self.d.is_empty() {
            return [0.0; 4];
        }
        let i = |x: f32| ((x - x.floor()) * self.n as f32) as usize & (self.n - 1);
        self.d[i(p.y) * self.n + i(p.x)].map(|v| v as f32 / 255.0)
    }
    /// Visit the texels in the box `c` +- `r`; `f` gets the offset from `c`.
    fn each(&mut self, c: Vec2, r: Vec2, mut f: impl FnMut(Vec2, &mut [u8; 4])) {
        let n = self.n as f32;
        let (lo, hi) = (((c - r) * n).floor(), ((c + r) * n).ceil());
        let m = self.n as i32 - 1;
        for y in lo.y as i32..=hi.y as i32 {
            for x in lo.x as i32..=hi.x as i32 {
                let o = vec2(x as f32 + 0.5, y as f32 + 0.5) / n - c;
                f(o, &mut self.d[(y & m) as usize * self.n + (x & m) as usize]);
            }
        }
    }
    /// Capsule of width `w` whose edge fades over `soft`; the stronger of old and new wins.
    fn line(&mut self, ch: usize, a: Vec2, b: Vec2, w: f32, soft: f32, k: f32) {
        let px = 1.0 / self.n as f32;
        let k = k * (w / px).min(1.0);
        let (h, s) = (w.max(px) * 0.5, soft.max(px * 0.5));
        let (c, u) = ((a + b) * 0.5, b - a);
        let l = u.length_squared().max(1e-12);
        self.each(c, u.abs() * 0.5 + h + s, |o, t| {
            let q = o + u * 0.5;
            let d = (q - u * (q.dot(u) / l).clamp(0.0, 1.0)).length();
            let v = k * ((h + s - d) / (2.0 * s)).clamp(0.0, 1.0);
            t[ch] = t[ch].max((v * 255.0) as u8);
        });
    }
    /// Hand-drawn stroke: starts along `ang`, wanders, tapers at both ends and skips.
    #[allow(clippy::too_many_arguments)]
    fn stroke(&mut self, ch: usize, r: &mut Rng, from: Vec2, ang: f32, len: f32, w: f32, k: f32, wander: f32) {
        let steps = ((len * 90.0) as usize).clamp(3, 60);
        let (mut p, mut a, mut turn) = (from, ang, 0.0);
        for i in 0..steps {
            let t = (i as f32 + 0.5) / steps as f32;
            turn = turn * 0.7 + r.gauss() * wander;
            a += turn;
            let q = p + Vec2::from_angle(a) * (len / steps as f32);
            let taper = (4.0 * t * (1.0 - t)).sqrt() * r.range(0.65, 1.0);
            self.line(ch, p, q, w * taper, 0.0, k * taper);
            p = q;
        }
    }
    /// Forking crack from `a` to `b`: a line broken at ever smaller scales.
    #[allow(clippy::too_many_arguments)]
    fn fissure(&mut self, ch: usize, r: &mut Rng, a: Vec2, b: Vec2, w: f32, k: f32, forks: u32) {
        let mut pts = vec![a, b];
        while pts[0].distance(pts[1]) > 3.0 / self.n as f32 && pts.len() < 400 {
            let mid = |s: &[Vec2], r: &mut Rng| (s[0] + s[1]) * 0.5 + (s[1] - s[0]).perp() * r.gauss() * 0.13;
            pts = pts.windows(2).flat_map(|s| [s[0], mid(s, r)]).chain([b]).collect();
        }
        let (n, mut v) = (pts.len() as f32, 0.7);
        for (i, s) in pts.windows(2).enumerate() {
            v = (v + r.gauss() * 0.12).clamp(0.25, 1.0);
            let fade = (1.4 * (1.0 - i as f32 / n)).min(1.0);
            self.line(ch, s[0], s[1], w * v * fade, 0.8 / self.n as f32, k * (0.4 + 0.6 * v) * fade);
        }
        for _ in 0..if forks > 0 { r.below(4) + 1 } else { 0 } {
            let i = r.below(pts.len() - 1);
            let d = (b - a).rotate(Vec2::from_angle(r.range(0.4, 1.3) * if r.chance(0.5) { 1.0 } else { -1.0 }));
            let e = pts[i] + d * r.range(0.12, 0.45);
            self.fissure(ch, r, pts[i], e, w * 0.7, k * 0.8, forks - 1);
        }
    }
    /// Many random strokes at once: length and width ranges in uv; `lean` pulls directions towards the x axis (0..1).
    #[allow(clippy::too_many_arguments)]
    fn scratches(&mut self, ch: usize, r: &mut Rng, count: usize, len: (f32, f32), w: (f32, f32), k: f32, wander: f32, lean: f32) {
        for _ in 0..count {
            let a = r.range(-1.0, 1.0) * PI * (1.0 - lean * r.f().sqrt()) + if r.chance(0.5) { PI } else { 0.0 };
            let l = lerp(len.0, len.1, r.f().powi(3));
            let (f, w, k) = (at(r), r.range(w.0, w.1), k * r.range(0.3, 1.0));
            self.stroke(ch, r, f, a, l, w, k, wander);
        }
    }
    /// Lopsided hole or bump `d` across, deepest in the middle.
    fn blob(&mut self, ch: usize, r: &mut Rng, c: Vec2, d: f32, k: f32) {
        let (a, b, e) = (r.range(0.0, TAU), r.range(0.0, TAU), Vec2::from_angle(r.range(0.0, PI)) * r.range(0.0, 0.5));
        let px = 1.0 / self.n as f32;
        self.each(c, Vec2::splat(d + px), |o, t| {
            let th = o.to_angle();
            let l = (o + e * o.dot(e)).length() * (1.0 + 0.16 * (2.0 * th + a).sin() + 0.12 * (3.0 * th + b).sin());
            let v = k * st(d * 0.5 + px * 0.5, d * 0.22, l);
            t[ch] = t[ch].max((v * 255.0) as u8);
        });
    }
    /// Round spot, hard rim when `soft` is small.
    fn spot(&mut self, ch: usize, c: Vec2, d: f32, soft: f32, k: f32) {
        self.line(ch, c, c, d, soft, k);
    }
}
fn at(r: &mut Rng) -> Vec2 {
    vec2(r.f(), r.f())
}

/// The drawn layer of each texture. See the matching arm of `texel` for what the channels mean.
fn marks(t: T, n: usize) -> Marks {
    let mut m = Marks { n, d: vec![] };
    let r = &mut Rng::new(900 + t as u32);
    if !matches!(t, T::Flat | T::Mosaic | T::Signs) {
        m = Marks::new(n);
    }
    match t {
        // 0 rubber scuffs, 1 scratches, 2 runs in the paint, 3 holes and long cracks
        T::Paint => {
            for _ in 0..9 {
                let (c, l, w) = (at(r), r.range(0.015, 0.09), r.range(0.0012, 0.0024));
                let b = c + vec2(r.range(-0.002, 0.002), l);
                m.line(2, c, b, w * 0.5, w * 0.6, 0.55);
                m.spot(2, b, w * 1.3, w * 0.7, 0.95);
            }
            for _ in 0..16 {
                let (c, a) = (at(r), r.gauss() * 0.25);
                for i in 0..r.below(4) + 1 {
                    let (o, l, w, k) = (vec2(r.range(-0.02, 0.02), i as f32 * 0.004), r.range(0.02, 0.12), r.range(0.001, 0.004), r.range(0.2, 0.7));
                    m.stroke(0, r, c + o, a, l, w, k, 0.02);
                }
            }
            for _ in 0..420 {
                let c = at(r);
                m.spot(0, c, r.range(0.0004, 0.0018), 0.0004, r.range(0.4, 1.0));
            }
            m.scratches(1, r, 90, (0.008, 0.16), (0.0002, 0.0007), 0.9, 0.02, 0.4);
            for _ in 0..8 {
                let c = at(r);
                m.spot(1, c, r.range(0.002, 0.005), 0.0012, 0.8);
                m.spot(3, c, r.range(0.0012, 0.002), 0.0003, 1.0);
            }
            for _ in 0..5 {
                let (c, a) = (at(r), r.range(0.0, TAU));
                let (e, w) = (c + Vec2::from_angle(a) * r.range(0.12, 0.45), r.range(0.0003, 0.0008));
                m.fissure(3, r, c, e, w, 0.85, 2);
            }
        }
        // 0 cracks, 1 gouges, 2 old filler, 3 pits
        T::Plaster => {
            for _ in 0..13 {
                let (c, a) = (at(r), r.range(0.0, TAU));
                let (e, w) = (c + Vec2::from_angle(a) * r.range(0.2, 0.7), r.range(0.0004, 0.0013));
                m.fissure(0, r, c, e, w, 1.0, 2);
            }
            m.scratches(1, r, 40, (0.01, 0.12), (0.0006, 0.002), 0.9, 0.03, 0.0);
            for _ in 0..5 {
                let c = at(r);
                m.spot(2, c, r.range(0.01, 0.03), 0.006, 0.9);
            }
            pits(&mut m, r, 3, 280, 0.0008, 0.0045);
        }
        // 0 stones and air holes
        T::Brick => pits(&mut m, r, 0, 1100, 0.0010, 0.0055),
        // 0 dirt runs, 1 scratches in the glaze, 2 shell chips (1 at the centre)
        T::WallTile => {
            for _ in 0..26 {
                let (c, l, w, k) = (at(r), r.range(0.05, 0.5), r.range(0.002, 0.008), r.range(0.15, 0.7));
                m.line(0, c, c + vec2(0.0, l), w * 0.3, w, k);
            }
            m.scratches(1, r, 40, (0.02, 0.2), (0.0003, 0.0008), 0.5, 0.02, 0.0);
            for _ in 0..34 {
                // on a joint, now and then at a corner
                let (i, along) = (r.below(7) as f32, if r.chance(0.3) { r.below(7) as f32 + r.gauss() * 0.02 } else { 7.0 * r.f() });
                let side = i + 0.022 * if r.chance(0.5) { 1.0 } else { -1.0 };
                let c = if r.chance(0.5) { vec2(along, side) } else { vec2(side, along) } / 7.0;
                let (d, a) = (0.003 + 0.009 * r.f().powi(3), r.range(0.0, TAU));
                m.each(c, Vec2::splat(d), |o, t| {
                    let v = 1.0 - o.length() / d * (1.0 + 0.18 * (3.0 * o.to_angle() + a).sin());
                    t[2] = t[2].max((v.max(0.0) * 255.0) as u8);
                });
            }
        }
        // 0 rust and damp runs, 1 cracks, 2 paint splashes, 3 bug holes
        T::Concrete => {
            for _ in 0..14 {
                let (c, l, w, k) = (at(r), r.range(0.08, 0.5), r.range(0.002, 0.012), r.range(0.15, 0.8));
                m.line(0, c, c + vec2(r.range(-0.01, 0.01), l), w * 0.3, w, k);
            }
            for _ in 0..5 {
                let (c, a, l, w) = (at(r), r.range(0.0, TAU), r.range(0.2, 0.6), r.range(0.0004, 0.0012));
                m.fissure(1, r, c, c + Vec2::from_angle(a) * l, w, 0.9, 2);
            }
            for _ in 0..40 {
                m.spot(2, at(r), r.f().powi(3) * 0.008 + 0.001, 0.0005, 0.7);
            }
            // trapped air gathers in some lifts
            for _ in 0..34 {
                let (c, n) = (at(r), r.below(26));
                for _ in 0..n {
                    let o = vec2(r.gauss() * 0.06, r.gauss() * 0.012);
                    let d = 0.0008 + 0.0042 * r.f().powi(4);
                    m.blob(3, r, c + o, d, 1.0);
                }
            }
        }
        // 0 black scuffs, 1 scratches, 2 dents and burns
        T::Checker | T::Lino => {
            for _ in 0..30 {
                let (c, a) = (at(r), r.range(0.0, TAU));
                for i in 0..r.below(3) + 1 {
                    let (o, l, w, k) = (Vec2::from_angle(a + 1.6) * i as f32 * 0.005, r.range(0.01, 0.07), r.range(0.001, 0.005), r.range(0.15, 0.75));
                    m.stroke(0, r, c + o, a, l, w, k, 0.06);
                }
            }
            m.scratches(1, r, 900, (0.006, 0.14), (0.0002, 0.0006), 0.7, 0.03, 0.0);
            m.scratches(1, r, 14, (0.2, 0.6), (0.0003, 0.0010), 0.9, 0.012, 0.0);
            for _ in 0..12 {
                let c = at(r);
                m.spot(2, c, r.range(0.004, 0.011), 0.001, r.range(0.4, 1.0));
            }
        }
        // 0 scratches, 1 dark dents and ink, 2 ring stains, 3 open pores
        T::Wood => {
            for _ in 0..52000 {
                let (c, l, k) = (at(r), 0.0012 + 0.0075 * r.f().powi(2), r.range(0.2, 1.0));
                m.line(3, c, c + vec2(r.gauss() * 0.03 * l, l), 0.0004, 0.0, k);
            }
            m.scratches(0, r, 170, (0.008, 0.20), (0.0002, 0.0009), 0.9, 0.015, 0.2);
            for _ in 0..90 {
                let (c, a, l) = (at(r), r.range(0.0, TAU), r.f().powi(3) * 0.010);
                m.line(1, c, c + Vec2::from_angle(a) * l, r.f() * 0.0012, r.range(0.0006, 0.0016), r.range(0.2, 0.9));
            }
            for _ in 0..3 {
                let (c, d, w) = (at(r), r.range(0.025, 0.032), r.range(0.0012, 0.0025));
                m.each(c, Vec2::splat(d + 0.01), |o, t| {
                    let k = st(w, 0.0, (o.length() - d).abs()) * (0.45 + 0.4 * (o.to_angle() * 1.5 + d * 400.0).sin());
                    t[2] = t[2].max((k.max(0.0) * 255.0) as u8);
                });
            }
        }
        T::Dirt => ground(&mut m, r),
        // 0 pits, 1 blisters
        T::Rust => {
            for _ in 0..60 {
                let (c, n) = (at(r), r.below(34));
                for _ in 0..n {
                    let o = vec2(r.gauss(), r.gauss()) * 0.03;
                    let d = 0.0010 + 0.0050 * r.f().powi(3);
                    m.blob(0, r, c + o, d, 1.0);
                }
            }
            for _ in 0..420 {
                let (c, d, k) = (at(r), 0.004 + 0.022 * r.f().powi(2), r.range(0.2, 1.0));
                m.blob(1, r, c, d, k);
            }
        }
        // 0 drips of grime, 1 hairlines, 2 pinhole rust and chips
        T::Enamel => {
            for _ in 0..22 {
                let (c, l, w, k) = (at(r), r.range(0.03, 0.3), r.range(0.0015, 0.007), r.range(0.15, 0.7));
                m.line(0, c, c + vec2(r.range(-0.006, 0.006), l), w * 0.3, w, k);
            }
            m.scratches(1, r, 130, (0.006, 0.09), (0.0003, 0.0007), 0.6, 0.03, 0.0);
            for _ in 0..7 {
                let (c, a) = (at(r), r.range(0.0, TAU));
                for i in 0..9 {
                    let (a, l) = (a + i as f32 * 0.7 + r.range(-0.2, 0.2), r.range(0.006, 0.03));
                    m.stroke(1, r, c, a, l, 0.0007, 1.0, 0.12);
                }
                m.spot(2, c, r.range(0.002, 0.005), 0.0006, 1.0);
            }
            for _ in 0..60 {
                m.spot(2, at(r), r.f().powi(4) * 0.003 + 0.0007, 0.0006, r.range(0.3, 1.0));
            }
        }
        // 0 scratches, 1 smears, 2 spots of tarnish
        T::Steel => {
            m.scratches(0, r, 320, (0.01, 0.30), (0.0003, 0.0009), 0.8, 0.012, 0.5);
            for _ in 0..24 {
                let (c, a) = (at(r), r.range(0.0, TAU));
                for i in 0..5 {
                    let o = Vec2::from_angle(a + 1.57) * (i as f32 * 0.012);
                    let (l, k) = (r.range(0.02, 0.09), r.range(0.2, 0.7));
                    m.line(1, c + o, c + o + Vec2::from_angle(a) * l, 0.004, 0.006, k);
                }
            }
            for _ in 0..90 {
                m.spot(2, at(r), r.f().powi(4) * 0.008 + 0.0008, 0.0025, r.range(0.2, 0.9));
            }
        }
        // 0 loose threads and creases, 1 small stains
        T::Cloth | T::Ticking => {
            for _ in 0..10 {
                let (c, a, l) = (at(r), r.range(0.0, TAU), r.range(0.01, 0.05));
                m.stroke(0, r, c, a, l, 0.0012, 0.8, 0.35);
            }
            for _ in 0..14 {
                let c = at(r);
                for _ in 0..4 {
                    let o = vec2(r.gauss(), r.gauss()) * 0.006;
                    m.spot(1, c + o, r.f().powi(2) * 0.02 + 0.002, 0.003, r.range(0.1, 0.6));
                }
            }
        }
        // 0 cracks, 1 scratches
        T::Leather => {
            for _ in 0..40 {
                let (c, a) = (at(r), r.gauss() * 0.5);
                let (l, w) = (r.range(0.03, 0.22), r.range(0.0006, 0.002));
                m.stroke(0, r, c, a, l, w, 0.9, 0.12);
            }
            m.scratches(1, r, 90, (0.01, 0.12), (0.0005, 0.0014), 0.8, 0.05, 0.0);
        }
        // 0 typing, 1 printed form, 2 stamp, 3 folds
        T::Paper => page(&mut m, r),
        _ => {}
    }
    m
}

/// Scattered pits, mostly small.
fn pits(m: &mut Marks, r: &mut Rng, ch: usize, count: usize, lo: f32, hi: f32) {
    for _ in 0..count {
        let (c, d, k) = (at(r), lerp(lo, hi, r.f().powi(4)), r.range(0.5, 1.0));
        m.blob(ch, r, c, d, k);
    }
}
/// Mud floor: channels are (height, hue, kind: 85 stone, 170 leaf, 255 twig, shade).
fn ground(m: &mut Marks, r: &mut Rng) {
    let put = |t: &mut [u8; 4], h: f32, hue: f32, kind: u8, shade: f32| {
        let h = (h * 255.0) as u8;
        if h > t[0] {
            *t = [h, (hue * 255.0) as u8, kind, (shade.clamp(0.0, 1.0) * 255.0) as u8];
        }
    };
    for i in 0..4200 {
        let (c, a, hue) = (at(r), r.range(0.0, PI), r.f());
        let s = if i < 40 { r.range(0.006, 0.014) } else { 0.0012 + 0.005 * r.f().powi(3) };
        let (ax, k, top) = (Vec2::from_angle(a), r.range(0.6, 1.0), 0.25 + s * r.range(20.0, 34.0));
        let bump = r.range(0.0, TAU);
        m.each(c, Vec2::splat(s * 1.2), |o, t| {
            let q = vec2(o.dot(ax), o.perp_dot(ax) / k) / s;
            let d = q.length() * (1.0 + 0.10 * (q.to_angle() * 3.0 + bump).sin() + 0.06 * (q.to_angle() * 5.0 - bump).sin());
            if d < 1.0 {
                put(t, top * (1.0 - 0.5 * d * d * d), hue, 85, 0.5 + 0.5 * (1.0 - d * d));
            }
        });
    }
    for i in 0..420 {
        // dead leaves: pointed oval, midrib, ribs, one side curled up
        let (c, a, hue) = (at(r), r.range(0.0, TAU), r.f());
        let l = if i < 230 { r.range(0.010, 0.022) } else { r.range(0.004, 0.010) };
        let (ax, w, curl, base, torn) = (Vec2::from_angle(a), r.range(0.32, 0.55), r.range(-0.22, 0.22), r.range(0.42, 0.6), r.range(0.55, 1.4));
        m.each(c, Vec2::splat(l * 1.1), |o, t| {
            let q = vec2(o.dot(ax), o.perp_dot(ax)) / l;
            let lobes = 1.0 + (0.05 + 0.13 * hue) * (q.x * 10.0 + hue * 9.0).sin();
            let half = w * (1.0 - q.x * q.x).max(0.0).powf(0.8) * lobes * (1.0 - 0.35 * q.x);
            if q.y.abs() < half && q.x < torn {
                let rib = st(0.05, 0.0, q.y.abs()).max(0.6 * st(0.8, 1.0, ((q.x + q.y.abs() * 0.8) * 22.0).sin()));
                // limp: the rim droops back to the ground
                let droop = 0.16 * (q.y.abs() / half.max(0.01)).powi(4);
                put(t, base + curl * q.y / w + 0.10 * q.x + 0.03 * rib - droop, hue, 170, 0.55 - 0.3 * rib + 0.4 * (q.y.abs() / half.max(0.01)).powi(3) * hue);
            }
        });
    }
    for _ in 0..70 {
        let (mut p, mut a, l, hue) = (at(r), r.range(0.0, TAU), r.range(0.01, 0.07), r.f());
        let w = r.range(0.0007, 0.0016);
        for _ in 0..8 {
            a += r.gauss() * 0.10;
            let q = p + Vec2::from_angle(a) * l / 8.0;
            let (u, len) = ((q - p) / (l / 8.0), l / 8.0);
            m.each((p + q) * 0.5, Vec2::splat(len * 0.5 + w), |o, t| {
                let d = o.perp_dot(u).abs() / w;
                if d < 1.0 && o.dot(u).abs() < len * 0.55 {
                    put(t, 0.62 + 0.10 * (1.0 - d * d), hue, 255, 1.0 - 0.6 * d);
                }
            });
            p = q;
        }
    }
}

/// 5x7 letter shapes, one byte per column, low bit on top: a-z then 0-9.
#[rustfmt::skip]
const FONT: [[u8; 5]; 36] = [
    [0x20,0x54,0x54,0x54,0x78], [0x7f,0x48,0x44,0x44,0x38], [0x38,0x44,0x44,0x44,0x28], [0x38,0x44,0x44,0x48,0x7f],
    [0x38,0x54,0x54,0x54,0x18], [0x08,0x7e,0x09,0x09,0x02], [0x18,0xa4,0xa4,0xa4,0x7c], [0x7f,0x08,0x04,0x04,0x78],
    [0x44,0x44,0x7d,0x40,0x40], [0x40,0x80,0x84,0x7d,0x00], [0x7f,0x10,0x28,0x44,0x40], [0x41,0x41,0x7f,0x40,0x40],
    [0x7c,0x04,0x78,0x04,0x78], [0x7c,0x08,0x04,0x04,0x78], [0x38,0x44,0x44,0x44,0x38], [0xfc,0x24,0x24,0x24,0x18],
    [0x18,0x24,0x24,0x24,0xfc], [0x44,0x7c,0x48,0x04,0x0c], [0x48,0x54,0x54,0x54,0x24], [0x04,0x3f,0x44,0x44,0x20],
    [0x3c,0x40,0x40,0x20,0x7c], [0x1c,0x20,0x40,0x20,0x1c], [0x3c,0x40,0x30,0x40,0x3c], [0x44,0x28,0x10,0x28,0x44],
    [0x1c,0xa0,0xa0,0xa0,0x7c], [0x44,0x64,0x54,0x4c,0x44],
    [0x3e,0x51,0x49,0x45,0x3e], [0x00,0x42,0x7f,0x40,0x00], [0x42,0x61,0x51,0x49,0x46], [0x21,0x41,0x45,0x4b,0x31],
    [0x18,0x14,0x12,0x7f,0x10], [0x27,0x45,0x45,0x45,0x39], [0x3c,0x4a,0x49,0x49,0x30], [0x01,0x71,0x09,0x05,0x03],
    [0x36,0x49,0x49,0x49,0x36], [0x06,0x49,0x49,0x29,0x1e],
];
const WORDS: &str = "patient was seen at night by the ward nurse and found quiet she does not sleep refuses water asks for the lamp \
no change in the condition door locked at nine heard walking in the corridor bed empty when checked returned before morning \
hands cold pulse slow given 20 drops per dr orders to be moved to ward 9 not to be left alone says it stands behind her";

/// A ward report: form header, ruled boxes, uneven typing with strike-overs, a date stamp, folds.
fn page(m: &mut Marks, r: &mut Rng) {
    // one glyph as strokes between lit dots, so the letters stay round at any size
    let glyph = |m: &mut Marks, ch: usize, c: u8, o: Vec2, s: Vec2, w: f32, k: f32| {
        let i = match c {
            b'a'..=b'z' => c - b'a',
            b'0'..=b'9' => c - b'0' + 26,
            _ => return,
        } as usize;
        let on = |x: i32, y: i32| (0..5).contains(&x) && (0..8).contains(&y) && FONT[i][x as usize] >> y & 1 == 1;
        let p = |x: i32, y: i32| o + vec2(x as f32 * s.x / 5.0, -y as f32 * s.y / 7.0);
        for x in 0..5 {
            for y in 0..8 {
                if !on(x, y) {
                    continue;
                }
                let mut lone = true;
                for (dx, dy) in [(1, 0), (0, 1), (1, 1), (1, -1)] {
                    // diagonals only where no square step already joins the dots
                    if on(x + dx, y + dy) && (dx * dy == 0 || !(on(x + dx, y) || on(x, y + dy))) {
                        m.line(ch, p(x, y), p(x + dx, y + dy), w, 0.0, k);
                        lone = false;
                    }
                }
                if lone {
                    m.spot(ch, p(x, y), w * 1.2, 0.0, k);
                }
            }
        }
    };
    let words: Vec<&str> = WORDS.split_whitespace().collect();
    // printed heading and form
    let mut x = 0.27;
    for c in "greyhollow hospital".bytes() {
        glyph(m, 1, c, vec2(x, 0.945), vec2(0.017, 0.016), 0.0026, 0.95);
        x += 0.0245;
    }
    for (i, s) in ["name", "ward", "age", "date"].iter().enumerate() {
        let (x0, y0) = (0.09 + 0.42 * (i % 2) as f32, 0.885 - 0.032 * (i / 2) as f32);
        for (j, c) in s.bytes().enumerate() {
            glyph(m, 1, c, vec2(x0 + j as f32 * 0.011, y0), vec2(0.007, 0.0085), 0.0012, 0.8);
        }
        m.line(1, vec2(x0 + 0.055, y0 - 0.011), vec2(x0 + 0.38, y0 - 0.011), 0.001, 0.0, 0.7);
    }
    for y in [0.915, 0.822, 0.818, 0.135] {
        m.line(1, vec2(0.075, y), vec2(0.925, y), 0.0013, 0.0, 0.85);
    }
    for x in [0.075, 0.925] {
        m.line(1, vec2(x, 0.135), vec2(x, 0.915), 0.0011, 0.0, 0.7);
    }
    m.line(1, vec2(0.17, 0.135), vec2(0.17, 0.818), 0.001, 0.0, 0.5);
    for i in 0..23 {
        let y = 0.79 - i as f32 * 0.0282;
        m.line(1, vec2(0.075, y - 0.0085), vec2(0.925, y - 0.0085), 0.0009, 0.0, 0.28);
    }
    // typing: 10 characters to the inch on a foolscap sheet
    let pitch = 0.0119;
    let mut w = r.below(words.len());
    for i in 0..23 {
        if i == 8 || i == 17 || (i > 20 && r.chance(0.5)) {
            continue;
        }
        let y = 0.79 - i as f32 * 0.0282;
        let (mut x, end) = (0.185, r.range(0.76, 0.90));
        let heavy = r.range(0.35, 0.90);
        if i % 9 == 0 {
            for c in "10 45".bytes() {
                glyph(m, 0, c, vec2(0.095 + x - 0.185, y), vec2(0.0092, 0.0125), 0.0019, heavy);
                x += pitch;
            }
            x = 0.185;
        }
        while x < end {
            let s = words[w % words.len()];
            w += 1;
            let strike = r.chance(0.03);
            for c in s.bytes() {
                let o = vec2(r.range(-0.0005, 0.0005), r.gauss() * 0.0007 + 0.0011 * unit(hash(c as u32)));
                let k = (heavy * r.range(0.35, 1.2)).min(1.0);
                glyph(m, 0, c, vec2(x, y) + o, vec2(0.0092, 0.0125), 0.0019, k);
                if strike {
                    glyph(m, 0, b'x', vec2(x, y) + o, vec2(0.0092, 0.0125), 0.002, 1.0);
                }
                x += pitch;
            }
            x += pitch;
        }
    }
    for (x0, y0, s) in [(0.16, 0.888, "m harrow"), (0.58, 0.888, "nine"), (0.16, 0.856, "31"), (0.58, 0.856, "4 nov 1961")] {
        for (j, c) in s.bytes().enumerate() {
            glyph(m, 0, c, vec2(x0 + j as f32 * pitch, y0 + r.gauss() * 0.0008), vec2(0.0092, 0.0125), 0.0019, 0.85);
        }
    }
    // signature: one looping pen line
    let mut p = vec2(0.60, 0.09);
    for i in 0..150 {
        let t = i as f32 * 0.21;
        let q = vec2(0.60 + t * 0.0062, 0.09 + (t * 1.9).sin() * 0.011 * (0.5 + 0.5 * (t * 0.43 + 1.0).sin().abs()) + (t * 0.31).sin() * 0.004) + vec2((t * 1.9 + 1.2).cos() * 0.007, 0.0);
        if i > 0 {
            m.line(0, p, q, 0.0016, 0.0, 0.75);
        }
        p = q;
    }
    // stamp: double ring and a date bar, set down crooked
    let (c, a) = (vec2(0.74, 0.27), Vec2::from_angle(0.21));
    let mut ink = Rng::new(5);
    for (d, w) in [(0.075, 0.0035), (0.052, 0.0015)] {
        for i in 0..72 {
            let (u, v) = (Vec2::from_angle(i as f32 * TAU / 72.0) * d, Vec2::from_angle((i + 1) as f32 * TAU / 72.0) * d);
            m.line(2, c + u, c + v, w, 0.0006, ink.range(0.45, 0.9));
        }
    }
    for (j, ch) in "4 nov 1961".bytes().enumerate() {
        glyph(m, 2, ch, c + a.rotate(vec2(-0.047 + j as f32 * 0.0098, 0.006)), vec2(0.0075, 0.0125), 0.0021, 0.8);
    }
    for (x, y) in [(0.0, 0.335), (0.0, 0.668)] {
        m.stroke(3, r, vec2(x, y), 0.0, 1.0, 0.0022, 1.0, 0.0006);
    }
    for _ in 0..16 {
        let (c, a, l) = (at(r), r.range(0.0, TAU), r.range(0.03, 0.22));
        m.stroke(3, r, c, a, l, 0.0016, 0.55, 0.05);
    }
}

// ---- slow fields: most of what a texture does happens over centimetres

const SLOW: usize = 512;
type Slow = [f32; 12];

/// Everything worked out before shading: the drawn marks, and the slow noise fields on a 512 grid.
pub struct Prep {
    marks: Marks,
    slow: Vec<Slow>,
}
/// Prepare texture `t` at `n` texels a side.
pub fn prepare(t: T, n: usize) -> Prep {
    let f = |i: usize| (i as f32 + 0.5) / SLOW as f32;
    Prep { marks: marks(t, n), slow: rows(SLOW, |y| (0..SLOW).map(|x| slow(t, vec2(f(x), f(y)))).collect()) }
}
impl Prep {
    /// Bilinear, wrapping.
    #[inline]
    fn slow(&self, p: Vec2) -> Slow {
        let q = (p - p.floor()) * SLOW as f32 + (SLOW as f32 - 0.5);
        let (x, y) = (q.x as usize, q.y as usize);
        let (fx, fy) = (q.x - x as f32, q.y - y as f32);
        let g = |x: usize, y: usize| &self.slow[(y & (SLOW - 1)) * SLOW + (x & (SLOW - 1))];
        let (a, b, c, d) = (g(x, y), g(x + 1, y), g(x, y + 1), g(x + 1, y + 1));
        std::array::from_fn(|i| lerp(lerp(a[i], b[i], fx), lerp(c[i], d[i], fx), fy))
    }
}

/// The slow fields of each texture, in the order its painter unpacks them. Nothing here may have more than about
/// 130 cells per tile. Fields named with a noun are 0..1, the rest are centred on zero.
fn slow(t: T, p: Vec2) -> Slow {
    let mut o = [0.0; 12];
    let mut put = |v: &[f32]| o[..v.len()].copy_from_slice(v);
    match t {
        T::Flat | T::Signs => {}
        T::Paint => {
            let w = warp(p, 6, 3, 1);
            let dull = fb(p + w * 0.05, sq(6), 4, 9);
            let turn = st(0.52, 0.60, fb(p + w * 0.1, sq(5), 2, 10));
            let wash = st(0.42, 0.68, fb(p, sq(5), 3, 20));
            let touch = fb(p + w * 0.04, (3, 4), 3, 18);
            put(&[w.x, w.y, fb(p, sq(3), 5, 7) - 0.5, dull, turn, fb(p, sq(9), 3, 11) - 0.5, fb(p, sq(5), 3, 12), touch, fb(p + w * 0.08, sq(6), 4, 4), fb(p, sq(5), 3, 13), wash]);
        }
        T::Plaster => {
            let w = warp(p, 7, 3, 31);
            let ring = st(0.42, 0.62, fb(p, sq(7), 2, 45));
            put(&[w.x, w.y, fb(p, sq(3), 5, 32) - 0.5, fb(p + w * 0.02, sq(26), 3, 34) - 0.5, fb(p + w * 0.05, sq(4), 6, 37), fb(p + w * 0.05, sq(4), 5, 41), ring]);
        }
        T::Brick => {
            let w = warp(p, 34, 2, 51) * 0.0045;
            let salt = st(0.52, 0.70, fb(p + w * 2.0, sq(5), 5, 63));
            put(&[w.x, w.y, fb(p, sq(3), 5, 56), fb(p, sq(9), 4, 57), fb(p, sq(6), 3, 62), salt, fb(p, sq(20), 3, 64), fb(p, sq(24), 3, 58)]);
        }
        T::WallTile => {
            let w = warp(p, 60, 2, 77);
            let deep = st(0.40, 0.58, fb(p, sq(9), 3, 76));
            let scum = fb(p + warp(p, 9, 2, 85) * 0.03, (24, 9), 3, 80);
            put(&[w.x, w.y, fb(p, sq(4), 5, 73) - 0.5, deep, scum, fb(p, sq(16), 3, 79) - 0.5, fb(p, sq(38), 2, 82) - 0.5, fb(p, sq(14), 4, 83), fb(p, sq(18), 3, 84)]);
        }
        T::Concrete => {
            let w = warp(p, 8, 3, 101);
            let worn = st(0.45, 0.62, fb(p, sq(5), 4, 106));
            let bloom = st(0.58, 0.78, fb(p + w * 0.08, (9, 4), 4, 112));
            put(&[w.x, w.y, fb(p + w * 0.05, sq(3), 5, 102) - 0.5, fb(p + w * 0.02, sq(22), 3, 103) - 0.5, worn, fb(p + w * 0.08, (5, 3), 5, 111), bloom, vn(p, sq(60), 107)]);
        }
        T::Checker => {
            let w = warp(p, 9, 3, 136);
            let film = fb(p + warp(p, 5, 2, 142) * 0.08, sq(5), 5, 143);
            put(&[w.x, w.y, fb(p, sq(3), 5, 132), fb(p, sq(18), 3, 133) - 0.5, film, fb(p, sq(16), 3, 141), fb(p, sq(11), 3, 139) - 0.5]);
        }
        T::Lino => {
            let w = warp(p, 7, 3, 151);
            let ring = st(0.40, 0.65, fb(p, sq(9), 2, 164));
            put(&[w.x, w.y, fb(p + w * 0.05, sq(3), 5, 152), fb(p, sq(24), 3, 153) - 0.5, fb(p + w * 0.1, sq(6), 3, 158), fb(p + w * 0.03, sq(5), 4, 162), ring, fb(p, sq(7), 3, 157) - 0.5]);
        }
        T::Mosaic => {
            let w = warp(p, 12, 2, 171);
            put(&[w.x, w.y, fb(p, sq(4), 5, 173), fb(p, sq(13), 2, 176), fb(p, sq(9), 4, 177), fb(p, sq(28), 3, 178)]);
        }
        T::Wood => {
            let w = warp(p, 4, 2, 191);
            let field = vn(p + w * 0.05, (3, 1), 194) * 52.0 + fb(p + w * 0.02, (11, 2), 3, 195) * 26.0;
            let worn = st(0.46, 0.66, fb(p + w * 0.06, sq(5), 5, 200));
            put(&[w.x, w.y, fb(p + w * 0.05, (5, 3), 4, 192) - 0.5, fb(p, (22, 6), 3, 193) - 0.5, field, worn, fb(p, sq(4), 3, 201), fb(p + w * 0.08, (7, 3), 5, 204), fb(p, (9, 5), 2, 205) - 0.5]);
        }
        T::Dirt => {
            let w = warp(p, 9, 3, 211);
            put(&[w.x, w.y, fb(p, sq(4), 5, 212) - 0.5, fb(p + w * 0.03, sq(20), 3, 213) - 0.5, fb(p + w * 0.06, sq(7), 4, 216)]);
        }
        T::Rust => {
            let w = warp(p, 11, 3, 231);
            let q = p + w * 0.035;
            let powder = st(0.54, 0.72, fb(q, sq(6), 4, 240));
            put(&[w.x, w.y, fb(p, sq(4), 5, 232) - 0.5, fb(q, sq(9), 4, 235), fb(q + w * 0.02, sq(17), 3, 236), powder, st(0.40, 0.60, fb(p, sq(13), 3, 239))]);
        }
        T::Enamel => {
            let w = warp(p, 6, 3, 251);
            put(&[w.x, w.y, fb(p, sq(4), 5, 252) - 0.5, fb(p + w * 0.05, sq(14), 4, 253) - 0.5, fb(p + w * 0.1, sq(6), 3, 258), fb(p, sq(9), 2, 260) - 0.5]);
        }
        T::Steel => {
            let w = warp(p, 5, 3, 271);
            put(&[w.y, fb(p + w * 0.06, sq(4), 5, 272), fb(p + w * 0.05, sq(16), 4, 273), fb(p, sq(6), 2, 279) - 0.5]);
        }
        T::Cloth => {
            let w = warp(p, 4, 2, 291);
            let f = |n: (i32, i32), s: u32| fb(p + w * 0.06, n, 2, s);
            let yellow = st(0.42, 0.72, fb(p + w * 0.08, sq(4), 5, 298));
            put(&[w.x, w.y, fb(p, sq(3), 4, 294) - 0.5, fb(p + w * 0.05, sq(28), 3, 295) - 0.5, f(sq(7), 296), f((5, 14), 297), f(sq(13), 299), yellow]);
        }
        T::Ticking => {
            let w = warp(p, 5, 3, 311);
            let (d, r) = (|s: u32| fb(p + w * 0.06, sq(3), 5, s), |s: u32| st(0.40, 0.62, fb(p, sq(8), 2, s)));
            put(&[w.x, w.y, fb(p, sq(3), 5, 312), fb(p, sq(34), 2, 313) - 0.5, fb(p + w * 0.05, sq(6), 3, 315) - 0.5, d(316), d(317), r(321), r(322)]);
        }
        T::Leather => {
            let w = warp(p, 8, 3, 331);
            let q = p + w * 0.02 + warp(p, 60, 2, 332) * 0.006;
            let crease = st(0.72, 0.95, ridge2((p + w * 0.06) * 6.0, 6, 3, 337));
            let dry = st(0.50, 0.64, fb(p + w * 0.05, sq(5), 4, 338));
            put(&[w.x, w.y, q.x - p.x, q.y - p.y, fb(p, sq(3), 4, 333) - 0.5, fb(p, sq(18), 3, 334) - 0.5, st(0.35, 0.62, fb(p, sq(6), 3, 336)), crease, dry, fb(p, sq(7), 2, 340) - 0.5]);
        }
        T::Paper => {
            let w = warp(p, 40, 2, 355);
            put(&[w.x, w.y, fb(p, sq(3), 5, 351) - 0.5, fb(p, sq(28), 3, 352) - 0.5, fb(p, sq(5), 4, 354) - 0.5, fb(p, sq(4), 3, 357) - 0.5]);
        }
    }
    o
}

/// Synthesis: uv in 0..1, must tile. `prep` comes from `prepare(t, n)`.
pub fn texel(t: T, prep: &Prep, p: Vec2) -> Px {
    // the sheet of paper is laid out with y up, like a page; everything else hangs from v = 0 downwards
    let p = if t == T::Paper { vec2(p.x, 1.0 - p.y) } else { p };
    let (k, s) = (prep.marks.at(p), prep.slow(p));
    match t {
        T::Flat | T::Signs => Px { c: Vec3::ONE, r: 0.6, h: 0.5 },
        T::Paint => paint(p, k, s),
        T::Plaster => plaster(p, k, s),
        T::Brick => brick(p, k, s),
        T::WallTile => wall_tile(p, k, s),
        T::Concrete => concrete(p, k, s),
        T::Checker => checker(p, k, s),
        T::Lino => lino(p, k, s),
        T::Mosaic => mosaic(p, s),
        T::Wood => wood(p, k, s),
        T::Dirt => dirt(p, k, s),
        T::Rust => rust(p, k, s),
        T::Enamel => enamel(p, k, s),
        T::Steel => steel(p, k, s),
        T::Cloth => cloth(p, k, s),
        T::Ticking => ticking(p, k, s),
        T::Leather => leather(p, k, s),
        T::Paper => paper(p, k, s),
    }
}

/// Brushed institutional gloss, many coats: brush drag, runs, blisters, alligatoring in patches. 2 m.
fn paint(p: Vec2, k: [f32; 4], [wx, wy, blot, dull, turn, und, yellow, touch, area, bl, wash, _]: Slow) -> Px {
    let w = vec2(wx, wy);
    // brush drag, laid off mostly upright with crossed patches, heavier here and there
    let q = p + w * 0.02;
    let brush = match turn {
        0.0 => fb(q, (380, 9), 2, 5),
        1.0 => fb(q, (11, 350), 2, 6),
        t => lerp(fb(q, (380, 9), 2, 5), fb(q, (11, 350), 2, 6), t),
    } - 0.5;
    let drag = 0.35 + 1.2 * st(0.35, 0.65, dull);
    let fine = vn(p, sq(700), 8) - 0.5;
    let mut h = 0.50 + 0.19 * und + 0.046 * drag * brush + 0.012 * fine + 0.16 * k[2];
    let mut c = vec3(0.86, 0.855, 0.84) * (1.0 + 0.18 * blot + 0.05 * drag * brush + 0.05 * fine);
    let mut r = 0.25 + 0.10 * brush + 0.42 * st(0.40, 0.66, dull);
    // yellowed, greasy areas; an old touch-up in flatter paint
    c *= Vec3::ONE.lerp(vec3(0.94, 0.87, 0.73), 0.8 * st(0.46, 0.70, yellow));
    let patch = st(0.605, 0.615, touch + 0.02 * brush);
    c *= Vec3::ONE.lerp(vec3(1.05, 1.03, 0.99), patch);
    r += 0.16 * patch;
    h += 0.02 * patch;
    // alligatoring: big old scales, broken up small only where the patch is worst
    let a = st(0.535, 0.68, area);
    let mut crack = 0.0f32;
    if a > 0.0 {
        let q = p + w * 0.03 + warp(p, 60, 2, 21) * 0.008;
        let (g1, c1) = craze(q, (24, 31), 0.020, 0.56, 22);
        crack = g1 * st(0.0, 0.4, a);
        // scales cup: their edges lift
        h += 0.055 * a * st(0.16, 0.01, c1.edge) * rnd(c1.id, 1);
        if a > 0.35 {
            let (g2, c2) = craze(q, (82, 66), 0.042, 0.50, 23);
            crack = crack.max(0.65 * g2 * st(0.35, 0.8, a));
            h += 0.030 * a * st(0.15, 0.0, c2.edge) * rnd(c2.id, 1);
        }
    }
    // blisters, some burst
    let bl = st(0.60, 0.70, bl);
    if bl > 0.0 {
        let b = cells(p + w * 0.02, sq(58), 1.0, 14);
        let size = 0.06 + rnd(b.id, 1).powi(3) * 0.42;
        let out = b.d * (0.85 + 0.6 * fb(p, sq(90), 2, 19));
        let dome = bl * st(size, size * 0.30, out);
        let burst = if rnd(b.id, 2) < 0.25 { st(size * 0.66, size * 0.52, out) * dome } else { 0.0 };
        h += 0.09 * dome - 0.15 * burst;
        crack = crack.max(0.45 * burst);
    }
    crack = crack.max(k[3]);
    // rubber scuffs break up on the brush ridges, scratches cut to the undercoat
    if k[0] > 0.0 {
        let scuff = k[0] * st(0.30, 0.62, fb(p, (60, 220), 2, 15));
        c = c.lerp(Vec3::splat(0.10), 0.75 * scuff);
        r += 0.18 * scuff;
    }
    c = c.lerp(Vec3::splat(0.90), 0.55 * k[1]);
    // thin dirt washed down the wall, starting and stopping anywhere
    if wash > 0.0 {
        let run = wash * st(0.52, 0.80, fb(p + w * vec2(0.03, 0.3), (52, 3), 3, 16));
        c *= Vec3::ONE.lerp(vec3(0.62, 0.55, 0.42), 0.6 * run);
        r += 0.14 * run;
    }
    c *= Vec3::ONE.lerp(vec3(0.22, 0.18, 0.14), 0.92 * crack);
    r += 0.25 * crack + 0.12 * k[1] - 0.05 * k[2];
    Px { c, r, h: h - 0.11 * crack - 0.02 * k[1] - 0.18 * k[3] * k[3] }
}

/// Old lime plaster: trowelled white skin, fallen away in places to the sandy brown coat. 2 m.
fn plaster(p: Vec2, k: [f32; 4], [wx, wy, big, mid, lost, d, ring, ..]: Slow) -> Px {
    let w = vec2(wx, wy);
    let grain = fb(p, sq(300), 2, 33) - 0.5;
    // trowel sweeps, long and bent
    let arc = vn(p + w * 0.22, (13, 170), 36) - 0.5;
    let mut c = vec3(0.64, 0.60, 0.53) * (1.0 + 0.36 * big + 0.26 * mid + 0.16 * grain + 0.06 * arc);
    let mut h = 0.62 + 0.24 * big + 0.08 * mid + 0.022 * grain + 0.022 * arc;
    let mut r = 0.86 + 0.14 * mid;
    // fallen skin breaks along straight little facets; a ghost of loose skin round each hole
    let mut lost = lost + 0.05 * mid;
    if (lost - 0.628).abs() < 0.03 {
        lost += 0.020 * (rnd(cells(p + w * 0.03, sq(190), 1.0, 44).id, 1) - 0.5) + 0.03 * grain;
    }
    let gone = st(0.622, 0.634, lost);
    if gone > 0.0 {
        // brown coat: coarse sand
        let sand = cells(p, sq(420), 1.0, 38);
        let coarse = fb(p, sq(80), 3, 39) - 0.5;
        let under = vec3(0.42, 0.345, 0.26) * (1.0 + 0.6 * coarse + 0.45 * (rnd(sand.id, 1) - 0.5) + 0.4 * big + 0.3 * mid);
        c = c.lerp(under, gone);
        h = lerp(h, h - 0.12 + 0.08 * coarse + 0.014 * st(0.6, 0.1, sand.d), gone);
        r = lerp(r, 0.97, gone);
    }
    c *= 1.0 + 0.08 * st(0.58, 0.622, lost) * (1.0 - gone);
    // damp: darker inside, a brown tide line that comes and goes along the edge
    let damp = st(0.48, 0.70, d);
    let tide = 0.7 * st(0.030, 0.0, (d - 0.565).abs()) * ring;
    c *= Vec3::ONE.lerp(vec3(0.74, 0.64, 0.50), 0.75 * damp);
    c *= Vec3::ONE.lerp(vec3(0.60, 0.43, 0.27), 0.65 * tide);
    // cracks, gouges, old filler, blown pits
    c = c.lerp(vec3(0.74, 0.72, 0.68), 0.6 * k[2] * (1.0 - gone));
    c *= (1.0 - 0.75 * k[0]) * (1.0 - 0.45 * k[3]) * (1.0 - 0.2 * k[1]);
    Px { c, r, h: h - 0.07 * k[0] - 0.05 * k[3] - 0.025 * k[1] }
}

/// Sooty red stocks in running bond, 9 bricks by 26 courses. 2 m.
fn brick(p: Vec2, k: [f32; 4], [wx, wy, soot, big, age, salt, blown, plum, ..]: Slow) -> Px {
    const N: Vec2 = vec2(9.0, 26.0);
    let q = (p + vec2(wx, wy)) * N;
    let row = q.y.floor();
    let x = q.x + 0.5 * (row as i32 & 1) as f32;
    let id = hash3((x.floor() as i32).rem_euclid(9), (row as i32).rem_euclid(26), 3, 52);
    let g = |i| rnd(id, i) - 0.5;
    // millimetres from the brick centre; each one a little off size, shifted and turned
    let l = (vec2(x - x.floor(), q.y - row) - 0.5) * vec2(222.0, 77.0) + vec2(g(1) * 5.0, g(2) * 4.0);
    let l = l + vec2(-l.y, l.x) * g(3) * 0.035;
    let b = vec2(106.0 + g(4) * 4.0, 32.5 + g(5) * 2.5);
    let (rough, fine) = (fb(p, sq(70), 3, 53) - 0.5, fb(p, sq(330), 2, 54) - 0.5);
    let e = l.abs() - b + 7.0;
    let dist = e.max(Vec2::ZERO).length() + e.x.max(e.y).min(0.0) - 7.0 + 3.0 * rough;
    let face = st(1.6, -1.6, dist);
    // brick colours: orange-red, red, plum, burnt header
    let u = rnd(id, 7);
    let base = if u < 0.40 { vec3(0.255, 0.098, 0.058) } else if u < 0.62 { vec3(0.295, 0.140, 0.080) } else if u < 0.92 { vec3(0.175, 0.074, 0.056) } else { vec3(0.095, 0.064, 0.058) };
    let mut c = base * (0.80 + 0.4 * rnd(id, 8)) * (1.0 + 0.9 * rough + 0.40 * fine);
    c = c.lerp(vec3(0.10, 0.058, 0.048), 0.7 * st(0.52, 0.70, plum) * rnd(id, 9));
    let drag = vn(p, (22, 420), 60) - 0.5;
    let mut h = 0.64 + 0.10 * g(10) + l.dot(vec2(g(11), g(12))) * 0.0016 + 0.16 * rough + 0.05 * fine + 0.02 * drag;
    h -= 0.12 * st(-9.0, 0.0, dist).powi(2);
    // spalled arrises and frost-blown faces show paler, coarser clay set back from the skin
    let spall = st(0.625, 0.675, blown + 0.12 * st(-22.0, 0.0, dist) + 0.09 * (rnd(id, 6) - 0.6) + 0.12 * rough);
    c = c.lerp(base * vec3(1.25, 1.35, 1.4) * (0.9 + 1.3 * rough + 0.7 * fine), 0.9 * spall);
    h -= spall * (0.10 - 0.12 * rough);
    // the odd stone or air hole
    c *= 1.0 - 0.45 * k[0];
    h -= 0.08 * k[0];
    // lime mortar: weathered back, lost in places, smeared over the brick in others
    let mor = if dist > -26.0 { fb(p, sq(60), 3, 61) - 0.5 } else { 0.0 };
    let mc = vec3(0.36, 0.325, 0.27) * (0.78 + 0.7 * mor + 0.6 * fine) * (1.0 - 0.45 * st(0.5, 0.65, age));
    let mh = 0.42 + 0.20 * mor + 0.08 * fine - 0.24 * st(0.54, 0.68, age) + 0.16 * st(0.46, 0.34, age);
    let smear = st(0.44, 0.32, age) * st(0.0, 0.07, rough) * st(-16.0, -2.0, dist) * 0.8;
    c = mc.lerp(c, face * (1.0 - smear));
    h = lerp(mh, h, face);
    // salts creeping out of the joints, soot over everything, green in the damp
    let salt = salt * st(-26.0, -2.0, dist + 26.0 * rough) * st(-0.12, 0.12, fine);
    c = c.lerp(vec3(0.60, 0.585, 0.55), 0.5 * salt);
    c *= Vec3::ONE.lerp(vec3(0.20, 0.19, 0.19), 0.90 * st(0.36, 0.66, soot + 0.3 * rough));
    c = c.lerp(vec3(0.045, 0.055, 0.028), 0.5 * st(0.56, 0.72, big) * st(-0.1, 0.1, rough + mor));
    let burnt = if u > 0.92 { 0.14 * face * (1.0 - spall) } else { 0.0 };
    Px { c: c.max(Vec3::splat(0.02)), r: 0.88 + 0.16 * rough - burnt + 0.06 * salt, h }
}

/// Glazed ceramic, 7 to the metre: crazing, chips, dished faces set a hair out of true. 1 m.
fn wall_tile(p: Vec2, k: [f32; 4], [wx, wy, blot, deep, scum, jag, und, soil, gone, ..]: Slow) -> Px {
    let q = p * 7.0;
    let i = q.floor();
    let id = hash3((i.x as i32).rem_euclid(7), (i.y as i32).rem_euclid(7), 5, 71);
    let g = |n| rnd(id, n) - 0.5;
    let l = (q - i - 0.5) * 142.9 + vec2(g(1), g(2)) * 1.1; // mm
    let e = l.abs() - 70.2 + 3.0;
    let dist = e.max(Vec2::ZERO).length() + e.x.max(e.y).min(0.0) - 3.0;
    let fine = fb(p, sq(260), 2, 74) - 0.5;
    // shell-shaped chips where an edge took a knock, biscuit showing
    let rough = if k[2] > 0.0 { fb(p, sq(90), 3, 72) } else { 0.5 };
    let chip = st(0.10, 0.22, k[2] * (0.6 + 0.8 * rough));
    let glaze = st(0.6, -0.5, dist) * (1.0 - chip);
    let mut c = vec3(0.84, 0.84, 0.81) * (1.0 + 0.10 * g(3)) * (1.0 + 0.08 * blot);
    if rnd(id, 4) < 0.07 {
        c *= vec3(0.95, 0.90, 0.80); // a replacement from another batch
    }
    // crazing: hairlines under the glaze, stained where water got in
    let deep = deep * st(0.35, 0.9, rnd(id, 5));
    let mut net = 0.0;
    if deep > 0.0 {
        let u = p + vec2(wx, wy) * 0.006;
        net = deep * craze(u, (58, 58), 0.050, 0.60, 78 + (id & 3)).0;
    }
    // a few split right across
    let split = if rnd(id, 6) < 0.09 { st(0.7, 0.2, (l.dot(Vec2::from_angle(rnd(id, 7) * PI)) + 12.0 * g(8) + 26.0 * jag).abs()) } else { 0.0 };
    c *= Vec3::ONE.lerp(vec3(0.55, 0.45, 0.33), 0.8 * net);
    c *= 1.0 - 0.8 * split;
    // scum: thin film on the lower half of each tile, runs down the wall
    let scum = st(0.42, 0.72, scum + 0.12 * blot + 0.0009 * l.y);
    let run = if k[0] > 0.0 { k[0] * st(0.25, 0.6, fb(p, (130, 14), 2, 81)) } else { 0.0 };
    c *= Vec3::ONE.lerp(vec3(0.72, 0.65, 0.52), 0.45 * scum);
    c *= Vec3::ONE.lerp(vec3(0.45, 0.33, 0.20), 0.65 * run);
    let mut r = 0.09 + 0.05 * rnd(id, 9) + 0.42 * scum * (1.0 + 0.8 * fine) + 0.35 * run + 0.25 * net + 0.2 * k[1] + 0.10 * st(-5.0, 0.0, dist);
    // cushion edge, dished face, set by hand
    let dish = l.dot(l) / 4900.0;
    let mut h = 0.70 + l.dot(vec2(g(10), g(11))) * 0.0038 + 0.05 * g(12) - 0.030 * dish * g(13) + 0.05 * und - 0.20 * st(-3.2, 0.4, dist).powi(2) - 0.05 * split - 0.012 * net;
    c = c.lerp(vec3(0.56, 0.49, 0.39) * (0.6 + 0.8 * rough), chip);
    r = lerp(r, 0.9, chip);
    h -= chip * (0.05 + 0.16 * k[2]) * (0.7 + 0.6 * rough);
    let grout = vec3(0.17, 0.15, 0.12) * (0.55 + 0.9 * soil) * (0.8 + 0.5 * fine);
    let k = glaze.max(chip);
    Px { c: grout.lerp(c, k), r: lerp(0.93, r, k), h: lerp(0.40 + 0.06 * fine - 0.25 * st(0.58, 0.64, gone), h, k) }
}

/// Board-marked concrete, sixteen boards high. 2.5 m.
fn concrete(p: Vec2, k: [f32; 4], [wx, wy, big, mid, worn, d, bloom, paste, ..]: Slow) -> Px {
    let w = vec2(wx, wy);
    let y = (p.y + w.y * 0.002) * 16.0;
    let i = y.floor();
    let id = hash(0x5eed ^ (i as i32).rem_euclid(16) as u32);
    let f = y - i;
    let fine = fb(p, sq(170), 3, 104) - 0.5;
    // grain printed by the boards, butt joints, fins of paste squeezed between
    let grain = fb(p + vec2(rnd(id, 1), 0.0) + w * 0.012, (6, 190), 2, 105 + (id & 7)) - 0.5;
    let joint = p.x + rnd(id, 2);
    let joint = joint - joint.floor();
    let fin = st(0.045, 0.0, f.min(1.0 - f)).max(st(0.0018, 0.0, joint.min(1.0 - joint)));
    let mut c = vec3(0.335, 0.325, 0.295) * (1.0 + 0.14 * (rnd(id, 3) - 0.5)) * (1.0 + 0.55 * big + 0.55 * mid + 0.34 * fine + 0.30 * grain * (1.0 - worn));
    let mut h = 0.60 + 0.08 * (rnd(id, 4) - 0.5) + 0.10 * grain * (1.0 - 0.8 * worn) + 0.09 * big + 0.09 * mid + 0.05 * fine;
    h += fin * 0.10 * (paste - 0.35) * (1.0 - worn);
    c *= 1.0 - 0.22 * fin;
    // sand and small aggregate where the skin has worn off
    let show = worn * st(0.0, 0.14, mid + 0.4 * fine);
    if show > 0.0 {
        let ag = cells(p + w * 0.01, sq(190), 1.0, 108);
        let size = 0.18 + 0.32 * rnd(ag.id, 3);
        let stone = show * st(size, size * 0.6, ag.d);
        c = c.lerp(vec3(0.30, 0.25, 0.19).lerp(vec3(0.15, 0.15, 0.16), rnd(ag.id, 1)) * (0.7 + 0.7 * rnd(ag.id, 2)), 0.55 * stone);
        h += 0.030 * stone - 0.035 * show;
    }
    // bug holes; damp, lime bloom, rusty runs, spatter
    c *= 1.0 - 0.55 * k[3];
    h -= 0.16 * k[3];
    let damp = st(0.48, 0.66, d + 0.10 * mid);
    c *= Vec3::ONE.lerp(vec3(0.50, 0.48, 0.45), damp);
    c = c.lerp(vec3(0.55, 0.54, 0.50), 0.4 * bloom * st(-0.2, 0.15, fine + mid));
    if k[0] > 0.0 {
        let run = k[0] * st(0.25, 0.65, fb(p, (110, 9), 3, 113));
        c *= Vec3::ONE.lerp(vec3(0.55, 0.36, 0.20), 0.8 * run);
    }
    c = c.lerp(Vec3::splat(0.58), 0.6 * k[2]);
    c *= 1.0 - 0.75 * k[1];
    Px { c, r: 0.86 + 0.25 * mid - 0.32 * damp - 0.12 * k[2], h: h - 0.12 * k[1] + 0.02 * k[2] }
}

/// Shared floor wear: heel marks, scratches, dents. `pale` is what a scratch lays bare.
fn tread(px: &mut Px, p: Vec2, k: [f32; 4], worn: f32, pale: f32) {
    if k[0] > 0.0 {
        let scuff = k[0] * st(0.32, 0.6, fb(p, sq(170), 2, 121));
        px.c = px.c.lerp(Vec3::splat(0.035), 0.8 * scuff);
        px.r += 0.1 * scuff;
    }
    px.c = px.c.lerp(Vec3::splat(pale), 0.55 * k[1]);
    px.c *= 1.0 - 0.45 * k[2];
    px.r += 0.22 * k[1] * (0.4 + worn);
    px.h -= 0.05 * k[1] + 0.13 * k[2];
}

/// Near-black and cream lino squares, 300 mm, laid by hand on black mastic. 1.2 m.
fn checker(p: Vec2, k: [f32; 4], [wx, wy, big, mid, film, weak, und, ..]: Slow) -> Px {
    let q = p * 4.0;
    let i = q.floor();
    let (ix, iy) = ((i.x as i32).rem_euclid(4), (i.y as i32).rem_euclid(4));
    let id = hash3(ix, iy, 9, 131);
    let g = |n| rnd(id, n) - 0.5;
    let black = (ix + iy) & 1 == 0;
    let l = (q - i - 0.5) * 300.0 + vec2(g(1), g(2)) * 1.0; // mm
    let l = l + vec2(-l.y, l.x) * g(3) * 0.005;
    let fine = fb(p, sq(300), 2, 134) - 0.5;
    let e = l.abs() - 149.3;
    let dist = e.x.max(e.y) + 0.8 * mid;
    // brittle edges break off in straight-sided crumbs, corners go first
    let corner = (150.0 - l.abs()).element_sum();
    let mut weak = weak - 0.05 + 0.21 * st(-15.0, 0.0, dist) + 0.09 * st(50.0, 0.0, corner);
    if (weak - 0.80).abs() < 0.06 {
        weak += 0.08 * (rnd(cells(p, sq(130), 1.0, 135).id, 1) - 0.5);
    }
    let bite = st(0.800, 0.815, weak);
    // one in five has lost or cracked a corner
    let s = vec2(if g(5) > 0.0 { 1.0 } else { -1.0 }, if g(6) > 0.0 { 1.0 } else { -1.0 });
    let snap = if rnd(id, 4) < 0.22 { 300.0 - l.dot(s) - 35.0 - 90.0 * rnd(id, 7) + 16.0 * mid + l.perp_dot(s) * 0.12 } else { 99.0 };
    let crack = st(0.9, 0.2, snap.abs());
    let off = if rnd(id, 17) < 0.4 { st(0.3, -0.3, snap) } else { 0.0 };
    let there = st(0.4, -0.3, dist) * (1.0 - bite.max(crack).max(off));
    // marbling: drawn-out flakes, one way in black tiles, the other in cream
    let v = p + vec2(wx, wy) * 0.07 + vec2(rnd(id, 8), rnd(id, 9));
    let (vein, fleck) = if black { (fb(v, (44, 11), 4, 137), fb(v, (120, 30), 2, 144)) } else { (fb(v, (11, 44), 4, 138), fb(v, (30, 120), 2, 145)) };
    let worn = st(0.38, 0.66, big + 0.3 * mid);
    let mut c = if black {
        vec3(0.036, 0.035, 0.034).lerp(vec3(0.115, 0.108, 0.098), 0.75 * st(0.54, 0.68, vein) + 0.5 * st(0.68, 0.78, fleck)) * (1.0 + 0.3 * g(10))
    } else {
        vec3(0.52, 0.455, 0.335).lerp(vec3(0.33, 0.255, 0.17), 0.65 * st(0.53, 0.68, vein) + 0.45 * st(0.67, 0.77, fleck)) * (1.0 + 0.16 * g(10))
    };
    c = c.lerp(if black { vec3(0.090, 0.085, 0.076) } else { vec3(0.40, 0.35, 0.265) }, 0.6 * worn);
    c *= 1.0 + 0.30 * fine + 0.45 * mid;
    // ground-in film, heaviest on the pale ones
    c *= Vec3::ONE.lerp(vec3(0.52, 0.45, 0.35), 0.85 * st(0.44, 0.74, film));
    // corners curling as the mastic dries
    let curl = if rnd(id, 11) < 0.5 { st(110.0, 0.0, corner) * rnd(id, 12) } else { 0.0 };
    let mut px = Px {
        c,
        r: 0.22 + 0.32 * worn + 0.16 * mid + 0.07 * g(13) + 0.05 * fine,
        h: 0.60 + 0.05 * g(14) + l.dot(vec2(g(15), g(16))) * 0.0006 + 0.14 * curl + 0.12 * und + 0.010 * fine - 0.03 * st(-2.5, 0.0, dist),
    };
    tread(&mut px, p, k, worn, if black { 0.20 } else { 0.62 });
    // trodden dirt gathers along the joints
    px.c *= Vec3::ONE.lerp(vec3(0.42, 0.34, 0.25), 0.7 * st(-13.0, 0.0, dist + 16.0 * mid));
    let bed = vec3(0.058, 0.046, 0.034) * (1.0 + 0.9 * mid + 1.2 * fine);
    Px { c: bed.lerp(px.c, there), r: lerp(0.85, px.r, there), h: lerp(0.44 + 0.16 * mid + 0.05 * fine, px.h, there) }
}

/// Marbled sheet lino, one 2 m width with its seam on the tile edge.
fn lino(p: Vec2, k: [f32; 4], [wx, wy, big, mid, brittle, d, ring, und, ..]: Slow) -> Px {
    let w = vec2(wx, wy);
    let fine = fb(p, sq(400), 2, 154) - 0.5;
    // calendered streaks along V: two colours of flake drawn out by the rollers
    let q = p + w * vec2(0.03, 0.10);
    let s1 = fb(q, (56, 13), 4, 155);
    let s2 = fb(q, (90, 24), 3, 156);
    let mut c = Vec3::splat(0.76) * (1.0 - 0.27 * st(0.46, 0.76, s1)) * (1.0 + 0.20 * st(0.50, 0.78, s2));
    c = c.lerp(vec3(0.80, 0.74, 0.62), 0.35 * st(0.56, 0.72, s2));
    let worn = st(0.42, 0.66, big + 0.25 * mid);
    c = c.lerp(vec3(0.66, 0.62, 0.54), 0.5 * worn) * (1.0 + 0.14 * fine + 0.26 * mid);
    let mut px = Px { c, r: 0.19 + 0.34 * worn + 0.20 * mid + 0.05 * fine, h: 0.55 + 0.42 * und + 0.09 * mid + 0.014 * fine };
    tread(&mut px, p, k, worn, 0.86);
    // brittle: fine cracks where the boards move; the seam frayed down to the hessian
    let a = st(0.565, 0.70, brittle);
    let mut gap = if a > 0.0 { a * craze(p + w * 0.06 + warp(p, 60, 2, 165) * 0.006, (34, 21), 0.018, 0.54, 159).0 } else { 0.0 };
    let x = p.x.min(1.0 - p.x) * 2000.0; // mm from the seam
    if x < 40.0 {
        let x = x + 1.6 * (vn(p, (4, 40), 160) - 0.5);
        gap = gap.max(st(1.4, 0.5, x));
        // torn along the edge in straight little rips, never far in
        let tear = fb(p, (30, 34), 4, 163) + 0.24 * st(26.0, 0.0, x) + 0.05 * (rnd(cells(p, sq(230), 1.0, 166).id, 1) - 0.5);
        let bare = st(0.735, 0.745, tear);
        let knit = 0.5 + 0.5 * ((p.x * TAU * 640.0).sin() * (p.y * TAU * 640.0).sin());
        px.c = px.c.lerp(vec3(0.27, 0.20, 0.125) * (0.55 + 0.6 * knit), bare);
        px.r = lerp(px.r, 0.93, bare);
        px.h += -0.20 * bare + 0.05 * bare * knit + 0.10 * st(14.0, 2.0, x) * vn(p, (4, 9), 161);
    }
    px.c *= Vec3::ONE.lerp(vec3(0.20, 0.16, 0.12), 0.9 * gap);
    // old spills: dulled inside, a broken dark edge
    let ring = ring * st(0.016, 0.0, (d - 0.63).abs());
    let spill = st(0.61, 0.66, d);
    px.c *= Vec3::ONE.lerp(vec3(0.62, 0.50, 0.35), 0.40 * ring + 0.22 * spill);
    px.r += 0.18 * spill + 0.25 * gap;
    px.h -= 0.22 * gap;
    px
}

/// 25 mm unglazed white hexagons, 40 by 46 rows, in blackened cement. 1 m.
fn mosaic(p: Vec2, [wx, wy, big, loose, soak, dirt, ..]: Slow) -> Px {
    let q = p * vec2(40.0, 46.0) + vec2(wx, wy) * 0.10;
    // nearest of the staggered row centres
    let (mut best, mut l, mut cell) = (9.0f32, Vec2::ZERO, (0, 0));
    let ry = q.y.floor();
    for dy in -1..=1 {
        let y = ry + dy as f32;
        let off = 0.5 * (y as i32).rem_euclid(2) as f32;
        let x = (q.x - off).floor();
        let o = vec2(q.x - off - x - 0.5, (q.y - y - 0.5) * 0.866);
        if o.length_squared() < best {
            (best, l, cell) = (o.length_squared(), o, ((x as i32).rem_euclid(40), (y as i32).rem_euclid(46)));
        }
    }
    let id = hash3(cell.0, cell.1, 11, 172);
    let g = |n| rnd(id, n) - 0.5;
    let mid = fb(p, sq(60), 3, 174) - 0.5;
    let fine = fb(p, sq(330), 2, 175) - 0.5;
    let l = (l + vec2(g(1), g(2)) * 0.035) * 25.0; // mm
    let l = l + vec2(-l.y, l.x) * g(3) * 0.09;
    let a = l.abs();
    let dist = a.x.max(a.x * 0.5 + a.y * 0.866) - 11.35 + 1.6 * st(0.12, 0.30, mid) + 0.5 * fine;
    // lost in clusters, a few singles
    let missing = rnd(id, 4) < 0.012 + 0.9 * st(0.79, 0.83, loose);
    let cut = if rnd(id, 5) < 0.05 { st(0.7, 0.2, (l.dot(Vec2::from_angle(rnd(id, 6) * TAU)) + 3.0 * g(7) + 4.0 * mid).abs()) } else { 0.0 };
    let body = if missing { 0.0 } else { st(0.5, -0.4, dist) * (1.0 - cut) };
    let worn = st(0.42, 0.62, big);
    let mut c = vec3(0.80, 0.79, 0.74) * (1.0 + 0.24 * g(8)) * (1.0 + 0.16 * mid + 0.10 * fine);
    if rnd(id, 9) < 0.07 {
        c *= vec3(0.80, 0.70, 0.54);
    }
    // soaked-in dirt: whole pieces go grey, edges first
    c *= Vec3::ONE.lerp(vec3(0.44, 0.39, 0.31), (0.75 * st(0.42, 0.74, soak) + 0.30 * rnd(id, 10) * worn + 0.35 * st(-3.5, 0.0, dist)).min(1.0));
    let (bed, low) = if missing {
        (vec3(0.23, 0.21, 0.18) * (1.0 + 0.9 * mid) * (0.75 + 0.4 * dirt), 0.22 + 0.14 * mid + 0.05 * fine)
    } else {
        (vec3(0.105, 0.092, 0.074) * (0.5 + 1.1 * dirt) * (1.0 + 0.4 * fine), 0.44 + 0.16 * (dirt - 0.5))
    };
    let r = 0.30 + 0.22 * worn + 0.14 * g(11) + 0.2 * mid;
    let h = 0.66 + 0.10 * g(12) + l.dot(vec2(g(13), g(14))) * 0.016 - 0.12 * st(-2.0, 0.4, dist) + 0.04 * mid;
    Px { c: bed.lerp(c, body), r: lerp(0.88, r, body), h: lerp(low, h, body) }
}

/// Varnished flat-sawn timber, grain along V. About 1.4 m.
fn wood(p: Vec2, k: [f32; 4], [wx, wy, big, mid, field, worn, bead, wet, und, ..]: Slow) -> Px {
    // growth rings are contours of a field stretched along the trunk: straight at the edges, arched in the middle
    let field = field + 0.6 * vn(p, (90, 6), 196);
    let year = field.floor();
    let ring = field - year;
    let year = hash(year as i32 as u32);
    let late = st(0.25, 0.95, ring) * st(1.0, 0.96, ring) * (0.35 + 0.65 * rnd(year, 1));
    let q = p + vec2(wx, wy) * 0.004;
    let fibre = fb(q, (480, 11), 2, 197) - 0.5;
    let hair = fb(q, (900, 34), 1, 198) - 0.5;
    // open pores, thickest in the early wood
    let pore = k[3] * (1.0 - 0.75 * late);
    let mut c = vec3(0.80, 0.78, 0.74).lerp(vec3(0.50, 0.45, 0.385), 0.8 * late);
    c *= 1.0 + 0.38 * big + 0.26 * mid + 0.40 * fibre + 0.16 * hair;
    c *= 1.0 - 0.24 * pore;
    // varnish: gone dull and pale where hands and water have been, shrunk into beads elsewhere
    let bead = st(0.52, 0.66, bead) * (1.0 - worn);
    let craze = if bead > 0.0 { bead * cracks(p + warp(p, 50, 2, 202) * 0.008, (260, 170), 0.12, 0.7, 203).0 } else { 0.0 };
    c = c.lerp(c * vec3(0.86, 0.88, 0.92) + Vec3::splat(0.05), 0.7 * worn);
    c *= 1.0 - 0.30 * craze;
    // black water staining along the grain, ring marks, scratches, dents
    let wet = st(0.52, 0.86, wet + 0.30 * fibre);
    c *= Vec3::ONE.lerp(vec3(0.36, 0.33, 0.31), 0.65 * wet);
    c *= 1.0 - 0.32 * k[2];
    c = c.lerp(vec3(0.95, 0.90, 0.82), 0.45 * k[0]);
    c *= 1.0 - 0.45 * k[1];
    let r = 0.28 + 0.34 * worn + 0.14 * mid + 0.16 * craze + 0.14 * wet + 0.22 * k[0] + 0.10 * pore + 0.12 * fibre + 0.05 * late;
    let h = 0.6 + 0.20 * und + 0.07 * fibre + 0.05 * late * (0.3 + worn) - 0.06 * pore - 0.06 * craze - 0.09 * k[0] - 0.18 * k[1];
    Px { c, r, h }
}

/// Mud, gravel, dead leaves and twigs. 2.5 m.
fn dirt(p: Vec2, k: [f32; 4], [wx, wy, big, mid, moss, ..]: Slow) -> Px {
    let w = vec2(wx, wy);
    let fine = fb(p, sq(170), 3, 214) - 0.5;
    let clod = cells(p + w * 0.05, sq(75), 1.0, 215);
    let mut c = vec3(0.088, 0.062, 0.042) * (1.0 + 0.9 * big + 0.8 * mid + 0.9 * fine);
    let low = st(0.0, -0.16, big + 0.4 * mid);
    let mut r = 0.82 + 0.2 * fine - 0.34 * low;
    c *= 1.0 - 0.35 * low;
    let mut h = 0.22 + 0.50 * big + 0.42 * mid + 0.12 * fine + 0.05 * st(0.6, 0.1, clod.d) * rnd(clod.id, 1);
    // moss and fine litter
    c = c.lerp(vec3(0.046, 0.055, 0.022) * (1.0 + 0.8 * fine), 0.6 * st(0.58, 0.72, moss));
    let (ph, hue, kind, shade) = (k[0], k[1], (k[2] * 3.0 + 0.5) as u32, k[3]);
    // things lie on or half sunk in the mud
    let top = ph * 0.62 + 0.42 * big;
    let on = if kind == 0 { 0.0 } else { st(-0.02, 0.05, top - h) };
    if on > 0.0 {
        let (tc, tr) = match kind {
            1 => {
                let base = if hue < 0.45 { vec3(0.20, 0.18, 0.15) } else if hue < 0.8 { vec3(0.13, 0.125, 0.12) } else { vec3(0.25, 0.19, 0.125) };
                (base * (0.55 + 0.6 * shade) * (1.0 + 0.5 * fine) * (0.7 + 0.5 * rnd((hue * 255.0) as u32, 3)), 0.62)
            }
            2 => {
                let base = if hue < 0.45 { vec3(0.092, 0.050, 0.026) } else if hue < 0.78 { vec3(0.135, 0.082, 0.044) } else if hue < 0.90 { vec3(0.195, 0.140, 0.075) } else { vec3(0.045, 0.032, 0.025) };
                (base * (0.55 + 0.9 * shade) * (1.0 + 0.4 * fine + mid), 0.40 + 0.25 * hue)
            }
            _ => (vec3(0.11, 0.080, 0.055) * (0.4 + 0.8 * shade) * (0.7 + 0.6 * hue), 0.75),
        };
        // mud splashed over them
        let mud = st(0.52, 0.70, fb(p, sq(48), 3, 217)) * 0.8;
        c = c.lerp(tc.lerp(c, mud), on);
        r = lerp(r, lerp(tr, r, mud), on);
        h = lerp(h, top, on);
    } else if kind != 0 {
        c *= 0.75;
    }
    Px { c: c.max(Vec3::splat(0.015)), r, h }
}

/// Old rust: black mill scale under brown plates, powdery orange in between. 1.25 m.
fn rust(p: Vec2, k: [f32; 4], [wx, wy, big, a, b, powder, fresh, ..]: Slow) -> Px {
    let w = vec2(wx, wy);
    let fine = fb(p, sq(260), 2, 233) - 0.5;
    let grit = fb(p, sq(90), 3, 234) - 0.5;
    let (a, b) = (a + 0.08 * grit, b + 0.09 * grit);
    // plates let go one on top of another: each threshold is an edge
    let l1 = st(0.475, 0.495, a);
    let l2 = st(0.545, 0.563, b) * l1;
    let l3 = st(0.610, 0.625, 0.92 * a + 0.08 * b);
    let deep = vec3(0.048, 0.030, 0.024);
    let brown = vec3(0.128, 0.055, 0.028);
    let orange = vec3(0.30, 0.120, 0.038);
    let mut c = deep.lerp(brown, st(-0.10, 0.12, 0.5 * big + 0.5 * grit));
    c = c.lerp(brown * (1.05 + 0.5 * grit), l1);
    c = c.lerp(vec3(0.078, 0.042, 0.030), 0.75 * l2);
    c = c.lerp(vec3(0.048, 0.040, 0.038), 0.6 * l3);
    // fresh powder where a plate has just gone and in the hollows
    let edge = st(0.035, 0.0, (a - 0.47).abs()) + 0.6 * st(0.03, 0.0, (b - 0.54).abs());
    let powder = (0.7 * edge * fresh + 0.75 * powder).min(1.0);
    c = c.lerp(orange * (1.0 + 0.7 * grit), 0.68 * powder * (1.0 - 0.5 * l2));
    // old runs of rusty water
    let run = st(0.56, 0.76, fb(p + w * 0.02, (44, 4), 2, 241));
    c = c.lerp(vec3(0.19, 0.075, 0.030), 0.35 * run);
    c *= (1.0 + 0.7 * fine) * (1.0 - 0.6 * k[0]);
    let r = 0.80 + 0.14 * powder - 0.26 * l3 - 0.14 * l2 + 0.2 * fine;
    let h = 0.40 + 0.16 * big + 0.09 * l1 + 0.08 * l2 + 0.07 * l3 + 0.12 * k[1] + 0.13 * grit + 0.05 * fine - 0.13 * k[0];
    Px { c: c.max(Vec3::splat(0.012)), r, h }
}

/// Stoved enamel: orange peel, hairlines, spider cracks at knocks, pinholes bleeding rust. 1.25 m.
fn enamel(p: Vec2, k: [f32; 4], [wx, wy, big, mid, area, und, ..]: Slow) -> Px {
    let fine = fb(p, sq(280), 2, 254) - 0.5;
    let peel = fb(p, sq(110), 2, 255) - 0.5;
    let mut c = vec3(0.86, 0.855, 0.83) * (1.0 + 0.14 * big + 0.06 * fine);
    // grey film of handling, thinner on the crowns of the peel
    let film = st(-0.08, 0.24, 0.6 * mid + 0.7 * big - 0.12 * peel + 0.10 * fine);
    c *= Vec3::ONE.lerp(vec3(0.70, 0.65, 0.55), 0.55 * film);
    let run = if k[0] > 0.0 { k[0] * st(0.22, 0.6, fb(p, (120, 10), 2, 257)) } else { 0.0 };
    c *= Vec3::ONE.lerp(vec3(0.46, 0.33, 0.19), 0.60 * run);
    let a = st(0.55, 0.70, area);
    let net = if a > 0.0 { a * craze(p + vec2(wx, wy) * 0.05, (27, 22), 0.019, 0.55, 259).0 } else { 0.0 };
    let line = net.max(k[1]);
    c *= Vec3::ONE.lerp(vec3(0.36, 0.27, 0.19), 0.65 * line);
    // rust bleeding round each chip
    c = c.lerp(vec3(0.13, 0.055, 0.028) * (1.0 + 0.8 * fine), k[2]);
    let r = 0.10 + 0.36 * film * (1.0 + 0.8 * fine) + 0.14 * mid + 0.28 * run + 0.2 * line + 0.6 * k[2];
    let h = 0.6 + 0.10 * peel + 0.26 * und + 0.02 * film * fine - 0.08 * line - 0.28 * k[2];
    Px { c, r, h }
}

/// Brushed along U, handled and tarnished. 1 m.
fn steel(p: Vec2, k: [f32; 4], [wy, big, mid, und, ..]: Slow) -> Px {
    let q = p + vec2(0.0, wy * 0.004);
    let brush = 0.45 * vn(q, (17, 512), 274) + 0.3 * vn(q, (41, 512), 275) + 0.25 * vn(q, (7, 200), 276) - 0.5;
    let fine = vn(p, sq(512), 277) - 0.5;
    let smear = if k[1] > 0.0 { k[1] * st(0.25, 0.6, fb(p, sq(60), 2, 278)) } else { 0.0 };
    let tarnish = st(0.34, 0.76, big);
    let bloom = st(0.36, 0.80, mid);
    let mut c = Vec3::splat(0.90) * (1.0 + 0.08 * brush + 0.04 * fine);
    c *= Vec3::ONE.lerp(vec3(0.80, 0.75, 0.68), 0.8 * tarnish);
    c *= Vec3::ONE.lerp(vec3(0.78, 0.72, 0.64), 0.6 * bloom);
    c *= Vec3::ONE.lerp(vec3(0.42, 0.29, 0.20), 0.65 * k[2] * st(0.3, 0.6, mid));
    c *= 1.0 - 0.10 * smear;
    let r = 0.29 + 0.16 * brush + 0.13 * tarnish + 0.13 * bloom + 0.12 * smear + 0.18 * k[2] - 0.07 * k[0];
    let h = 0.5 + 0.10 * brush + 0.45 * und + 0.05 * (mid - 0.5) - 0.12 * k[0] + 0.04 * k[2] * fine;
    Px { c, r, h }
}

/// Over-and-under thread pattern: (height 0..1, gap darkness 0..1). `n` threads per tile each way, even.
fn weave(p: Vec2, n: i32, s: u32) -> (f32, f32) {
    let q = p * n as f32;
    let i = q.floor();
    let f = (q - i - 0.5) * 2.0;
    let (ix, iy) = (i.x as i32, i.y as i32);
    let over = (ix + iy) & 1 == 0;
    // slubs: each thread swells and thins along its length
    let fat = |t: i32, along: f32, s: u32| 0.80 + 0.34 * vn(vec2((t.rem_euclid(n) as f32 + 0.5) / n as f32, along), (n, 40), s);
    let (a, b, wd) = if over { (f.x, f.y, fat(ix, p.y, s)) } else { (f.y, f.x, fat(iy, p.x, s + 1)) };
    let across = (1.0 - (a / wd) * (a / wd)).max(0.0).sqrt();
    let along = 1.0 - 0.55 * b * b;
    (across * along, st(0.55, 0.05, across * along))
}

/// Washed-out institutional cotton. 0.5 m, thread pitch 1 mm.
fn cloth(p: Vec2, k: [f32; 4], [wx, wy, big, mid, n1, n2, n3, yellow, ..]: Slow) -> Px {
    let (t, gap) = weave(p + vec2(wx, wy) * 0.006, 512, 292);
    // crumple: folds as sharp-crested waves in a few directions, softened by washing
    let fold = |v: f32| (1.0 - (2.0 * v - 1.0).abs() * 2.2).max(0.0);
    let (f1, f2, f3) = (fold(n1), fold(n2), fold(n3));
    let crease = 0.5 * f1 * f1 + 0.3 * f2 * f2 + 0.2 * f3;
    let mut c = vec3(0.87, 0.865, 0.85) * (1.0 + 0.14 * big + 0.10 * mid) * (0.90 + 0.12 * t) * (1.0 - 0.26 * gap);
    c *= 1.0 - 0.05 * f1.powi(4);
    // yellowing and small brown spots, faint: the tile is only half a metre
    c *= Vec3::ONE.lerp(vec3(0.88, 0.80, 0.64), 0.5 * yellow);
    c *= Vec3::ONE.lerp(vec3(0.72, 0.56, 0.36), 0.30 * k[1]);
    Px { c, r: 0.88 + 0.12 * mid - 0.04 * k[1], h: 0.40 + 0.055 * t + 0.13 * crease + 0.25 * big + 0.06 * mid + 0.05 * k[0] }
}

/// Mattress ticking: indigo stripes on ecru twill, sixteen repeats across, stained. 0.83 m.
fn ticking(p: Vec2, k: [f32; 4], [wx, wy, big, mid, und, d1, d2, r1, r2, ..]: Slow) -> Px {
    let q = p + vec2(wx, wy) * 0.008;
    // twill: threads step sideways one per row
    let tw = 0.5 + 0.5 * ((q.x + q.y) * 340.0 * PI).sin();
    let thread = vn(q, (510, 60), 314) - 0.5;
    let x = q.x * 16.0;
    let x = x - x.floor();
    let edge = 0.012 + 0.010 * thread;
    let band = |a: f32, b: f32| st(a - edge, a + edge, x) * st(b + edge, b - edge, x);
    let blue = band(0.30, 0.50).max(band(0.20, 0.235)).max(band(0.565, 0.60)).max(0.7 * band(0.885, 0.905));
    let fade = (0.62 + 0.4 * st(0.66, 0.36, big) + 0.6 * mid).clamp(0.3, 0.95);
    let mut c = vec3(0.80, 0.77, 0.70).lerp(vec3(0.115, 0.140, 0.215), blue * fade);
    c *= (0.90 + 0.12 * tw) * (1.0 + 0.24 * thread + 0.16 * mid);
    // felled seam with a row of stitches
    let s = (p.x - 0.5 / 16.0).abs() * 830.0; // mm
    let dash = (p.y * 140.0).fract();
    let stitch = st(0.9, 0.4, (s - 3.2).abs()) * st(0.12, 0.22, dash) * st(0.88, 0.78, dash);
    let mut h = 0.45 + 0.026 * tw + 0.05 * thread + 0.50 * und + 0.06 * st(7.5, 6.0, s) - 0.07 * st(1.2, 0.0, s);
    h += 0.05 * stitch - 0.05 * st(3.0, 0.5, (s - 3.2).abs()) * (1.0 - stitch);
    c = c.lerp(vec3(0.78, 0.73, 0.62), stitch) * (1.0 - 0.45 * st(0.9, 0.1, s));
    // old stains, one over another; the dried edge shows here and there
    for (d, on, lim, tone, amt) in [(d1, r1, 0.56, vec3(0.72, 0.61, 0.45), 0.60), (d2, r2, 0.64, vec3(0.52, 0.39, 0.27), 0.50)] {
        let d = d + 0.03 * mid;
        let ring = on * st(0.016, 0.0, (d - lim).abs());
        c *= Vec3::ONE.lerp(tone, amt * (0.65 * st(lim - 0.10, lim + 0.12, d) + 0.35 * ring).min(1.0));
    }
    c *= Vec3::ONE.lerp(vec3(0.46, 0.33, 0.22), 0.25 * k[1]);
    Px { c, r: 0.90 + 0.10 * mid, h: h + 0.05 * k[0] }
}

/// Cracked hide or leathercloth. 0.5 m.
fn leather(p: Vec2, k: [f32; 4], [wx, wy, qx, qy, big, mid, tight, crease, dry, und, ..]: Slow) -> Px {
    let q = p + vec2(qx, qy);
    // pebble grain, stretched smooth in places
    let g1 = cells(q, (150, 128), 0.9, 335);
    let pebble = st(0.0, 0.34, g1.edge) * (0.75 + 0.5 * rnd(g1.id, 1));
    let worn = st(-0.02, 0.18, big);
    let net = if dry > 0.0 { dry * cracks(q + vec2(wx, wy) * 0.05, (30, 52), 0.05, 0.65, 339).0 } else { 0.0 };
    let crack = net.max(k[0] * st(-0.3, 0.0, mid));
    let mut c = vec3(0.80, 0.78, 0.76) * (1.0 + 0.30 * big + 0.25 * mid) * (0.82 + 0.2 * pebble);
    c = c.lerp(vec3(0.90, 0.80, 0.68), 0.55 * worn * pebble);
    c = c.lerp(vec3(0.90, 0.78, 0.60), 0.6 * k[1]);
    c *= 1.0 - 0.7 * crack;
    let r = 0.34 + 0.18 * (1.0 - pebble) + 0.20 * worn + 0.14 * mid + 0.3 * crack + 0.12 * dry;
    let h = 0.55 + 0.075 * pebble * (0.35 + 0.65 * tight) - 0.10 * crease + 0.25 * und - 0.16 * crack - 0.03 * k[1];
    Px { c, r, h }
}

/// One typed sheet, top edge at v = 0; here y runs up the page. The tint supplies the buff colour.
fn paper(p: Vec2, k: [f32; 4], [wx, wy, big, mid, creep, und, ..]: Slow) -> Px {
    let fibre = fb(p, (160, 420), 2, 353) - 0.5;
    // age creeps in from the edges
    let e = p.min(1.0 - p).min_element() + 0.05 * mid;
    let mut c = vec3(0.90, 0.885, 0.85) * (1.0 + 0.10 * big + 0.06 * mid + 0.06 * fibre);
    c *= Vec3::ONE.lerp(vec3(0.70, 0.52, 0.32), 0.40 * st(0.07, 0.0, e) + 0.35 * st(-0.08, 0.25, big));
    // damp crept in at one corner; foxing
    let d = (p - vec2(1.02, -0.02)).length() + 0.30 * creep;
    let wet = st(0.36, 0.33, d);
    c *= Vec3::ONE.lerp(vec3(0.80, 0.68, 0.48), 0.6 * wet + 0.75 * st(0.018, 0.0, (d - 0.345).abs()));
    let f = cells(p + vec2(wx, wy) * 0.01, sq(26), 1.0, 356);
    let fox = if rnd(f.id, 1) < 0.24 { st(0.30 * rnd(f.id, 2) + 0.05, 0.0, f.d) } else { 0.0 };
    c *= Vec3::ONE.lerp(vec3(0.60, 0.36, 0.18), 0.65 * fox);
    // inks: typing through a worn-out ribbon, printed form, violet stamp; all bleed where it was wet
    let bite = 0.25 + 0.95 * st(-0.20, 0.12, 0.5 * fibre + 0.5 * mid);
    let lost = 1.0 - 0.75 * wet;
    c = c.lerp(vec3(0.045, 0.045, 0.060), (k[0] * bite * lost).min(0.95));
    c = c.lerp(vec3(0.070, 0.075, 0.070), (0.85 * k[1] * lost).min(0.9));
    c = c.lerp(vec3(0.16, 0.075, 0.26), 0.62 * k[2] * st(-0.20, 0.08, mid));
    let fold = k[3];
    c *= 1.0 - 0.18 * fold;
    let h = 0.5 + 0.035 * fibre + 0.45 * und - 0.16 * fold + 0.10 * wet * mid - 0.05 * k[0];
    Px { c, r: 0.80 + 0.1 * mid - 0.12 * k[0] + 0.08 * fold, h }
}

/// `n` rows in order, across all cores where there are threads.
fn rows<R: Send>(n: usize, f: impl Fn(usize) -> Vec<R> + Sync + Send) -> Vec<R> {
    #[cfg(not(target_arch = "wasm32"))]
    {
        use rayon::prelude::*;
        (0..n).into_par_iter().flat_map_iter(f).collect()
    }
    #[cfg(target_arch = "wasm32")]
    (0..n).flat_map(f).collect()
}
/// Linear 0..1 to an sRGB byte, by table: a powf per texel would dominate the build.
fn srgb8(x: f32) -> u8 {
    static LUT: LazyLock<Vec<u8>> = LazyLock::new(|| (0..=8192).map(|i| (to_srgb(i as f32 / 8192.0) * 255.0 + 0.5) as u8).collect());
    LUT[(x.clamp(0.0, 1.0) * 8192.0 + 0.5) as usize]
}
fn unorm(x: f32) -> u8 {
    (x.clamp(0.0, 1.0) * 255.0 + 0.5) as u8
}

/// Darken and dull what lies below its surroundings, where a broom never reaches; polish what stands proud.
fn settle(px: &mut [Px], n: usize, rad: usize, k: f32) {
    // wrapping box blur along x that hands back its transpose; twice does both axes
    let blur = |s: &[f32]| -> Vec<f32> {
        let mut o = vec![0.0; n * n];
        for (y, row) in s.chunks_exact(n).enumerate() {
            let mut sum: f32 = (0..2 * rad + 1).map(|i| row[(i + n - rad) % n]).sum();
            for x in 0..n {
                o[x * n + y] = sum / (2 * rad + 1) as f32;
                sum += row[(x + rad + 1) & (n - 1)] - row[(x + n - rad) & (n - 1)];
            }
        }
        o
    };
    let h: Vec<f32> = px.iter().map(|p| p.h).collect();
    for (p, b) in px.iter_mut().zip(blur(&blur(&h))) {
        let d = (p.h - b) * k;
        let low = (-d).clamp(0.0, 0.5);
        p.c *= Vec3::ONE.lerp(vec3(0.30, 0.25, 0.20), low * 1.6) * (1.0 + 0.5 * d.clamp(0.0, 0.2));
        p.r += 0.35 * low - 0.25 * d.clamp(0.0, 0.2);
    }
}

impl TexSet {
    pub fn build(n: usize, relief: f32, f: impl Fn(Vec2) -> Px + Sync + Send) -> TexSet {
        Self::from_px(n, relief, &Self::shade(n, f))
    }
    fn shade(n: usize, f: impl Fn(Vec2) -> Px + Sync + Send) -> Vec<Px> {
        rows(n, |y| (0..n).map(|x| f(vec2(x as f32 + 0.5, y as f32 + 0.5) / n as f32)).collect())
    }
    pub fn from_px(n: usize, relief: f32, px: &[Px]) -> TexSet {
        let h = |x: usize, y: usize| px[(y % n) * n + x % n].h;
        let k = relief * n as f32 * 0.5;
        let a = rows(n, |y| px[y * n..][..n].iter().map(|p| [srgb8(p.c.x), srgb8(p.c.y), srgb8(p.c.z), unorm(p.r)]).collect());
        let b = rows(n, |y| {
            (0..n)
                .map(|x| {
                    let v = vec3((h(x + n - 1, y) - h(x + 1, y)) * k, (h(x, y + n - 1) - h(x, y + 1)) * k, 1.0).normalize();
                    // a byte step is half a degree, visible as facets on gloss: dither it away
                    let j = hash3(x as i32, y as i32, 1, 5);
                    let d = |s: f32, j: u32| if s == 0.0 { 0.0 } else { ((j & 255) as f32 / 255.0 - 0.5) / 255.0 };
                    [unorm(v.x * 0.5 + 0.5 + d(v.x, j)), unorm(v.y * 0.5 + 0.5 + d(v.y, j >> 8)), unorm(px[y * n + x].h), 255]
                })
                .collect()
        });
        Self::with_mips(n, a, b)
    }
    /// Box-filtered chain. Colour is averaged as light; bumps too small to see in a mip widen its roughness instead,
    /// so distant gloss keeps the right highlight.
    pub fn with_mips(n: usize, a: Vec<[u8; 4]>, b: Vec<[u8; 4]>) -> TexSet {
        let lin: [f32; 256] = std::array::from_fn(|i| to_linear(i as f32 / 255.0));
        let mut mips = vec![Mip { n, a, b }];
        while let Some(m) = mips.last().filter(|m| m.n > 1) {
            let k = m.n / 2;
            let quad = |x: usize, y: usize| [(0, 0), (1, 0), (0, 1), (1, 1)].map(|(dx, dy)| (y * 2 + dy) * m.n + x * 2 + dx);
            let b: Vec<[u8; 4]> = rows(k, |y| (0..k).map(|x| {
                let q = quad(x, y).map(|i| m.b[i]);
                std::array::from_fn(|i| ((q.iter().map(|t| t[i] as u32).sum::<u32>() + 2) / 4) as u8)
            }).collect());
            let a = rows(k, |y| (0..k).map(|x| {
                let q = quad(x, y);
                let c = |i: usize| srgb8(q.iter().map(|&j| lin[m.a[j][i] as usize]).sum::<f32>() * 0.25);
                let nrm = q.map(|j| vec2(m.b[j][0] as f32, m.b[j][1] as f32) * (2.0 / 255.0));
                let mean = (nrm[0] + nrm[1] + nrm[2] + nrm[3]) * 0.25;
                let var = nrm.iter().map(|v| v.distance_squared(mean)).sum::<f32>() * 0.25;
                let a2 = q.iter().map(|&j| (m.a[j][3] as f32 / 255.0).powi(4)).sum::<f32>() * 0.25 + var;
                [c(0), c(1), c(2), unorm(a2.sqrt().sqrt())]
            }).collect());
            mips.push(Mip { n: k, a, b });
        }
        TexSet { size: n, mips }
    }
    /// Procedural set, or `assets/tex/<Name>_{color,normal,rough,height}.jpg` if present.
    pub fn load(t: T) -> TexSet {
        Self::from_files(t).unwrap_or_else(|| crate::cache::texture(t.name(), || Self::synthesise(t)))
    }
    fn synthesise(t: T) -> TexSet {
        let (n, relief) = spec(t);
        if t == T::Signs {
            return crate::signs::build();
        }
        // litter has hard little outlines: draw it at twice the size and keep the averaged half
        let over = (t == T::Dirt) as usize;
        let n = n << over;
        let prep = prepare(t, n);
        let mut px = Self::shade(n, |p| texel(t, &prep, p));
        drop(prep);
        let (rad, k) = cavity(t);
        let rad = rad << over;
        if rad > 0 {
            settle(&mut px, n, rad, k);
        }
        // nothing real is blacker than soot or whiter than fresh plaster
        for p in &mut px {
            let m = p.c.max_element().max(1e-4);
            p.c *= m.clamp(0.03, 0.9) / m;
        }
        let mut set = Self::from_px(n, relief, &px);
        set.mips.drain(..over);
        set.size >>= over;
        set
    }
    fn from_files(t: T) -> Option<TexSet> {
        let dir = asset_dir().join("tex");
        let get = |k: &str| image::open(dir.join(format!("{}_{k}.jpg", t.name()))).ok().map(|i| i.to_rgb8());
        let (c, nr) = (get("color")?, get("normal")?);
        let n = c.width() as usize;
        if c.height() as usize != n || !n.is_power_of_two() || nr.width() as usize != n {
            return None;
        }
        let (r, h) = (get("rough"), get("height"));
        let ch = |i: &Option<image::RgbImage>, k: usize, d: u8| i.as_ref().filter(|i| i.width() as usize == n).map_or(d, |i| i.as_raw()[k * 3]);
        let a = (0..n * n).map(|k| { let p = &c.as_raw()[k * 3..]; [p[0], p[1], p[2], ch(&r, k, 160)] }).collect();
        let b = (0..n * n).map(|k| { let p = &nr.as_raw()[k * 3..]; [p[0], 255 - p[1], ch(&h, k, 128), 255] }).collect();
        Some(Self::with_mips(n, a, b))
    }
}

pub fn asset_dir() -> PathBuf {
    std::env::var_os("WARD_ASSETS").map(PathBuf::from).unwrap_or_else(|| PathBuf::from(concat!(env!("CARGO_MANIFEST_DIR"), "/../../assets")))
}
