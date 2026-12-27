//! Path integrator, light sampling and volumetric beam.
use crate::bvh::*;
use crate::shade::*;
use rayon::prelude::*;
use std::collections::HashMap;
use std::f32::consts::{PI, TAU};
use std::sync::Arc;
use world::noise::{hash, smoothstep, unit};
use world::*;

#[derive(Clone, Copy, Debug)]
pub struct Opts {
    pub w: usize,
    pub h: usize,
    pub spp: u32,
    /// Light bounces after the first hit.
    pub bounces: u32,
    /// How many of the `spp` samples follow diffuse and dull reflections (0 = all). Direct light and mirrors always get all of them.
    pub gi: u32,
    /// Fog samples per half-resolution pixel.
    pub fog: u32,
    /// Shutter as a fraction of the frame interval (0.5 = 180 degrees).
    pub shutter: f32,
    pub seed: u32,
}
impl Default for Opts {
    fn default() -> Self {
        Opts { w: 960, h: 540, spp: 8, bounces: 2, gi: 0, fog: 6, shutter: 0.5, seed: 0 }
    }
}

/// Linear HDR image plus the guides the denoiser and the temporal filter need.
pub struct Buffers {
    pub w: usize,
    pub h: usize,
    pub color: Vec<Vec3>,
    pub albedo: Vec<Vec3>,
    pub normal: Vec<Vec3>,
    pub depth: Vec<f32>,
    /// In-scattered light (already includes extinction) and transmittance, full resolution.
    pub fog: Vec<Vec4>,
}

/// A set, ready to trace.
pub struct Tracer {
    pub set: Set,
    pub tx: Arc<Textures>,
    meshes: Vec<Mesh>,
    blas: Vec<Blas>,
    /// (object index or none for merged statics, mesh, vis, glow name, base transform)
    slots: Vec<(Option<usize>, usize, u8, String, Affine3A)>,
    inst: Vec<Inst>,
    tlas: Tlas,
    lights: Vec<Light>,
    /// Lights named `mirror_*`: they exist only in reflections.
    mirror_lights: Vec<Light>,
    /// CRT picture, linear, row-major.
    pub screen: Option<(usize, usize, Vec<Vec3>)>,
}

