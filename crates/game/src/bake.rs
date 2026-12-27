//! Irradiance probes: for every light, how much of it arrives at each grid point after one and two
//! bounces. Kept per light so lamps can go on and off without baking again.
use crate::bvh::*;
use world::noise::smoothstep;
use world::*;

const RAYS: usize = 80;
/// L1 spherical harmonics of incoming light, cosine-convolved and divided by pi:
/// reflected radiance of a surface with normal n is albedo * (c[0] + c[1..4] . n).
pub type Sh = [Vec3; 4];

#[derive(Clone, Copy, Debug, Default)]
pub struct Grid {
    pub lo: Vec3,
    pub step: Vec3,
    pub n: [usize; 3],
}
impl Grid {
    pub fn new(lo: Vec3, hi: Vec3, max: usize) -> Grid {
        let d = (hi - lo).max(Vec3::splat(0.5));
        let mut s = 0.65f32;
        let count = |s: f32| (d / s).ceil() + 1.0;
        while count(s).element_product() > max as f32 {
            s *= 1.06;
        }
        let n = count(s);
        Grid { lo, step: d / (n - 1.0), n: [n.x as usize, n.y as usize, n.z as usize] }
    }
    pub fn len(&self) -> usize {
        self.n[0] * self.n[1] * self.n[2]
    }
    fn pos(&self, i: usize) -> Vec3 {
        let (x, y, z) = (i % self.n[0], i / self.n[0] % self.n[1], i / (self.n[0] * self.n[1]));
        self.lo + self.step * vec3(x as f32, y as f32, z as f32)
    }
    fn sample(&self, sh: &[Sh], p: Vec3, n: Vec3) -> Vec3 {
        let q = ((p + n * self.step * 0.4 - self.lo) / self.step).max(Vec3::ZERO);
        let mut s = [Vec3::ZERO; 4];
        let f = q - q.floor();
        for k in 0..8 {
            let c = [k & 1, k >> 1 & 1, k >> 2];
            let id = |a: usize| (q[a] as usize + c[a]).min(self.n[a] - 1);
            let w: f32 = (0..3).map(|a| if c[a] == 1 { f[a] } else { 1.0 - f[a] }).product();
            let v = &sh[(id(2) * self.n[1] + id(1)) * self.n[0] + id(0)];
            (0..4).for_each(|i| s[i] += v[i] * w);
        }
        (s[0] + s[1] * n.x + s[2] * n.y + s[3] * n.z).max(Vec3::ZERO)
    }
}

/// Mean reflectance of a material, for bounces.
pub fn mean_albedo(m: &Material, tex: &[Vec3]) -> Vec3 {
    let mut c = m.tint * tex[m.tex as usize];
    if let Some(l) = &m.over {
        c = c.lerp(l.tint * tex[l.tex as usize] * 0.8, l.amount * 0.8);
    }
    c * (1.0 - m.metal * 0.4) * (1.0 - 0.18 * m.grime) * (1.0 - 0.4 * m.wet)
}

/// Unshadowed irradiance arriving from a light, and where to test for shadow.
pub fn arrive(l: &Light, p: Vec3, n: Vec3) -> Option<(Vec3, Vec3)> {
    let (to, e) = match l.kind {
        LightKind::Point { radius } => {
            let d = l.pos - p;
            let r2 = d.length_squared();
            (l.pos - d.normalize_or_zero() * radius, l.color / r2.max(radius * radius * 2.0 + 1e-3))
        }
        LightKind::Spot { cos_in, cos_out, .. } => {
            let d = l.pos - p;
            (l.pos, l.color * smoothstep(cos_out, cos_in, -d.normalize_or_zero().dot(l.dir)) / d.length_squared().max(1e-2))
        }
        LightKind::Rect { u, v } => {
            let d = l.pos - p;
            let a = 4.0 * u.cross(v).length();
            (l.pos, l.color * (-d.normalize_or_zero().dot(l.dir)).max(0.0) * a / d.length_squared().max(a * 0.05))
        }
        LightKind::Sun { .. } => (p - l.dir * 200.0, l.color),
    };
    let e = e * (to - p).normalize_or_zero().dot(n).max(0.0);
    (e.max_element() > 1e-5).then_some((to, e))
}

