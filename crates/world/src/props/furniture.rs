//! Hospital furniture: beds, chairs, trolleys, tubs, casework. Soft goods are settled by a small
//! cloth solver at build time, so folds hang the way real ones do.
use crate::geom::*;
use crate::noise::*;
use crate::*;
use std::collections::{HashMap, HashSet};
use std::f32::consts::{FRAC_PI_2, PI, TAU};

/// Tubing of the wheelchair, gurney and trolleys.
const TUBE: M = M::Steel;
/// Woven cane and pale unvarnished timber.
const CANE: M = M::Floorboards;
/// Limescale crust below the tide mark of the tub.
const SCALE: M = M::Plaster;

/// UV for grained materials (wood, ticking): the grain or stripe runs along texture V.
fn grain_uv(along: f32, across: f32) -> Vec2 {
    vec2(across, along)
}

// ---------------------------------------------------------------- shaping helpers

/// Places a part made along +Y so that it starts at `p` and points along `dir`.
fn on(p: Vec3, dir: Vec3) -> Affine3A {
    Affine3A::from_rotation_translation(Quat::from_rotation_arc(Vec3::Y, dir.normalize_or(Vec3::Y)), p)
}
/// Rotation (degrees, about X then Y then Z) followed by a move.
fn posed(p: Vec3, deg: Vec3) -> Affine3A {
    let r = deg * (PI / 180.0);
    Affine3A::from_rotation_translation(Quat::from_euler(EulerRot::ZYX, r.z, r.y, r.x), p)
}
/// Turned part: a lathe profile standing on `p` along `dir`.
fn turned(m: &mut Mesh, p: Vec3, dir: Vec3, prof: &[(f32, f32)], seg: u32, mat: M) {
    let mut b = Mesh::new();
    b.lathe(prof, seg, mat);
    m.add(&b, on(p, dir));
}
/// Bent tube through corner points.
fn pipe(m: &mut Mesh, pts: &[Vec3], r: f32, corner: f32, mat: M) {
    let sides = (6.0 + r * 420.0).clamp(6.0, 16.0) as u32;
    m.tube(&bend(pts, corner, 6), r, sides, mat);
}
/// Straight rod.
fn rod(m: &mut Mesh, a: Vec3, b: Vec3, r: f32, mat: M) {
    pipe(m, &[a, b], r, 0.0, mat);
}
/// Domed bolt or rivet head on a surface with normal `n`.
fn bolt(m: &mut Mesh, p: Vec3, n: Vec3, r: f32, mat: M) {
    turned(m, p - n * 0.001, n, &[(r * 1.05, 0.0), (r, r * 0.35), (r * 0.62, r * 0.68), (0.0, r * 0.8)], 10, mat);
}
/// Parametric surface over the unit square; front is dP/du x dP/dv. Creases above 50 degrees stay sharp.
fn surf(nu: u32, nv: u32, mat: M, f: impl Fn(f32, f32) -> (Vec3, Vec2)) -> Mesh {
    let mut b = Mesh::new();
    for j in 0..=nv {
        for i in 0..=nu {
            let (p, uv) = f(i as f32 / nu as f32, j as f32 / nv as f32);
            b.vert(p, Vec3::Y, uv);
        }
    }
    let k = nu + 1;
    for j in 0..nv {
        for i in 0..nu {
            let a = j * k + i;
            for t in [[a, a + 1, a + k + 1], [a, a + k + 1, a + k]] {
                let [p, q, r] = t.map(|i| b.v[i as usize].p);
                if (q - p).cross(r - p).length_squared() > 1e-16 {
                    b.tri(t[0], t[1], t[2], mat);
                }
            }
        }
    }
    b.smooth(50.0);
    b
}
/// Ring of round section about `axis`: tyres, hand rims, stool rings.
fn torus(m: &mut Mesh, c: Vec3, axis: Vec3, big: f32, r: f32, seg: (u32, u32), mat: M) {
    let b = surf(seg.1, seg.0, mat, |j, i| {
        let (a, k) = (i * TAU, j * TAU);
        let out = vec3(a.cos(), 0.0, a.sin());
        (out * (big + r * k.cos()) + Vec3::Y * (r * k.sin()), vec2(k * r, a * big))
    });
    m.add(&b, on(c, axis));
}
/// Carved bar with super-elliptic sections (`e` = 2 round, 6 nearly square). `f(t)` gives the centre and
/// the two half-axes of the section; both ends are closed and eased.
fn loft(m: &mut Mesh, n: (u32, u32), e: f32, mat: M, f: impl Fn(f32) -> (Vec3, Vec3, Vec3)) {
    let (c0, a0, b0) = f(0.0);
    let c1 = f(0.02).0;
    let hand = if a0.cross(b0).dot(c1 - c0) < 0.0 { -1.0 } else { 1.0 };
    let pw = |x: f32| x.signum() * x.abs().powf(2.0 / e);
    let rows = n.0 + 4;
    let per = 2.0 * (a0.length() + b0.length());
    let len: f32 = (0..n.0).map(|k| f(k as f32 / n.0 as f32).0.distance(f((k + 1) as f32 / n.0 as f32).0)).sum();
    let off = unit(hash(m.v.len() as u32 + 7)) * 3.0;
    let b = surf(n.1, rows, mat, |u, v| {
        let k = (v * rows as f32).round() as i32;
        let (t, s) = match k {
            0 => (0.0, 0.0),
            1 => (0.0, 0.84),
            k if k == rows as i32 => (1.0, 0.0),
            k if k == rows as i32 - 1 => (1.0, 0.84),
            k => ((k - 2) as f32 / n.0 as f32, 1.0),
        };
        let ease = if s == 1.0 { 0.004 / len.max(0.02) } else { 0.0 };
        let t2 = t.clamp(ease, 1.0 - ease);
        let (c, a, b) = f(t2);
        let w = u * TAU;
        (c + (a * pw(w.cos()) + b * hand * pw(w.sin())) * s, grain_uv(t * len + off, u * per * 2.0 + off * 0.7))
    });
    m.add(&b, Affine3A::IDENTITY);
}
/// Flat band (strap, webbing, steel strip) along `pts`; `side` is its width direction.
fn band(m: &mut Mesh, pts: &[Vec3], side: Vec3, w: f32, t: f32, mat: M) {
    let n = pts.len() - 1;
    let frame = |i: usize| {
        let d = (pts[(i + 1).min(n)] - pts[i.saturating_sub(1)]).normalize_or(Vec3::Z);
        let s = (side - d * side.dot(d)).normalize_or(d.any_orthonormal_vector());
        (pts[i], s * (w * 0.5), d.cross(s) * (t * 0.5))
    };
    let b = surf(4, n as u32, mat, |u, v| {
        let (c, s, up) = frame((v * n as f32).round() as usize);
        let k = (u * 4.0).round() as usize % 4;
        let (x, y) = [(-1.0, -1.0), (1.0, -1.0), (1.0, 1.0), (-1.0, 1.0)][k];
        (c + s * x + up * y, vec2(x * w * 0.5, v * n as f32 * 0.03))
    });
    m.add(&b, Affine3A::IDENTITY);
    for i in [0, n] {
        let (c, s, up) = frame(i);
        let k = if i == 0 { -1.0 } else { 1.0 };
        m.quad(c - s * k - up, s * 2.0 * k, up * 2.0, 1.0, mat);
    }
}
/// Upholstered slab `size` centred on x and z, base at y = 0; `top(x, z)` displaces the upper face.
fn cushion(size: Vec3, n: (u32, u32), mat: M, top: impl Fn(f32, f32) -> f32) -> Mesh {
    let half = size * 0.5;
    let edge = |a: f32| (a * FRAC_PI_2).sin();
    let mut b = Mesh::new();
    for s in [1.0f32, -1.0] {
        let g = surf(n.0, n.1, mat, |u, v| {
            let (x, z) = (edge(u * 2.0 - 1.0), edge(1.0 - v * 2.0) * s);
            let k = ((1.0 - x.abs().powi(8)) * (1.0 - z.abs().powi(8))).max(0.0).powf(0.42);
            let (px, pz) = (x * half.x, z * half.z);
            let y = half.y * (1.0 + s * k) + if s > 0.0 { top(px, pz) * k } else { 0.0 };
            (vec3(px, y, pz), grain_uv(pz, px))
        });
        b.add(&g, Affine3A::IDENTITY);
    }
    b.smooth(70.0);
    b
}
/// Box with one-segment rounded edges and smooth normals: a third of the triangles of `bevel_box`.
fn eased_box(lo: Vec3, hi: Vec3, r: f32, mat: M) -> Mesh {
    let (ilo, ihi) = (lo + r, hi - r);
    let mut b = Mesh::new();
    for ax in 0..3 {
        let (i, j) = ((ax + 1) % 3, (ax + 2) % 3);
        for s in [-1.0f32, 1.0] {
            let base = b.v.len() as u32;
            for (jv, ja) in [(ilo[j], -1.0f32), (ilo[j], 0.0), (ihi[j], 0.0), (ihi[j], 1.0)] {
                for (iv, ia) in [(ilo[i], -1.0f32), (ilo[i], 0.0), (ihi[i], 0.0), (ihi[i], 1.0)] {
                    let (mut c, mut n) = (Vec3::ZERO, Vec3::ZERO);
                    (c[ax], c[i], c[j]) = (if s > 0.0 { ihi[ax] } else { ilo[ax] }, iv, jv);
                    (n[ax], n[i], n[j]) = (s, ia, ja);
                    let n = n.normalize();
                    b.vert(c + n * r, n, Vec2::ZERO);
                }
            }
            for k in 0..9 {
                let a = base + k / 3 * 4 + k % 3;
                let q = if s > 0.0 { [a, a + 1, a + 5, a + 4] } else { [a, a + 4, a + 5, a + 1] };
                b.tri(q[0], q[1], q[2], mat);
                b.tri(q[0], q[2], q[3], mat);
            }
        }
    }
    b
}
/// Timber with eased edges; the grain follows its longest side.
fn board(m: &mut Mesh, lo: Vec3, hi: Vec3, mat: M) {
    let d = (hi - lo).abs();
    let (lo, hi) = (lo.min(hi), lo.max(hi));
    let mut b = eased_box(lo, hi, (d.min_element() * 0.22).min(0.0045), mat);
    let ax = if d.x >= d.y && d.x >= d.z { 0 } else if d.y >= d.z { 1 } else { 2 };
    let (i, j) = ((ax + 1) % 3, (ax + 2) % 3);
    let h = hash(m.v.len() as u32 ^ 0x51);
    let off = vec2(unit(h), unit(hash(h))) * 4.0;
    for v in &mut b.v {
        let n = v.n.abs();
        let across = if n[i] < n[j] { v.p[i] } else { v.p[j] };
        let along = if n[ax] > 0.8 { v.p[i] * 0.3 + v.p[j] * 0.3 } else { v.p[ax] };
        v.uv = grain_uv(along, across) + off;
    }
    m.add(&b, Affine3A::IDENTITY);
}
/// Low-frequency warp in metres: nothing old is square.
fn settle(m: &mut Mesh, amt: f32, seed: u32) {
    m.deform(|p| {
        let q = p * 1.7;
        p + (vec3(fbm3(q, 2, seed), 0.5, fbm3(q, 2, seed + 9)) - 0.5) * (2.0 * amt * smoothstep(0.0, 0.3, p.y))
    });
}
/// Rounded rectangle in the XZ plane, closed, counter-clockwise from above.
fn rrect(hx: f32, hz: f32, r: f32, seg: usize) -> Vec<Vec3> {
    let mut o = vec![];
    for (k, (sx, sz)) in [(1.0, -1.0), (-1.0, -1.0), (-1.0, 1.0), (1.0, 1.0)].into_iter().enumerate() {
        for i in 0..=seg {
            let a = (k as f32 + i as f32 / seg as f32) * FRAC_PI_2;
            o.push(vec3(sx * (hx - r) + r * a.cos(), 0.0, sz * (hz - r) - r * a.sin()));
        }
    }
    o.push(o[0]);
    o
}
/// Roller buckle, frame in the XY plane, `w` wide.
fn buckle(w: f32) -> Mesh {
    let (mut m, h) = (Mesh::new(), w * 0.42);
    let c = [vec3(-w * 0.55, 0.0, 0.0), vec3(-w * 0.55, h, 0.0), vec3(w * 0.55, h, 0.0), vec3(w * 0.55, -h, 0.0), vec3(-w * 0.55, -h, 0.0), vec3(-w * 0.55, 0.0, 0.0)];
    pipe(&mut m, &c, 0.0019, 0.005, M::Brass);
    rod(&mut m, vec3(-w * 0.55, 0.0, 0.001), vec3(w * 0.55, 0.0, 0.001), 0.0016, M::Brass);
    rod(&mut m, vec3(0.0, 0.0, 0.003), vec3(0.002, -h - 0.004, 0.004), 0.0015, M::Brass);
    m
}

// ---------------------------------------------------------------- cloth

/// Position-based cloth, run once at build time. UVs are the flat pattern in metres and give rest lengths.
struct Cloth {
    p: Vec<Vec3>,
    v: Vec<Vec3A>,
    /// Inverse mass: 0 pins a point.
    w: Vec<f32>,
    uv: Vec<Vec2>,
    t: Vec<[u32; 3]>,
    /// Stretch links (a, b, rest length squared) and the softer ones across each edge that resist folding.
    links: Vec<(u32, u32, f32)>,
    bends: Vec<(u32, u32, f32)>,
    bend: f32,
    hem: Vec<bool>,
    /// Solver sweeps per step: 3 for loose linen, more for stretched canvas.
    sweeps: u32,
}
impl Cloth {
    /// Sheet of `size` metres in `n` cells; `lay` maps the flat pattern (origin at the centre) to a start pose.
    fn sheet(size: Vec2, n: (u32, u32), lay: impl Fn(Vec2) -> Vec3) -> Cloth {
        let mut c = Cloth { p: vec![], v: vec![], w: vec![], uv: vec![], t: vec![], links: vec![], bends: vec![], bend: 0.05, hem: vec![], sweeps: 3 };
        for j in 0..=n.1 {
            for i in 0..=n.0 {
                let q = (vec2(i as f32 / n.0 as f32, j as f32 / n.1 as f32) - 0.5) * size;
                c.p.push(lay(q));
                c.uv.push(q);
            }
        }
        for j in 0..n.1 {
            for i in 0..n.0 {
                let a = j * (n.0 + 1) + i;
                let (b, d, e) = (a + 1, a + n.0 + 2, a + n.0 + 1);
                c.t.extend(if (i + j) % 2 == 0 { [[a, d, b], [a, e, d]] } else { [[a, e, b], [b, e, d]] });
            }
        }
        c
    }
    /// Two panels sewn together round the edge.
    fn pillow(size: Vec2, n: (u32, u32), x: Affine3A) -> Cloth {
        let mut c = Self::sheet(size, n, |q| {
            let k = (1.0 - (2.0 * q.x / size.x).powi(2)) * (1.0 - (2.0 * q.y / size.y).powi(2));
            x.transform_point3(vec3(q.x, 0.03 * k + 0.012 * (fbm2(q * 9.0, 0, 2, 5) - 0.5) * k, q.y))
        });
        let (k, front) = (n.0 + 1, c.t.clone());
        let mut twin: Vec<u32> = (0..c.p.len() as u32).collect();
        for j in 1..n.1 {
            for i in 1..n.0 {
                let a = (j * k + i) as usize;
                twin[a] = c.p.len() as u32;
                let q = c.uv[a];
                c.p.push(c.p[a] - x.transform_vector3(Vec3::Y) * (0.06 * (1.0 - (2.0 * q.x / size.x).powi(2)) * (1.0 - (2.0 * q.y / size.y).powi(2))));
                c.uv.push(q);
            }
        }
        c.t.extend(front.iter().map(|t| [twin[t[0] as usize], twin[t[2] as usize], twin[t[1] as usize]]));
        c
    }
    /// Derive stretch links from edges and bending links across them.
    fn sew(mut self, bend: f32) -> Cloth {
        let mut far: HashMap<(u32, u32), u32> = HashMap::new();
        for t in &self.t {
            for k in 0..3 {
                let (a, b, c) = (t[k], t[(k + 1) % 3], t[(k + 2) % 3]);
                let e = (a.min(b), a.max(b));
                if let Some(d) = far.remove(&e) {
                    self.bends.push((c, d, self.uv[c as usize].distance_squared(self.uv[d as usize]).max(1e-6)));
                } else {
                    far.insert(e, c);
                    self.links.push((a, b, self.uv[a as usize].distance_squared(self.uv[b as usize])));
                }
            }
        }
        // edges met only once are the hem
        self.hem = vec![false; self.p.len()];
        for (a, b) in far.into_keys() {
            self.hem[a as usize] = true;
            self.hem[b as usize] = true;
        }
        self.bend = bend;
        self.v = vec![Vec3A::ZERO; self.p.len()];
        self.w.resize(self.p.len(), 1.0);
        self
    }
    fn pin(mut self, f: impl Fn(Vec2) -> bool) -> Cloth {
        self.w = self.uv.iter().map(|u| if f(*u) { 0.0 } else { 1.0 }).collect();
        self
    }
    /// Let it fall for `steps` of 1/240 s. `puff` inflates (m/s2), `gap` keeps layers apart, `hit` pushes a
    /// point out of whatever the cloth lies on.
    fn run(&mut self, steps: u32, g: f32, puff: f32, gap: f32, hit: impl Fn(Vec3) -> Vec3) {
        const DT: f32 = 1.0 / 240.0;
        // Pull a link to its rest length; the ratio is a square-root-free approximation, exact at rest.
        #[inline(always)]
        fn tie(p: &mut [Vec3A], w: &[f32], &(a, b, r2): &(u32, u32, f32), stiff: f32) {
            let (a, b) = (a as usize, b as usize);
            let (wa, wb) = (w[a], w[b]);
            let d = p[b] - p[a];
            let c = d * ((0.5 - r2 / (d.length_squared() + r2)) * (3.0 - wa - wb) * stiff);
            p[a] += c * wa;
            p[b] -= c * wb;
        }
        let n = self.p.len();
        let mut p: Vec<Vec3A> = self.p.iter().map(|p| Vec3A::from(*p)).collect();
        let (mut q, w) = (p.clone(), self.w.clone());
        let mut near = vec![];
        for s in 0..steps {
            if puff > 0.0 {
                let mut f = vec![Vec3A::ZERO; n];
                for t in &self.t {
                    let [a, b, c] = t.map(|i| p[i as usize]);
                    let k = (b - a).cross(c - a).normalize_or_zero();
                    t.iter().for_each(|&i| f[i as usize] += k);
                }
                for (v, f) in self.v.iter_mut().zip(&f) {
                    *v += *f * (puff * DT / 6.0);
                }
            }
            for i in 0..n {
                q[i] = p[i];
                if w[i] > 0.0 {
                    self.v[i] = ((self.v[i] - Vec3A::Y * (g * DT)) * 0.99).clamp_length_max(2.5);
                    p[i] += self.v[i] * DT;
                }
            }
            self.bends.iter().for_each(|l| tie(&mut p, &w, l, self.bend * 3.0));
            for it in 0..self.sweeps {
                if (s + it) % 2 == 0 {
                    self.links.iter().for_each(|l| tie(&mut p, &w, l, 1.0));
                } else {
                    self.links.iter().rev().for_each(|l| tie(&mut p, &w, l, 1.0));
                }
            }
            if gap > 0.0 && s % 2 == 0 {
                if s % 16 == 0 {
                    near = self.near(&p, gap);
                }
                for &(i, j) in &near {
                    let (i, j) = (i as usize, j as usize);
                    let d = p[j] - p[i];
                    let l2 = d.length_squared();
                    if l2 < gap * gap && l2 > 1e-12 && w[i] + w[j] > 0.0 {
                        let l = l2.sqrt();
                        let c = d * ((l - gap) / (l * (w[i] + w[j])) * 0.8);
                        p[i] += c * w[i];
                        p[j] -= c * w[j];
                    }
                }
            }
            for i in 0..n {
                if w[i] > 0.0 {
                    let h = Vec3A::from(hit(p[i].into()));
                    if h != p[i] {
                        p[i] = h;
                        q[i] = q[i].lerp(h, 0.55); // friction
                    }
                    self.v[i] = (p[i] - q[i]) / DT;
                }
            }
        }
        self.p.iter_mut().zip(&p).for_each(|(a, b)| *a = (*b).into());
    }
    /// Iron out single-cell spikes: `k` light averaging passes.
    fn iron(&mut self, k: u32) {
        for _ in 0..k {
            let mut sum = vec![(Vec3::ZERO, 0.0f32); self.p.len()];
            for &(a, b, r2) in &self.links {
                for (i, j) in [(a, b), (b, a)] {
                    let s = &mut sum[i as usize];
                    *s = (s.0 + self.p[j as usize] / r2, s.1 + 1.0 / r2);
                }
            }
            for (i, (s, n)) in sum.into_iter().enumerate() {
                if !self.hem[i] {
                    self.p[i] = self.p[i].lerp(s / n, 0.4);
                }
            }
        }
    }
    /// Pairs of points of different layers that could come closer than `gap` within the next few steps.
    fn near(&self, p: &[Vec3A], gap: f32) -> Vec<(u32, u32)> {
        let n = p.len();
        let size = (n * 2).next_power_of_two();
        let reach = gap * 1.8;
        let cell = |p: Vec3A| (p / reach).floor().as_ivec3();
        let slot = |c: glam::IVec3| hash3(c.x, c.y, c.z, 1) as usize & (size - 1);
        let mut start = vec![0u32; size + 1];
        p.iter().for_each(|p| start[slot(cell(*p))] += 1);
        let mut sum = 0;
        start.iter_mut().for_each(|s| {
            sum += *s;
            *s = sum;
        });
        let mut ids = vec![0u32; n];
        for i in 0..n {
            let s = slot(cell(p[i]));
            start[s] -= 1;
            ids[start[s] as usize] = i as u32;
        }
        let mut pairs = vec![];
        for i in 0..n {
            let c = cell(p[i]);
            for k in 0..27 {
                let s = slot(c + glam::ivec3(k % 3 - 1, k / 3 % 3 - 1, k / 9 - 1));
                for &j in &ids[start[s] as usize..start[s + 1] as usize] {
                    let b = j as usize;
                    if b > i && p[b].distance_squared(p[i]) < reach * reach && self.uv[i].distance_squared(self.uv[b]) > (gap * 1.8).powi(2) {
                        pairs.push((i as u32, j));
                    }
                }
            }
        }
        pairs
    }
    /// Thin solid: both faces plus the cut edge, `thick` metres.
    fn mesh(&self, thick: f32, mat: M) -> Mesh {
        let mut nrm = vec![Vec3::ZERO; self.p.len()];
        let mut dir = HashSet::new();
        for t in &self.t {
            let [a, b, c] = t.map(|i| self.p[i as usize]);
            let n = (b - a).cross(c - a);
            t.iter().for_each(|&i| nrm[i as usize] += n);
            (0..3).for_each(|k| {
                dir.insert((t[k], t[(k + 1) % 3]));
            });
        }
        let mut m = Mesh::new();
        let n = self.p.len() as u32;
        for s in [1.0f32, -1.0] {
            for (i, p) in self.p.iter().enumerate() {
                let k = nrm[i].normalize_or(Vec3::Y);
                m.vert(*p + k * (s * thick * 0.5), k * s, self.uv[i]);
            }
        }
        for t in &self.t {
            m.tri(t[0], t[1], t[2], mat);
            m.tri(t[0] + n, t[2] + n, t[1] + n, mat);
            for k in 0..3 {
                let (a, b) = (t[k], t[(k + 1) % 3]);
                if !dir.contains(&(b, a)) {
                    m.tri(a, a + n, b + n, mat);
                    m.tri(a, b + n, b, mat);
                }
            }
        }
        m
    }
    /// Outer face only, for closed shapes such as pillows.
    fn skin(&self, mat: M) -> Mesh {
        let mut m = Mesh::new();
        self.p.iter().zip(&self.uv).for_each(|(p, uv)| {
            m.vert(*p, Vec3::Y, *uv);
        });
        self.t.iter().for_each(|t| m.tri(t[0], t[1], t[2], mat));
        m.smooth(75.0);
        m
    }
}
/// Push `p` out of a box with rounded edges.
fn out_of_box(p: Vec3, lo: Vec3, hi: Vec3, r: f32) -> Vec3 {
    let c = p.clamp(lo + r, hi - r);
    let d = p - c;
    let l = d.length();
    if l < 1e-5 { vec3(p.x, hi.y, p.z) } else if l < r { c + d * (r / l) } else { p }
}