impl Tracer {
    pub fn new(set: Set, tx: Arc<Textures>) -> Tracer {
        assert!(is_x86_feature_detected!("avx2") && is_x86_feature_detected!("fma"), "the film renderer needs AVX2 and FMA");
        let mut meshes: Vec<Mesh> = vec![];
        let mut slots = vec![];
        let mut merged: HashMap<(u8, String), usize> = HashMap::new();
        let mut used: HashMap<usize, usize> = HashMap::new();
        for (i, o) in set.objects.iter().enumerate() {
            if o.dynamic {
                let id = *used.entry(o.mesh).or_insert_with(|| {
                    meshes.push(set.meshes[o.mesh].clone());
                    meshes.len() - 1
                });
                slots.push((Some(i), id, o.vis, o.glow.clone(), o.xf));
            } else {
                let id = *merged.entry((o.vis, o.glow.clone())).or_insert_with(|| {
                    meshes.push(Mesh::new());
                    slots.push((None, meshes.len() - 1, o.vis, o.glow.clone(), Affine3A::IDENTITY));
                    meshes.len() - 1
                });
                meshes[id].add(&set.meshes[o.mesh], o.xf);
            }
        }
        let blas = meshes.iter().map(|m| Blas::new(&m.t.iter().map(|t| t.map(|i| m.v[i as usize].p)).collect::<Vec<_>>())).collect();
        Tracer { set, tx, meshes, blas, slots, inst: vec![], tlas: Tlas::new(&[], &[]), lights: vec![], mirror_lights: vec![], screen: None }
    }
    pub fn triangles(&self) -> usize {
        self.meshes.iter().map(|m| m.t.len()).sum()
    }
    /// Apply a frame's moves and light levels.
    pub fn pose(&mut self, f: &Frame) {
        let moves: HashMap<&str, Affine3A> = f.moves.iter().map(|m| (m.0.as_str(), m.1)).collect();
        let shows: HashMap<&str, u8> = f.shows.iter().map(|m| (m.0.as_str(), m.1)).collect();
        let levels: HashMap<&str, f32> = f.levels.iter().map(|m| (m.0.as_str(), m.1)).collect();
        self.lights = self.set.lights.clone();
        for l in &mut self.lights {
            l.level = *levels.get(l.name.as_str()).unwrap_or(&l.level);
        }
        let level = |n: &str| -> f32 {
            if n.is_empty() {
                return 1.0;
            }
            levels.get(n).copied().or_else(|| self.lights.iter().find(|l| l.name == n).map(|l| l.level)).unwrap_or(1.0)
        };
        self.inst = self
            .slots
            .iter()
            .map(|(o, mesh, vis, glow, base)| {
                let name = o.map(|i| self.set.objects[i].name.as_str()).unwrap_or("");
                let x = if name.is_empty() { *base } else { *moves.get(name).unwrap_or(base) };
                let v = if name.is_empty() { *vis } else { *shows.get(name).unwrap_or(vis) };
                let v = if v == vis::MIRROR_ONLY && glow.is_empty() { v | vis::MIRROR_WORLD } else { v };
                Inst { blas: *mesh, to_local: x.inverse(), to_world: x, vis: v, glow: level(glow), has_light: !glow.is_empty() && self.lights.iter().any(|l| l.name == *glow) }
            })
            .collect();
        self.lights.retain(|l| l.level > 1e-4);
        (self.mirror_lights, self.lights) = std::mem::take(&mut self.lights).into_iter().partition(|l| l.name.starts_with("mirror_"));
        self.tlas = Tlas::new(&self.inst, &self.blas);
    }
    #[inline]
    fn hit(&self, r: &Ray, mask: u8) -> Option<Hit> {
        self.tlas.hit(&self.inst, &self.blas, r, mask)
    }
    #[inline]
    fn blocked(&self, o: Vec3, to: Vec3, mask: u8) -> bool {
        let d = to - o;
        let l = d.length();
        self.tlas.blocked(&self.inst, &self.blas, &Ray { o, d: d / l, tmin: 1e-4, tmax: l - 2e-3 }, mask)
    }
    fn surf(&self, r: &Ray, h: &Hit, spread: f32, detail: bool) -> (Surf, f32, bool) {
        let i = &self.inst[h.inst as usize];
        let m = &self.meshes[i.blas];
        let t = m.t[h.prim as usize];
        let [a, b, c] = t.map(|k| m.v[k as usize]);
        let w = 1.0 - h.u - h.v;
        let (e1, e2) = (b.p - a.p, c.p - a.p);
        let nm = |n: Vec3| Vec3::from(i.to_local.matrix3.transpose() * Vec3A::from(n)).normalize_or(Vec3::Y);
        let mut ng = nm(e1.cross(e2).normalize_or(Vec3::Y));
        let mut n = nm(a.n * w + b.n * h.u + c.n * h.v);
        if ng.dot(n) < 0.0 {
            n = -n;
        }
        let back = ng.dot(r.d) > 0.0;
        if back {
            ng = -ng;
            n = -n;
        }
        if n.dot(ng) < 0.05 {
            n = ng;
        }
        let uv = a.uv * w + b.uv * h.u + c.uv * h.v;
        let (d1, d2) = (b.uv - a.uv, c.uv - a.uv);
        let det = d1.x * d2.y - d2.x * d1.y;
        let tan = if det.abs() > 1e-12 { (e1 * d2.y - e2 * d1.y) / det } else { n.any_orthonormal_vector() };
        let tan = i.to_world.transform_vector3(tan);
        let tan = (tan - n * n.dot(tan)).normalize_or(n.any_orthonormal_vector());
        let mut bit = n.cross(tan);
        if det.abs() > 1e-12 {
            let bt = i.to_world.transform_vector3((e2 * d1.x - e1 * d2.x) / det);
            if bt.dot(bit) < 0.0 {
                bit = -bit;
            }
        }
        // hit point from barycentrics is more accurate than o + t d
        let p = i.to_world.transform_point3(a.p * w + b.p * h.u + c.p * h.v);
        let foot = h.t * spread / ng.dot(-r.d).abs().max(0.15);
        (surface(&self.tx, m.m[h.prim as usize], p, ng, n, uv, tan, bit, foot, detail), i.glow, i.has_light)
    }
}

