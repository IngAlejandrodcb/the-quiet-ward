//! Small deterministic noise toolbox. Everything is seeded so every run gives the same building.
use glam::{Vec2, Vec3};

#[inline]
pub fn hash(mut x: u32) -> u32 {
    x ^= x >> 16;
    x = x.wrapping_mul(0x7feb352d);
    x ^= x >> 15;
    x = x.wrapping_mul(0x846ca68b);
    x ^ (x >> 16)
}
#[inline]
pub fn hash3(x: i32, y: i32, z: i32, s: u32) -> u32 {
    hash((x as u32).wrapping_mul(0x8da6b343) ^ (y as u32).wrapping_mul(0xd8163841) ^ (z as u32).wrapping_mul(0xcb1ab31f) ^ s.wrapping_mul(0x9e3779b9))
}
#[inline]
pub fn unit(h: u32) -> f32 {
    (h >> 8) as f32 * (1.0 / 16777216.0)
}
#[inline]
pub fn smooth(t: f32) -> f32 {
    t * t * t * (t * (t * 6.0 - 15.0) + 10.0)
}
#[inline]
pub fn smoothstep(a: f32, b: f32, x: f32) -> f32 {
    let t = ((x - a) / (b - a)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}
#[inline]
pub fn lerp(a: f32, b: f32, t: f32) -> f32 {
    a + (b - a) * t
}

/// Random stream for scattering things.
#[derive(Clone)]
pub struct Rng(pub u32);
impl Rng {
    pub fn new(seed: u32) -> Self {
        Rng(hash(seed ^ 0xa511e9b3))
    }
    #[inline]
    pub fn u(&mut self) -> u32 {
        self.0 = self.0.wrapping_add(0x9e3779b9);
        hash(self.0)
    }
    /// 0..1
    #[inline]
    pub fn f(&mut self) -> f32 {
        unit(self.u())
    }
    #[inline]
    pub fn range(&mut self, a: f32, b: f32) -> f32 {
        a + (b - a) * self.f()
    }
    pub fn chance(&mut self, p: f32) -> bool {
        self.f() < p
    }
    pub fn below(&mut self, n: usize) -> usize {
        ((self.f() * n as f32) as usize).min(n.saturating_sub(1))
    }
    /// Approximately normal, mean 0, sigma 1.
    pub fn gauss(&mut self) -> f32 {
        let s: f32 = (0..6).map(|_| self.f()).sum();
        (s - 3.0) * 1.4142
    }
}

/// Value noise 0..1. `per` > 0 makes it tile every `per` cells on x,y (for textures).
pub fn vnoise2(p: Vec2, per: i32, seed: u32) -> f32 {
    let (xi, yi) = (p.x.floor(), p.y.floor());
    let (fx, fy) = (smooth(p.x - xi), smooth(p.y - yi));
    let w = |v: i32| if per > 0 { v.rem_euclid(per) } else { v };
    let (x0, y0) = (xi as i32, yi as i32);
    let g = |x: i32, y: i32| unit(hash3(w(x), w(y), 0, seed));
    lerp(lerp(g(x0, y0), g(x0 + 1, y0), fx), lerp(g(x0, y0 + 1), g(x0 + 1, y0 + 1), fx), fy)
}
/// Tiling fbm 0..1; `per` is the period in cells of the first octave.
pub fn fbm2(p: Vec2, per: i32, oct: u32, seed: u32) -> f32 {
    let (mut a, mut s, mut n, mut q, mut pr) = (0.5, 0.0, 0.0, p, per);
    for i in 0..oct {
        s += a * vnoise2(q, pr, seed.wrapping_add(i * 131));
        n += a;
        a *= 0.5;
        q *= 2.0;
        pr *= 2;
    }
    s / n
}
/// Ridged tiling fbm 0..1, sharp crests: cracks, creases.
pub fn ridge2(p: Vec2, per: i32, oct: u32, seed: u32) -> f32 {
    let (mut a, mut s, mut n, mut q, mut pr) = (0.5, 0.0, 0.0, p, per);
    for i in 0..oct {
        let v = 1.0 - (2.0 * vnoise2(q, pr, seed.wrapping_add(i * 977)) - 1.0).abs();
        s += a * v * v;
        n += a;
        a *= 0.5;
        q *= 2.0;
        pr *= 2;
    }
    s / n
}
/// Tiling Worley: (nearest distance F1, F2, id of nearest cell as 0..1).
pub fn worley2(p: Vec2, per: i32, jitter: f32, seed: u32) -> (f32, f32, f32) {
    let (xi, yi) = (p.x.floor() as i32, p.y.floor() as i32);
    let w = |v: i32| if per > 0 { v.rem_euclid(per) } else { v };
    let (mut f1, mut f2, mut id) = (9.0f32, 9.0f32, 0.0);
    for dy in -1..=1 {
        for dx in -1..=1 {
            let (cx, cy) = (xi + dx, yi + dy);
            let h = hash3(w(cx), w(cy), 7, seed);
            let q = Vec2::new(
                cx as f32 + 0.5 + (unit(h) - 0.5) * jitter,
                cy as f32 + 0.5 + (unit(hash(h ^ 0x51ed27)) - 0.5) * jitter,
            );
            let d = q.distance(p);
            if d < f1 {
                f2 = f1;
                f1 = d;
                id = unit(hash(h ^ 0x1234567));
            } else if d < f2 {
                f2 = d;
            }
        }
    }
    (f1, f2, id)
}

pub fn vnoise3(p: Vec3, seed: u32) -> f32 {
    let i = p.floor();
    let f = p - i;
    let (fx, fy, fz) = (smooth(f.x), smooth(f.y), smooth(f.z));
    let (x, y, z) = (i.x as i32, i.y as i32, i.z as i32);
    let g = |a: i32, b: i32, c: i32| unit(hash3(x + a, y + b, z + c, seed));
    let l = |b: i32, c: i32| lerp(g(0, b, c), g(1, b, c), fx);
    lerp(lerp(l(0, 0), l(1, 0), fy), lerp(l(0, 1), l(1, 1), fy), fz)
}
pub fn fbm3(p: Vec3, oct: u32, seed: u32) -> f32 {
    let (mut a, mut s, mut n, mut q) = (0.5, 0.0, 0.0, p);
    for i in 0..oct {
        s += a * vnoise3(q, seed.wrapping_add(i * 131));
        n += a;
        a *= 0.5;
        q *= 2.03;
    }
    s / n
}
/// Smooth 1D noise in -1..1, for hand-held cameras and flickers.
pub fn wobble(t: f32, seed: u32) -> f32 {
    let i = t.floor();
    let f = smooth(t - i);
    let a = unit(hash3(i as i32, 0, 0, seed)) * 2.0 - 1.0;
    let b = unit(hash3(i as i32 + 1, 0, 0, seed)) * 2.0 - 1.0;
    lerp(a, b, f)
}

/// 64^3 tiling noise volume (3 octaves, roughly 0..1): the shading-time mask source.
/// Sampled trilinearly in world space by both renderers so grime and peeling never tile visibly.
pub struct Volume {
    pub n: usize,
    pub data: Vec<u8>,
}
impl Volume {
    pub fn new(seed: u32) -> Self {
        let n = 64usize;
        let mut data = vec![0u8; n * n * n];
        for z in 0..n {
            for y in 0..n {
                for x in 0..n {
                    let (mut s, mut a, mut t) = (0.0, 0.5, 0.0);
                    for o in 0..3u32 {
                        let cells = 8 << o;
                        let q = Vec3::new(x as f32, y as f32, z as f32) * (cells as f32 / n as f32);
                        let i = q.floor();
                        let f = q - i;
                        let (fx, fy, fz) = (smooth(f.x), smooth(f.y), smooth(f.z));
                        let g = |a: i32, b: i32, c: i32| {
                            unit(hash3((i.x as i32 + a) % cells, (i.y as i32 + b) % cells, (i.z as i32 + c) % cells, seed + o))
                        };
                        let l = |b: i32, c: i32| lerp(g(0, b, c), g(1, b, c), fx);
                        s += a * lerp(lerp(l(0, 0), l(1, 0), fy), lerp(l(0, 1), l(1, 1), fy), fz);
                        t += a;
                        a *= 0.5;
                    }
                    let v = ((s / t - 0.5) * 1.7 + 0.5).clamp(0.0, 1.0);
                    data[(z * n + y) * n + x] = (v * 255.0) as u8;
                }
            }
        }
        Volume { n, data }
    }
    /// `p` is in volume periods: p = world * freq / 8 gives about `freq` blobs per metre.
    #[inline]
    pub fn get(&self, p: Vec3) -> f32 {
        let q = (p - p.floor()) * self.n as f32;
        let m = self.n - 1;
        let (x, y, z) = (q.x as usize & m, q.y as usize & m, q.z as usize & m);
        let (fx, fy, fz) = (q.x.fract(), q.y.fract(), q.z.fract());
        let (x1, y1, z1) = ((x + 1) & m, (y + 1) & m, (z + 1) & m);
        let n = self.n;
        let g = |x: usize, y: usize, z: usize| self.data[(z * n + y) * n + x] as f32;
        let a = lerp(lerp(g(x, y, z), g(x1, y, z), fx), lerp(g(x, y1, z), g(x1, y1, z), fx), fy);
        let b = lerp(lerp(g(x, y, z1), g(x1, y, z1), fx), lerp(g(x, y1, z1), g(x1, y1, z1), fx), fy);
        lerp(a, b, fz) * (1.0 / 255.0)
    }
}