// ---------------------------------------------------------------- wheels, castors, handles

/// Wire-spoked wheel turning on X, tyre radius `r`, centred on the origin; the hand rim is on +X.
fn spoked_wheel(r: f32, seed: u32) -> Mesh {
    let mut g = Rng::new(seed);
    let mut w = Mesh::new();
    let ry = r - 0.0135;
    torus(&mut w, Vec3::ZERO, Vec3::Y, ry, 0.0135, (72, 12), M::Rubber);
    // tyre seam and the steel channel it sits in
    for y in [-0.0125, 0.0125] {
        torus(&mut w, vec3(0.0, y, 0.0), Vec3::Y, ry - 0.006, 0.0022, (72, 6), M::Rubber);
    }
    w.lathe(&[(ry - 0.003, 0.0125), (ry - 0.007, 0.0138), (ry - 0.012, 0.0125), (ry - 0.017, 0.007), (ry - 0.019, 0.0), (ry - 0.017, -0.007), (ry - 0.012, -0.0125), (ry - 0.007, -0.0138), (ry - 0.003, -0.0125)], 72, M::Chrome);
    let hub = [(0.0, -0.043), (0.011, -0.043), (0.012, -0.036), (0.029, -0.0345), (0.03, -0.031), (0.016, -0.027), (0.0135, -0.018), (0.0135, 0.018), (0.016, 0.027), (0.03, 0.031), (0.029, 0.0345), (0.012, 0.036), (0.012, 0.046), (0.0095, 0.052), (0.0, 0.0535)];
    w.lathe(&hub, 20, M::Chrome);
    let n = 36;
    let (lost, bent) = (g.below(n), g.below(n));
    for i in 0..n {
        if i == lost {
            continue;
        }
        let a = i as f32 / n as f32 * TAU;
        let side = if i % 2 == 0 { 1.0 } else { -1.0 };
        let lean = if i / 2 % 2 == 0 { 1.15 } else { -1.15 };
        let dir = |a: f32| vec3(a.cos(), 0.0, a.sin());
        let p = dir(a + lean) * 0.0265 + Vec3::Y * (side * 0.0335);
        let q = dir(a) * (ry - 0.018) + Vec3::Y * (side * 0.003);
        let mid = p.lerp(q, 0.5) + if i == bent { vec3(0.004, side * 0.016, -0.006) } else { vec3(0.0, g.range(-0.0008, 0.0008), 0.0) };
        w.tube(&if i == bent { curve(&[p, mid, q], 6) } else { vec![p, mid, q] }, 0.0013, 5, M::Steel);
        w.tube(&[q.lerp(p, 0.07), q], 0.0024, 6, M::Brass);
    }
    // hand rim on six standoffs
    let (hr, hy) = (ry - 0.034, 0.045);
    torus(&mut w, vec3(0.0, hy, 0.0), Vec3::Y, hr, 0.0092, (72, 12), M::Chrome);
    for i in 0..6 {
        let a = (i as f32 + 0.25) / 6.0 * TAU;
        let d = vec3(a.cos(), 0.0, a.sin());
        pipe(&mut w, &[d * (ry - 0.018) + Vec3::Y * 0.004, d * (ry - 0.026) + Vec3::Y * 0.02, d * hr + Vec3::Y * (hy - 0.006)], 0.0032, 0.01, M::Steel);
        bolt(&mut w, d * hr + Vec3::Y * (hy + 0.009), Vec3::Y, 0.0038, M::Steel);
    }
    // valve stub
    rod(&mut w, vec3(ry - 0.018, 0.0, 0.006), vec3(ry - 0.05, 0.003, 0.007), 0.0032, M::Brass);
    w.transformed(Affine3A::from_quat(Quat::from_rotation_z(-FRAC_PI_2)))
}
/// Swivel castor: the stem's axis is the Y axis with its top at `h`, the tyre (radius `r`) touches y = 0 and trails to -Z.
fn castor(r: f32, h: f32, tread: M) -> Mesh {
    let mut m = Mesh::new();
    let n = if r < 0.05 { 14 } else { 24 };
    let (t, trail) = (r * 0.32, r * 0.55);
    let c = vec3(0.0, r, -trail);
    let mut w = Mesh::new();
    w.lathe(&[(r * 0.72, -t * 0.8), (r * 0.9, -t), (r * 0.985, -t * 0.6), (r, 0.0), (r * 0.985, t * 0.6), (r * 0.9, t), (r * 0.72, t * 0.8)], n, tread);
    w.lathe(&[(0.0, -t * 1.1), (r * 0.24, -t * 1.1), (r * 0.26, -t * 0.4), (r * 0.62, -t * 0.35), (r * 0.74, -t * 0.82)], n, M::Steel);
    w.lathe(&[(r * 0.74, t * 0.82), (r * 0.62, t * 0.35), (r * 0.26, t * 0.4), (r * 0.24, t * 1.1), (0.0, t * 1.1)], n, M::Steel);
    m.add(&w, Affine3A::from_rotation_translation(Quat::from_rotation_z(-FRAC_PI_2), c));
    let top = r * 2.0 + 0.012;
    for s in [-1.0, 1.0] {
        let x = s * (t * 1.1 + 0.004);
        band(&mut m, &curve(&[vec3(x * 0.4, top, 0.0), vec3(x, top - 0.006, -0.004), vec3(x, r * 1.35, -trail * 0.6), vec3(x, r * 0.82, -trail * 1.05)], 4), Vec3::Z, r * 0.42, 0.003, M::Steel);
        bolt(&mut m, vec3(x + s * 0.0015, r, -trail), vec3(s, 0.0, 0.0), r * 0.17, M::Steel);
    }
    m.lathe(&[(0.0, top - 0.004), (r * 0.34, top - 0.002), (r * 0.36, top + 0.006), (r * 0.22, top + 0.01), (0.0085, top + 0.013), (0.0085, h), (0.0, h)], n.min(16), M::Steel);
    m
}
/// D-shaped pull along X, `w` between the feet, standing off a face at z = 0.
fn pull(w: f32, mat: M) -> Mesh {
    let mut m = Mesh::new();
    let h = w * 0.5;
    pipe(&mut m, &[vec3(-h, 0.0, 0.0), vec3(-h, 0.0, 0.024), vec3(h, 0.0, 0.024), vec3(h, 0.0, 0.0)], 0.0042, 0.012, mat);
    for x in [-h, h] {
        turned(&mut m, vec3(x, 0.0, 0.0), Vec3::Z, &[(0.0105, 0.0), (0.0105, 0.002), (0.006, 0.0045), (0.0, 0.005)], 14, mat);
    }
    m
}
/// Turned knob standing off a face at z = 0.
fn knob(r: f32, mat: M) -> Mesh {
    let mut m = Mesh::new();
    turned(&mut m, Vec3::ZERO, Vec3::Z, &[(r * 0.8, 0.0), (r * 0.7, 0.002), (r * 0.42, 0.005), (r * 0.45, r * 0.8), (r * 0.95, r * 1.2), (r, r * 1.6), (r * 0.7, r * 2.05), (0.0, r * 2.15)], 16, mat);
    m
}

// ---------------------------------------------------------------- paper and small clutter

/// One curled sheet lying on y = 0, `w` by `l`, printed side up.
fn leaf(w: f32, l: f32, curl: f32, seed: u32) -> Mesh {
    let mut g = Rng::new(seed);
    let (a, b, c) = (g.range(-1.0, 1.0), g.range(0.3, 1.0), g.range(0.0, 6.0));
    let mut m = Mesh::new();
    for s in [1.0f32, -1.0] {
        let f = surf(6, 8, M::Paper, |u, v| {
            let u = if s > 0.0 { u } else { 1.0 - u };
            let (x, z) = (u - 0.5, 0.5 - v);
            let k = (x * a + z * b) * 2.0;
            let y = curl * (k * k + 0.25 * (k * 3.0 + c).sin().abs() * (x + 0.5)) + 0.0006;
            (vec3(x * w, y + s * 0.00015, z * l), vec2(u, v))
        });
        m.add(&f, Affine3A::IDENTITY);
    }
    m
}
/// `n` loose sheets thrown over a w x d patch centred on the origin.
fn papers(n: u32, w: f32, d: f32, seed: u32) -> Mesh {
    let mut g = Rng::new(seed);
    let mut m = Mesh::new();
    for i in 0..n {
        let p = vec3(g.range(-0.5, 0.5) * w, i as f32 * 0.0008, g.range(-0.5, 0.5) * d);
        let small = g.chance(0.3);
        let s = leaf(if small { 0.13 } else { 0.21 }, if small { 0.18 } else { 0.297 }, g.range(0.002, 0.012), g.u());
        m.add(&s, at_yaw(p.x, p.y, p.z, g.gauss() * 0.5));
    }
    m
}
/// Suspension files standing in a drawer: `w` wide, filling z = -d..0 unevenly from y = 0.
fn files(w: f32, h: f32, d: f32, full: f32, seed: u32) -> Mesh {
    let mut g = Rng::new(seed);
    let mut m = Mesh::new();
    let mut z = -d + 0.012;
    while z < -0.02 {
        if !g.chance(full) {
            z += g.range(0.02, 0.08);
            continue;
        }
        let (hh, ww) = (h * g.range(0.78, 1.0), w * g.range(0.88, 0.98));
        let lean = g.range(2.0, 14.0);
        let mut f = Mesh::new();
        let t = g.range(0.002, 0.009);
        let bow = g.range(-0.006, 0.006);
        for s in [1.0f32, -1.0] {
            let tab = g.range(-0.3, 0.3);
            let q = surf(9, 5, M::Paper, |u, v| {
                let x = (u - 0.5) * s;
                let lift = if s < 0.0 && (x - tab).abs() < 0.13 && v == 1.0 { 0.014 } else { 0.0 };
                (vec3(x * ww, v * hh + lift, s * t * 0.5 * (1.0 - v * 0.4) + bow * (x * 5.0).cos() * v), vec2(u, 1.0 - v))
            });
            f.add(&q, Affine3A::IDENTITY);
        }
        m.add(&f, posed(vec3(g.range(-0.004, 0.004), 0.0, z), vec3(lean, g.range(-1.5, 1.5), g.range(-1.2, 1.2))));
        z += t + g.range(0.004, 0.012);
    }
    m
}
/// Bottle standing on y = 0. Glass bodies hold no liquid.
fn bottle(r: f32, h: f32, glass: M, stopper: M) -> Mesh {
    let mut m = Mesh::new();
    m.lathe(&[(0.0, 0.004), (r * 0.8, 0.0), (r * 0.98, 0.004), (r, 0.012), (r, h * 0.66), (r * 0.93, h * 0.73), (r * 0.5, h * 0.81), (r * 0.36, h * 0.85), (r * 0.36, h * 0.94), (r * 0.48, h * 0.95), (r * 0.48, h * 0.985), (r * 0.36, h)], 22, glass);
    m.lathe(&[(r * 0.3, h * 0.96), (r * 0.31, h), (r * 0.42, h * 1.01), (r * 0.42, h * 1.06), (0.0, h * 1.07)], 14, stopper);
    // paper label round two thirds of the body
    let b = surf(14, 2, M::Paper, |u, v| {
        let a = -(u - 0.5) * 3.6 + FRAC_PI_2;
        (vec3(a.cos(), 0.0, a.sin()) * (r + 0.0005) + Vec3::Y * (h * (0.18 + 0.36 * v)), vec2(u * 0.3, 0.2 - v * 0.2))
    });
    m.add(&b, Affine3A::IDENTITY);
    m
}
/// Enamel bowl or kidney dish: rolled rim, open top. `kidney` bends it round a vertical axis.
fn bowl(r: f32, h: f32, kidney: f32) -> Mesh {
    let mut m = Mesh::new();
    let t = 0.0022;
    m.lathe(&[(0.0, 0.0), (r * 0.5, 0.0), (r * 0.56, 0.003), (r * 0.82, h * 0.45), (r * 0.94, h * 0.93), (r + 0.002, h - 0.003), (r + 0.004, h), (r + 0.002, h + 0.0025), (r - 0.002, h + 0.001), (r * 0.93 - t, h * 0.93), (r * 0.81 - t, h * 0.46), (r * 0.54, 0.006), (0.0, 0.0045)], 36, M::Enamel);
    if kidney > 0.0 {
        m.deform(|p| {
            let z = p.z * 1.75;
            vec3(p.x * 0.8 * (1.0 + 0.4 * (p.z / r).powi(2)) + kidney * z * z * 7.0, p.y, z)
        });
    }
    m
}

// ---------------------------------------------------------------- beds

const BED_X: f32 = 0.44;
const BED_Z: f32 = 0.975;
/// Height of a castor, lost at the foot-left corner of bed variant 2.
const BED_DROP: f32 = 0.085;

/// Rigid lean of the bed variant: apply it to a mattress, bedding or figure lying on that bed.
pub fn bed_tilt(variant: u32) -> Affine3A {
    if variant % 4 != 2 {
        return Affine3A::IDENTITY;
    }
    let (rx, rz) = (BED_DROP * 0.25 / BED_Z, BED_DROP * 0.25 / BED_X);
    Affine3A::from_rotation_translation(Quat::from_euler(EulerRot::ZYX, rz, 0.0, rx), vec3(0.0, -BED_DROP * 0.25, 0.0))
}
/// How far the body hollow in an old mattress sinks at (x, z).
fn hollow(x: f32, z: f32) -> f32 {
    0.030 * (-(x / 0.24).powi(2)).exp() * (-((z - 0.08) / 0.66).powi(4)).exp()
}

/// 1950s iron hospital bed, 0.92 x 2.0 m, head at -Z, 1.05 m high. The mattress top belongs at y = 0.58.
/// 0 sound, 1 bent bars and one missing, 2 lost castor (leans, see `bed_tilt`), 3 buckled foot end and torn springs.
pub fn ward_bed(variant: u32) -> Mesh {
    let k = variant % 4;
    let mut g = Rng::new(900 + variant);
    let mut m = Mesh::new();
    let iron = M::Enamel;
    let (bx, bz) = (BED_X, BED_Z);
    for (z, top, bars) in [(-bz, 1.03, 7), (bz, 0.80, 7)] {
        let head = z < 0.0;
        let out = z.signum();
        // one bent tube: leg, shoulder, top rail, leg
        pipe(&mut m, &[vec3(-bx, 0.10, z), vec3(-bx, top, z), vec3(bx, top, z), vec3(bx, 0.10, z)], 0.0175, 0.13, iron);
        for y in if head { vec![0.36, 0.665] } else { vec![0.36] } {
            pipe(&mut m, &[vec3(-bx, y, z), vec3(bx, y, z)], 0.0115, 0.0, iron);
            for s in [-1.0, 1.0] {
                // cast knuckle where the rail meets the post
                loft(&mut m, (4, 12), 2.4, iron, |t| (vec3(s * (bx - 0.032 + t * 0.052), y, z), Vec3::Y * lerp(0.0145, 0.024, smooth(t)), Vec3::Z * lerp(0.0145, 0.0225, smooth(t))));
            }
        }
        for i in 0..bars {
            let f = (i as f32 + 1.0) / (bars as f32 + 1.0) * 2.0 - 1.0;
            let x = f * bx;
            let y1 = top - if f.abs() > 0.8 { 0.012 } else { 0.0 };
            if k == 1 && head && i == 4 {
                continue; // wrenched out
            }
            let mut p = vec![vec3(x, 0.36, z), vec3(x, y1, z)];
            if k == 1 && head && (i == 3 || i == 5) {
                let push = if i == 3 { -0.045 } else { 0.028 };
                p = curve(&[p[0], vec3(x, 0.50, z), vec3(x + push * 0.7, 0.70, z + 0.02), vec3(x + push, 0.83, z + 0.035), vec3(x + push * 0.3, 0.96, z + 0.01), p[1]], 5);
            }
            m.tube(&p, 0.0056, 8, iron);
            for y in [0.374, y1 - 0.018] {
                m.sphere(vec3(x, y, z), 0.0098, 8, iron);
            }
            if head && k != 1 {
                m.sphere(vec3(x, 0.665, z), 0.0125, 8, iron);
            }
        }
        for s in [-1.0, 1.0] {
            // wedge lock that carries the side rail
            loft(&mut m, (3, 12), 5.0, iron, |t| (vec3(s * (bx - 0.006), 0.355 + t * 0.105, z - out * 0.021), Vec3::X * lerp(0.021, 0.026, t), Vec3::Z * lerp(0.012, 0.017, t)));
            bolt(&mut m, vec3(s * (bx - 0.006), 0.43, z - out * 0.038), Vec3::Z * -out, 0.007, M::Rust);
        }
    }
    // angle-iron side rails and end irons
    for s in [-1.0, 1.0] {
        let x = s * 0.434;
        m.add(&eased_box(vec3(x - 0.0025, 0.395, -bz + 0.02), vec3(x + 0.0025, 0.437, bz - 0.02), 0.002, iron), Affine3A::IDENTITY);
        m.add(&eased_box(vec3(x.min(x - s * 0.036), 0.395, -bz + 0.02), vec3(x.max(x - s * 0.036), 0.400, bz - 0.02), 0.002, iron), Affine3A::IDENTITY);
        for i in 0..5 {
            bolt(&mut m, vec3(x + s * 0.0025, 0.417, -0.8 + i as f32 * 0.4), Vec3::X * s, 0.0055, M::Rust);
        }
    }
    for z in [-0.925f32, 0.925] {
        m.add(&eased_box(vec3(-0.432, 0.400, z - 0.0025), vec3(0.432, 0.44, z + 0.0025), 0.002, iron), Affine3A::IDENTITY);
        m.add(&eased_box(vec3(-0.432, 0.400, z.min(z + z.signum() * 0.03)), vec3(0.432, 0.404, z.max(z + z.signum() * 0.03)), 0.0015, iron), Affine3A::IDENTITY);
    }
    for z in [-0.31, 0.31] {
        m.add(&eased_box(vec3(-0.43, 0.386, z - 0.016), vec3(0.43, 0.391, z + 0.016), 0.002, M::Rust), Affine3A::IDENTITY);
    }
    // link mesh: neighbouring zigzag wires hook each other, sprung at both ends
    let sag = |x: f32, z: f32| 0.442 - (0.030 + if k == 3 { 0.05 } else { 0.0 }) * (1.0 - (x / 0.44).powi(2)).max(0.0) * (1.0 - (z / 0.93).powi(4)).max(0.0);
    let (wires, half) = (15, 0.835);
    let pitch = 0.80 / wires as f32;
    let steps = 30;
    let torn = |x: f32, z: f32| k == 3 && vec2((x - 0.16) / 0.12, (z - 0.25) / 0.22).length() < 1.0 + 0.4 * wobble(z * 40.0, 3);
    for i in 0..wires {
        let xc = (i as f32 - (wires - 1) as f32 * 0.5) * pitch;
        let mut run: Vec<Vec3> = vec![];
        for j in 0..=steps {
            let z = (j as f32 / steps as f32 * 2.0 - 1.0) * half;
            let zig = if (i + j) % 2 == 0 { 0.5 } else { -0.5 };
            let x = xc + if j == 0 || j == steps { 0.0 } else { zig * pitch * 1.04 };
            if torn(x, z) {
                if run.len() > 1 {
                    let e = run[run.len() - 1];
                    run.push(e + vec3(g.range(-0.02, 0.02), g.range(-0.08, -0.03), 0.03));
                    m.tube(&run, 0.0014, 3, M::Steel);
                }
                run.clear();
            } else {
                run.push(vec3(x, sag(x, z) + if j % 2 == 0 { 0.0014 } else { -0.0014 }, z));
            }
        }
        if run.len() > 1 {
            m.tube(&run, 0.0014, 3, M::Steel);
        }
        for s in [-1.0f32, 1.0] {
            // helical tension spring from the wire end to the end iron
            if k == 3 && s > 0.0 && (i == 9 || i == 11) {
                continue;
            }
            let (a, b) = (vec3(xc, sag(xc, half), s * half), vec3(xc, 0.438, s * 0.924));
            let n = 25;
            let coil: Vec<Vec3> = (0..=n)
                .map(|q| {
                    let t = q as f32 / n as f32;
                    let r = 0.0066 * smoothstep(0.0, 0.12, t) * (1.0 - smoothstep(0.88, 1.0, t));
                    let w = t * TAU * 4.5;
                    a.lerp(b, t) + vec3(w.cos() * r, w.sin() * r, 0.0)
                })
                .collect();
            m.tube(&coil, 0.0013, 3, M::Steel);
        }
    }
    if k == 3 {
        // foot end kicked in
        m.deform(|p| {
            let t = smoothstep(0.44, 0.85, p.y) * smoothstep(0.9, 0.97, p.z);
            let d = (-((p.x + 0.22) / 0.2).powi(2)).exp();
            p + vec3(0.03 * t, -0.055 * t * d, 0.10 * t * (0.35 + d))
        });
    }
    // chart holder on the foot end
    if k != 2 {
        let t = if k == 3 { posed(vec3(0.13, 0.555, bz + 0.058), vec3(7.0, 0.0, 12.0)) } else { posed(vec3(0.10, 0.56, bz + 0.017), vec3(0.0, 0.0, 0.9)) };
        let mut c = Mesh::new();
        c.add(&eased_box(vec3(-0.115, -0.16, 0.0), vec3(0.115, 0.16, 0.0022), 0.001, M::MetalPaint), Affine3A::IDENTITY);
        c.add(&eased_box(vec3(-0.045, 0.125, 0.002), vec3(0.045, 0.15, 0.009), 0.002, M::Steel), Affine3A::IDENTITY);
        c.add(&leaf(0.205, 0.285, 0.006, 40 + variant), posed(vec3(0.0, -0.012, 0.0035), vec3(90.0, 0.0, 0.0)));
        for s in [-1.0, 1.0] {
            pipe(&mut c, &[vec3(s * 0.07, 0.15, 0.001), vec3(s * 0.07, 0.26, 0.0), vec3(s * 0.07, 0.262, -0.036), vec3(s * 0.07, 0.235, -0.038)], 0.002, 0.012, M::Steel);
        }
        m.add(&c, t);
    }
    settle(&mut m, 0.004, 31 + variant);
    // castors, each swivelled its own way
    for (i, (x, z)) in [(-bx, -bz), (bx, -bz), (-bx, bz), (bx, bz)].into_iter().enumerate() {
        let yaw = g.range(-2.5, 2.5);
        if k == 2 && i == 2 {
            m.add(&eased_box(vec3(x - 0.012, 0.085, z - 0.012), vec3(x + 0.012, 0.105, z + 0.012), 0.004, M::Rust), Affine3A::IDENTITY);
            continue;
        }
        m.add(&castor(0.038, 0.112, M::Rubber), at_yaw(x, 0.0, z, yaw));
        torus(&mut m, vec3(x, 0.104, z), Vec3::Y, 0.0165, 0.0035, (16, 6), iron);
    }
    if k == 2 {
        // three castors left: a rigid lean plus a little twist of the frame
        let x = bed_tilt(2);
        m.deform(|p| x.transform_point3(p) + Vec3::Y * (BED_DROP * 0.25 * (p.x / BED_X) * (p.z / BED_Z)));
        m.add(&eased_box(vec3(-0.51, 0.0, 0.93), vec3(-0.40, 0.012, 1.05), 0.002, M::Rust), Affine3A::IDENTITY);
    }
    m
}