/// Low-discrepancy sampler: Cranley-Patterson rotated R-sequence per pixel.
struct Smp {
    h: u32,
    i: u32,
    dim: u32,
}
impl Smp {
    #[inline]
    fn next(&mut self) -> f32 {
        const A: [f64; 4] = [0.8566748838545029, 0.733891856627126, 0.6287067210378087, 0.5385972572236101];
        let d = self.dim;
        self.dim += 1;
        let r = unit(hash(self.h ^ d.wrapping_mul(0x9e3779b9)));
        if d < 16 {
            // new decorrelated 4D block every four dimensions
            let j = if d < 4 { self.i } else { hash(self.i.wrapping_mul(0x2545f491) ^ (d / 4)) & 0xffff };
            ((r as f64 + (j as f64 + 1.0) * A[(d & 3) as usize]).fract() as f32).min(0.999999)
        } else {
            unit(hash(self.h ^ self.i.wrapping_mul(0x51d7348d) ^ d.wrapping_mul(0x85ebca6b)))
        }
    }
    #[inline]
    fn two(&mut self) -> (f32, f32) {
        (self.next(), self.next())
    }
}

#[inline]
fn basis(n: Vec3) -> (Vec3, Vec3) {
    n.any_orthonormal_pair()
}
#[inline]
fn disk(a: f32, b: f32) -> (f32, f32) {
    let (s, c) = (b * TAU).sin_cos();
    let r = a.sqrt();
    (r * c, r * s)
}
#[inline]
pub fn lum(c: Vec3) -> f32 {
    c.dot(vec3(0.2126, 0.7152, 0.0722))
}

/// Diffuse + GGX response times cosine, for light arriving along `l`.
#[inline]
fn brdf(s: &Surf, v: Vec3, l: Vec3) -> Vec3 {
    let nl = s.n.dot(l);
    if nl <= 0.0 || s.ng.dot(l) <= 0.0 {
        return Vec3::ZERO;
    }
    let nv = s.n.dot(v).max(0.02);
    let h = (v + l).normalize_or(s.n);
    let (nh, vh) = (s.n.dot(h).max(0.0), v.dot(h).max(0.0));
    let f0 = Vec3::splat(0.04).lerp(s.albedo, s.metal);
    let f = f0 + (Vec3::ONE - f0) * (1.0 - vh).powi(5);
    let a = (s.rough * s.rough).max(0.002);
    let a2 = a * a;
    let d = a2 / (PI * (nh * nh * (a2 - 1.0) + 1.0).powi(2));
    let g = 0.5 / (nl * (nv * nv * (1.0 - a2) + a2).sqrt() + nv * (nl * nl * (1.0 - a2) + a2).sqrt());
    let mut c = s.albedo * (1.0 - s.metal) * (Vec3::ONE - f) / PI + f * (d * g);
    if s.kind == Kind::Cloth {
        c += s.albedo * (0.35 * (1.0 - nh * nh).max(0.0).powf(1.5) * (1.0 - nv).powi(2)) / PI;
    }
    c * nl
}

struct Dl {
    l: Vec3,
    /// Point to test visibility against.
    to: Vec3,
    e: Vec3,
}

fn sample_light(l: &Light, p: Vec3, u: (f32, f32)) -> Option<Dl> {
    let c = l.color * l.level;
    match l.kind {
        LightKind::Point { radius } => {
            let d = l.pos - p;
            let n = d.normalize_or(Vec3::Y);
            let (t, b) = basis(n);
            let (x, y) = disk(u.0, u.1);
            let q = l.pos + (t * x + b * y) * radius;
            let d = q - p;
            let r2 = d.length_squared().max(radius * radius * 2.0 + 1e-3);
            let dn = d.normalize();
            Some(Dl { l: dn, to: q - dn * radius, e: c / r2 })
        }
        LightKind::Spot { radius, cos_in, cos_out } => {
            let n = (l.pos - p).normalize_or(Vec3::Y);
            let (t, b) = basis(n);
            let (x, y) = disk(u.0, u.1);
            let q = l.pos + (t * x + b * y) * radius;
            let d = q - p;
            let dn = d.normalize();
            let k = smoothstep(cos_out, cos_in, -dn.dot(l.dir));
            (k > 0.0).then(|| Dl { l: dn, to: q, e: c * k / d.length_squared().max(radius * radius * 2.0 + 1e-3) })
        }
        LightKind::Rect { u: hu, v: hv } => {
            let q = l.pos + hu * (u.0 * 2.0 - 1.0) + hv * (u.1 * 2.0 - 1.0);
            let d = q - p;
            let dn = d.normalize_or(Vec3::Y);
            let k = -dn.dot(l.dir);
            let area = 4.0 * hu.cross(hv).length();
            (k > 0.0).then(|| Dl { l: dn, to: q, e: c * k * area / d.length_squared().max(area * 0.05) })
        }
        LightKind::Sun { spread } => {
            let (t, b) = basis(-l.dir);
            let (x, y) = disk(u.0, u.1);
            let dn = (-l.dir + (t * x + b * y) * spread).normalize();
            Some(Dl { l: dn, to: p + dn * 200.0, e: c })
        }
    }
}
#[inline]
fn torch_at(t: &Torch, p: Vec3, u: (f32, f32)) -> Option<Dl> {
    if t.level <= 0.0 {
        return None;
    }
    let n = t.dir;
    let (a, b) = basis(n);
    let (x, y) = disk(u.0, u.1);
    let q = t.pos + (a * x + b * y) * 0.022;
    let d = q - p;
    let r2 = d.length_squared();
    let dn = d / r2.sqrt();
    let k = Torch::cookie(-dn.dot(t.dir));
    (k > 1e-4).then(|| Dl { l: dn, to: q, e: Torch::COLOR * (t.level * k / (r2 + 0.25)) })
}

