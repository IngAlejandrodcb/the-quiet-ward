//! Turns a hit into a surface: texture lookup, peeling layers, puddles, grime.
use world::noise::{Volume, smoothstep};
use world::*;

/// One mip level, interleaved so that a texel is one load: albedo as square roots, roughness, normal xy, height.
struct Level {
    n: usize,
    px: Vec<[u8; 8]>,
}
pub struct Textures {
    sets: Vec<Vec<Level>>,
    /// The mask volume with its first slice repeated at the end of every axis, so that lookups never wrap.
    vol: Vec<u8>,
    pub mats: Vec<Material>,
}
/// Cells per axis of the mask volume.
const V: usize = 64;

impl Textures {
    pub fn load() -> Self {
        use rayon::prelude::*;
        let root: [u8; 256] = std::array::from_fn(|i| (world::tex::to_linear(i as f32 / 255.0).sqrt() * 255.0 + 0.5) as u8);
        let pack = |s: TexSet| -> Vec<Level> {
            let px = |(a, b): (&[u8; 4], &[u8; 4])| [root[a[0] as usize], root[a[1] as usize], root[a[2] as usize], a[3], b[0], b[1], b[2], 0];
            s.mips.iter().map(|m| Level { n: m.n, px: m.a.iter().zip(&m.b).map(px).collect() }).collect()
        };
        let v = Volume::new(77);
        assert_eq!(v.n, V);
        let w = V + 1;
        Textures {
            sets: T::ALL.par_iter().map(|t| pack(TexSet::load(*t))).collect(),
            vol: (0..w * w * w).map(|i| v.data[((i / w / w) % V * V + i / w % w % V) * V + i % w % V]).collect(),
            mats: material::library(),
        }
    }
    /// Same field as `Volume::get`.
    #[inline]
    pub fn noise(&self, p: Vec3) -> f32 {
        const W: usize = V + 1;
        let q = (p - p.floor()) * V as f32;
        let (x, y, z) = ((q.x as usize).min(V - 1), (q.y as usize).min(V - 1), (q.z as usize).min(V - 1));
        let i = (z * W + y) * W + x;
        let c = &self.vol[i..i + W * W + W + 2];
        let g = |k: usize| vec4(c[k] as f32, c[k + W] as f32, c[k + W * W] as f32, c[k + W * W + W] as f32);
        let a = g(0);
        let a = a + (g(1) - a) * (q.x - x as f32);
        let (fy, fz) = (q.y - y as f32, q.z - z as f32);
        let (l, h) = (a.x + (a.y - a.x) * fy, a.z + (a.w - a.z) * fy);
        (l + (h - l) * fz) * (1.0 / 255.0)
    }
    /// Bilinear lookup: linear albedo, roughness, tangent-space normal xy, height.
    #[inline]
    fn get(&self, t: T, uv: Vec2, texels: f32) -> (Vec3, f32, Vec2, f32) {
        const K: f32 = 1.0 / 255.0;
        const SQUARE: [f32; 8] = [K * K, K * K, K * K, 0.0, 0.0, 0.0, 0.0, 0.0];
        const PLAIN: [f32; 8] = [0.0, 0.0, 0.0, K, 2.0 * K, 2.0 * K, K, 0.0];
        let s = &self.sets[t as usize];
        // `texels` is the footprint in uv units
        let lod = (texels * s[0].n as f32).max(1.0).log2() + 0.3;
        let m = &s[(lod as usize).min(s.len() - 1)];
        let n = m.n;
        let (x, y) = (uv.x * n as f32 - 0.5, uv.y * n as f32 - 0.5);
        let (xf, yf) = (x.floor(), y.floor());
        let (fx, fy) = (x - xf, y - yf);
        let mask = n - 1;
        let (x0, y0) = (xf as i32 as usize & mask, yf as i32 as usize & mask);
        let (x1, y1) = ((x0 + 1) & mask, (y0 + 1) & mask);
        let mut o = [0f32; 8];
        for (i, w) in [(y0 * n + x0, (1.0 - fx) * (1.0 - fy)), (y0 * n + x1, fx * (1.0 - fy)), (y1 * n + x0, (1.0 - fx) * fy), (y1 * n + x1, fx * fy)] {
            let p = &m.px[i];
            for k in 0..8 {
                let v = p[k] as f32;
                o[k] += v * (v * SQUARE[k] + PLAIN[k]) * w;
            }
        }
        (vec3(o[0], o[1], o[2]), o[3], vec2(o[4], o[5]) - 1.004, o[6])
    }
}

#[derive(Clone, Copy)]
pub struct Surf {
    pub p: Vec3,
    /// Geometric normal, facing the viewer.
    pub ng: Vec3,
    /// Interpolated vertex normal, and the same with the normal map applied.
    pub ns: Vec3,
    pub n: Vec3,
    pub albedo: Vec3,
    pub rough: f32,
    pub metal: f32,
    pub emit: Vec3,
    pub kind: Kind,
    pub mat: M,
    pub uv: Vec2,
}