/// Horsehair mattress in ticking, 0.86 x 1.9 x 0.13 m, underside at y = 0, head at -Z.
/// 0 flat with a body hollow, 1 head end curled up, 2 slumped with lifted corners, 3 folded double towards the head.
pub fn mattress(variant: u32) -> Mesh {
    let k = variant % 4;
    let seed = 70 + variant;
    const HALF: Vec3 = vec3(0.43, 0.13, 0.95);
    // centre line along the length: pitch angle integrated from the foot end
    let n = 96usize;
    let pitch = |s: f32| match k {
        1 => 0.85 * smoothstep(1.28, 1.72, s) + 0.02,
        3 => PI * smoothstep(0.80, 1.22, s) - 0.05 * smoothstep(1.25, 1.5, s),
        _ => 0.0,
    };
    let mut spine = vec![vec2(0.0, 0.0); n + 1];
    for i in 0..n {
        let a = pitch((i as f32 + 0.5) / n as f32 * 1.9);
        spine[i + 1] = spine[i] + vec2(-a.cos(), a.sin()) * (1.9 / n as f32);
    }
    let shift = if k == 3 { 0.36 } else { 0.95 };
    let line = |s: f32| {
        let f = (s / 1.9).clamp(0.0, 1.0) * n as f32;
        let i = (f as usize).min(n - 1);
        let q = spine[i].lerp(spine[i + 1], f - i as f32);
        let a = pitch(s);
        (vec3(0.0, q.y, q.x + shift), vec3(0.0, a.cos(), a.sin()))
    };
    // tufts in a quincunx
    let mut tufts = vec![];
    for r in 0..9 {
        let odd = r % 2;
        for c in 0..(4 - odd) {
            tufts.push(vec2((c as f32 - (3 - odd) as f32 * 0.5) * 0.215, -0.80 + r as f32 * 0.20));
        }
    }
    let dent = |x: f32, z: f32| -> f32 { tufts.iter().map(|t| (-(vec2(x, z) - *t).length_squared() / 0.0011).exp() + 0.6 * (-(vec2(x, z) - *t).length_squared() / 0.0075).exp()).sum::<f32>().min(1.6) };
    // body space: x across, z along (-Z head), h 0..1 through the thickness
    let place = |x: f32, z: f32, h: f32| {
        let (c, up) = line(0.95 - z);
        let lump = 0.026 * (fbm2(vec2(x, z) * 6.0, 0, 3, seed) - 0.5) + 0.005 * (ridge2(vec2(x * 7.0, z * 16.0), 0, 2, seed + 2) - 0.5);
        let body = if k == 3 { 0.5 } else { 1.0 } * hollow(x, z);
        let top = HALF.y - body + lump - 0.020 * dent(x, z);
        let low = 0.006 * dent(x, z) + 0.010 * (fbm2(vec2(x, z) * 5.0, 0, 2, seed + 3) - 0.3).max(0.0);
        let mut p = c + Vec3::X * x + up * lerp(low, top, h);
        let corner = (x.abs() / HALF.x).powi(3) * (z.abs() / HALF.z).powi(6);
        p += up * corner * match k { 2 => if x * z < 0.0 { 0.075 } else { 0.02 }, 1 => 0.02, _ => 0.012 };
        p.x += 0.008 * (fbm2(vec2(z * 3.0, h), 0, 2, seed + 5) - 0.5);
        if k == 2 {
            p.x += 0.05 * smoothstep(-0.1, 0.9, z) * smoothstep(-0.1, 0.9, z);
        }
        p
    };
    let mut m = Mesh::new();
    // faces dome towards the edge seam, then a bulging border panel closes the side
    let seam = 0.011;
    let ease = |a: f32| (a * FRAC_PI_2).sin().signum() * (1.0 - (1.0 - a.abs()).powf(1.7));
    for (h, s, nu, nv) in [(1.0f32, 1.0f32, 34, 72), (0.0, -1.0, 12, 40)] {
        let g = surf(nu, nv, M::Mattress, |u, v| {
            let (a, b) = (ease(u * 2.0 - 1.0), ease(1.0 - 2.0 * v) * s);
            let (x, z) = (a * HALF.x, b * HALF.z);
            let rim = 1.0 - ((1.0 - a.abs().powi(10)) * (1.0 - b.abs().powi(22))).max(0.0).powf(0.5);
            (place(x, z, lerp(h, 0.5 + (h - 0.5) * 0.76, rim)), grain_uv(z, x))
        });
        m.add(&g, Affine3A::IDENTITY);
    }
    let edge = rrect(HALF.x, HALF.z, 0.045, 5);
    let loop_at = |per: usize| -> Vec<(Vec2, f32)> {
        let mut o = vec![(vec2(edge[0].x, edge[0].z), 0.0)];
        for w in edge.windows(2) {
            let l = w[0].distance(w[1]);
            let q = if l > 0.1 { per } else { 1 };
            for i in 1..=q {
                let p = w[0].lerp(w[1], i as f32 / q as f32);
                let s = o[o.len() - 1].1 + l / q as f32;
                o.push((vec2(p.x, p.z), s));
            }
        }
        o
    };
    let ring = loop_at(30);
    let ns = ring.len() as u32 - 1;
    let wall = surf(ns, 4, M::Mattress, |u, v| {
        let (q, s) = ring[(u * ns as f32).round() as usize];
        let bulge = 0.007 * (v * PI).sin() + 0.006 * (fbm2(vec2(s * 9.0, v * 2.0), 0, 2, seed + 8) - 0.5);
        let out = vec2(q.x / HALF.x, q.y / HALF.z).powf(9.0).normalize_or_zero();
        let q = q - vec2(q.x.signum(), q.y.signum()) * 0.004 + out * bulge;
        (place(q.x, q.y, lerp(0.12, 0.88, v)), grain_uv(v * 0.1, s))
    });
    m.add(&wall, Affine3A::IDENTITY);
    for h in [0.12, 0.88] {
        let p: Vec<Vec3> = ring.iter().map(|(q, s)| place(q.x, q.y, h + 0.02 * wobble(s * 14.0, seed))).collect();
        m.tube(&p, seam * 0.5, 7, M::Mattress);
    }
    for t in &tufts {
        let p = place(t.x, t.y, 1.0);
        let up = line(0.95 - t.y).1;
        turned(&mut m, p - up * 0.001, up, &[(0.011, 0.0), (0.0115, 0.0025), (0.007, 0.0052), (0.0, 0.0055)], 9, M::Leather);
    }
    if k != 0 {
        let lo = m.bounds().0.y;
        m = m.transformed(at(0.0, -lo.min(0.0), 0.0));
    }
    m
}

/// Crumpled pillow and pulled-back sheet lying on a mattress whose top is y = 0.58, in bed space.
/// 0 turned back on one side, 1 kicked into a heap at the foot, 2 dragged off to the floor, 3 stripped, pillow askew.
pub fn bedding(variant: u32) -> Mesh {
    let k = variant % 4;
    let seed = 300 + variant;
    let lie = |p: Vec3, r: f32| {
        let q = p + Vec3::Y * hollow(p.x, p.z);
        let mut o = out_of_box(q, vec3(-0.456, 0.42, -0.95), vec3(0.456, 0.584 + r, 0.95), 0.022 + r) - Vec3::Y * hollow(p.x, p.z);
        if p.z > 0.90 && o.y < 0.76 {
            o.z = o.z.min(0.945); // foot rails
        }
        o.y = o.y.max(0.004 + r * 0.3);
        o
    };
    let mut m = Mesh::new();
    // feather pillow, pressed by a head that is no longer there
    let (pos, deg) = match k {
        1 => (vec3(-0.06, 0.66, -0.66), vec3(0.0, 12.0, 0.0)),
        2 => (vec3(0.10, 0.68, -0.60), vec3(4.0, -28.0, -6.0)),
        3 => (vec3(-0.20, 0.68, -0.52), vec3(0.0, 63.0, 3.0)),
        _ => (vec3(0.01, 0.66, -0.70), vec3(0.0, -4.0, 0.0)),
    };
    let x = posed(pos, deg);
    // the case is cut a little too big for the feathers, so it creases as it fills
    let mut p = Cloth::pillow(vec2(0.72, 0.47), (52, 34), x * Affine3A::from_scale(vec3(0.91, 1.0, 0.89))).sew(0.018);
    let head = x.transform_point3(vec3(0.03, 0.125, 0.02));
    p.run(240, 9.8, 17.0, 0.0, |p| {
        let d = (p - head) / vec3(0.115, 0.095, 0.10);
        let l = d.length();
        lie(if l < 1.0 { head + d / l.max(1e-4) * vec3(0.115, 0.095, 0.10) } else { p }, 0.004)
    });
    let mut skin = p.skin(M::Sheet);
    for v in &mut skin.v {
        // clumped feathers
        let q = x.inverse().transform_point3(v.p);
        v.p += v.n * (0.016 * (fbm3(q * 11.0, 2, seed) - 0.5) + 0.004 * (ridge2(vec2(q.x * 9.0 + q.z * 5.0, q.z * 14.0), 0, 2, seed) - 0.5));
    }
    skin.smooth(75.0);
    m.add(&skin, Affine3A::IDENTITY);
    if k == 3 {
        return m;
    }
    let size = vec2(1.45, 2.05);
    let nz = |q: Vec2, f: f32, s: u32| fbm2(q * f, 0, 3, seed + s) - 0.5;
    let mut c = Cloth::sheet(size, (58, 80), |q| {
        let s = 1.02 - q.y; // metres from the foot hem
        let jig = vec3(nz(q, 5.0, 0) * 0.05, nz(q, 8.0, 1) * 0.05, nz(q, 5.0, 2) * 0.05);
        let p = match k {
            // turned back along a slanting fold
            0 => {
                let line = 1.12 + q.x * 0.55;
                let z = 0.93 - s * 0.93;
                if s < line { vec3(q.x * 0.93, 0.62, z) } else { vec3(q.x * 0.90 + (s - line) * 0.22, 0.665 + 0.02 * (s - line), 0.93 - line * 0.93 + (s - line) * 0.94) }
            }
            // squeezed towards the foot in deep waves
            1 => {
                let w = s * 11.0 + nz(q, 2.0, 3) * 7.0;
                vec3(q.x * 0.72 + 0.06 + nz(q, 3.0, 4) * 0.12, 0.70 + 0.10 * w.sin(), 0.90 - s * 0.40)
            }
            // sliding over the side
            _ => {
                let x = q.x * 0.9 + 0.42 + 0.20 * smoothstep(0.2, 1.6, s);
                vec3(x, 0.64 + 0.03 * (s * 13.0 + nz(q, 2.0, 3) * 6.0).sin(), 0.86 - s * 0.62)
            }
        };
        p + jig
    })
    .sew(0.035);
    c.run(if k == 2 { 420 } else { 300 }, 9.8, 0.0, 0.015, |p| lie(p, 0.004));
    c.iron(2);
    m.add(&c.mesh(0.0016, M::Sheet), Affine3A::IDENTITY);
    m
}
/// Bed, mattress and bedding together.
pub fn made_bed(variant: u32) -> Mesh {
    let mut m = ward_bed(variant);
    let t = bed_tilt(variant);
    m.add(&mattress(0), t * at(0.0, 0.45, 0.0));
    m.add(&bedding(variant), t);
    m
}

// ---------------------------------------------------------------- wheelchair

/// Body and wheels of the wheelchair apart, so that the wheels can turn.
pub struct WheelchairParts {
    pub body: Mesh,
    /// Turns about X, centred on its own origin; hand rim towards +X. Yaw it by 180 degrees for the -X side.
    pub wheel: Mesh,
    /// Where the +X wheel goes; mirror x for the other one. Its y is also the rolling radius.
    pub hub: Vec3,
}