struct Ctx<'a> {
    t: &'a Tracer,
    f: &'a Frame,
    o: &'a Opts,
}

impl Ctx<'_> {
    fn sky(&self, d: Vec3) -> Vec3 {
        let e = &self.t.set.env;
        e.horizon.lerp(e.zenith, d.y.max(0.0).powf(0.45))
    }
    /// Direct light: the torch every time, plus one other light chosen by its unshadowed effect.
    /// `mirrored`: seen in a reflection, where the `mirror_*` lights and their figures are real.
    fn direct(&self, s: &Surf, v: Vec3, mirrored: bool, q: &mut Smp) -> Vec3 {
        let shadow = if mirrored { vis::SHADOW | vis::MIRROR_WORLD } else { vis::SHADOW };
        let mut out = Vec3::ZERO;
        let o = s.p + s.ng * 1e-3;
        let u = q.two();
        if let Some(d) = torch_at(&self.f.torch, s.p, u) {
            let c = brdf(s, v, d.l) * d.e;
            if lum(c) > 2e-5 && !self.t.blocked(o, d.to, shadow) {
                out += c;
            }
        }
        let u = q.two();
        let mut pick = q.next();
        let (mut sum, mut best) = (0.0, None);
        let extra: &[Light] = if mirrored { &self.t.mirror_lights } else { &[] };
        for l in self.t.lights.iter().chain(extra) {
            if let Some(d) = sample_light(l, s.p, u) {
                let c = brdf(s, v, d.l) * d.e;
                let w = lum(c);
                if w > 1e-6 {
                    sum += w;
                    let k = w / sum;
                    if pick < k {
                        pick /= k;
                        best = Some((c, w, d.to));
                    } else {
                        pick = (pick - k) / (1.0 - k).max(1e-6);
                    }
                }
            }
        }
        if let Some((c, w, to)) = best {
            if !self.t.blocked(o, to, shadow) {
                out += c * (sum / w);
            }
        }
        out
    }
    fn water_normal(&self, p: Vec3, n: Vec3) -> Vec3 {
        let t = self.f.time;
        let mut g = vec2(0.0, 0.0);
        for (c, age, k) in &self.f.ripple {
            let d = vec2(p.x - c.x, p.z - c.z);
            let r = d.length().max(1e-3);
            let front = age * 0.55;
            let env = (-((r - front * 0.7) / (0.10 + 0.25 * front)).powi(2)).exp() * (-age * 0.7).exp();
            g += d / r * ((r - front) * 42.0).cos() * env * *k * 0.35;
        }
        let v = &self.t.tx;
        let q = p * 0.35;
        let a = v.noise(q + vec3(t * 0.010, 0.0, t * 0.007)) - v.noise(q + vec3(0.012 + t * 0.010, 0.0, t * 0.007));
        let b = v.noise(q + vec3(t * 0.010, 0.0, t * 0.007)) - v.noise(q + vec3(t * 0.010, 0.0, 0.012 + t * 0.007));
        g += vec2(a, b) * 0.05;
        (n + vec3(g.x, 0.0, g.y)).normalize()
    }

    /// Radiance along a camera ray, what came by way of a dull surface apart from the rest (left out unless `gi`).
    /// Also returns guides: albedo, normal, distance.
    fn path(&self, mut r: Ray, spread: f32, gi: bool, q: &mut Smp) -> (Vec3, Vec3, Vec3, Vec3, f32) {
        let (mut l, mut th) = (Vec3::ZERO, Vec3::ONE);
        // light gathered before the first dull bounce, once there has been one
        let mut first = None;
        let (mut ga, mut gn, mut gd) = (Vec3::ONE, Vec3::ZERO, 1e4f32);
        let mut guide = true;
        let mut mask = vis::CAMERA;
        // still looking along an unbroken chain of mirrors / have we been through one
        let (mut pure, mut mirrored) = (true, false);
        let mut spec = true;
        let mut dist = 0.0;
        let mut b = 0;
        let mut through = 0;
        while b <= self.o.bounces {
            let Some(h) = self.t.hit(&r, mask) else {
                l += th * self.sky(r.d);
                if guide {
                    ga = Vec3::ZERO;
                }
                break;
            };
            dist += h.t;
            let (s, glow, has_light) = self.t.surf(&Ray { tmax: h.t, ..r }, &h, spread * dist / h.t, b == 0);
            let v = -r.d;
            if gd > 9e3 {
                gd = dist;
            }
            if s.kind == Kind::Screen {
                if let Some((w, hh, px)) = &self.t.screen {
                    let (x, y) = ((s.uv.x.clamp(0.0, 0.9999) * *w as f32) as usize, (s.uv.y.clamp(0.0, 0.9999) * *hh as f32) as usize);
                    if spec || !has_light {
                        l += th * px[y * w + x] * glow;
                    }
                    if guide {
                        ga = (px[y * w + x] * glow).min(Vec3::ONE);
                        gn = s.n;
                        guide = false;
                    }
                }
            }
            if s.emit != Vec3::ZERO && (spec || !has_light) {
                l += th * s.emit * glow;
                if guide {
                    ga = Vec3::ONE;
                    gn = s.n;
                }
                break;
            }
            if s.kind == Kind::Glass {
                let f = 0.04 + 0.96 * (1.0 - s.n.dot(v).abs()).powi(5);
                if q.next() < f {
                    r = Ray { o: s.p + s.ng * 1e-3, d: r.d - 2.0 * r.d.dot(s.n) * s.n, tmin: 0.0, tmax: 1e5 };
                    mask = vis::REFLECT;
                    mirrored |= pure;
                    b += 1;
                } else {
                    th *= s.albedo;
                    r = Ray { o: s.p - s.ng * 1e-3, d: r.d, tmin: 0.0, tmax: 1e5 };
                    through += 1;
                    if through > 6 {
                        b += 1;
                    }
                }
                continue;
            }
            if s.kind == Kind::Water {
                let n = self.water_normal(s.p, s.n);
                let f = 0.02 + 0.98 * (1.0 - n.dot(v).max(0.0)).powi(5);
                // glint of the torch on the ripples
                let glossy = Surf { n, rough: 0.09, albedo: Vec3::ZERO, ..s };
                l += th * self.direct(&glossy, v, mirrored, q);
                let pr = f.clamp(0.35, 0.9);
                if q.next() < pr {
                    let d = r.d - 2.0 * r.d.dot(n) * n;
                    th *= f / pr;
                    r = Ray { o: s.p + s.ng * 1e-3, d: vec3(d.x, d.y.abs().max(1e-3), d.z).normalize(), tmin: 0.0, tmax: 1e5 };
                    mask = vis::REFLECT;
                    mirrored |= pure;
                    spec = true;
                    b += 1;
                    continue;
                }
                th *= (1.0 - f) / (1.0 - pr);
            }
            if guide {
                ga = s.albedo * (1.0 - s.metal) + Vec3::splat(0.04 + 0.6 * s.metal);
                gn = s.n;
                guide = false;
            }
            let mut d = th * self.direct(&s, v, mirrored, q);
            if b > 0 {
                // tame fireflies on indirect light
                let m = lum(d);
                if m > 1.5 {
                    d *= 1.5 / m;
                }
            }
            l += d + th * s.albedo * self.t.set.env.ambient;
            if b == self.o.bounces {
                break;
            }
            // choose specular or diffuse continuation
            let f0 = Vec3::splat(0.04).lerp(s.albedo, s.metal);
            let fr = f0 + (Vec3::ONE - f0) * (1.0 - s.n.dot(v).max(0.0)).powi(5) * (1.0 - s.rough * 0.8);
            let (ls, ld) = (lum(fr), lum(s.albedo) * (1.0 - s.metal));
            let ps = if ls + ld <= 1e-5 { break } else { (ls / (ls + ld)).clamp(0.08, 0.95) };
            let u = q.two();
            if q.next() < ps {
                let a = s.rough * s.rough;
                let (t, bt) = basis(s.n);
                let ct = ((1.0 - u.0) / (1.0 + (a * a - 1.0) * u.0)).max(0.0).sqrt();
                let st = (1.0 - ct * ct).max(0.0).sqrt();
                let (sp, cp) = (u.1 * TAU).sin_cos();
                let h = (t * (st * cp) + bt * (st * sp) + s.n * ct).normalize();
                let d = (2.0 * v.dot(h) * h - v).normalize();
                if d.dot(s.ng) <= 0.0 {
                    break;
                }
                let nl = s.n.dot(d).max(0.0);
                let k = a * 0.5 + 0.03;
                let g = nl / (nl * (1.0 - k) + k);
                th *= fr * (g / ps);
                spec = s.rough < 0.3;
                if !spec && first.is_none() {
                    if !gi {
                        break;
                    }
                    first = Some(std::mem::take(&mut l));
                }
                mask = if spec { vis::REFLECT } else { vis::GI };
                pure &= spec;
                mirrored |= pure;
                r = Ray { o: s.p + s.ng * 1e-3, d, tmin: 0.0, tmax: 1e5 };
            } else {
                let (x, y) = disk(u.0, u.1);
                let (t, bt) = basis(s.n);
                let d = (t * x + bt * y + s.n * (1.0 - x * x - y * y).max(0.0).sqrt()).normalize();
                if d.dot(s.ng) <= 0.0 {
                    break;
                }
                th *= s.albedo * (1.0 - s.metal) * (Vec3::ONE - fr) / (1.0 - ps);
                spec = false;
                if first.is_none() {
                    if !gi {
                        break;
                    }
                    first = Some(std::mem::take(&mut l));
                }
                mask = if mirrored { vis::GI | vis::MIRROR_WORLD } else { vis::GI };
                pure = false;
                r = Ray { o: s.p + s.ng * 1e-3, d, tmin: 0.0, tmax: 1e5 };
            }
            b += 1;
            let m = th.max_element();
            if m < 0.12 {
                if q.next() * 0.12 > m {
                    break;
                }
                th *= 0.12 / m;
            }
        }
        if !l.is_finite() {
            l = Vec3::ZERO;
        }
        let (l, dull) = first.map_or((l, Vec3::ZERO), |f| (f, l));
        (l, dull, ga.min(Vec3::ONE), gn, gd)
    }

    /// Single scattering along the view ray: equiangular samples towards the torch, uniform for room lights.
    fn beam(&self, r: &Ray, tmax: f32, q: &mut Smp) -> Vec4 {
        let env = &self.t.set.env;
        let sig = env.fog * self.f.fog_mul;
        let tmax = tmax.min(40.0);
        if sig <= 0.0 {
            return vec4(0.0, 0.0, 0.0, 1.0);
        }
        let n = self.o.fog.max(1);
        let mut l = Vec3::ZERO;
        let tx = &self.t.tx;
        let dens = |p: Vec3| {
            let w = p * 0.06 + vec3(self.f.time * 0.004, -self.f.time * 0.002, self.f.time * 0.003);
            0.35 + 1.3 * tx.noise(w) * tx.noise(w * 3.1 + 0.4) * 2.0
        };
        let phase = |c: f32| {
            let g = 0.35f32;
            0.5 / (4.0 * PI) + 0.5 * (1.0 - g * g) / (4.0 * PI * (1.0 + g * g - 2.0 * g * c).powf(1.5))
        };
        let torch = &self.f.torch;
        // equiangular set-up about the torch
        let delta = (torch.pos - r.o).dot(r.d);
        let dd = r.o.distance_squared(torch.pos).max(delta * delta) - delta * delta;
        let dd = dd.max(0.01).sqrt();
        let (ta, tb) = ((-delta).atan2(dd), (tmax - delta).atan2(dd));
        let j = q.next();
        for i in 0..n {
            let u = (i as f32 + j) / n as f32;
            if torch.level > 0.0 {
                let t = delta + dd * (ta + (tb - ta) * u).tan();
                if t > 0.0 && t < tmax {
                    let p = r.o + r.d * t;
                    let pdf = dd / ((tb - ta) * (dd * dd + (t - delta) * (t - delta)));
                    if let Some(d) = torch_at(torch, p, (0.5, 0.0)) {
                        // keep haze off the lens
                        let fade = smoothstep(0.3, 1.6, t);
                        let c = d.e * (phase(-d.l.dot(r.d) * -1.0) * dens(p) * sig * (-sig * t).exp() * fade / (pdf * n as f32));
                        if lum(c) > 1e-6 && !self.t.blocked(p, d.to, vis::SHADOW) {
                            l += c;
                        }
                    }
                }
            }
            if !self.t.lights.is_empty() {
                let t = tmax * u;
                let p = r.o + r.d * t;
                let k = ((q.next() * self.t.lights.len() as f32) as usize).min(self.t.lights.len() - 1);
                if let Some(d) = sample_light(&self.t.lights[k], p, q.two()) {
                    let c = d.e * (phase(d.l.dot(r.d)) * dens(p) * sig * (-sig * t).exp() * tmax * self.t.lights.len() as f32 / n as f32);
                    let c = c * (0.4 / lum(c).max(0.4));
                    if lum(c) > 1e-6 && !self.t.blocked(p, d.to, vis::SHADOW) {
                        l += c;
                    }
                }
            }
        }
        let tr = (-sig * tmax).exp();
        l = l * env.fog_tint + env.fog_tint * env.ambient * (1.0 - tr);
        if !l.is_finite() {
            l = Vec3::ZERO;
        }
        l.extend(tr)
    }
}

