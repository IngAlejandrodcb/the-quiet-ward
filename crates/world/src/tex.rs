//! Tiling texture sets, synthesised at build time from noise (or loaded from `assets/tex` when a
//! photoscanned replacement exists there). One set = albedo, normal, roughness, height, metalness mask.
use crate::noise::*;
use glam::{Vec2, Vec3, vec2, vec3};
use std::path::PathBuf;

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
        T::Paint => (1024, 0.004),
        T::Plaster => (1024, 0.010),
        T::Brick => (1024, 0.012),
        T::WallTile => (1024, 0.006),
        T::Concrete => (1024, 0.006),
        T::Checker => (1024, 0.003),
        T::Lino => (1024, 0.003),
        T::Mosaic => (1024, 0.004),
        T::Wood => (1024, 0.005),
        T::Dirt => (1024, 0.035),
        T::Rust => (1024, 0.010),
        T::Enamel => (1024, 0.003),
        T::Steel => (1024, 0.0012),
        T::Cloth => (1024, 0.006),
        T::Ticking => (1024, 0.006),
        T::Leather => (1024, 0.006),
        T::Paper => (1024, 0.003),
        T::Signs => (1024, 0.002),
    }
}

/// Synthesis: uv in 0..1, must tile.
pub fn texel(t: T, p: Vec2) -> Px {
    match t {
        T::Flat => Px { c: Vec3::ONE, r: 0.6, h: 0.5 },
        T::Paint => {
            // brushed gloss paint: craze lines, brush drag, blisters
            let warp = vec2(fbm2(p * 6.0, 6, 3, 1), fbm2(p * 6.0, 6, 3, 2)) - 0.5;
            let (f1, f2, _) = worley2(p * 14.0 + warp * 1.6, 14, 0.95, 3);
            let craze = 1.0 - smoothstep(0.0, 0.035, f2 - f1);
            let craze = craze * smoothstep(0.42, 0.62, fbm2(p * 4.0, 4, 3, 4));
            let brush = fbm2(vec2(p.x * 180.0, p.y * 8.0), 0, 2, 5);
            let blister = smoothstep(0.62, 0.9, fbm2(p * 16.0, 16, 3, 6));
            let blot = fbm2(p * 3.0, 3, 5, 7);
            let fine = fbm2(p * 128.0, 128, 2, 8);
            let c = Vec3::splat(0.86 + 0.16 * (blot - 0.5) + 0.05 * (fine - 0.5)) * (1.0 - 0.55 * craze);
            Px { c, r: 0.34 + 0.25 * blot + 0.3 * craze, h: 0.55 + 0.10 * (brush - 0.5) + 0.35 * blister - 0.4 * craze + 0.25 * (blot - 0.5) }
        }
        T::Plaster => {
            let b = fbm2(p * 4.0, 4, 6, 11);
            let g = fbm2(p * 64.0, 64, 3, 12);
            let crack = smoothstep(0.90, 0.985, ridge2(p * 3.0 + Vec2::splat(fbm2(p * 9.0, 9, 3, 13) * 0.5), 3, 4, 14));
            let pit = smoothstep(0.66, 0.8, fbm2(p * 40.0, 40, 2, 15));
            let v = 0.62 + 0.30 * (b - 0.5) + 0.12 * (g - 0.5);
            let c = vec3(1.0, 0.93, 0.83) * v * (1.0 - 0.6 * crack) * (1.0 - 0.25 * pit);
            Px { c, r: 0.92, h: 0.5 + 0.6 * (b - 0.5) + 0.25 * (g - 0.5) - 0.5 * crack - 0.25 * pit }
        }
        _ => {
            let b = fbm2(p * 5.0, 5, 5, 40 + t as u32);
            Px { c: Vec3::splat(0.5 + 0.4 * (b - 0.5)), r: 0.6, h: b }
        }
    }
}

impl TexSet {
    pub fn build(n: usize, relief: f32, f: impl Fn(Vec2) -> Px + Sync) -> TexSet {
        let row = |y: usize| -> Vec<Px> { (0..n).map(|x| f(vec2(x as f32 + 0.5, y as f32 + 0.5) / n as f32)).collect() };
        #[cfg(not(target_arch = "wasm32"))]
        let px: Vec<Px> = {
            use rayon::prelude::*;
            (0..n).into_par_iter().flat_map_iter(row).collect()
        };
        #[cfg(target_arch = "wasm32")]
        let px: Vec<Px> = (0..n).flat_map(row).collect();
        Self::from_px(n, relief, &px)
    }
    pub fn from_px(n: usize, relief: f32, px: &[Px]) -> TexSet {
        let h = |x: usize, y: usize| px[(y % n) * n + x % n].h;
        let k = relief * n as f32 * 0.5;
        let mut a = Vec::with_capacity(n * n);
        let mut b = Vec::with_capacity(n * n);
        let q = |x: f32| (x.clamp(0.0, 1.0) * 255.0 + 0.5) as u8;
        for y in 0..n {
            for x in 0..n {
                let p = px[y * n + x];
                let nx = (h(x + n - 1, y) - h(x + 1, y)) * k;
                let ny = (h(x, y + n - 1) - h(x, y + 1)) * k;
                let v = vec3(nx, ny, 1.0).normalize();
                a.push([q(to_srgb(p.c.x)), q(to_srgb(p.c.y)), q(to_srgb(p.c.z)), q(p.r)]);
                b.push([q(v.x * 0.5 + 0.5), q(v.y * 0.5 + 0.5), q(p.h), 255]);
            }
        }
        Self::with_mips(n, a, b)
    }
    pub fn with_mips(n: usize, a: Vec<[u8; 4]>, b: Vec<[u8; 4]>) -> TexSet {
        let mut mips = vec![Mip { n, a, b }];
        while mips.last().unwrap().n > 1 {
            let m = mips.last().unwrap();
            let k = m.n / 2;
            let down = |s: &Vec<[u8; 4]>| -> Vec<[u8; 4]> {
                let mut o = Vec::with_capacity(k * k);
                for y in 0..k {
                    for x in 0..k {
                        let g = |dx: usize, dy: usize| s[(y * 2 + dy) * m.n + x * 2 + dx];
                        let (p, q, r, t) = (g(0, 0), g(1, 0), g(0, 1), g(1, 1));
                        o.push(std::array::from_fn(|i| ((p[i] as u32 + q[i] as u32 + r[i] as u32 + t[i] as u32 + 2) / 4) as u8));
                    }
                }
                o
            };
            let (a, b) = (down(&m.a), down(&m.b));
            mips.push(Mip { n: k, a, b });
        }
        TexSet { size: n, mips }
    }
    /// Procedural set, or `assets/tex/<Name>_{color,normal,rough,height}.jpg` if present.
    pub fn load(t: T) -> TexSet {
        let (n, relief) = spec(t);
        if t == T::Signs {
            return crate::signs::build();
        }
        if let Some(s) = Self::from_files(t) {
            return s;
        }
        Self::build(n, relief, |p| texel(t, p))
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