/// 1940s hospital wheelchair, 0.70 wide x 1.02 deep x 1.14 m high, front +Z, seat at y = 0.51.
pub fn wheelchair() -> Mesh {
    let p = wheelchair_parts();
    let mut m = p.body;
    m.add(&p.wheel, at(p.hub.x, p.hub.y, p.hub.z));
    m.add(&p.wheel, posed(vec3(-p.hub.x, p.hub.y, p.hub.z), vec3(37.0, 180.0, 0.0)));
    m
}
pub fn wheelchair_parts() -> WheelchairParts {
    let mut g = Rng::new(1947);
    let mut m = Mesh::new();
    let hub = vec3(0.283, 0.305, -0.155);
    let (x0, wood) = (0.222, M::WoodDark);
    // the back reclines and bows a little
    let back = |y: f32| -0.172 - 0.15 * (y - 0.5) - 0.10 * (y - 0.5).powi(2);
    for s in [-1.0f32, 1.0] {
        let x = s * x0;
        let r = 0.0115;
        // back post running into the push handle
        pipe(&mut m, &[vec3(x, 0.20, -0.196), vec3(x, 0.52, -0.200), vec3(x, 0.965, back(0.965) - 0.026), vec3(x * 1.02, 1.0, -0.45)], r, 0.055, TUBE);
        turned(&mut m, vec3(x * 1.012, 0.991, -0.352), vec3(x * 0.08, 0.085, -1.0), &[(0.0125, 0.0), (0.0165, 0.004), (0.0165, 0.012), (0.0145, 0.016), (0.016, 0.034), (0.0168, 0.055), (0.0155, 0.08), (0.0175, 0.098), (0.0165, 0.108), (0.0, 0.112)], 16, M::Rubber);
        // seat rail turning down to the castor housing, lower rail, arm loop
        pipe(&mut m, &[vec3(x, 0.472, -0.20), vec3(x, 0.472, 0.232), vec3(x, 0.165, 0.232)], r, 0.06, TUBE);
        pipe(&mut m, &[vec3(x, 0.232, -0.196), vec3(x, 0.232, 0.232)], r * 0.92, 0.0, TUBE);
        pipe(&mut m, &[vec3(x, 0.700, -0.222), vec3(x, 0.703, 0.165), vec3(x, 0.472, 0.190)], r * 0.92, 0.075, TUBE);
        pipe(&mut m, &[vec3(x, 0.703, -0.03), vec3(x, 0.472, -0.03)], r * 0.7, 0.0, TUBE);
        // brazed collars where tubes meet
        for (p, d) in [
            (vec3(x, 0.472, -0.200), Vec3::Y), (vec3(x, 0.232, -0.196), Vec3::Y), (vec3(x, 0.700, -0.226), Vec3::Y),
            (vec3(x, 0.232, 0.232), Vec3::Y), (vec3(x, 0.472, 0.189), Vec3::Z), (vec3(x, 0.472, -0.03), Vec3::Z), (vec3(x, 0.702, -0.03), Vec3::Z),
        ] {
            turned(&mut m, p - d * 0.016, d, &[(r, 0.0), (r + 0.0032, 0.003), (r + 0.0036, 0.016), (r + 0.0032, 0.029), (r, 0.032)], 16, TUBE);
        }
        // axle plate
        m.bevel_box(vec3(x + s * 0.011 - 0.0022, 0.216, -0.213), vec3(x + s * 0.011 + 0.0022, 0.375, -0.115), 0.0018, TUBE);
        for (y, z) in [(0.232, -0.13), (0.355, -0.198), (0.232, -0.198), (0.355, -0.13)] {
            bolt(&mut m, vec3(x + s * 0.0132, y, z), Vec3::X * s, 0.0062, M::Rust);
        }
        rod(&mut m, vec3(x - s * 0.012, hub.y, hub.z), vec3(hub.x * s - s * 0.03, hub.y, hub.z), 0.0085, M::Steel);
        turned(&mut m, vec3(x - s * 0.004, hub.y, hub.z), Vec3::X * -s, &[(0.0125, 0.0), (0.0125, 0.008), (0.008, 0.010), (0.0075, 0.016), (0.0, 0.017)], 6, M::Rust);
        // brake: lever, pivot and rubber shoe just clear of the tyre
        let bx = x + s * 0.024;
        let off = if s > 0.0 { 0.0 } else { 0.045 };
        pipe(&mut m, &[vec3(bx, 0.405, 0.150), vec3(bx, 0.476, 0.158), vec3(bx + s * 0.012, 0.600 - off * 0.6, 0.205 + off)], 0.0048, 0.03, TUBE);
        m.sphere(vec3(bx + s * 0.012, 0.606 - off * 0.6, 0.207 + off), 0.0125, 14, M::Bakelite);
        rod(&mut m, vec3(x, 0.472, 0.158), vec3(bx + s * 0.007, 0.472, 0.158), 0.0065, M::Rust);
        m.bevel_box(vec3(bx - 0.006, 0.392, 0.128), vec3(bx + 0.028 * s.max(0.2), 0.418, 0.150), 0.003, M::Rubber);
        // castor in its housing
        turned(&mut m, vec3(x, 0.158, 0.232), Vec3::Y, &[(0.0, 0.0), (0.0165, 0.0), (0.0178, 0.004), (0.0165, 0.010), (0.0165, 0.058), (0.0178, 0.064), (0.0165, 0.068), (0.0118, 0.071)], 18, TUBE);
        m.add(&castor(0.072, 0.175, M::Rubber), at_yaw(x, 0.0, 0.232, if s > 0.0 { 0.5 } else { -0.22 }));
        // carved arm on two screws, worn round at the front
        loft(&mut m, (16, 20), 3.2, wood, |t| {
            let z = lerp(-0.248, 0.222, t);
            let w = 0.0215 + 0.0105 * smoothstep(0.45, 0.88, t) - 0.004 * smoothstep(0.93, 1.0, t);
            let y = 0.7255 - 0.016 * smoothstep(0.80, 1.0, t).powi(2) + 0.003 * (t * PI).sin();
            (vec3(x + s * 0.007 * smoothstep(0.4, 0.9, t), y, z), Vec3::X * w, Vec3::Y * (0.0118 + 0.002 * smoothstep(0.7, 1.0, t)))
        });
        for z in [-0.15, 0.10] {
            bolt(&mut m, vec3(x + s * 0.002, 0.7395, z), Vec3::Y, 0.0045, M::Brass);
        }
        // footrest hanger, hinge and ribbed cast plate; the left one has dropped
        let droop = if s < 0.0 { 0.028 } else { 0.0 };
        pipe(&mut m, &[vec3(s * 0.203, 0.455, 0.225), vec3(s * 0.203, 0.450, 0.300), vec3(s * 0.178, 0.105 - droop, 0.405)], 0.0088, 0.06, TUBE);
        turned(&mut m, vec3(s * 0.203, 0.455, 0.212), Vec3::Z, &[(0.0105, 0.0), (0.0125, 0.003), (0.0125, 0.024), (0.0105, 0.027)], 14, M::Rust);
        let mut plate = Mesh::new();
        let outline = rrect(0.068, 0.085, 0.022, 4);
        let poly: Vec<Vec2> = outline[1..].iter().map(|p| vec2(p.x, -p.z)).collect();
        plate.extrude(&poly, 0.0065, TUBE);
        let mut plate = plate.transformed(Affine3A::from_quat(Quat::from_rotation_x(-FRAC_PI_2)));
        for i in 0..7 {
            let z = -0.063 + i as f32 * 0.021;
            plate.bevel_box(vec3(-0.056, 0.005, z - 0.0025), vec3(0.056, 0.0095, z + 0.0025), 0.0015, TUBE);
        }
        rod(&mut plate, vec3(s * 0.071, 0.002, -0.075), vec3(s * 0.071, 0.002, 0.06), 0.006, M::Rust);
        m.add(&plate, posed(vec3(s * 0.098, 0.098 - droop, 0.425), if s > 0.0 { vec3(12.0, 0.0, 3.0) } else { vec3(17.0, -4.0, 13.0) }));
        // back stile
        loft(&mut m, (14, 14), 3.6, wood, |t| {
            let y = lerp(0.505, 1.105, t);
            (vec3(s * (0.199 - 0.006 * t), y, back(y)), Vec3::X * (0.0165 - 0.002 * t), Vec3::Z * 0.0118)
        });
        for y in [0.56, 0.90] {
            bolt(&mut m, vec3(s * 0.203, y, back(y) + 0.0115), Vec3::Z, 0.0045, M::Brass);
        }
    }
    // crest and lower rails of the back
    loft(&mut m, (22, 16), 3.0, wood, |t| {
        let x = lerp(-0.213, 0.213, t);
        let arch = 1.0 - (x / 0.213).powi(2);
        let y = 1.097 + 0.026 * arch;
        (vec3(x, y, back(y) - 0.006 * arch), Vec3::Y * (0.021 + 0.012 * arch), Vec3::Z * 0.0125)
    });
    loft(&mut m, (10, 14), 3.4, wood, |t| (vec3(lerp(-0.19, 0.19, t), 0.568, back(0.568) - 0.002), Vec3::Y * 0.019, Vec3::Z * 0.0105));
    m.add(&cane(0.366, 0.500, vec2(-0.075, -0.13), 0.062, 11), {
        let (a, b) = (vec3(0.0, 0.585, back(0.585) + 0.002), vec3(0.0, 1.085, back(1.085) + 0.002));
        Affine3A::from_rotation_translation(Quat::from_rotation_arc(Vec3::Y, (b - a).normalize()), (a + b) * 0.5)
    });
    // folding cross under the seat
    for (s, z) in [(1.0f32, -0.045), (-1.0, -0.031)] {
        let (a, b) = (vec3(-s * 0.205, 0.236, z), vec3(s * 0.205, 0.462, z));
        band(&mut m, &[a, a.lerp(b, 0.5), b], Vec3::Y, 0.022, 0.0045, TUBE);
        rod(&mut m, vec3(s * 0.205, 0.462, -0.17), vec3(s * 0.205, 0.462, 0.17), 0.0085, TUBE);
    }
    turned(&mut m, vec3(0.0, 0.349, -0.054), Vec3::Z, &[(0.0, 0.0), (0.0075, 0.0), (0.0075, 0.032), (0.0, 0.034)], 6, M::Rust);
    // sagging leather seat, nailed to its rails
    let crease = |x: f32, z: f32| 0.0045 * (ridge2(vec2(x * 9.0, z * 5.0), 0, 3, 21) - 0.45);
    let seat = surf(40, 40, M::Leather, |u, v| {
        let (a, b) = (u * 2.0 - 1.0, 1.0 - v * 2.0);
        let (x, z) = (a * 0.216, b * 0.212 + 0.012);
        let d = (1.0 - a.abs().powf(2.6)) * (1.0 - 0.72 * b.abs().powf(3.0));
        let roll = smoothstep(0.86, 1.0, b);
        (vec3(x, 0.503 - 0.034 * d + crease(x, z) * (d + 0.1) - 0.024 * roll * roll, z - 0.006 * roll), vec2(x, z))
    });
    m.add(&seat, Affine3A::IDENTITY);
    m.add(&seat, Affine3A::from_scale_rotation_translation(vec3(1.0, 1.0, 1.0), Quat::IDENTITY, vec3(0.0, -0.005, 0.0)));
    for s in [-1.0f32, 1.0] {
        board(&mut m, vec3(s * 0.196, 0.478, -0.196), vec3(s * 0.219, 0.500, 0.212), wood);
        for i in 0..14 {
            let z = -0.185 + i as f32 * 0.0295;
            if g.chance(0.12) {
                continue;
            }
            bolt(&mut m, vec3(s * 0.2085, 0.5045, z), Vec3::Y, 0.0048, M::Brass);
        }
    }
    // heel strap between the hangers
    let heel: Vec<Vec3> = curve(&[vec3(-0.196, 0.235, 0.345), vec3(-0.10, 0.205, 0.318), vec3(0.03, 0.198, 0.308), vec3(0.12, 0.214, 0.322), vec3(0.193, 0.255, 0.345)], 6);
    band(&mut m, &heel, Vec3::Y, 0.034, 0.003, M::Leather);
    // waist strap: buckled to the right rail, across the seat, over the edge and hanging
    let belt = curve(&[
        vec3(0.206, 0.585, -0.196), vec3(0.186, 0.535, -0.165), vec3(0.150, 0.496, -0.115), vec3(0.095, 0.482, -0.045), vec3(0.055, 0.480, 0.045), vec3(0.036, 0.487, 0.130),
        vec3(0.030, 0.494, 0.190), vec3(0.028, 0.488, 0.224), vec3(0.027, 0.455, 0.236), vec3(0.030, 0.390, 0.231), vec3(0.037, 0.330, 0.226),
    ], 6);
    band(&mut m, &belt, vec3(1.0, 0.12, 0.3), 0.036, 0.0032, M::Leather);
    m.add(&buckle(0.040), posed(vec3(0.038, 0.314, 0.226), vec3(4.0, 14.0, 6.0)));
    band(&mut m, &curve(&[vec3(0.021, 0.358, 0.2335), vec3(0.022, 0.349, 0.235), vec3(0.052, 0.349, 0.2345), vec3(0.053, 0.356, 0.2325)], 3), Vec3::Y, 0.010, 0.002, M::Leather);
    // its other half, hanging down the inside of the left post
    let tail = curve(&[vec3(-0.209, 0.600, -0.190), vec3(-0.190, 0.570, -0.150), vec3(-0.186, 0.520, -0.128), vec3(-0.170, 0.497, -0.090), vec3(-0.120, 0.484, -0.050), vec3(-0.085, 0.481, -0.075)], 6);
    band(&mut m, &tail, vec3(0.1, 0.3, 1.0), 0.034, 0.003, M::Leather);
    // wrist cuff left open on the left arm
    let c = vec3(-x0, 0.7255, 0.085);
    let cuff = curve(&[
        c + vec3(0.012, -0.040, 0.004), c + vec3(-0.020, -0.034, 0.0), c + vec3(-0.036, -0.010, 0.0), c + vec3(-0.030, 0.014, 0.0), c + vec3(0.0, 0.0185, 0.0), c + vec3(0.030, 0.015, 0.002),
        c + vec3(0.040, -0.012, 0.006), c + vec3(0.043, -0.065, 0.012), c + vec3(0.040, -0.130, 0.017),
    ], 6);
    band(&mut m, &cuff, Vec3::Z, 0.038, 0.0034, M::Leather);
    m.add(&buckle(0.030), posed(c + vec3(0.0395, -0.139, 0.0175), vec3(0.0, 84.0, 0.0)));
    settle(&mut m, 0.0022, 5);
    WheelchairParts { body: m, wheel: spoked_wheel(hub.y, 3), hub }
}
/// Six-way woven cane panel `w` x `h` in the XY plane, slack, with a burst hole at `hole` of radius `tear`.
fn cane(w: f32, h: f32, hole: Vec2, tear: f32, seed: u32) -> Mesh {
    let mut m = Mesh::new();
    let mut g = Rng::new(seed);
    let pitch = 0.0132;
    let half = vec2(w, h) * 0.5;
    let sag = |q: Vec2| -0.016 * (1.0 - (q.x / half.x).powi(2)).max(0.0) * (1.0 - (q.y / half.y).powi(2)).max(0.0);
    let torn = |q: Vec2| ((q - hole) / vec2(1.0, 1.35)).length() < tear * (0.55 + 0.9 * vnoise2(q * 38.0, 0, seed));
    // (direction, spacing, height in the weave)
    let sets = [(vec2(0.0, 1.0), pitch, 0.0), (vec2(1.0, 0.0), pitch, 0.0012), (vec2(1.0, 1.0).normalize(), pitch * 0.7071, 0.0022), (vec2(1.0, -1.0).normalize(), pitch * 0.7071, 0.0032)];
    for (k, (d, gap, lift)) in sets.into_iter().enumerate() {
        let n = vec2(-d.y, d.x);
        let reach = half.x * n.x.abs() + half.y * n.y.abs();
        let count = (reach / gap) as i32;
        for i in -count..=count {
            for pair in if k < 2 { &[-0.0016f32, 0.0016][..] } else { &[0.0][..] } {
                let c = n * (i as f32 * gap + if k < 2 { 0.0 } else { 0.0 } + pair + g.range(-0.0004, 0.0004));
                // clip the line c + d t to the panel
                let (mut t0, mut t1) = (-9.0f32, 9.0f32);
                for a in 0..2 {
                    if d[a].abs() > 1e-4 {
                        let (p, q) = ((-half[a] - c[a]) / d[a], (half[a] - c[a]) / d[a]);
                        (t0, t1) = (t0.max(p.min(q)), t1.min(p.max(q)));
                    }
                }
                let len = t1 - t0;
                if len < 0.02 {
                    continue;
                }
                let steps = (len / 0.03).ceil() as usize;
                let mut run: Vec<Vec3> = vec![];
                let mut flush = |run: &mut Vec<Vec3>, broken: bool, m: &mut Mesh| {
                    if run.len() > 1 {
                        if broken {
                            let (e, p) = (run[run.len() - 1], run[run.len() - 2]);
                            let dir = (e - p).normalize_or_zero();
                            let curl = g.range(0.4, 1.4);
                            run.push(e + dir * 0.012 + vec3(0.0, -0.002, -0.006 * curl));
                            run.push(e + dir * 0.019 + vec3(g.range(-0.004, 0.004), -0.006, -0.017 * curl));
                        }
                        cane_strand(m, run, n, 0.0024);
                    }
                    run.clear();
                };
                for j in 0..=steps {
                    let q = c + d * (t0 + len * j as f32 / steps as f32);
                    let p = vec3(q.x, q.y, sag(q) + lift);
                    if torn(q) {
                        flush(&mut run, true, &mut m);
                    } else {
                        run.push(p);
                    }
                }
                flush(&mut run, false, &mut m);
            }
        }
    }
    m
}
/// Flat two-sided strip, cheap enough to use by the hundred.
fn cane_strand(m: &mut Mesh, p: &[Vec3], side: Vec2, w: f32) {
    let s = side.extend(0.0) * (w * 0.5);
    for f in [1.0f32, -1.0] {
        let base = m.v.len() as u32;
        let mut len = 0.0;
        for (i, q) in p.iter().enumerate() {
            len += if i > 0 { q.distance(p[i - 1]) } else { 0.0 };
            for e in [-1.0f32, 1.0] {
                m.vert(*q + s * e + Vec3::Z * (f * 0.0004), (Vec3::Z * f + s * (e * 260.0)).normalize(), grain_uv(len, e * w));
            }
        }
        for i in 0..p.len() as u32 - 1 {
            let a = base + i * 2;
            let up = s.cross(p[i as usize + 1] - p[i as usize]).z * f > 0.0;
            let q = if up { [a, a + 1, a + 3, a + 2] } else { [a, a + 2, a + 3, a + 1] };
            m.tri(q[0], q[1], q[2], CANE);
            m.tri(q[0], q[2], q[3], CANE);
        }
    }
}

// ---------------------------------------------------------------- hydrotherapy

/// Inner wall of the tub: (height, inset from the lip).
const TUB: [(f32, f32); 11] = [(0.62, 0.0), (0.56, 0.009), (0.48, 0.018), (0.38, 0.030), (0.28, 0.048), (0.225, 0.070), (0.190, 0.100), (0.170, 0.142), (0.158, 0.200), (0.152, 0.270), (0.150, 0.350)];

/// Half-width, head end and tap end extents of the inside at height `y`; the head end slopes more.
fn tub_section(y: f32) -> (f32, f32, f32) {
    let y = y.clamp(TUB[10].0, TUB[0].0);
    let i = TUB.iter().rposition(|p| p.0 >= y).unwrap_or(0).min(9);
    let (a, b) = (TUB[i], TUB[i + 1]);
    let inset = lerp(a.1, b.1, (a.0 - y) / (a.0 - b.0));
    let slope = 0.17 * (1.0 - (y - 0.15) / 0.47).powf(1.4);
    (0.350 - inset, 0.900 - inset * 0.9 - slope, 0.900 - inset * 0.95)
}
/// Point of a tub ring: superellipse, squarer at the tap end (+Z).
fn tub_ring(a: f32, (hx, head, tap): (f32, f32, f32)) -> Vec3 {
    let (s, c) = a.sin_cos();
    let e = if s > 0.0 { 2.0 / 3.6 } else { 2.0 / 2.7 };
    let p = |v: f32| v.signum() * v.abs().powf(e);
    vec3(hx * p(c), 0.0, if s > 0.0 { tap } else { head } * p(s))
}

/// Angles of `n` + 1 points spaced evenly round the lip, with their running distance.
fn tub_round(n: u32) -> Vec<(f32, f32)> {
    let lip = |a: f32| tub_ring(a, (0.350, 0.900, 0.900));
    let fine = 4096;
    let mut run = vec![0.0f32];
    for i in 0..fine {
        let a = |i: usize| i as f32 / fine as f32 * TAU;
        run.push(run[i] + lip(a(i)).distance(lip(a(i + 1))));
    }
    let total = run[fine];
    (0..=n)
        .map(|k| {
            let want = total * k as f32 / n as f32;
            let i = run.partition_point(|r| *r < want).clamp(1, fine);
            let t = (want - run[i - 1]) / (run[i] - run[i - 1]).max(1e-9);
            ((i as f32 - 1.0 + t) / fine as f32 * TAU, want)
        })
        .collect()
}