#[derive(Clone, Copy)]
struct Seen {
    p: Vec3,
    n: Vec3,
    /// Reflectance; negative x marks sky or nothing.
    a: Vec3,
    emit: Vec3,
    glow: u16,
}

/// Resumable bake: call `step` until it returns true.
pub struct Baker {
    pub grid: Grid,
    /// Channel 0 is sky and always-on emission, then one per light.
    pub chan: Vec<Vec<Sh>>,
    lights: Vec<Light>,
    /// Channel for each glow name.
    glow_chan: Vec<usize>,
    env: Env,
    albedo: Vec<Vec3>,
    emit: Vec<Vec3>,
    dirs: Vec<Vec3>,
    seen: Vec<Seen>,
    good: Vec<bool>,
    /// Second bounce of the channel being worked on.
    extra: Vec<Sh>,
    phase: usize,
    at: usize,
}

impl Baker {
    pub fn new(set: &Set, glows: &[String], lo: Vec3, hi: Vec3, mats: &[Material], tex: &[Vec3], max: usize) -> Baker {
        let grid = Grid::new(lo - 0.02, hi + 0.02, max);
        let mut chan = vec![vec![[Vec3::ZERO; 4]; grid.len()]; 1 + set.lights.len()];
        let mut glow_chan = vec![0];
        for g in &glows[1..] {
            // glowing things whose light exists are already counted by that light
            glow_chan.push(match set.lights.iter().position(|l| l.name == *g) {
                Some(_) => usize::MAX,
                None => {
                    chan.push(vec![[Vec3::ZERO; 4]; grid.len()]);
                    chan.len() - 1
                }
            });
        }
        let dirs = (0..RAYS)
            .map(|i| {
                let y = 1.0 - (i as f32 + 0.5) * 2.0 / RAYS as f32;
                let (s, c) = (i as f32 * 2.399963).sin_cos();
                let r = (1.0 - y * y).sqrt();
                vec3(r * c, y, r * s)
            })
            .collect();
        Baker {
            grid,
            chan,
            lights: set.lights.clone(),
            glow_chan,
            env: set.env,
            albedo: mats.iter().map(|m| mean_albedo(m, tex)).collect(),
            emit: mats.iter().map(|m| m.emit).collect(),
            dirs,
            seen: vec![],
            good: vec![true; grid.len()],
            extra: vec![],
            phase: 0,
            at: 0,
        }
    }
    /// Work items: gather all probes, then two bounces per channel.
    pub fn progress(&self) -> f32 {
        let n = 1 + self.chan.len() * 2;
        (self.phase as f32 + self.at as f32 / self.grid.len() as f32) / n as f32
    }
    /// Which glow channel index a glow name drives: (chan, glow id) pairs for emitters without a light.
    pub fn glow_channels(&self) -> Vec<(usize, usize)> {
        self.glow_chan.iter().enumerate().skip(1).filter(|g| *g.1 != usize::MAX).map(|(i, c)| (*c, i)).collect()
    }
    fn gather(&self, bvh: &Bvh, i: usize) -> (Vec<Seen>, usize) {
        let p = self.grid.pos(i);
        let mut back = 0;
        let v = self
            .dirs
            .iter()
            .map(|d| match bvh.hit(p, *d, 1e4) {
                Some(h) => {
                    back += h.back as usize;
                    Seen { p: h.p, n: h.n, a: self.albedo[h.m as usize], emit: self.emit[h.m as usize], glow: h.glow }
                }
                None => Seen { p, n: *d, a: Vec3::NEG_ONE, emit: self.env.horizon.lerp(self.env.zenith, d.y.max(0.0).powf(0.45)), glow: 0 },
            })
            .collect();
        (v, back)
    }
    fn bounce(&self, bvh: &Bvh, i: usize, ch: usize, second: bool) -> Sh {
        let mut sh = [Vec3::ZERO; 4];
        for (d, s) in self.dirs.iter().zip(&self.seen[i * RAYS..]) {
            let mut l = Vec3::ZERO;
            if s.a.x < 0.0 {
                if ch == 0 && !second {
                    l = s.emit;
                }
            } else if !second {
                if self.glow_chan[s.glow as usize] == ch {
                    l = s.emit;
                }
                if ch >= 1 && ch <= self.lights.len() {
                    let o = s.p + s.n * 2e-3;
                    if let Some((to, e)) = arrive(&self.lights[ch - 1], o, s.n) {
                        if !bvh.blocked(o, to) {
                            l += s.a * e / std::f32::consts::PI;
                        }
                    }
                }
            } else {
                l = s.a * self.grid.sample(&self.chan[ch], s.p, s.n);
            }
            let l = l.min(Vec3::splat(6.0));
            sh[0] += l;
            sh[1] += l * d.x * 2.0;
            sh[2] += l * d.y * 2.0;
            sh[3] += l * d.z * 2.0;
        }
        sh.map(|c| c / RAYS as f32)
    }
    /// Process up to `n` probes; true when the bake is finished.
    pub fn step(&mut self, bvh: &Bvh, n: usize) -> bool {
        let total = self.grid.len();
        let r = self.at..(self.at + n).min(total);
        if self.phase == 0 {
            for (i, (s, back)) in r.clone().zip(parallel(r.clone(), |i| self.gather(bvh, i))) {
                self.seen.extend(s);
                self.good[i] = back * 4 < RAYS;
            }
        } else {
            let ch = (self.phase - 1) / 2;
            let second = (self.phase - 1) % 2 == 1;
            let out = parallel(r.clone(), |i| self.bounce(bvh, i, ch, second));
            if second {
                self.extra.extend(out);
            } else {
                self.chan[ch][r.clone()].copy_from_slice(&out);
            }
        }
        self.at = r.end;
        if self.at < total {
            return false;
        }
        self.at = 0;
        if self.phase == 0 && self.good.iter().filter(|g| **g).count() * 3 < total {
            self.good.fill(true); // geometry with unreliable facing
        }
        if self.phase > 0 {
            let ch = (self.phase - 1) / 2;
            // empty after the first bounce
            for (c, e) in self.chan[ch].iter_mut().zip(self.extra.drain(..)) {
                (0..4).for_each(|k| c[k] += e[k]);
            }
            self.heal(ch);
        }
        self.phase += 1;
        self.phase > self.chan.len() * 2
    }
    /// Probes stuck inside walls borrow from their neighbours.
    fn heal(&mut self, ch: usize) {
        let g = self.grid;
        let mut ok = self.good.clone();
        for _ in 0..4 {
            let prev = ok.clone();
            for i in (0..g.len()).filter(|i| !prev[*i]) {
                let (x, y, z) = (i % g.n[0], i / g.n[0] % g.n[1], i / (g.n[0] * g.n[1]));
                let (mut s, mut n) = ([Vec3::ZERO; 4], 0.0);
                for dz in z.saturating_sub(1)..(z + 2).min(g.n[2]) {
                    for dy in y.saturating_sub(1)..(y + 2).min(g.n[1]) {
                        for dx in x.saturating_sub(1)..(x + 2).min(g.n[0]) {
                            let j = (dz * g.n[1] + dy) * g.n[0] + dx;
                            if prev[j] {
                                (0..4).for_each(|k| s[k] += self.chan[ch][j][k]);
                                n += 1.0;
                            }
                        }
                    }
                }
                self.chan[ch][i] = if n > 0.0 { s.map(|c| c / n) } else { [Vec3::ZERO; 4] };
                ok[i] = n > 0.0;
            }
        }
    }
}

/// Map a range on all cores (one after the other in the browser).
pub fn parallel<R: Send>(r: std::ops::Range<usize>, f: impl Fn(usize) -> R + Sync) -> Vec<R> {
    #[cfg(target_arch = "wasm32")]
    return r.map(f).collect();
    #[cfg(not(target_arch = "wasm32"))]
    {
        let n = std::thread::available_parallelism().map_or(1, |n| n.get()).min(r.len().max(1));
        let size = r.len().div_ceil(n);
        std::thread::scope(|s| {
            let f = &f;
            let parts: Vec<_> = (0..n).map(|k| {
                let q = (r.start + k * size).min(r.end)..(r.start + (k + 1) * size).min(r.end);
                s.spawn(move || q.map(f).collect::<Vec<_>>())
            }).collect();
            parts.into_iter().flat_map(|p| p.join().unwrap()).collect()
        })
    }
}