/// `foot` = pixel footprint in metres at the hit.
#[allow(clippy::too_many_arguments)]
pub fn surface(tx: &Textures, m: M, p: Vec3, ng: Vec3, ns: Vec3, uv: Vec2, tan: Vec3, bit: Vec3, foot: f32, detail: bool) -> Surf {
    let mt = &tx.mats[m as usize];
    let mut s = Surf { p, ng, ns, n: ns, albedo: mt.tint, rough: 0.6, metal: mt.metal, emit: mt.emit, kind: mt.kind, mat: m, uv };
    if matches!(mt.kind, Kind::Glass | Kind::Water | Kind::Screen) {
        s.rough = mt.rough_mul;
        return s;
    }
    let (c, r, nr, h) = tx.get(mt.tex, uv * mt.uv, foot * mt.uv);
    s.albedo = mt.tint * c;
    s.rough = r * mt.rough_mul + mt.rough_add;
    let mut nt = nr * mt.bump;
    if let Some(l) = &mt.over {
        let mask = |q: Vec3| {
            let a = tx.noise(q * (l.scale / 8.0));
            let b = tx.noise(q * (l.scale * 5.3 / 8.0) + 0.37);
            a + 0.34 * (b - 0.5) + l.low * 0.45 * (1.0 - smoothstep(0.0, 1.2, q.y))
        };
        let thr = 0.5 + (0.5 - l.amount) * 0.72;
        let v = mask(p) + 0.10 * (h - 0.5);
        let d = (v - thr) * l.sharp;
        if d > -3.0 {
            let k = (d + 0.5).clamp(0.0, 1.0);
            if k > 0.0 {
                let (c2, r2, n2, h2) = tx.get(l.tex, uv * l.uv, foot * l.uv);
                let under = l.tint * c2 * (0.72 + 0.28 * smoothstep(0.2, 2.5, d)) * (0.85 + 0.3 * h2);
                s.albedo = s.albedo.lerp(under, k);
                s.rough = s.rough + (r2 - s.rough) * k;
                nt = nt.lerp(n2, k);
                if l.tex == T::Rust {
                    s.metal *= 1.0 - k;
                }
            }
            // raised, lit lip where the coat ends
            if detail && d < 3.0 && foot < 0.02 {
                let e = 0.004f32.max(foot);
                let v0 = mask(p);
                let g = vec2(mask(p + tan * e) - v0, mask(p + bit * e) - v0) * (l.sharp * l.lip / e);
                let w = (1.0 - (d - 0.2).abs() / 2.2).max(0.0);
                nt += g * w * 14.0;
                s.albedo *= 1.0 - 0.35 * (1.0 - (d - 1.0).abs()).max(0.0);
            }
        }
    }
    if mt.grime > 0.0 {
        let g = tx.noise(p * 0.09 + 0.21);
        let mut k = 0.75 * smoothstep(0.42, 0.85, g);
        if ng.y.abs() < 0.5 {
            // rising dirt and vertical runs
            k += 0.6 * (-p.y.max(0.0) / 0.22).exp();
            let st = tx.noise(vec3(p.x * 0.55, p.y * 0.035, p.z * 0.55));
            k += 0.55 * smoothstep(0.58, 0.85, st);
        }
        s.albedo *= Vec3::ONE.lerp(vec3(0.34, 0.27, 0.19), (k * mt.grime).min(1.0));
        s.rough += 0.12 * k * mt.grime;
    }
    let mut n = (tan * nt.x + bit * nt.y + ns * (1.0 - nt.length_squared().min(0.9)).sqrt()).normalize();
    if mt.wet > 0.0 && ng.y > 0.7 {
        let q = p * vec3(1.0, 0.0, 1.0);
        let v = tx.noise(q * 0.055 + 0.63) + 0.22 * (tx.noise(q * 0.31) - 0.5) - 0.22 * (h - 0.5);
        let d = v - (0.5 + (0.5 - mt.wet) * 0.72);
        let damp = smoothstep(-0.14, 0.02, d);
        let pool = smoothstep(0.0, 0.035, d);
        s.albedo *= 1.0 - 0.55 * damp;
        s.rough = s.rough * (1.0 - 0.45 * damp);
        s.rough += (0.035 - s.rough) * pool;
        n = n.lerp(ns, pool * 0.985).normalize();
    }
    s.rough = s.rough.clamp(0.03, 1.0);
    if n.dot(ng) < 0.02 {
        n = (n + ng * (0.04 - n.dot(ng))).normalize();
    }
    s.n = n;
    s
}