/// Roll-top cast-iron hydrotherapy tub, 0.8 x 1.9 m, rim at 0.62 m, hollow; head at -Z, taps at +Z (pipes reach z = 1.05).
pub fn bathtub() -> Mesh {
    let mut m = Mesh::new();
    let seg = 84u32;
    let rim = (0.350, 0.900, 0.900);
    let grow = |(a, b, c): (f32, f32, f32), d: f32| (a + d, b + d, c + d);
    let wave = |a: f32, y: f32| 0.0022 * (fbm2(vec2(a * 3.0, y * 9.0), 0, 2, 8) - 0.5);
    let lip = tub_round(seg);
    let round = |u: f32| lip[(u * seg as f32).round() as usize];
    // inside, from the lip down: enamel, a rusty tide line of wandering width, then limescale
    let tide = |a: f32| 0.486 + 0.010 * wobble(a * 2.3, 4) + 0.005 * wobble(a * 9.0, 5);
    let line = |a: f32| 0.004 + 0.007 * vnoise2(vec2(a * 6.0, 0.0), 0, 6).powi(2);
    // height and depth down the wall as a function of arc length
    let mut arc = vec![0.0f32];
    for w in TUB.windows(2) {
        arc.push(arc[arc.len() - 1] + vec2(w[0].0 - w[1].0, w[0].1 - w[1].1).length());
    }
    let depth = |y: f32| {
        let i = TUB.iter().rposition(|p| p.0 >= y).unwrap_or(0).min(9);
        lerp(arc[i], arc[i + 1], ((TUB[i].0 - y) / (TUB[i].0 - TUB[i + 1].0)).clamp(0.0, 1.0))
    };
    let height = |d: f32| {
        let i = arc.iter().rposition(|a| *a <= d).unwrap_or(0).min(9);
        lerp(TUB[i].0, TUB[i + 1].0, ((d - arc[i]) / (arc[i + 1] - arc[i])).clamp(0.0, 1.0))
    };
    for (part, rows, mat) in [(0, 6u32, M::Enamel), (1, 1, M::Rust), (2, 20, SCALE), (3, 14, SCALE)] {
        let g = surf(seg, rows, mat, |u, v| {
            let (a, len) = round(1.0 - u);
            let (d0, d1) = match part {
                0 => (depth(0.603), depth(tide(a))),
                1 => (depth(tide(a)), depth(tide(a) - line(a))),
                2 => (depth(tide(a) - line(a)), 0.40),
                _ => (0.40, arc[10]),
            };
            let d = lerp(d0, d1, v);
            let y = height(d);
            let p = tub_ring(a, grow(tub_section(y), wave(a, y) * smoothstep(0.17, 0.25, y)));
            // floor falls towards the waste
            let fall = 0.012 * smoothstep(0.30, 0.16, y) * (p.z / 0.8);
            (p + Vec3::Y * (y - fall), if part == 3 { vec2(p.x + 0.35, p.z) } else { vec2(len, d) })
        });
        m.add(&g, Affine3A::IDENTITY);
    }
    // rolled rim
    let roll = surf(16, seg, M::Enamel, |u, v| {
        let (a, len) = round(v);
        let k = PI + (u * 1.42 - 0.02) * -PI;
        let c = grow(rim, 0.0235);
        let r = 0.0245;
        let d = tub_ring(a, grow(c, r * k.cos()));
        (d + Vec3::Y * (0.597 + r * k.sin() + 0.0015 * wobble(a * 1.3, 2)), vec2(u * 0.1, len))
    });
    m.add(&roll, Affine3A::IDENTITY);
    // outside, closed underneath
    let shell = surf(seg, 22, M::Enamel, |u, v| {
        let (a, len) = round(u);
        let y = lerp(0.128, 0.586, v.powf(1.6));
        let p = tub_ring(a, grow(tub_section(y + 0.012), 0.013 + wave(a + 3.0, y)));
        (p + Vec3::Y * y, vec2(len, -y - (0.35 - p.x.abs()).max(0.0)))
    });
    // surf faces dP/du x dP/dv: going round clockwise from above, so walk it backwards
    m.add(&shell, Affine3A::IDENTITY);
    // ball feet on cast brackets
    for (sx, z) in [(-1.0f32, -0.52f32), (1.0, -0.52), (-1.0, 0.62), (1.0, 0.62)] {
        let sz = z.signum();
        let q = |t: f32| {
            let p = curve(&[vec3(0.236, 0.186, 0.0), vec3(0.262, 0.160, 0.0), vec3(0.285, 0.100, 0.0), vec3(0.262, 0.050, 0.0), vec3(0.285, 0.018, 0.0)], 8);
            let f = t * (p.len() - 1) as f32;
            let i = (f as usize).min(p.len() - 2);
            p[i].lerp(p[i + 1], f - i as f32)
        };
        loft(&mut m, (18, 14), 2.6, M::Enamel, |t| {
            let (p, d) = (q(t), (q((t + 0.03).min(1.0)) - q((t - 0.03).max(0.0))).normalize());
            let w = 0.060 * (1.0 - smoothstep(0.0, 0.55, t)) + 0.017 + 0.012 * smoothstep(0.8, 1.0, t);
            let th = 0.010 + 0.010 * (t * PI).sin();
            (vec3(p.x * sx, p.y, z + sz * 0.02 * t), Vec3::Z * w, vec3(-d.y * sx, d.x, 0.0) * th)
        });
        m.sphere(vec3(0.292 * sx, 0.022, z + sz * 0.02), 0.0225, 18, M::Enamel);
        bolt(&mut m, vec3(0.270 * sx, 0.158, z), vec3(sx, 0.5, 0.0).normalize(), 0.008, M::Rust);
    }
    // supplies on standpipes behind the tap end, joined by a mixer with a swan neck
    let (py, pz) = (0.80, 1.005);
    for s in [-1.0f32, 1.0] {
        let x = s * 0.095;
        rod(&mut m, vec3(x, 0.0, pz), vec3(x, py, pz), 0.0135, M::Brass);
        turned(&mut m, vec3(x, 0.0, pz), Vec3::Y, &[(0.036, 0.0), (0.036, 0.004), (0.024, 0.010), (0.0145, 0.014)], 20, M::Chrome);
        for y in [0.33, 0.62] {
            turned(&mut m, vec3(x, y, pz), Vec3::Y, &[(0.0135, 0.0), (0.019, 0.002), (0.019, 0.022), (0.0135, 0.024)], 6, M::Brass);
        }
        turned(&mut m, vec3(x, py - 0.02, pz), Vec3::Y, &[(0.014, 0.0), (0.022, 0.006), (0.023, 0.034), (0.018, 0.042), (0.013, 0.050), (0.011, 0.066), (0.0, 0.067)], 18, M::Chrome);
        // cross handle with ball ends
        let c = vec3(x, py + 0.055, pz);
        for i in 0..4 {
            let a = i as f32 * FRAC_PI_2 + if s > 0.0 { 0.35 } else { 0.9 };
            let d = vec3(a.cos(), 0.0, a.sin());
            turned(&mut m, c, d, &[(0.0052, 0.0), (0.0046, 0.018), (0.0070, 0.027), (0.0076, 0.033), (0.0052, 0.038), (0.0, 0.040)], 10, M::Chrome);
        }
        turned(&mut m, c - Vec3::Y * 0.009, Vec3::Y, &[(0.009, 0.0), (0.0115, 0.006), (0.0115, 0.013), (0.0085, 0.018), (0.0, 0.0195)], 16, M::Chrome);
        // wall stay
        rod(&mut m, vec3(x, 0.545, pz), vec3(x * 0.9, 0.545, 0.918), 0.006, M::Brass);
    }
    rod(&mut m, vec3(-0.095, py, pz), vec3(0.095, py, pz), 0.0155, M::Chrome);
    turned(&mut m, vec3(0.0, py - 0.022, pz), Vec3::Y, &[(0.0, 0.0), (0.020, 0.002), (0.026, 0.012), (0.026, 0.034), (0.019, 0.044), (0.0145, 0.050)], 18, M::Chrome);
    pipe(&mut m, &[vec3(0.0, py + 0.02, pz), vec3(0.0, py + 0.125, pz), vec3(0.0, py + 0.125, pz - 0.185), vec3(0.0, py + 0.03, pz - 0.185)], 0.0115, 0.065, M::Chrome);
    turned(&mut m, vec3(0.0, py + 0.038, pz - 0.185), Vec3::NEG_Y, &[(0.0115, 0.0), (0.0145, 0.003), (0.0145, 0.020), (0.0118, 0.022), (0.0105, 0.012)], 16, M::Chrome);
    // waste: grid in the floor, trap and pipe below; overflow rose under the taps
    let wz = 0.60;
    turned(&mut m, vec3(0.0, 0.1395, wz), Vec3::Y, &[(0.036, 0.0), (0.036, 0.0035), (0.031, 0.0045), (0.026, 0.0025), (0.0, 0.0022)], 24, M::Brass);
    for i in 0..6 {
        let a = i as f32 / 6.0 * TAU;
        turned(&mut m, vec3(a.cos() * 0.0155, 0.1412, wz + a.sin() * 0.0155), Vec3::Y, &[(0.0052, 0.0), (0.0, 0.0008)], 10, M::Void);
    }
    pipe(&mut m, &[vec3(0.0, 0.14, wz), vec3(0.0, 0.055, wz), vec3(0.0, 0.055, wz + 0.17), vec3(0.0, 0.0, wz + 0.17)], 0.024, 0.045, M::Rust);
    turned(&mut m, vec3(0.0, 0.085, wz), Vec3::Y, &[(0.024, 0.0), (0.033, 0.003), (0.033, 0.026), (0.024, 0.029)], 8, M::Rust);
    let oz = tub_section(0.535).2;
    turned(&mut m, vec3(0.0, 0.535, oz + 0.001), vec3(0.0, 0.1, -1.0), &[(0.030, 0.0), (0.030, 0.003), (0.026, 0.005), (0.0, 0.006)], 22, M::Brass);
    for i in 0..5 {
        let a = i as f32 / 5.0 * TAU + 0.3;
        turned(&mut m, vec3(a.cos() * 0.014, 0.535 + a.sin() * 0.014, oz - 0.0042), vec3(0.0, 0.1, -1.0), &[(0.0045, 0.0), (0.0, 0.0008)], 10, M::Void);
    }
    m
}
/// Still water filling `bathtub()` to y = 0.47, normal up.
pub fn tub_water() -> Mesh {
    let s = tub_section(0.47);
    let edge = (s.0 + 0.003, s.1 + 0.003, s.2 + 0.003);
    let mut m = Mesh::new();
    let (seg, rings) = (84u32, 18u32);
    let lip = tub_round(seg);
    for r in 0..=rings {
        let k = r as f32 / rings as f32;
        for i in 0..seg {
            let p = tub_ring(lip[i as usize].0, edge) * k + Vec3::Y * 0.47;
            m.vert(p, Vec3::Y, vec2(p.x, p.z));
        }
    }
    for r in 0..rings {
        for i in 0..seg {
            let (a, b) = (r * seg + i, r * seg + (i + 1) % seg);
            if r > 0 {
                m.tri(a, b, b + seg, M::Water);
            }
            m.tri(a, b + seg, a + seg, M::Water);
        }
    }
    m
}
/// How far the tub lip must grow to pass through a plan point (negative inside), and the outward direction there.
fn tub_off(p: Vec2) -> (f32, Vec2) {
    let e = if p.y > 0.0 { 3.6 } else { 2.7 };
    let (mut d, mut n) = (0.0f32, Vec2::X);
    for _ in 0..4 {
        let h = vec2(0.350, 0.900) + d.max(-0.3);
        let q = (p / h).abs().max(Vec2::splat(1e-4));
        let f = (q.x.powf(e) + q.y.powf(e)).powf(1.0 / e).max(1e-3);
        let g = (q / f).powf(e - 1.0) / h;
        d += (f - 1.0) / g.dot(q).max(0.2);
        n = vec2(p.x.signum() * g.x, p.y.signum() * g.y).normalize_or(Vec2::X);
    }
    (d, n)
}
/// Canvas cover laced over the tub rim with a hemmed neck hole near the head end (centre z = -0.60).
pub fn tub_canvas() -> Mesh {
    let hole = vec2(0.0, -0.60);
    let hr = vec2(0.125, 0.105);
    let rim = |a: f32, d: f32| tub_ring(a, (0.350 + d, 0.900 + d, 0.900 + d));
    // flat pattern: rings from the neck hole out to the edge, which folds a hand's breadth down over the roll
    let (seg, rings) = (108u32, 34u32);
    let lip = tub_round(seg);
    let angle = |i: u32| lip[(i % seg) as usize].0;
    let mut c = Cloth { p: vec![], v: vec![], w: vec![], uv: vec![], t: vec![], links: vec![], bends: vec![], bend: 0.05, hem: vec![], sweeps: 18 };
    for r in 0..=rings {
        // wide rings over the span, then 1 cm ones that can follow the roll
        let k = (r as f32 / (rings - 13) as f32).min(1.0).powf(1.1);
        let grow = -0.020 + 0.132 * r.saturating_sub(rings - 13) as f32 / 13.0;
        for i in 0..seg {
            let a = angle(i);
            let o = rim(a, grow);
            let q = (hole + vec2(a.cos(), a.sin()) * hr).lerp(vec2(o.x, o.z), k);
            let (d, n) = tub_off(q);
            let down = (d - 0.052).max(0.0);
            let e = q - n * down;
            c.uv.push(q);
            c.p.push(vec3(e.x, 0.630 - down * 1.05 + 0.004 * (fbm2(q * 9.0, 0, 2, 3) - 0.5), e.y));
        }
    }
    for r in 0..rings {
        for i in 0..seg {
            let (a, b) = (r * seg + i, r * seg + (i + 1) % seg);
            c.t.extend(if (r + i) % 2 == 0 { [[a, b, b + seg], [a, b + seg, a + seg]] } else { [[a, b, a + seg], [b, b + seg, a + seg]] });
        }
    }
    let mut c = c.sew(0.10);
    // eyelets: every fourth point of the edge is lashed down, two of them slackly
    let last = (rings * seg) as usize;
    let mut eyes = vec![];
    for i in (0..seg as usize).step_by(4) {
        let slack = if i == 24 || i == 28 { 0.02 } else { 0.0 };
        c.p[last + i] = rim(angle(i as u32), 0.056 + slack) + Vec3::Y * (0.546 - slack);
        c.w[last + i] = 0.0;
        eyes.push(last + i);
    }
    // keep off the roll of the rim
    c.run(150, 3.0, 0.0, 0.0, |p| {
        let (d, n) = tub_off(vec2(p.x, p.z));
        let (q, clear) = (vec2(d - 0.0235, p.y - 0.597), 0.0275);
        let l = q.length();
        if l > clear {
            return p;
        }
        let k = q * (clear / l.max(1e-3) - 1.0);
        p + vec3(n.x * k.x, k.y, n.y * k.x)
    });
    let mut m = c.mesh(0.0022, M::Sheet);
    // corded hem round the hole and the lacing below the rim
    let ring: Vec<Vec3> = (0..=seg as usize).map(|i| c.p[i % seg as usize]).collect();
    m.tube(&ring, 0.0062, 9, M::Sheet);
    let edge: Vec<Vec3> = (0..=seg as usize).map(|i| c.p[last + i % seg as usize]).collect();
    m.tube(&edge, 0.0042, 7, M::Sheet);
    for (k, &i) in eyes.iter().enumerate() {
        let p = c.p[i];
        let out = vec3(p.x / 0.41, 0.0, p.z / 0.96).normalize();
        torus(&mut m, p + out * 0.004 + Vec3::Y * 0.012, out, 0.0068, 0.0019, (14, 6), M::Brass);
        let i = i as u32 - last as u32;
        let under = |a: f32, y: f32| rim(a, 0.020) + Vec3::Y * y;
        let (before, after) = (angle(i + seg - 2), angle(i + 2));
        if k != 6 {
            let cord = curve(&[under(before, 0.505), p + out * 0.007 + Vec3::Y * 0.004, p + out * 0.010 + Vec3::Y * 0.013, p + out * 0.006 + Vec3::Y * 0.003, under(after, 0.505)], 4);
            m.tube(&cord, 0.0024, 6, M::Sheet);
        } else {
            m.tube(&curve(&[p + out * 0.008 + Vec3::Y * 0.012, p + out * 0.016 - Vec3::Y * 0.02, p + out * 0.010 - Vec3::Y * 0.12, p + out * 0.022 - Vec3::Y * 0.21], 6), 0.0024, 6, M::Sheet);
        }
    }
    m
}

// ---------------------------------------------------------------- wheeled steel

/// Tubular stretcher trolley, 0.62 x 2.0 m, pad surface at y = 0.85, head at -Z, side rails (the +X one dropped).
pub fn gurney() -> Mesh {
    let mut m = Mesh::new();
    let (hx, hz, r) = (0.275, 0.965, 0.0145);
    // litter frame and slats
    let ring: Vec<Vec3> = rrect(hx, hz, 0.075, 8).into_iter().map(|p| p + Vec3::Y * 0.775).collect();
    m.tube(&ring, r, 14, TUBE);
    for i in 0..9 {
        let z = -0.84 + i as f32 * 0.21;
        m.bevel_box(vec3(-hx, 0.768, z - 0.02), vec3(hx, 0.773, z + 0.02), 0.002, TUBE);
    }
    // legs: two crossed pairs a side, tied by stretchers
    for s in [-1.0f32, 1.0] {
        let x = s * 0.235;
        for (z0, z1) in [(-0.70, -0.80), (0.70, 0.80)] {
            pipe(&mut m, &[vec3(x, 0.775, z0), vec3(x, 0.20, z1), vec3(x, 0.165, z1)], r * 0.95, 0.03, TUBE);
            turned(&mut m, vec3(x, 0.742, z0), Vec3::Y, &[(r, 0.0), (r + 0.004, 0.003), (r + 0.004, 0.026), (r, 0.030)], 14, TUBE);
            // jacking strut
            pipe(&mut m, &[vec3(x, 0.40, z1 * 0.957), vec3(x, 0.745, z0 * 0.60)], 0.0085, 0.0, TUBE);
            bolt(&mut m, vec3(x + s * 0.013, 0.40, z1 * 0.957), Vec3::X * s, 0.008, M::Rust);
        }
        rod(&mut m, vec3(x, 0.27, -0.775), vec3(x, 0.27, 0.775), r * 0.85, TUBE);
        // guard rail: up on the left, swung down on the right
        let (y0, y1, dx) = if s < 0.0 { (0.80, 1.045, 0.0) } else { (0.755, 0.52, 0.022) };
        let gx = s * (hx + 0.022 + dx);
        let lift = |z: f32| if s < 0.0 { 0.006 * z } else { -0.022 * (z + 0.6) };
        pipe(&mut m, &[vec3(gx, y0, -0.62), vec3(gx, y1 + lift(-0.62), -0.62), vec3(gx, y1 + lift(0.62), 0.62), vec3(gx, y0, 0.62)], 0.0095, 0.07, TUBE);
        for (i, z) in [-0.31, 0.0, 0.31].into_iter().enumerate() {
            pipe(&mut m, &[vec3(gx, y0, z), vec3(gx, y1 + lift(z), z)], 0.0062, 0.0, TUBE);
            if i == 1 {
                rod(&mut m, vec3(gx, lerp(y0, y1, 0.5), -0.62), vec3(gx, lerp(y0, y1, 0.5) + lift(0.62) * 0.5, 0.62), 0.0062, TUBE);
            }
        }
        for z in [-0.62, 0.62] {
            turned(&mut m, vec3(s * hx, 0.778, z), Vec3::X * s, &[(0.0, -0.005), (0.017, -0.004), (0.017, 0.022 + dx), (0.012, 0.028 + dx), (0.0, 0.029 + dx)], 14, TUBE);
        }
    }
    for z in [-0.775, 0.775] {
        rod(&mut m, vec3(-0.235, 0.27, z), vec3(0.235, 0.27, z), r * 0.85, TUBE);
        // push handles at both ends
        let e = z.signum();
        pipe(&mut m, &[vec3(-0.17, 0.775, e * hz), vec3(-0.17, 0.80, e * (hz + 0.055)), vec3(0.17, 0.80, e * (hz + 0.055)), vec3(0.17, 0.775, e * hz)], 0.0105, 0.04, TUBE);
        rod(&mut m, vec3(-0.095, 0.80, e * (hz + 0.055)), vec3(0.095, 0.80, e * (hz + 0.055)), 0.0142, M::Rubber);
    }
    // wire tray below
    for i in 0..13 {
        let x = -0.21 + i as f32 * 0.035;
        rod(&mut m, vec3(x, 0.282 - 0.008 * (1.0 - (x / 0.21f32).powi(2)), -0.77), vec3(x, 0.282, 0.77), 0.0022, TUBE);
    }
    settle(&mut m, 0.003, 77);
    let mut g = Rng::new(12);
    for x in [-0.235, 0.235] {
        for z in [-0.80, 0.80] {
            m.add(&castor(0.075, 0.19, M::Rubber), at_yaw(x, 0.0, z, g.range(-2.6, 2.6)));
        }
    }
    // thin cracked pad, hollowed by use
    let pad = cushion(vec3(0.535, 0.066, 1.88), (36, 80), M::Leather, |x, z| {
        -0.010 * hollow(x * 1.3, z) / 0.03 + 0.0036 * (ridge2(vec2(x * 7.0, z * 13.0), 0, 3, 61) - 0.45) - 0.004 * (-((z.abs() - 0.46) / 0.012).powi(2)).exp()
    });
    m.add(&pad, at(0.0, 0.786, 0.0));
    let seam: Vec<Vec3> = rrect(0.268, 0.940, 0.022, 4).into_iter().flat_map(|p| [p + Vec3::Y * 0.819]).collect();
    m.tube(&seam, 0.0042, 7, M::Leather);
    // straps: one buckled across, one undone with both ends hanging
    let y = |x: f32| 0.857 - 0.004 * (1.0 - (x / 0.27f32).powi(2)) + 0.002;
    let across: Vec<Vec3> = (0..=16).map(|i| lerp(-0.262, 0.262, i as f32 / 16.0)).map(|x| vec3(x, y(x), 0.40 + 0.01 * (x * 5.0).sin())).collect();
    let mut a = vec![vec3(-0.275, 0.765, 0.398), vec3(-0.281, 0.80, 0.398), vec3(-0.277, 0.84, 0.399)];
    a.extend(across);
    a.extend([vec3(0.277, 0.84, 0.405), vec3(0.281, 0.80, 0.406), vec3(0.275, 0.765, 0.406)]);
    band(&mut m, &curve(&a, 2), Vec3::Z, 0.045, 0.0034, M::Leather);
    m.add(&buckle(0.050), posed(vec3(0.075, 0.863, 0.404), vec3(-90.0, 90.0, 0.0)));
    for (s, len, z) in [(-1.0f32, 0.36, -0.30), (1.0, 0.15, -0.33)] {
        let p = curve(&[vec3(s * 0.035, y(0.0) - 0.004, z + 0.030), vec3(s * 0.13, y(0.13) - 0.002, z + 0.010), vec3(s * 0.235, y(0.235), z), vec3(s * 0.276, 0.845, z - 0.002), vec3(s * 0.304, 0.79, z - 0.004), vec3(s * 0.307, 0.79 - len * 0.5, z - 0.01), vec3(s * 0.300, 0.79 - len, z - 0.004)], 6);
        band(&mut m, &p, Vec3::Z, 0.045, 0.0034, M::Leather);
        if s > 0.0 {
            m.add(&buckle(0.050), posed(vec3(0.300, 0.79 - len - 0.016, z - 0.004), vec3(0.0, 90.0, 0.0)));
        }
    }
    m
}

/// Two-tier enamel instrument trolley, 0.62 x 0.44 m, top at 0.83 m, laid out with bowls, bottles and a tray.
pub fn instrument_trolley() -> Mesh {
    let mut m = Mesh::new();
    let (hx, hz, r) = (0.295, 0.205, 0.0105);
    for (sx, sz) in [(-1.0f32, -1.0f32), (1.0, -1.0), (-1.0, 1.0), (1.0, 1.0)] {
        let (x, z) = (sx * hx, sz * hz);
        rod(&mut m, vec3(x, 0.115, z), vec3(x, 0.872, z), r, M::Enamel);
        turned(&mut m, vec3(x, 0.870, z), Vec3::Y, &[(r, 0.0), (0.0135, 0.003), (0.0135, 0.010), (0.006, 0.017), (0.0, 0.018)], 14, M::Chrome);
        for y in [0.30, 0.80] {
            turned(&mut m, vec3(x, y - 0.014, z), Vec3::Y, &[(r, 0.0), (0.0145, 0.002), (0.0145, 0.026), (r, 0.028)], 14, M::Enamel);
        }
    }
    let shelf = |y: f32, sag: f32| {
        let mut b = Mesh::new();
        // pressed steel tray: floor, turned-up lip, rolled edge
        let f = surf(24, 16, M::Enamel, |u, v| {
            let (x, z) = ((u - 0.5) * 2.0 * (hx - 0.004), (0.5 - v) * 2.0 * (hz - 0.004));
            (vec3(x, y - sag * (1.0 - (x / hx).powi(2)) * (1.0 - (z / hz).powi(2)), z), vec2(x, z))
        });
        b.add(&f, Affine3A::IDENTITY);
        b.add(&f, Affine3A::from_scale_rotation_translation(vec3(1.0, -1.0, 1.0), Quat::IDENTITY, vec3(0.0, 2.0 * y - 0.0016 - 2.0 * sag, 0.0)));
        let edge = rrect(hx - 0.002, hz - 0.002, 0.012, 4);
        band(&mut b, &edge.iter().map(|p| *p + Vec3::Y * (y + 0.004)).collect::<Vec<_>>(), Vec3::Y, 0.026, 0.0014, M::Enamel);
        b.tube(&edge.iter().map(|p| *p + Vec3::Y * (y + 0.0165)).collect::<Vec<_>>(), 0.0032, 8, M::Enamel);
        b
    };
    m.add(&shelf(0.815, 0.002), Affine3A::IDENTITY);
    m.add(&shelf(0.300, 0.006), posed(vec3(0.0, 0.0, 0.0), vec3(0.0, 0.0, 0.6)));
    // gallery rail and push bar
    let gal = |z: f32| [vec3(-hx, 0.862, z), vec3(hx, 0.862, z)];
    rod(&mut m, gal(-hz)[0], gal(-hz)[1], 0.0045, M::Chrome);
    pipe(&mut m, &[vec3(hx, 0.79, -hz * 0.75), vec3(hx + 0.075, 0.83, -hz * 0.75), vec3(hx + 0.075, 0.83, hz * 0.75), vec3(hx, 0.79, hz * 0.75)], 0.0085, 0.045, M::Chrome);
    settle(&mut m, 0.002, 41);
    for (i, (x, z)) in [(-hx, -hz), (hx, -hz), (-hx, hz), (hx, hz)].into_iter().enumerate() {
        m.add(&castor(0.045, 0.125, M::Rubber), at_yaw(x, 0.0, z, [0.4, 2.1, -1.0, 2.7][i]));
    }
    // top: big bowl, stained cloth under an instrument tray, bottles, kidney dish
    let y = 0.8145;
    m.add(&bowl(0.105, 0.062, 0.0), at(-0.165, y, -0.075));
    m.add(&bowl(0.056, 0.036, 0.5), posed(vec3(-0.170, y, 0.125), vec3(0.0, 74.0, 0.0)));
    for (x, z, r, h, g) in [(0.03, -0.140, 0.032, 0.165, M::Bakelite), (0.105, -0.150, 0.026, 0.125, M::Glass), (0.165, -0.135, 0.030, 0.150, M::Bakelite), (0.225, -0.155, 0.021, 0.100, M::Glass)] {
        m.add(&bottle(r, h, g, M::Rubber), at_yaw(x, y, z, x * 9.0));
    }
    let mut c = Cloth::sheet(vec2(0.34, 0.25), (34, 25), |q| vec3(q.x * 0.97 + 0.115, 0.845 + 0.02 * fbm2(q * 14.0, 0, 2, 5), q.y * 0.97 + 0.050)).sew(0.05);
    c.run(110, 9.8, 0.0, 0.008, |p| if p.x.abs() < hx + 0.004 && p.z < hz + 0.004 { vec3(p.x, p.y.max(if p.z > hz - 0.014 { 0.8345 } else { y + 0.002 }), p.z) } else { p });
    m.add(&c.mesh(0.0012, M::Sheet), Affine3A::IDENTITY);
    let mut t = Mesh::new();
    t.bevel_box(vec3(-0.125, 0.0, -0.075), vec3(0.125, 0.002, 0.075), 0.001, M::Steel);
    band(&mut t, &rrect(0.127, 0.077, 0.018, 5).iter().map(|p| *p + Vec3::Y * 0.009).collect::<Vec<_>>(), Vec3::Y, 0.018, 0.0012, M::Steel);
    t.tube(&rrect(0.128, 0.078, 0.018, 5).iter().map(|p| *p + Vec3::Y * 0.018).collect::<Vec<_>>(), 0.0018, 6, M::Steel);
    t.add(&forceps(0.150), at_yaw(-0.045, 0.006, 0.0, 0.12));
    t.add(&forceps(0.125), at_yaw(0.012, 0.006, 0.008, -0.2));
    t.add(&syringe(), at_yaw(0.075, 0.010, 0.0, 0.35));
    m.add(&t, posed(vec3(0.115, y + 0.007, 0.045), vec3(0.0, 7.0, 1.0)));
    // below: folded linen, a tipped bowl, a dropped bottle
    let mut g = Rng::new(8);
    for i in 0..5 {
        let l = cushion(vec3(0.24 + g.range(-0.008, 0.008), 0.017, 0.27), (14, 14), M::Sheet, |x, z| 0.004 * fbm2(vec2(x, z) * 14.0, 0, 2, 9 + i));
        m.add(&l, at_yaw(-0.135 + g.range(-0.005, 0.005), 0.292 + i as f32 * 0.0148, 0.0, g.range(-0.05, 0.05)));
    }
    m.add(&bowl(0.085, 0.052, 0.0), posed(vec3(0.115, 0.334, 0.055), vec3(62.0, 24.0, 0.0)));
    m.add(&bottle(0.027, 0.135, M::Bakelite, M::Rubber), posed(vec3(0.075, 0.325, -0.105), vec3(0.0, 0.0, -88.0)));
    m
}
/// Artery forceps lying flat along Z, `l` long.
fn forceps(l: f32) -> Mesh {
    let mut m = Mesh::new();
    for s in [-1.0f32, 1.0] {
        let p = curve(&[vec3(s * 0.001, 0.0, -l * 0.5), vec3(s * 0.003, 0.0, -l * 0.30), vec3(-s * 0.004, 0.0, -l * 0.12), vec3(-s * 0.012, 0.0, l * 0.20), vec3(-s * 0.013, 0.0, l * 0.36)], 6);
        m.tube(&p, 0.0024, 7, M::Chrome);
        torus(&mut m, vec3(-s * 0.018, 0.0, l * 0.42), Vec3::Y, 0.0115, 0.0022, (18, 7), M::Chrome);
    }
    turned(&mut m, vec3(0.0, -0.002, -l * 0.2), Vec3::Y, &[(0.0045, 0.0), (0.0045, 0.005), (0.0, 0.0065)], 10, M::Chrome);
    m
}
/// Glass and nickel syringe lying along Z.
fn syringe() -> Mesh {
    let mut m = Mesh::new();
    let z = |a: f32| vec3(0.0, 0.0, a);
    turned(&mut m, z(-0.035), Vec3::Z, &[(0.0, 0.0), (0.0075, 0.0), (0.0075, 0.066), (0.0, 0.066)], 14, M::Glass);
    for (a, l, r) in [(-0.043, 0.010, 0.0085), (0.029, 0.008, 0.0088), (-0.002, 0.004, 0.0068)] {
        turned(&mut m, z(a), Vec3::Z, &[(0.0, 0.0), (r, 0.0), (r, l), (0.0, l)], 14, M::Chrome);
    }
    rod(&mut m, z(0.0), z(0.058), 0.0022, M::Chrome);
    turned(&mut m, z(0.057), Vec3::Z, &[(0.0, 0.0), (0.0095, 0.0), (0.0095, 0.003), (0.0, 0.003)], 14, M::Chrome);
    turned(&mut m, z(-0.043), Vec3::NEG_Z, &[(0.0032, 0.0), (0.0024, 0.008), (0.0005, 0.0085), (0.0004, 0.044), (0.0, 0.045)], 8, M::Chrome);
    m
}