pub fn cam_ray(c: &Camera, w: usize, h: usize, x: f32, y: f32, lens: (f32, f32)) -> Ray {
    let k = (c.fov * 0.5).tan();
    let asp = w as f32 / h as f32;
    let d = vec3((x / w as f32 * 2.0 - 1.0) * k * asp, (1.0 - y / h as f32 * 2.0) * k, -1.0);
    if c.aperture > 0.0 {
        let (a, b) = disk(lens.0, lens.1);
        let o = vec3(a, b, 0.0) * c.aperture;
        let t = d * c.focus;
        return Ray { o: c.pos + c.rot * o, d: (c.rot * (t - o)).normalize(), tmin: 0.0, tmax: 1e5 };
    }
    Ray { o: c.pos, d: (c.rot * d).normalize(), tmin: 0.0, tmax: 1e5 }
}

/// Render one frame. `next` is the pose at the end of the frame interval, for motion blur.
pub fn render(t: &Tracer, f: &Frame, next: Option<&Camera>, o: &Opts) -> Buffers {
    let cx = Ctx { t, f, o };
    let (w, h) = (o.w, o.h);
    let spread = 2.0 * (f.cam.fov * 0.5).tan() / h as f32;
    let blur = next.map(|n| f.cam.lerp(n, o.shutter));
    const TILE: usize = 16;
    let (tw, thh) = (w.div_ceil(TILE), h.div_ceil(TILE));
    let tiles: Vec<Vec<(Vec3, Vec3, Vec3, f32)>> = (0..tw * thh)
        .into_par_iter()
        .map(|k| {
            let (tx, ty) = (k % tw, k / tw);
            let mut out = Vec::with_capacity(TILE * TILE);
            for y in ty * TILE..((ty + 1) * TILE).min(h) {
                for x in tx * TILE..((tx + 1) * TILE).min(w) {
                    let px = hash((y * w + x) as u32 ^ hash(o.seed));
                    let (mut c, mut a, mut n, mut d) = (Vec3::ZERO, Vec3::ZERO, Vec3::ZERO, 0.0);
                    let gi = if o.gi == 0 { o.spp } else { o.gi.min(o.spp) };
                    let more = o.spp as f32 / gi as f32;
                    for i in 0..o.spp {
                        let mut q = Smp { h: px, i, dim: 0 };
                        let (jx, jy) = q.two();
                        let tm = q.next();
                        let lens = (q.next(), unit(hash(px ^ i.wrapping_mul(0x1b873593))));
                        let cam = match &blur {
                            Some(b) => f.cam.lerp(b, tm),
                            None => f.cam,
                        };
                        let r = cam_ray(&cam, w, h, x as f32 + jx, y as f32 + jy, lens);
                        let (l, dull, ga, gn, gd) = cx.path(r, spread, i < gi, &mut q);
                        c += l * (12.0 / lum(l).max(12.0)) + dull * (more * 6.0 / lum(dull).max(6.0));
                        a += ga;
                        n += gn;
                        d += gd;
                    }
                    let k = 1.0 / o.spp as f32;
                    out.push((c * k, a * k, n * k, d * k));
                }
            }
            out
        })
        .collect();
    let mut b = Buffers { w, h, color: vec![Vec3::ZERO; w * h], albedo: vec![Vec3::ZERO; w * h], normal: vec![Vec3::ZERO; w * h], depth: vec![0.0; w * h], fog: vec![] };
    for (k, t) in tiles.into_iter().enumerate() {
        let (tx, ty) = (k % tw, k / tw);
        let mut it = t.into_iter();
        for y in ty * TILE..((ty + 1) * TILE).min(h) {
            for x in tx * TILE..((tx + 1) * TILE).min(w) {
                let (c, a, n, d) = it.next().unwrap();
                let i = y * w + x;
                (b.color[i], b.albedo[i], b.normal[i], b.depth[i]) = (c, a, n, d);
            }
        }
    }
    b.fog = fog(&cx, &b);
    b
}