/// Cast-base drip stand, 1.93 m, two hooks, an inverted bottle and its perished tube.
pub fn drip_stand() -> Mesh {
    let mut m = Mesh::new();
    turned(&mut m, vec3(0.0, 0.105, 0.0), Vec3::Y, &[(0.0, 0.0), (0.024, 0.0), (0.030, 0.010), (0.030, 0.030), (0.020, 0.046), (0.0165, 0.075), (0.013, 0.080)], 18, M::Enamel);
    for i in 0..4 {
        let a = i as f32 * FRAC_PI_2 + 0.45;
        let d = vec3(a.cos(), 0.0, a.sin());
        loft(&mut m, (12, 12), 2.8, M::Enamel, |t| {
            let y = 0.128 - 0.052 * smooth(t) + 0.012 * (t * PI).sin();
            (d * lerp(0.018, 0.265, t) + Vec3::Y * y, d.cross(Vec3::Y) * lerp(0.014, 0.0105, t), Vec3::Y * lerp(0.016, 0.0085, t))
        });
        m.add(&castor(0.028, 0.078, M::Rubber), at_yaw(d.x * 0.258, 0.0, d.z * 0.258, a * 2.7 + 1.0));
    }
    rod(&mut m, vec3(0.0, 0.17, 0.0), vec3(0.0, 1.10, 0.0), 0.0125, M::Chrome);
    rod(&mut m, vec3(0.0, 1.08, 0.0), vec3(0.004, 1.885, 0.006), 0.0085, M::Chrome);
    turned(&mut m, vec3(0.0, 1.072, 0.0), Vec3::Y, &[(0.0125, 0.0), (0.0175, 0.003), (0.0175, 0.034), (0.012, 0.042), (0.0088, 0.043)], 16, M::Brass);
    rod(&mut m, vec3(0.012, 1.09, 0.0), vec3(0.036, 1.09, 0.0), 0.0045, M::Brass);
    m.add(&{
        let mut w = Mesh::new();
        w.bevel_box(vec3(-0.004, -0.017, -0.0025), vec3(0.004, 0.017, 0.0025), 0.002, M::Brass);
        w
    }, posed(vec3(0.040, 1.09, 0.0), vec3(24.0, 0.0, 0.0)));
    // double hook, one arm bent down
    for s in [-1.0f32, 1.0] {
        let dy = if s < 0.0 { -0.045 } else { 0.0 };
        let p = curve(&[vec3(0.004, 1.875, 0.006), vec3(s * 0.045, 1.915 + dy * 0.2, 0.006), vec3(s * 0.105, 1.905 + dy, 0.006), vec3(s * 0.128, 1.872 + dy, 0.006), vec3(s * 0.143, 1.868 + dy, 0.006), vec3(s * 0.153, 1.888 + dy, 0.006)], 7);
        m.tube(&p, 0.0045, 9, M::Chrome);
        m.sphere(p[p.len() - 1], 0.0062, 10, M::Chrome);
    }
    turned(&mut m, vec3(0.004, 1.872, 0.006), Vec3::Y, &[(0.009, 0.0), (0.0125, 0.003), (0.0125, 0.020), (0.007, 0.030), (0.0, 0.031)], 14, M::Chrome);
    // bottle upside down in a wire bail
    let (bx, bz) = (0.133, 0.008);
    m.add(&bottle(0.042, 0.205, M::Glass, M::Rubber), posed(vec3(bx, 1.800, bz), vec3(180.0, 0.0, 3.0)));
    for a in [0.4f32, 2.0, 3.55, 5.1] {
        let d = vec3(a.cos(), 0.0, a.sin()) * 0.0435;
        rod(&mut m, vec3(bx, 1.665, bz) + d, vec3(bx, 1.795, bz) + d, 0.0012, M::Steel);
    }
    for y in [1.668, 1.765] {
        torus(&mut m, vec3(bx, y, bz), Vec3::Y, 0.0435, 0.0014, (28, 6), M::Steel);
    }
    pipe(&mut m, &[vec3(bx - 0.043, 1.795, bz), vec3(bx - 0.030, 1.850, bz), vec3(bx, 1.872, bz), vec3(bx + 0.030, 1.850, bz), vec3(bx + 0.043, 1.795, bz)], 0.0014, 0.03, M::Steel);
    // rubber tube: drip chamber, a lazy loop round the pole, end trailing low
    let tube = curve(&[vec3(bx + 0.005, 1.590, bz), vec3(bx + 0.004, 1.48, bz + 0.002), vec3(bx - 0.005, 1.25, bz + 0.012), vec3(bx - 0.035, 0.98, bz + 0.030), vec3(0.045, 0.80, 0.052), vec3(-0.012, 0.765, 0.030), vec3(-0.026, 0.80, -0.012), vec3(0.010, 0.845, -0.030), vec3(0.040, 0.80, 0.000), vec3(0.052, 0.66, 0.040), vec3(0.075, 0.45, 0.065), vec3(0.070, 0.33, 0.085)], 7);
    m.tube(&tube, 0.0035, 8, M::Rubber);
    turned(&mut m, vec3(bx + 0.004, 1.50, bz + 0.001), Vec3::Y, &[(0.0035, 0.0), (0.009, 0.006), (0.0095, 0.045), (0.006, 0.055), (0.0035, 0.058)], 14, M::Glass);
    let e = tube[tube.len() - 1];
    turned(&mut m, e, vec3(-0.05, -1.0, 0.15), &[(0.0048, 0.0), (0.0048, 0.014), (0.002, 0.020), (0.0008, 0.021), (0.0006, 0.055), (0.0, 0.056)], 10, M::Chrome);
    settle(&mut m, 0.003, 14);
    m
}

/// Revolving steel stool, seat at y = 0.52, 0.34 m across, four legs and a foot ring.
pub fn stool() -> Mesh {
    let mut m = Mesh::new();
    for i in 0..4 {
        let a = i as f32 * FRAC_PI_2 + 0.6;
        let d = vec3(a.cos(), 0.0, a.sin());
        pipe(&mut m, &[d * 0.030 + Vec3::Y * 0.425, d * 0.085 + Vec3::Y * 0.425, d * 0.195 + Vec3::Y * 0.012], 0.0115, 0.045, M::Enamel);
        turned(&mut m, d * 0.1965 + Vec3::Y * 0.0, Vec3::Y, &[(0.0, 0.0), (0.0175, 0.0), (0.0185, 0.006), (0.0155, 0.026), (0.0118, 0.028)], 14, M::Rubber);
        bolt(&mut m, d * 0.171 + Vec3::Y * 0.153, d, 0.006, M::Rust);
    }
    torus(&mut m, vec3(0.0, 0.152, 0.0), Vec3::Y, 0.150, 0.0075, (44, 9), M::Enamel);
    turned(&mut m, vec3(0.0, 0.330, 0.0), Vec3::Y, &[(0.0, 0.0), (0.023, 0.0), (0.026, 0.004), (0.026, 0.105), (0.034, 0.110), (0.034, 0.122), (0.0145, 0.124), (0.0125, 0.150), (0.0125, 0.168), (0.060, 0.171), (0.062, 0.176), (0.0, 0.177)], 22, M::MetalPaint);
    // thread of the screw, then the dished pressed seat with a rolled edge
    for i in 0..5 {
        torus(&mut m, vec3(0.0, 0.458 + i as f32 * 0.0052, 0.0), vec3(0.05, 1.0, 0.0), 0.0125, 0.0018, (18, 6), M::Steel);
    }
    let mut s = Mesh::new();
    s.lathe(&[(0.0, 0.0), (0.10, 0.0), (0.150, 0.003), (0.1665, 0.001), (0.1715, 0.0), (0.1745, 0.004), (0.1745, 0.010), (0.1700, 0.0145), (0.158, 0.0135), (0.130, 0.0085), (0.080, 0.0045), (0.0, 0.0030)], 48, M::Enamel);
    m.add(&s, posed(vec3(0.0, 0.506, 0.0), vec3(1.6, 0.0, -2.2)));
    m
}

// ---------------------------------------------------------------- seats and casework

/// Institutional chair, seat y = 0.45, front +Z. 0 wooden slat-back, 1 tubular with ply seat and back,
/// 2 the wooden one with a slat gone and a racked frame, 3 tubular with split vinyl pads.
pub fn dayroom_chair(variant: u32) -> Mesh {
    match variant % 4 {
        k @ (0 | 2) => wooden_chair(k == 2, 500 + variant),
        k => tubular_chair(k == 3, 500 + variant),
    }
}
fn wooden_chair(broken: bool, seed: u32) -> Mesh {
    let mut m = Mesh::new();
    let w = M::WoodDark;
    // back legs run up into the raked back posts
    let post = |s: f32, y: f32| {
        let up = (y - 0.43).max(0.0);
        vec3(s * (0.178 + 0.010 * (0.43 - y).max(0.0) + 0.012 * up), y, -0.180 - 0.11 * (0.43 - y).max(0.0) - 0.20 * up - 0.10 * up * up)
    };
    let foot = |s: f32, y: f32| vec3(s * (0.186 + 0.02 * (0.43 - y)), y, 0.178 + 0.035 * (0.43 - y));
    for s in [-1.0f32, 1.0] {
        loft(&mut m, (18, 12), 3.6, w, |t| {
            let y = lerp(0.0, 0.865, t);
            let r = 0.0175 - 0.0045 * smoothstep(0.5, 1.0, t) - 0.003 * smoothstep(0.45, 0.0, t);
            (post(s, y), Vec3::X * r, Vec3::Z * (r + 0.002))
        });
        loft(&mut m, (6, 12), 3.6, w, |t| {
            let r = lerp(0.0135, 0.0185, t);
            (foot(s, lerp(0.0, 0.435, t)), Vec3::X * r, Vec3::Z * r)
        });
        // side rail and two rungs
        board(&mut m, vec3(s * 0.172, 0.375, -0.175), vec3(s * 0.192, 0.432, 0.175), w);
        for (y, r) in [(0.135, 0.0085), (0.235, 0.0085)] {
            let (a, b) = (post(s, y), foot(s, y + 0.01));
            loft(&mut m, (6, 10), 2.2, w, |t| (a.lerp(b, t), Vec3::X * r * (1.0 + 0.35 * (t * PI).sin()), Vec3::Y * r * (1.0 + 0.35 * (t * PI).sin())));
        }
        for z in [-0.12, 0.13] {
            bolt(&mut m, vec3(s * 0.1925, 0.405, z), Vec3::X * s, 0.0045, M::Steel);
        }
    }
    board(&mut m, vec3(-0.175, 0.375, 0.170), vec3(0.175, 0.432, 0.189), w);
    board(&mut m, vec3(-0.165, 0.380, -0.192), vec3(0.165, 0.432, -0.175), w);
    for (y, z) in [(0.185, 0.0f32), (0.30, -1.0)] {
        let f = |s: f32| if z < 0.0 { post(s, y) } else { post(s, y).lerp(foot(s, y), 0.5) };
        let (a, b) = (f(-1.0), f(1.0));
        loft(&mut m, (6, 10), 2.2, w, |t| (a.lerp(b, t), Vec3::Z * 0.009, Vec3::Y * 0.009));
    }
    // seat: three boards glued up and hollowed, corners eased, the front edge worn over
    let half = vec2(0.208, 0.205);
    let shape = |u: f32, v: f32, top: f32| {
        let (a, b) = ((u - 0.5) * 2.0, (0.5 - v) * 2.0);
        let (a, b) = ((a * FRAC_PI_2).sin(), (b * FRAC_PI_2).sin());
        let c = 1.0 - 0.055 * (a * a * b * b).powi(3);
        let k = ((1.0 - a.abs().powi(14)) * (1.0 - b.abs().powi(14))).max(0.0).powf(0.45);
        let (x, z) = (a * half.x * c * (0.95 + 0.05 * b), b * half.y * c + 0.005);
        let sad = 0.008 * (-(vec2(x.abs() - 0.085, z + 0.03) / vec2(0.085, 0.13)).length_squared()).exp();
        let front = 0.006 * smoothstep(0.55, 1.0, b);
        (vec3(x, 0.441 + top * (0.0095 * k) - (sad + front) * top.max(0.0), z), grain_uv(x, z + (z * 7.0).floor() * 0.37))
    };
    m.add(&surf(36, 36, w, |u, v| shape(u, v, 1.0)), Affine3A::IDENTITY);
    m.add(&surf(12, 12, w, |u, v| shape(1.0 - u, v, -1.0)), Affine3A::IDENTITY);
    // back: three curved slats and a shaped crest
    let slats = [(0.545f32, 0.019f32), (0.635, 0.019), (0.725, 0.019), (0.825, 0.034)];
    for (i, (y, h)) in slats.into_iter().enumerate() {
        if broken && i == 1 {
            // snapped off, a splintered stump left in the mortice
            loft(&mut m, (4, 10), 3.0, w, |t| (post(-1.0, y) + vec3(0.012 + t * 0.055, -0.004 * t, -0.012 * t), Vec3::Y * h * (1.0 - 0.75 * t * t), Vec3::Z * 0.0055 * (1.0 - 0.5 * t)));
            continue;
        }
        loft(&mut m, (16, 12), 4.0, w, |t| {
            let x = lerp(-1.0f32, 1.0, t);
            let p = post(1.0, y);
            let bow = 0.030 * (1.0 - x * x);
            let crown = if i == 3 { 0.014 * (1.0 - x * x) } else { 0.0 };
            let slip = if broken && i == 2 { -0.020 * x } else { 0.0 };
            (vec3(x * (p.x + 0.004), y + crown + slip, p.z - bow), Vec3::Y * (h + crown * 0.4), Vec3::Z * 0.0065)
        });
    }
    settle(&mut m, 0.0025, seed);
    if broken {
        m.deform(|p| p + vec3(0.045 * p.y + 0.02 * p.y * p.y, 0.0, 0.0));
    }
    m
}
fn tubular_chair(padded: bool, seed: u32) -> Mesh {
    let mut m = Mesh::new();
    let (hx, r) = (0.195, 0.0112);
    let tube = if padded { M::Chrome } else { M::Enamel };
    for s in [-1.0f32, 1.0] {
        let x = s * hx;
        // front leg, seat rail, back leg; and the back post brazed to it
        pipe(&mut m, &[vec3(x * 1.06, 0.018, 0.215), vec3(x, 0.425, 0.185), vec3(x, 0.415, -0.165), vec3(x * 1.06, 0.018, -0.235)], r, 0.055, tube);
        turned(&mut m, vec3(x * 1.06, 0.0, 0.216), Vec3::Y, &[(0.0, 0.0), (0.0155, 0.0), (0.0165, 0.004), (0.0145, 0.026), (0.0115, 0.028)], 14, M::Rubber);
        if !(padded && s > 0.0) {
            turned(&mut m, vec3(x * 1.06, 0.0, -0.237), Vec3::Y, &[(0.0, 0.0), (0.0155, 0.0), (0.0165, 0.004), (0.0145, 0.026), (0.0115, 0.028)], 14, M::Rubber);
        }
        for z in [-0.115, 0.125] {
            bolt(&mut m, vec3(x, 0.4585, z) + if padded { Vec3::Y * -0.045 } else { Vec3::ZERO }, Vec3::Y, 0.006, M::Steel);
        }
        rod(&mut m, vec3(x * 1.035, 0.20, 0.201), vec3(x * 1.035, 0.20, -0.203), r * 0.7, tube);
    }
    let back = |y: f32| -0.170 - 0.24 * (y - 0.42) - 0.10 * (y - 0.42).powi(2);
    pipe(&mut m, &[vec3(-hx, 0.405, -0.100), vec3(-hx, 0.43, -0.172), vec3(-hx, 0.60, back(0.60)), vec3(-hx, 0.845, back(0.845)), vec3(hx, 0.845, back(0.845)), vec3(hx, 0.60, back(0.60)), vec3(hx, 0.43, -0.172), vec3(hx, 0.405, -0.100)], r, 0.05, tube);
    for z in [-0.12, 0.13] {
        rod(&mut m, vec3(-hx, 0.419, z), vec3(hx, 0.419, z), r * 0.75, tube);
    }
    if padded {
        // vinyl pads, seat split along the front seam with the stuffing pushing out
        let pad = cushion(vec3(0.415, 0.052, 0.395), (34, 34), M::Leather, |x, z| {
            let split = (-((z - 0.125 - 0.012 * (x * 21.0).sin()) / 0.008).powi(2)).exp() * smoothstep(0.13, 0.05, (x + 0.03).abs());
            -0.012 * (-(x * x + z * z) / 0.016).exp() + 0.004 * (ridge2(vec2(x, z) * 11.0, 0, 3, seed) - 0.45) - 0.014 * split
        });
        m.add(&pad, at(0.0, 0.424, 0.005));
        let tuft = surf(26, 8, M::Sheet, |u, v| {
            let x = (u - 0.5) * 0.19 - 0.03;
            let k = (u * PI).sin();
            let z = 0.130 + 0.012 * (x * 21.0).sin() + (0.5 - v) * 0.017 * k;
            (vec3(x, 0.4665 + 0.0085 * (v * PI).sin() * k * (0.5 + fbm2(vec2(x * 60.0, v * 3.0), 0, 2, 4)), z), vec2(x, z))
        });
        m.add(&tuft, Affine3A::IDENTITY);
        m.tube(&rrect(0.207, 0.197, 0.02, 4).iter().map(|p| *p + vec3(0.0, 0.450, 0.005)).collect::<Vec<_>>(), 0.0036, 7, M::Leather);
        let b = cushion(vec3(0.375, 0.040, 0.215), (30, 20), M::Leather, |x, z| 0.0035 * (ridge2(vec2(x, z) * 12.0, 0, 3, seed + 1) - 0.45) - 0.006 * (-(x * x * 40.0 + z * z * 90.0)).exp());
        m.add(&b, posed(vec3(0.0, 0.735, back(0.735) - 0.010), vec3(76.0, 0.0, 0.0)));
    } else {
        // pressed ply: seat rolls over at the front, back wraps round
        for (s, n) in [(1.0f32, 24u32), (-1.0, 12)] {
            let ply = surf(n, n, M::WoodDark, |u, v| {
                let u = if s > 0.0 { u } else { 1.0 - u };
                let (a, b) = ((u - 0.5) * 2.0, (0.5 - v) * 2.0);
                let c = 1.0 - 0.10 * (a * a * b * b).powi(2);
                let (x, z) = (a * 0.198 * c, b * 0.195 * c);
                let y = 0.4465 - 0.010 * (1.0 - a * a) * (1.0 - b * b) - 0.022 * smoothstep(0.62, 1.0, b).powi(2) + 0.006 * smoothstep(-0.6, -1.0, b);
                (vec3(x, y + s * 0.0045, z), grain_uv(z, x))
            });
            m.add(&ply, Affine3A::IDENTITY);
            let rest = surf(n, 10, M::WoodDark, |u, v| {
                let u = if s > 0.0 { u } else { 1.0 - u };
                let (a, b) = ((u - 0.5) * 2.0, (v - 0.5) * 2.0);
                let c = 1.0 - 0.12 * (a * a * b * b).powi(2);
                let y = 0.745 + b * 0.085 * c;
                let h = 0.012 * smoothstep(0.75, 1.0, a.abs());
                (vec3(a * 0.205 * c, y, back(y) + 0.016 - 0.020 * (1.0 - a * a) + h + s * 0.004), grain_uv(a * 0.205, y))
            });
            m.add(&rest, Affine3A::IDENTITY);
        }
        // the edge of the ply shows its laminations
        let rim = |k: i32| -> Vec<Vec3> {
            (0..=48).map(|i| {
                let q = i as f32 / 48.0 * 4.0;
                let (e, f) = ((q as i32).min(3), q - (q as i32).min(3) as f32);
                let (a, b) = [(1.0, 1.0 - 2.0 * f), (1.0 - 2.0 * f, -1.0), (-1.0, 2.0 * f - 1.0), (2.0 * f - 1.0, 1.0)][e as usize];
                let c = 1.0 - 0.10 * ((a * a * b * b) as f32).powi(2);
                if k == 0 {
                    let y = 0.4465 - 0.022 * smoothstep(0.62, 1.0, b).powi(2) + 0.006 * smoothstep(-0.6, -1.0, b);
                    vec3(a * 0.198 * c, y, b * 0.195 * c)
                } else {
                    let c = 1.0 - 0.12 * ((a * a * b * b) as f32).powi(2);
                    let y = 0.745 + b * 0.085 * c;
                    vec3(a * 0.205 * c, y, back(y) + 0.016 - 0.020 * (1.0 - a * a) + 0.012 * smoothstep(0.75, 1.0, (a as f32).abs()))
                }
            }).collect()
        };
        for k in 0..2 {
            m.tube(&rim(k), if k == 0 { 0.0047 } else { 0.0042 }, 7, CANE);
        }
        for s in [-1.0f32, 1.0] {
            for y in [0.71, 0.78] {
                bolt(&mut m, vec3(s * hx, y, back(y) + 0.027), Vec3::Z, 0.006, M::Steel);
            }
        }
    }
    settle(&mut m, 0.0025, seed);
    m
}

/// Open drawer box `w` x `h` x `d` hanging back from its front, whose face is at z = 0.
fn drawer(w: f32, h: f32, d: f32, mat: M, inside: M) -> Mesh {
    let mut m = Mesh::new();
    let (hw, t) = (w * 0.5, 0.010);
    board(&mut m, vec3(-hw, 0.0, -0.018), vec3(hw, h, 0.0), mat);
    let (iw, y0, y1) = (hw - 0.012, 0.012, h * 0.82);
    m.cuboid_cells(vec3(-iw, y0, -d), vec3(iw, y0 + 0.006, -0.018), 0.2, inside);
    for s in [-1.0f32, 1.0] {
        let (a, b) = (s * iw, s * (iw - t));
        m.cuboid_cells(vec3(a.min(b), y0, -d), vec3(a.max(b), y1, -0.018), 0.2, inside);
    }
    m.cuboid_cells(vec3(-iw, y0, -d), vec3(iw, y1 - 0.01, -d + t), 0.2, inside);
    m
}
/// Card in a small metal holder on a face at z = 0.
fn label(w: f32) -> Mesh {
    let mut m = Mesh::new();
    let (h, f) = (w * 0.32, w * 0.5);
    m.cuboid(vec3(-f, -h, 0.0), vec3(f, h, 0.0012), M::Paper);
    for v in &mut m.v {
        v.uv = vec2(v.p.x / w * 0.3 + 0.5, 0.12 - v.p.y / h * 0.04);
    }
    pipe(&mut m, &[vec3(-f, h, 0.0015), vec3(-f, -h, 0.0015), vec3(f, -h, 0.0015), vec3(f, h, 0.0015)], 0.0014, 0.002, M::Brass);
    m
}

/// Clerk's pedestal desk in dark wood, 1.42 x 0.76 m, top at y = 0.77; drawers (sitter's side) face +Z.
pub fn desk() -> Mesh {
    let mut m = Mesh::new();
    let w = M::WoodDark;
    let (hx, hz) = (0.71, 0.38);
    // top in three planks with an apron moulding and a leather skiver
    for i in 0..3 {
        let z = -hz + i as f32 * (2.0 * hz / 3.0);
        board(&mut m, vec3(-hx, 0.740 + [0.0, 0.0006, -0.0004][i], z), vec3(hx, 0.770 + [0.0, 0.0006, -0.0004][i], z + 2.0 * hz / 3.0 - 0.0006), w);
    }
    board(&mut m, vec3(-hx + 0.015, 0.722, -hz + 0.015), vec3(hx - 0.015, 0.742, hz - 0.015), w);
    let skiver = surf(30, 18, M::Leather, |u, v| {
        let (x, z) = ((u - 0.5) * 1.06, (0.5 - v) * 0.50);
        let lift = 0.010 * smoothstep(0.40, 0.53, x) * smoothstep(0.12, 0.25, z);
        (vec3(x, 0.7716 + lift + 0.0006 * fbm2(vec2(x, z) * 20.0, 0, 2, 3), z + 0.02), vec2(x, z))
    });
    m.add(&skiver, Affine3A::IDENTITY);
    let mut g = Rng::new(61);
    for s in [-1.0f32, 1.0] {
        let (a, b) = (s * 0.685, s * 0.285);
        let (lo, hi) = (a.min(b), a.max(b));
        for x in [lo, hi - 0.018] {
            board(&mut m, vec3(x, 0.075, -0.35), vec3(x + 0.018, 0.724, 0.345), w);
        }
        board(&mut m, vec3(lo + 0.018, 0.09, -0.348), vec3(hi - 0.018, 0.722, -0.336), w);
        board(&mut m, vec3(lo, 0.075, -0.33), vec3(hi, 0.095, 0.345), w);
        board(&mut m, vec3(lo - 0.006, 0.0, -0.355), vec3(hi + 0.006, 0.078, 0.350), w);
        // raised field on the outer cheek
        let xs = s * 0.6865;
        m.bevel_box(vec3(xs.min(xs + s * 0.006), 0.17, -0.26), vec3(xs.max(xs + s * 0.006), 0.64, 0.26), 0.005, w);
        let mut y = 0.100;
        for (i, h) in [0.255f32, 0.180, 0.165].into_iter().enumerate() {
            let out = match (s > 0.0, i) { (true, 1) => 0.23, (true, 2) => 0.018, (false, 0) => 0.012, _ => 0.0 };
            let mut d = drawer(0.358, h - 0.006, 0.60, w, CANE);
            for v in [0.0] {
                d.add(&pull(0.095, M::Brass), posed(vec3(v, h * 0.54, 0.0), vec3(0.0, 0.0, if i == 2 && s < 0.0 { 9.0 } else { 0.0 })));
            }
            turned(&mut d, vec3(0.0, h * 0.82, -0.001), Vec3::Z, &[(0.0085, 0.0), (0.008, 0.0025), (0.003, 0.003), (0.0, 0.001)], 14, M::Brass);
            if out > 0.1 {
                d.add(&papers(9, 0.12, 0.26, 21), at(0.0, 0.022, -0.27));
            }
            m.add(&d, posed(vec3((lo + hi) * 0.5, y, 0.346 + out), vec3(-out * 9.0, g.range(-0.5, 0.5) + out * 5.0, 0.0)));
            y += h;
            board(&mut m, vec3(lo + 0.018, y - 0.004, 0.31), vec3(hi - 0.018, y + 0.004, 0.343), w);
            y += 0.006;
        }
    }
    // knee-hole drawer and modesty panel
    let mut c = drawer(0.52, 0.10, 0.48, w, CANE);
    c.add(&pull(0.10, M::Brass), at(0.0, 0.052, 0.0));
    m.add(&c, posed(vec3(0.0, 0.620, 0.352), vec3(0.0, 0.8, 0.0)));
    board(&mut m, vec3(-0.285, 0.22, -0.340), vec3(0.285, 0.722, -0.322), w);
    settle(&mut m, 0.0025, 90);
    // what was left on it
    m.add(&papers(7, 0.36, 0.20, 33), at(-0.22, 0.773, 0.03));
    m.add(&papers(3, 0.30, 0.30, 35), at(0.38, 0.774, -0.10));
    m.add(&book(0.17, 0.24, 0.032, w), at_yaw(-0.54, 0.7705, -0.17, 0.3));
    m.add(&book(0.15, 0.22, 0.022, M::Leather), at_yaw(-0.535, 0.8035, -0.165, -0.12));
    let mut ink = Mesh::new();
    ink.bevel_box(vec3(-0.075, 0.0, -0.045), vec3(0.075, 0.014, 0.045), 0.004, M::Bakelite);
    for x in [-0.040, 0.040] {
        ink.add(&{
            let mut b = Mesh::new();
            b.lathe(&[(0.0, 0.0), (0.021, 0.0), (0.022, 0.004), (0.020, 0.024), (0.0125, 0.030), (0.0125, 0.034), (0.015, 0.035), (0.013, 0.043), (0.0, 0.046)], 18, if x < 0.0 { M::Bakelite } else { M::Brass });
            b
        }, at(x, 0.013, -0.012));
    }
    m.add(&ink, at_yaw(0.16, 0.7725, -0.225, -0.05));
    turned(&mut m, vec3(0.05, 0.7785, -0.06), vec3(1.0, 0.01, 0.55), &[(0.0008, 0.0), (0.0026, 0.012), (0.0036, 0.03), (0.0040, 0.10), (0.0026, 0.165), (0.0, 0.168)], 9, M::Bakelite);
    m
}
/// Closed book `w` x `d`, `t` thick, spine to -X.
fn book(w: f32, d: f32, t: f32, cover: M) -> Mesh {
    let mut m = Mesh::new();
    let (x, z) = (w * 0.5, d * 0.5);
    m.bevel_box(vec3(-x, 0.0, -z), vec3(x, 0.0028, z), 0.0012, cover);
    m.bevel_box(vec3(-x, t - 0.0028, -z), vec3(x, t, z), 0.0012, cover);
    let spine = surf(8, 6, cover, |u, v| {
        let a = PI * (0.5 + v);
        (vec3(-x + 0.004 + a.cos() * 0.007, t * 0.5 + a.sin() * t * 0.5, (u - 0.5) * d), vec2(u * d, v * t))
    });
    m.add(&spine, Affine3A::IDENTITY);
    m.cuboid(vec3(-x + 0.004, 0.0027, -z + 0.004), vec3(x - 0.004, t - 0.0027, z - 0.004), M::Paper);
    m
}
/// Big ledger lying open, 0.52 x 0.34 m, gutter along Z.
fn ledger() -> Mesh {
    let mut m = Mesh::new();
    m.bevel_box(vec3(-0.262, 0.0, -0.172), vec3(0.262, 0.004, 0.172), 0.0015, M::Leather);
    for (s, t) in [(-1.0f32, 0.021f32), (1.0, 0.014)] {
        // the page block swells away from the gutter; a few leaves have lifted
        for k in 0..3 {
            let lift = if s > 0.0 { k as f32 * 0.0065 } else { k as f32 * 0.0015 };
            let page = surf(18, 6, M::Paper, |u, v| {
                let a = if s > 0.0 { u } else { 1.0 - u };
                let y = 0.004 + t * (1.0 - (1.0 - (a * 5.0).min(1.0)).powi(2) * 0.85) - 0.004 * a + lift * smoothstep(0.1, 1.0, a).powf(1.6) + 0.0004 * k as f32;
                (vec3(s * (0.002 + a * 0.248), y, (0.5 - v) * 0.33), vec2(u, v))
            });
            m.add(&page, Affine3A::IDENTITY);
        }
        for z in [-1.0f32, 1.0] {
            let e = surf(18, 1, M::Paper, |u, v| {
                let a = if s * z > 0.0 { u } else { 1.0 - u };
                let y = 0.004 + t * (1.0 - (1.0 - (a * 5.0).min(1.0)).powi(2) * 0.85) - 0.004 * a;
                (vec3(s * (0.002 + a * 0.248), lerp(0.003, y, v), z * 0.165), vec2(a, v * 0.02))
            });
            m.add(&e, Affine3A::IDENTITY);
        }
        m.quad(vec3(s * 0.250, 0.003, s * 0.165), vec3(0.0, 0.0, -s * 0.33), vec3(0.0, t - 0.004, 0.0), 1.0, M::Paper);
    }
    band(&mut m, &curve(&[vec3(0.004, 0.020, -0.12), vec3(0.010, 0.0195, 0.05), vec3(0.016, 0.016, 0.168), vec3(0.020, 0.002, 0.182), vec3(0.030, 0.001, 0.215)], 5), Vec3::X, 0.010, 0.0008, M::Leather);
    m
}

/// Four-drawer steel cabinet, 0.46 x 0.62 x 1.32 m, front +Z. 0 nearly shut, 1 second drawer hauled out,
/// 2 top and bottom open and a dented side, 3 a drawer missing, files spilt inside.
pub fn filing_cabinet(variant: u32) -> Mesh {
    let k = variant % 4;
    let mut g = Rng::new(700 + variant);
    let mut m = Mesh::new();
    let p = M::MetalPaint;
    let (hx, hz, top) = (0.23, 0.31, 1.32);
    let t = 0.014;
    for s in [-1.0f32, 1.0] {
        let (a, b) = (s * hx, s * (hx - t));
        m.bevel_box(vec3(a.min(b), 0.05, -hz), vec3(a.max(b), top - 0.002, hz), 0.004, p);
        // pressed panel lines
        let e = surf(10, 24, p, |u, v| {
            let (a, b) = ((u * 2.0 - 1.0) * s, v * 2.0 - 1.0);
            let q = 0.003 * (smoothstep(1.0, 0.94, a.abs()) * smoothstep(1.0, 0.97, b.abs()));
            let (y, z) = (0.69 + b * 0.57, -a * 0.255);
            (vec3(s * (hx + q - 0.0002), y, z), vec2(z, -y))
        });
        m.add(&e, Affine3A::IDENTITY);
    }
    m.bevel_box(vec3(-hx, top - 0.024, -hz), vec3(hx, top, hz + 0.004), 0.006, p);
    m.bevel_box(vec3(-hx + t, 0.05, -hz), vec3(hx - t, top - 0.02, -hz + 0.010), 0.002, p);
    m.bevel_box(vec3(-hx + 0.012, 0.0, -hz + 0.012), vec3(hx - 0.012, 0.052, hz - 0.030), 0.004, p);
    let outs = match k {
        0 => [0.006, 0.0, 0.014, 0.0],
        1 => [0.0, 0.010, 0.44, 0.030],
        2 => [0.33, 0.0, 0.008, 0.16],
        _ => [0.0, -1.0, 0.020, 0.0],
    };
    for (i, out) in outs.into_iter().enumerate() {
        let y = 0.062 + i as f32 * 0.309;
        m.bevel_box(vec3(-hx + 0.010, y + 0.300, hz - 0.030), vec3(hx - 0.010, y + 0.307, hz - 0.004), 0.002, p);
        for s in [-1.0f32, 1.0] {
            // runners
            m.bevel_box(vec3((s * 0.216).min(s * 0.204), y + 0.13, -0.28), vec3((s * 0.216).max(s * 0.204), y + 0.15, 0.28), 0.002, M::Steel);
        }
        if out < 0.0 {
            m.add(&files(0.36, 0.23, 0.30, 0.7, 5), posed(vec3(0.0, y + 0.012, 0.12), vec3(0.0, 4.0, 2.0)));
            m.add(&papers(6, 0.12, 0.25, 6), at(0.02, y + 0.012, 0.08));
            continue;
        }
        let mut d = Mesh::new();
        d.bevel_box(vec3(-0.212, 0.0, -0.020), vec3(0.212, 0.297, 0.0), 0.005, p);
        let (iw, depth) = (0.198, 0.575);
        d.cuboid_cells(vec3(-iw, 0.010, -depth), vec3(iw, 0.013, -0.02), 0.2, p);
        for s in [-1.0f32, 1.0] {
            let (a, b) = (s * iw, s * (iw - 0.003));
            d.cuboid_cells(vec3(a.min(b), 0.010, -depth), vec3(a.max(b), 0.17, -0.02), 0.2, p);
            d.tube(&[vec3(s * (iw - 0.001), 0.172, -depth), vec3(s * (iw - 0.001), 0.172, -0.02)], 0.004, 7, p);
        }
        d.cuboid_cells(vec3(-iw, 0.010, -depth), vec3(iw, 0.16, -depth + 0.003), 0.2, p);
        // cup handle, card holder, lock on the top drawer
        d.add(&cup_pull(), posed(vec3(0.0, 0.158, 0.0), vec3(0.0, 0.0, if k == 2 && i == 1 { 11.0 } else { 0.0 })));
        d.add(&label(0.085), posed(vec3(g.range(-0.002, 0.002), 0.216, 0.0), vec3(0.0, 0.0, g.range(-1.0, 1.0))));
        if i == 3 {
            turned(&mut d, vec3(0.165, 0.25, 0.0), Vec3::Z, &[(0.0095, 0.0), (0.009, 0.004), (0.004, 0.0045), (0.0, 0.002)], 16, M::Chrome);
        }
        if out > 0.1 {
            d.add(&files(0.372, 0.235, depth - 0.02, 0.88, 40 + variant + i as u32), at(0.0, 0.014, -0.02));
            m.add(&leaf(0.21, 0.297, 0.03, 77 + variant), posed(vec3(0.05, y + 0.262, hz + out - 0.20), vec3(9.0, 24.0, -5.0)));
        }
        m.add(&d, posed(vec3(0.0, y, hz + out), vec3(out * 5.0, g.range(-0.4, 0.4) + if i == 3 { out * 6.0 } else { 0.0 }, g.range(-0.25, 0.25))));
    }
    if k == 2 {
        m.deform(|p| {
            let d = (-((p.y - 0.62) / 0.13).powi(2) - ((p.z - 0.05) / 0.12).powi(2)).exp() * smoothstep(0.15, 0.23, p.x);
            p - Vec3::X * (0.035 * d)
        });
    }
    settle(&mut m, 0.0025, 60 + variant);
    m.add(&papers(2 + k, 0.12, 0.20, 90 + variant), at(0.02, top + 0.001, 0.0));
    if k == 1 || k == 3 {
        m.add(&book(0.17, 0.24, 0.045, M::Leather), at_yaw(-0.09, top + 0.004, -0.08, 0.2));
    }
    m
}
/// Pressed cup handle, open underneath, 0.1 m wide.
fn cup_pull() -> Mesh {
    let mut m = Mesh::new();
    for s in [1.0f32, -1.0] {
        let c = surf(18, 9, M::Chrome, |u, v| {
            let u = if s > 0.0 { u } else { 1.0 - u };
            let (a, b) = ((u - 0.5) * PI, v * FRAC_PI_2);
            let r = if s > 0.0 { 1.0 } else { 0.95 };
            (vec3(a.sin() * 0.050 * r, -0.014 + 0.032 * b.sin() * r, 0.026 * a.cos().max(0.0).powf(0.6) * b.cos().powf(0.8) * r), vec2(u * 0.1, v * 0.04))
        });
        m.add(&c, Affine3A::IDENTITY);
    }
    for x in [-0.040, 0.040] {
        bolt(&mut m, vec3(x, 0.022, 0.0), Vec3::Z, 0.0035, M::Steel);
    }
    m
}

/// Bedside locker, 0.42 x 0.40 x 0.83 m, front +Z. 0 shut with a mug on it, 1 door hanging open, 2 drawer gone and
/// door ajar, 3 drawer half out, bottle fallen over.
pub fn bedside_locker(variant: u32) -> Mesh {
    let k = variant % 4;
    let mut m = Mesh::new();
    let p = M::WoodPainted;
    let (hx, hz) = (0.21, 0.20);
    for s in [-1.0f32, 1.0] {
        let (a, b) = (s * hx, s * (hx - 0.018));
        board(&mut m, vec3(a.min(b), 0.055, -hz), vec3(a.max(b), 0.800, hz), p);
        for z in [-1.0f32, 1.0] {
            loft(&mut m, (3, 12), 3.2, p, |t| (vec3(s * (hx - 0.022), 0.012 + 0.05 * t, z * (hz - 0.022)), Vec3::X * lerp(0.014, 0.019, t), Vec3::Z * lerp(0.014, 0.019, t)));
            turned(&mut m, vec3(s * (hx - 0.022), 0.0, z * (hz - 0.022)), Vec3::Y, &[(0.0, 0.0), (0.012, 0.0), (0.0135, 0.004), (0.011, 0.014), (0.0, 0.015)], 12, M::Steel);
        }
    }
    board(&mut m, vec3(-hx - 0.012, 0.800, -hz - 0.004), vec3(hx + 0.012, 0.822, hz + 0.016), p);
    // raised lip round three sides of the top
    for s in [-1.0f32, 1.0] {
        let (a, b) = (s * (hx + 0.010), s * hx);
        board(&mut m, vec3(a.min(b), 0.820, -hz), vec3(a.max(b), 0.842, hz - 0.03), p);
    }
    board(&mut m, vec3(-hx, 0.820, -hz - 0.002), vec3(hx, 0.846, -hz + 0.010), p);
    board(&mut m, vec3(-hx + 0.018, 0.055, -hz), vec3(hx - 0.018, 0.80, -hz + 0.010), p);
    for y in [0.068f32, 0.36, 0.620] {
        board(&mut m, vec3(-hx + 0.018, y, -hz + 0.010), vec3(hx - 0.018, y + 0.016, hz - if y == 0.36 { 0.04 } else { 0.002 }), p);
    }
    if k != 2 {
        let mut d = drawer(0.380, 0.152, 0.34, p, CANE);
        d.add(&knob(0.014, M::Bakelite), at(0.0, 0.080, 0.0));
        let out = if k == 3 { 0.16 } else { 0.004 * k as f32 };
        if k == 3 {
            d.add(&papers(3, 0.1, 0.05, 71), at(0.0, 0.022, -0.17));
            d.add(&bottle(0.022, 0.10, M::Bakelite, M::Rubber), posed(vec3(-0.08, 0.045, -0.12), vec3(88.0, 30.0, 0.0)));
        }
        m.add(&d, posed(vec3(0.0, 0.641, hz + 0.001 + out), vec3(out * 14.0, out * -12.0, 0.0)));
    } else {
        m.add(&leaf(0.15, 0.21, 0.02, 9), at_yaw(0.02, 0.637, 0.03, 0.6));
    }
    // framed door on butt hinges along -X
    let mut d = Mesh::new();
    let (w, h) = (0.380, 0.545);
    for (a, b) in [(vec3(0.0, 0.0, 0.0), vec3(0.052, h, 0.018)), (vec3(w - 0.052, 0.0, 0.0), vec3(w, h, 0.018)), (vec3(0.052, 0.0, 0.0), vec3(w - 0.052, 0.058, 0.018)), (vec3(0.052, h - 0.052, 0.0), vec3(w - 0.052, h, 0.018)), (vec3(0.048, 0.05, 0.005), vec3(w - 0.048, h - 0.048, 0.011))] {
        board(&mut d, a, b, p);
    }
    d.add(&knob(0.013, M::Bakelite), at(w - 0.026, h * 0.60, 0.018));
    turned(&mut d, vec3(w - 0.026, h * 0.50, 0.0175), Vec3::Z, &[(0.0, 0.0008), (0.010, 0.0015), (0.012, 0.0008), (0.012, 0.0)], 14, M::Brass);
    let open = [0.0, 104.0, 21.0, 1.5][k as usize];
    let sag = if k == 1 { -2.4 } else { 0.0 };
    m.add(&d, posed(vec3(-0.190, 0.072, hz - 0.016), vec3(0.0, -open, sag)));
    for y in [0.13, 0.56] {
        rod(&mut m, vec3(-0.193, y, hz + 0.004), vec3(-0.193, y + 0.055, hz + 0.004), 0.0042, M::Brass);
    }
    // towel rail on the side
    for z in [-0.12, 0.12] {
        rod(&mut m, vec3(hx, 0.70, z), vec3(hx + 0.045, 0.70, z), 0.005, M::Steel);
    }
    rod(&mut m, vec3(hx + 0.042, 0.70, -0.14), vec3(hx + 0.042, 0.70, 0.14), 0.0055, M::Steel);
    settle(&mut m, 0.003, 80 + variant);
    // left behind
    match k {
        0 => {
            m.add(&mug(), at_yaw(0.09, 0.822, 0.05, 2.2));
            m.add(&bowl(0.080, 0.050, 0.0), at(-0.07, 0.822, -0.05));
        }
        1 => {
            let mut c = Cloth::sheet(vec2(0.34, 0.62), (22, 40), |q| vec3(hx + 0.052 + 0.012 * if q.y > 0.04 { 1.0 } else { -1.6 }, 0.712 - (q.y - 0.04).abs(), q.x * 0.74 + 0.012 * (q.x * 60.0).sin())).sew(0.03).pin(|q| (q.y - 0.04).abs() < 0.009);
            c.run(160, 9.8, 0.0, 0.006, |p| vec3(if p.y < 0.69 { p.x.max(hx + 0.004) } else { p.x }, p.y, p.z));
            m.add(&c.mesh(0.002, M::Sheet), Affine3A::IDENTITY);
            m.add(&bottle(0.030, 0.15, M::Glass, M::Bakelite), at(-0.10, 0.822, -0.08));
            m.add(&bowl(0.075, 0.045, 0.0), posed(vec3(0.02, 0.140, 0.02), vec3(58.0, 10.0, 0.0)));
        }
        2 => {
            m.add(&papers(4, 0.10, 0.10, 72), at(0.0, 0.823, 0.0));
        }
        _ => {
            m.add(&bottle(0.028, 0.150, M::Bakelite, M::Rubber), posed(vec3(-0.07, 0.8505, 0.0), vec3(90.0, 40.0, 0.0)));
            m.add(&mug(), at_yaw(0.12, 0.822, -0.09, 0.4));
        }
    }
    m
}
/// Enamel mug with a strap handle.
fn mug() -> Mesh {
    let mut m = Mesh::new();
    m.lathe(&[(0.0, 0.001), (0.036, 0.0), (0.039, 0.004), (0.040, 0.076), (0.0418, 0.079), (0.0405, 0.081), (0.038, 0.078), (0.037, 0.006), (0.0, 0.0045)], 30, M::Enamel);
    band(&mut m, &curve(&[vec3(0.039, 0.066, 0.0), vec3(0.058, 0.066, 0.0), vec3(0.066, 0.045, 0.0), vec3(0.055, 0.022, 0.0), vec3(0.039, 0.016, 0.0)], 6), Vec3::Z, 0.011, 0.0022, M::Enamel);
    m
}