/// Half-resolution volumetrics, smoothed with a depth-aware blur, then upsampled.
fn fog(cx: &Ctx, b: &Buffers) -> Vec<Vec4> {
    let (w, h) = (b.w, b.h);
    let (hw, hh) = (w.div_ceil(2), h.div_ceil(2));
    let dep = |x: usize, y: usize| b.depth[(y * 2).min(h - 1) * w + (x * 2).min(w - 1)];
    let mut f: Vec<Vec4> = (0..hw * hh)
        .into_par_iter()
        .map(|i| {
            let (x, y) = (i % hw, i / hw);
            let mut q = Smp { h: hash(i as u32 ^ hash(cx.o.seed ^ 0xf06)), i: 0, dim: 4 };
            let r = cam_ray(&cx.f.cam, w, h, x as f32 * 2.0 + 1.0, y as f32 * 2.0 + 1.0, (0.0, 0.0));
            cx.beam(&r, dep(x, y), &mut q)
        })
        .collect();
    for pass in 0..2 {
        for horiz in [true, false] {
            f = (0..hw * hh)
                .into_par_iter()
                .map(|i| {
                    let (x, y) = ((i % hw) as i32, (i / hw) as i32);
                    let d0 = dep(x as usize, y as usize).min(40.0);
                    let (mut s, mut ws) = (Vec3::ZERO, 0.0);
                    for k in -5i32..=5 {
                        let o = k * (1 + pass);
                        let (a, c) = if horiz { (x + o, y) } else { (x, y + o) };
                        if a < 0 || c < 0 || a >= hw as i32 || c >= hh as i32 {
                            continue;
                        }
                        let d = dep(a as usize, c as usize).min(40.0);
                        let g = (-(k * k) as f32 / 14.0).exp() * (-((d - d0).abs() / (0.12 * d0 + 0.1))).exp();
                        s += f[c as usize * hw + a as usize].truncate() * g;
                        ws += g;
                    }
                    (s / ws).extend(f[i].w)
                })
                .collect();
        }
    }
    let sig = cx.t.set.env.fog * cx.f.fog_mul;
    (0..w * h)
        .into_par_iter()
        .map(|i| {
            let (x, y) = ((i % w) as f32 * 0.5 - 0.25, (i / w) as f32 * 0.5 - 0.25);
            let (x0, y0) = (x.max(0.0) as usize, y.max(0.0) as usize);
            let (fx, fy) = ((x - x0 as f32).clamp(0.0, 1.0), (y - y0 as f32).clamp(0.0, 1.0));
            let (x1, y1) = ((x0 + 1).min(hw - 1), (y0 + 1).min(hh - 1));
            let d0 = b.depth[i].min(40.0);
            let (mut s, mut ws) = (Vec3::ZERO, 0.0);
            for (a, c, k) in [(x0, y0, (1.0 - fx) * (1.0 - fy)), (x1, y0, fx * (1.0 - fy)), (x0, y1, (1.0 - fx) * fy), (x1, y1, fx * fy)] {
                let g = k * (-((dep(a, c).min(40.0) - d0).abs() / (0.1 * d0 + 0.05))).exp() + 1e-4;
                s += f[c * hw + a].truncate() * g;
                ws += g;
            }
            (s / ws).extend((-sig * d0).exp())
        })
        .collect()
}