/// Rectangular frame of stiles and rails with a raised field, in the XY plane, facing +Z, from (0, 0) to (w, h).
fn panel(w: f32, h: f32, mat: M) -> Mesh {
    let mut m = Mesh::new();
    let (s, t) = (0.070, 0.022);
    board(&mut m, vec3(0.0, 0.0, 0.0), vec3(s, h, t), mat);
    board(&mut m, vec3(w - s, 0.0, 0.0), vec3(w, h, t), mat);
    board(&mut m, vec3(s, 0.0, 0.0), vec3(w - s, s * 1.2, t - 0.0006), mat);
    board(&mut m, vec3(s, h - s, 0.0), vec3(w - s, h, t - 0.0006), mat);
    // ogee bead, then the bevelled field
    let (x0, y0, x1, y1) = (s, s * 1.2, w - s, h - s);
    let ring = [vec3(x0, y0, 0.0), vec3(x1, y0, 0.0), vec3(x1, y1, 0.0), vec3(x0, y1, 0.0)];
    for i in 0..4 {
        let (a, b) = (ring[i], ring[(i + 1) % 4]);
        m.tube(&[a + Vec3::Z * 0.0135, b + Vec3::Z * 0.0135], 0.0068, 8, mat);
    }
    let off = unit(hash((w * 9999.0) as u32));
    let field = surf(20, 20, mat, |u, v| {
        let e = |a: f32, l: f32| {
            // sample the bevel densely, the flat sparsely
            let q = a * 20.0;
            let edge = [0.0, 0.004, 0.034, 0.038, 0.040];
            if q <= 4.0 { edge[q.round() as usize] } else if q >= 16.0 { l - edge[(20.0 - q).round() as usize] } else { lerp(0.040, l - 0.040, (q - 4.0) / 12.0) }
        };
        let (x, y) = (e(u, x1 - x0), e(v, y1 - y0));
        let d = x.min(y).min(x1 - x0 - x).min(y1 - y0 - y);
        let z = 0.004 + 0.010 * smoothstep(0.004, 0.034, d) + 0.0032 * smoothstep(0.034, 0.037, d);
        (vec3(x0 + x, y0 + y, z), grain_uv(y, x + off))
    });
    m.add(&field, Affine3A::IDENTITY);
    m
}

/// Lobby reception counter, 3.6 m along X, visitors at +Z (face z = 0.36), clerk behind at -Z (worktop to z = -0.42, y = 0.77).
/// Raised top at y = 1.13, brass grille posts to 1.72, bell and ledger on it; letter racks face the clerk.
pub fn reception_counter() -> Mesh {
    let mut m = Mesh::new();
    let w = M::WoodDark;
    let hx = 1.8;
    let (face, high) = (0.335, 1.085);
    // plinth, panelled front, cornice moulding
    board(&mut m, vec3(-hx, 0.0, 0.10), vec3(hx, 0.125, face - 0.012), w);
    board(&mut m, vec3(-hx - 0.006, 0.110, 0.10), vec3(hx + 0.006, 0.135, face + 0.016), w);
    for i in 0..6 {
        let p = panel(0.6, 0.915, w);
        m.add(&p, at(-hx + i as f32 * 0.6, 0.133, face - 0.012));
        if i > 0 {
            // reeded pilaster over each joint
            let x = -hx + i as f32 * 0.6;
            for dx in [-0.017f32, 0.0, 0.017] {
                loft(&mut m, (4, 10), 2.4, w, |t| (vec3(x + dx, lerp(0.150, 1.030, t), face + 0.010), Vec3::X * 0.0078, Vec3::Z * 0.0070));
            }
        }
    }
    for (y, z, r) in [(1.050f32, 0.012f32, 0.013f32), (1.072, 0.026, 0.016)] {
        rod(&mut m, vec3(-hx - z * 0.6, y, face + z), vec3(hx + z * 0.6, y, face + z), r, w);
    }
    for s in [-1.0f32, 1.0] {
        // panelled ends
        let e = panel(0.76, 0.915, w);
        let x = s * hx;
        m.add(&e, at_yaw(x - s * 0.012, 0.133, if s > 0.0 { face } else { face - 0.76 }, s * FRAC_PI_2));
        board(&mut m, vec3((x - s * 0.03).min(x), 0.0, -0.40), vec3((x - s * 0.03).max(x), 0.133, face), w);
        board(&mut m, vec3((x - s * 0.03).min(x - s * 0.013), 0.13, -0.42), vec3((x - s * 0.03).max(x - s * 0.013), 1.085, face), w);
    }
    // raised top in two long planks, worn hollow where people leaned
    for (z0, z1) in [(0.055f32, 0.232f32), (0.2325, 0.410)] {
        for (x0, x1) in [(-hx - 0.045, 0.31f32), (0.3106, hx + 0.045)] {
            let mut b = Mesh::new();
            board(&mut b, vec3(x0, high, z0), vec3(x1, 1.128, z1), w);
            m.add(&b, Affine3A::IDENTITY);
        }
    }
    board(&mut m, vec3(-hx, 0.77, 0.095), vec3(hx, high, 0.110), w);
    // clerk's side: worktop, pedestals with drawers and cupboards, knee holes
    board(&mut m, vec3(-hx + 0.03, 0.740, -0.42), vec3(hx - 0.03, 0.770, 0.10), w);
    for (i, x) in [-1.50f32, -0.45, 0.60, 1.50].into_iter().enumerate() {
        for s in [-1.0f32, 1.0] {
            let a = x + s * 0.235;
            board(&mut m, vec3(a - 0.009, 0.0, -0.39), vec3(a + 0.009, 0.742, 0.10), w);
        }
        for (j, (y, h)) in [(0.08f32, 0.33f32), (0.42, 0.15), (0.58, 0.15)].into_iter().enumerate() {
            let mut d = drawer(0.448, h, 0.42, w, CANE);
            d.add(&pull(0.09, M::Brass), at(0.0, h * 0.55, 0.0));
            let out = if (i, j) == (1, 2) { 0.19 } else if (i, j) == (2, 1) { 0.05 } else { 0.0 };
            if out > 0.1 {
                d.add(&papers(5, 0.16, 0.1, 15), at(0.0, 0.022, -0.2));
            }
            m.add(&d, at_yaw(x, y, -0.392 - out, PI + out * 0.2));
        }
        board(&mut m, vec3(x - 0.226, 0.0, -0.37), vec3(x + 0.226, 0.078, -0.35), w);
    }
    // letter racks under the raised top
    board(&mut m, vec3(-1.785, high, -0.088), vec3(1.785, high + 0.016, 0.056), w);
    let mut g = Rng::new(1928);
    let (ya, yb) = (0.772f32, high);
    board(&mut m, vec3(-1.77, 0.925, -0.075), vec3(1.77, 0.935, 0.097), w);
    for i in 0..=22 {
        let x = -1.77 + i as f32 * (3.54 / 22.0);
        board(&mut m, vec3(x - 0.005, ya, -0.075), vec3(x + 0.005, yb, 0.097), w);
        if i < 22 {
            for (y, n) in [(ya, g.below(5)), (0.936, g.below(4))] {
                for q in 0..n {
                    let e = leaf(0.115, 0.17, 0.004, g.u());
                    m.add(&e, posed(vec3(x + 0.080 + g.range(-0.008, 0.008), y + 0.003 + q as f32 * 0.004, 0.005 + g.range(-0.045, 0.01)), vec3(0.0, g.range(-7.0, 7.0), g.range(-2.0, 2.0))));
                }
            }
        }
    }
    // grille: brass posts and a rail; most of the bars are long gone
    let gz = 0.105;
    let posts: Vec<f32> = (0..=6).map(|i| -1.74 + i as f32 * 0.58).collect();
    for (i, &x) in posts.iter().enumerate() {
        let lean = if i == 4 { vec3(0.016, 1.0, -0.020) } else { Vec3::Y };
        turned(&mut m, vec3(x, 1.127, gz), lean, &[(0.030, 0.0), (0.031, 0.004), (0.024, 0.009), (0.014, 0.018), (0.0115, 0.030), (0.0105, 0.10), (0.0105, 0.46), (0.0115, 0.53), (0.0165, 0.540), (0.0165, 0.548), (0.0115, 0.556), (0.0112, 0.575), (0.019, 0.590), (0.0205, 0.602), (0.016, 0.616), (0.0, 0.622)], 20, M::Brass);
    }
    for (y, r) in [(1.672f32, 0.0085f32), (1.205, 0.0065)] {
        for (i, q) in posts.windows(2).enumerate() {
            if y < 1.5 && !matches!(i, 0 | 1 | 5) {
                continue;
            }
            let drop = if i == 3 { -0.012 } else { 0.0 };
            rod(&mut m, vec3(q[0], y, gz), vec3(q[1], y + drop, gz), r, M::Brass);
        }
    }
    for (i, q) in posts.windows(2).enumerate() {
        if !matches!(i, 0 | 1 | 5) {
            continue;
        }
        for j in 1..8 {
            if (i, j) == (1, 5) || (i, j) == (1, 6) || (i, j) == (5, 2) {
                continue;
            }
            let x = lerp(q[0], q[1], j as f32 / 8.0);
            let bow = if (i, j) == (1, 4) { 0.035 } else { 0.0 };
            m.tube(&curve(&[vec3(x, 1.205, gz), vec3(x + bow, 1.40, gz + bow * 0.6), vec3(x + bow * 0.5, 1.55, gz), vec3(x, 1.672, gz)], if bow > 0.0 { 5 } else { 1 }), 0.0042, 8, M::Brass);
            m.sphere(vec3(x, 1.205, gz), 0.0088, 10, M::Brass);
        }
    }
    settle(&mut m, 0.003, 18);
    // on the raised top: bell, open ledger with its pen, scattered cards
    let y = 1.129;
    m.add(&bell(), at(0.84, y, 0.300));
    m.add(&ledger(), Affine3A::from_scale_rotation_translation(Vec3::splat(0.95), Quat::from_rotation_y(0.03), vec3(-0.292, y, 0.250)));
    turned(&mut m, vec3(0.03, y + 0.007, 0.22), vec3(0.5, 0.0, 1.0), &[(0.0008, 0.0), (0.0026, 0.012), (0.0038, 0.03), (0.0042, 0.09), (0.0026, 0.16), (0.0, 0.163)], 9, M::Bakelite);
    m.add(&papers(4, 0.35, 0.05, 28), at(1.15, y, 0.25));
    m.add(&papers(8, 0.9, 0.12, 29), at(-0.95, 0.771, -0.25));
    m.add(&papers(5, 0.5, 0.12, 30), at(1.0, 0.771, -0.25));
    m.add(&book(0.20, 0.30, 0.050, M::Leather), at_yaw(0.12, 0.771, -0.24, 1.35));
    // the sheet nobody finished reading, half over the edge
    m.add(&leaf(0.21, 0.297, 0.018, 31), posed(vec3(-0.80, y + 0.004, 0.27), vec3(0.0, 21.0, 0.0)));
    m
}
/// Brass counter bell.
fn bell() -> Mesh {
    let mut m = Mesh::new();
    m.lathe(&[(0.0, 0.0), (0.042, 0.0), (0.043, 0.003), (0.040, 0.007), (0.012, 0.009), (0.007, 0.012), (0.007, 0.022)], 28, M::Bakelite);
    m.lathe(&[(0.0375, 0.0175), (0.0395, 0.0165), (0.0400, 0.0185), (0.0385, 0.026), (0.034, 0.036), (0.025, 0.0445), (0.013, 0.0490), (0.0065, 0.0500), (0.0060, 0.0560)], 36, M::Brass);
    m.lathe(&[(0.0030, 0.050), (0.0030, 0.0590), (0.0078, 0.0600), (0.0085, 0.0625), (0.0070, 0.0650), (0.0, 0.0660)], 18, M::Chrome);
    m
}

/// Free-standing wall unit of pigeonholes, 2.4 x 0.34 x 2.15 m, front +Z: cupboards below, 8 x 5 numbered holes above.
/// Stand it against the wall behind `reception_counter`.
pub fn pigeonholes() -> Mesh {
    let mut m = Mesh::new();
    let w = M::WoodDark;
    let (hx, hz) = (1.2, 0.17);
    for x in [-hx, hx - 0.026] {
        board(&mut m, vec3(x, 0.0, -hz), vec3(x + 0.026, 2.09, hz), w);
    }
    m.cuboid_cells(vec3(-hx + 0.02, 0.05, -hz), vec3(hx - 0.02, 2.08, -hz + 0.010), 0.5, w);
    board(&mut m, vec3(-hx - 0.03, 2.090, -hz), vec3(hx + 0.03, 2.115, hz + 0.034), w);
    board(&mut m, vec3(-hx - 0.045, 2.114, -hz), vec3(hx + 0.045, 2.150, hz + 0.050), w);
    rod(&mut m, vec3(-hx - 0.012, 2.078, hz + 0.008), vec3(hx + 0.012, 2.078, hz + 0.008), 0.015, w);
    board(&mut m, vec3(-hx + 0.02, 0.0, -hz), vec3(hx - 0.02, 0.09, hz - 0.03), w);
    board(&mut m, vec3(-hx - 0.012, 0.735, -hz), vec3(hx + 0.012, 0.762, hz + 0.022), w);
    // cupboard doors, one hanging open
    for i in 0..4 {
        let mut d = panel(0.580, 0.625, w);
        d.add(&knob(0.012, M::Brass), at(if i % 2 == 0 { 0.545 } else { 0.035 }, 0.34, 0.022));
        let x = -1.168 + i as f32 * 0.584;
        let open = if i == 2 { -38.0 } else { 0.0 };
        m.add(&d, posed(vec3(x, 0.100, hz - 0.022), vec3(0.0, open, 0.0)));
    }
    let mut g = Rng::new(55);
    let (nx, ny) = (8, 5);
    let (cw, ch) = (2.348 / nx as f32, 1.300 / ny as f32);
    for i in 1..nx {
        let x = -1.174 + i as f32 * cw;
        board(&mut m, vec3(x - 0.006, 0.762, -hz + 0.01), vec3(x + 0.006, 2.075, hz - 0.006), w);
    }
    for j in 0..ny {
        let y = 0.764 + j as f32 * ch;
        if j > 0 {
            board(&mut m, vec3(-1.174, y - 0.006, -hz + 0.01), vec3(1.174, y + 0.006, hz - 0.006), w);
        }
        for i in 0..nx {
            let x = -1.174 + (i as f32 + 0.5) * cw;
            let mut l = label(0.034);
            l = l.transformed(at(x, y - if j > 0 { 0.0 } else { 0.014 }, hz - if j > 0 { 0.006 } else { -0.022 }));
            if g.chance(0.85) {
                m.add(&l, Affine3A::IDENTITY);
            }
            // letters lying flat, leaning files, or a key on its hook
            match g.below(5) {
                0 => {}
                1 => {
                    m.add(&files(0.20, 0.21, 0.13, 0.8, g.u()), posed(vec3(x - 0.06, y + 0.007, 0.0), vec3(0.0, 82.0, 0.0)));
                }
                _ => {
                    for q in 0..g.below(7) {
                        let (a, b) = (g.range(0.11, 0.21), g.range(0.17, 0.26));
                        m.add(&leaf(a, b, 0.006, g.u()), posed(vec3(x + g.range(-0.03, 0.03), y + 0.007 + q as f32 * 0.0035, g.range(-0.02, 0.06)), vec3(0.0, g.range(-14.0, 14.0), g.range(-1.5, 1.5))));
                    }
                }
            }
        }
    }
    settle(&mut m, 0.0035, 56);
    m
}

/// Name -> builder, for the preview tool.
pub const LIST: &[(&str, fn() -> Mesh)] = &[
    ("ward_bed", || ward_bed(0)),
    ("ward_bed1", || ward_bed(1)),
    ("ward_bed2", || ward_bed(2)),
    ("ward_bed3", || ward_bed(3)),
    ("mattress", || mattress(0)),
    ("mattress1", || mattress(1)),
    ("mattress2", || mattress(2)),
    ("mattress3", || mattress(3)),
    ("bedding", || bedding(0)),
    ("bedding1", || bedding(1)),
    ("bedding2", || bedding(2)),
    ("bedding3", || bedding(3)),
    ("made_bed", || made_bed(0)),
    ("made_bed1", || made_bed(1)),
    ("made_bed2", || made_bed(2)),
    ("made_bed3", || made_bed(3)),
    ("wheelchair", wheelchair),
    ("gurney", gurney),
    ("instrument_trolley", instrument_trolley),
    ("drip_stand", drip_stand),
    ("stool", stool),
    ("dayroom_chair", || dayroom_chair(0)),
    ("dayroom_chair1", || dayroom_chair(1)),
    ("dayroom_chair2", || dayroom_chair(2)),
    ("dayroom_chair3", || dayroom_chair(3)),
    ("desk", desk),
    ("filing_cabinet", || filing_cabinet(0)),
    ("filing_cabinet1", || filing_cabinet(1)),
    ("filing_cabinet2", || filing_cabinet(2)),
    ("filing_cabinet3", || filing_cabinet(3)),
    ("bedside_locker", || bedside_locker(0)),
    ("bedside_locker1", || bedside_locker(1)),
    ("bedside_locker2", || bedside_locker(2)),
    ("bedside_locker3", || bedside_locker(3)),
    ("reception_counter", reception_counter),
    ("pigeonholes", pigeonholes),
    ("bathtub", bathtub),
    ("tub_water", tub_water),
    ("tub_canvas", tub_canvas),
    ("tub_full", || {
        let mut m = bathtub();
        m.add(&tub_water(), Affine3A::IDENTITY);
        m
    }),
    ("tub_covered", || {
        let mut m = bathtub();
        m.add(&tub_canvas(), Affine3A::IDENTITY);
        m
    }),
];

#[cfg(test)]
mod tests {
    use super::*;

    /// Every piece is finite, has unit normals, stands on the floor and keeps to a sane triangle count.
    #[test]
    fn pieces_are_sound() {
        for (name, make) in LIST {
            let t = std::time::Instant::now();
            let m = make();
            let (lo, hi) = m.bounds();
            eprintln!("{name:20} {:6} tris {:4} ms  {lo:.3} .. {hi:.3}", m.t.len(), t.elapsed().as_millis());
            assert!(m.v.iter().all(|v| v.p.is_finite() && v.uv.is_finite() && (v.n.length() - 1.0).abs() < 0.01), "{name}: bad vertex");
            assert!(lo.y > -0.03 && hi.max_element() < 2.5, "{name}: {lo} .. {hi}");
            assert!((100..70_000).contains(&m.t.len()), "{name}: {} triangles", m.t.len());
        }
    }
    /// Two runs give the same mesh, cloth included.
    #[test]
    fn builders_are_deterministic() {
        for make in [|| bedding(1), tub_canvas, wheelchair] as [fn() -> Mesh; 3] {
            assert!(make().v == make().v);
        }
    }
}
