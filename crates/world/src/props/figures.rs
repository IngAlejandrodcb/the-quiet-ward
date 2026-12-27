//! Human shapes under old bed sheets. Bodies are signed-distance solids, sheets are a small deterministic
//! cloth solver (XPBD, one iteration per substep) dropped over them and then skinned with a cubic B-spline.
use crate::geom::*;
use crate::noise::*;
use crate::*;
use glam::IVec3;

// ---------------------------------------------------------------------------------------------- solids

#[derive(Clone, Copy)]
enum Shape {
    /// Capsule whose radius runs from `ra` to `rb`.
    Limb { a: Vec3, b: Vec3, ra: f32, rb: f32 },
    /// Ellipsoid; `q` rotates the world into its frame.
    Egg { c: Vec3, q: Quat, r: Vec3 },
    /// Box with rounded edges.
    Slab { c: Vec3, q: Quat, h: Vec3, r: f32 },
}
impl Shape {
    fn dist(&self, p: Vec3) -> f32 {
        match *self {
            Shape::Limb { a, b, ra, rb } => {
                let (pa, ba) = (p - a, b - a);
                let t = (pa.dot(ba) / ba.length_squared().max(1e-9)).clamp(0.0, 1.0);
                (pa - ba * t).length() - lerp(ra, rb, t)
            }
            Shape::Egg { c, q, r } => {
                let e = q * (p - c);
                let (k0, k1) = ((e / r).length(), (e / (r * r)).length());
                if k1 < 1e-6 { -r.min_element() } else { k0 * (k0 - 1.0) / k1 }
            }
            Shape::Slab { c, q, h, r } => {
                let e = (q * (p - c)).abs() - h + r;
                e.max(Vec3::ZERO).length() + e.max_element().min(0.0) - r
            }
        }
    }
    fn bounds(&self) -> (Vec3, Vec3) {
        match *self {
            Shape::Limb { a, b, ra, rb } => ((a - ra).min(b - rb), (a + ra).max(b + rb)),
            Shape::Egg { c, r: h, .. } | Shape::Slab { c, h, .. } => (c - h.length(), c + h.length()),
        }
    }
}

/// Union of shapes, each blended into the previous ones over `k` metres, less the union of `cut`.
#[derive(Clone, Default)]
struct Solid(Vec<(Shape, f32)>, Vec<Shape>);
impl Solid {
    fn limb(&mut self, a: Vec3, b: Vec3, ra: f32, rb: f32, k: f32) -> &mut Self {
        self.0.push((Shape::Limb { a, b, ra, rb }, k));
        self
    }
    fn egg(&mut self, c: Vec3, rot: Quat, r: Vec3, k: f32) -> &mut Self {
        self.0.push((Shape::Egg { c, q: rot.inverse(), r }, k));
        self
    }
    fn slab(&mut self, c: Vec3, rot: Quat, h: Vec3, r: f32, k: f32) -> &mut Self {
        self.0.push((Shape::Slab { c, q: rot.inverse(), h, r }, k));
        self
    }
    fn dist(&self, p: Vec3) -> f32 {
        let d = self.0.iter().fold(9.0, |d, (s, k)| {
            let e = s.dist(p);
            let h = (k - (d - e).abs()).max(0.0) / k.max(1e-6);
            d.min(e) - h * h * k * 0.25
        });
        self.1.iter().fold(d, |d, s| d.max(-s.dist(p)))
    }
    fn normal(&self, p: Vec3) -> Vec3 {
        let e = 2e-3;
        let d = self.dist(p);
        (vec3(self.dist(p + Vec3::X * e), self.dist(p + Vec3::Y * e), self.dist(p + Vec3::Z * e)) - d).normalize_or(Vec3::Y)
    }
    /// Triangle skin by surface nets, displaced outwards by `bump` metres. Texture coordinates are a box projection.
    fn mesh(&self, cell: f32, m: M, bump: impl Fn(Vec3) -> f32 + Sync) -> Mesh {
        let (lo, hi) = self.bounds();
        let lo = lo - 2.0 * cell;
        let n = ((hi - lo) / cell).ceil().as_uvec3().to_array().map(|k| k as usize + 3);
        let at = |x: usize, y: usize, z: usize| lo + vec3(x as f32, y as f32, z as f32) * cell;
        let f = |p: Vec3| {
            let d = self.dist(p);
            if d.abs() < 4.0 * cell { d - bump(p) } else { d }
        };
        let d = par(n[2], |z| (0..n[0] * n[1]).map(|k| f(at(k % n[0], k / n[0], z))).collect::<Vec<f32>>()).concat();
        let id = |x: usize, y: usize, z: usize| (z * n[1] + y) * n[0] + x;
        let mut cells = vec![u32::MAX; d.len()];
        let mut p: Vec<Vec3> = vec![];
        for z in 0..n[2] - 1 {
            for y in 0..n[1] - 1 {
                for x in 0..n[0] - 1 {
                    let c: [f32; 8] = std::array::from_fn(|k| d[id(x + (k & 1), y + (k >> 1 & 1), z + (k >> 2))]);
                    let (mut s, mut w) = (Vec3::ZERO, 0.0);
                    for a in 0..8usize {
                        for b in [1, 2, 4].map(|e| a | e).into_iter().filter(|&b| b != a) {
                            if (c[a] < 0.0) != (c[b] < 0.0) {
                                let corner = |k: usize| vec3((k & 1) as f32, (k >> 1 & 1) as f32, (k >> 2) as f32);
                                s += corner(a).lerp(corner(b), c[a] / (c[a] - c[b]));
                                w += 1.0;
                            }
                        }
                    }
                    if w > 0.0 {
                        cells[id(x, y, z)] = p.len() as u32;
                        p.push(at(x, y, z) + s / w * cell);
                    }
                }
            }
        }
        let e = cell * 0.5;
        let nrm = par(p.len(), |k| {
            let q = p[k];
            vec3(f(q + Vec3::X * e) - f(q - Vec3::X * e), f(q + Vec3::Y * e) - f(q - Vec3::Y * e), f(q + Vec3::Z * e) - f(q - Vec3::Z * e)).normalize_or(Vec3::Y)
        });
        let mut out = Mesh::new();
        let mut seen: std::collections::HashMap<(u32, usize), u32> = Default::default();
        let mut put = |out: &mut Mesh, k: u32, axis: usize| {
            *seen.entry((k, axis)).or_insert_with(|| {
                let q = p[k as usize];
                out.vert(q, nrm[k as usize], [vec2(q.z, -q.y), vec2(q.x, q.z), vec2(q.x, -q.y)][axis])
            })
        };
        for z in 1..n[2] - 1 {
            for y in 1..n[1] - 1 {
                for x in 1..n[0] - 1 {
                    let a = d[id(x, y, z)];
                    for (axis, b, q) in [
                        (0, id(x + 1, y, z), [(x, y - 1, z - 1), (x, y, z - 1), (x, y, z), (x, y - 1, z)]),
                        (1, id(x, y + 1, z), [(x - 1, y, z - 1), (x - 1, y, z), (x, y, z), (x, y, z - 1)]),
                        (2, id(x, y, z + 1), [(x - 1, y - 1, z), (x, y - 1, z), (x, y, z), (x - 1, y, z)]),
                    ] {
                        if (a < 0.0) == (d[b] < 0.0) {
                            continue;
                        }
                        let mut q = q.map(|(x, y, z)| cells[id(x, y, z)]);
                        if a >= 0.0 {
                            q.reverse();
                        }
                        let q = q.map(|k| put(&mut out, k, axis));
                        out.tri(q[0], q[1], q[2], m);
                        out.tri(q[0], q[2], q[3], m);
                    }
                }
            }
        }
        out
    }
    fn bounds(&self) -> (Vec3, Vec3) {
        self.0.iter().fold((Vec3::MAX, Vec3::MIN), |(a, b), (s, _)| {
            let (c, d) = s.bounds();
            (a.min(c), b.max(d))
        })
    }
}

/// `f` over 0..n, on all cores where there are threads.
fn par<T: Send>(n: usize, f: impl Fn(usize) -> T + Sync + Send) -> Vec<T> {
    #[cfg(not(target_arch = "wasm32"))]
    {
        use rayon::prelude::*;
        (0..n).into_par_iter().with_min_len(1 + n / 64).map(f).collect()
    }
    #[cfg(target_arch = "wasm32")]
    (0..n).map(f).collect()
}

/// A solid sampled on a grid, so collision costs the same however detailed the body is.
struct Field {
    lo: Vec3A,
    n: [usize; 3],
    cell: f32,
    d: Vec<f32>,
}
impl Field {
    fn bake(s: &Solid, cell: f32) -> Field {
        let (lo, hi) = s.bounds();
        let (lo, hi) = (lo - 0.2, hi + 0.2);
        let n = ((hi - lo) / cell).ceil().as_uvec3().to_array().map(|k| k as usize + 1);
        let d = par(n[2], |z| {
            let mut o = Vec::with_capacity(n[0] * n[1]);
            for y in 0..n[1] {
                for x in 0..n[0] {
                    o.push(s.dist(lo + vec3(x as f32, y as f32, z as f32) * cell));
                }
            }
            o
        });
        Field { lo: lo.into(), n, cell, d: d.concat() }
    }
    /// Distance and unit gradient, or None well outside.
    #[inline]
    fn get(&self, p: Vec3A) -> Option<(f32, Vec3A)> {
        let q = (p - self.lo) / self.cell;
        if q.min_element() < 0.0 {
            return None;
        }
        let i = q.floor();
        let [x, y, z] = i.to_array().map(|k| k as usize);
        let [nx, ny, nz] = self.n;
        if x + 1 >= nx || y + 1 >= ny || z + 1 >= nz {
            return None;
        }
        let f = q - i;
        let o = (z * ny + y) * nx + x;
        let g = |k: usize| self.d[k];
        let (a, b, c, d) = (g(o), g(o + 1), g(o + nx), g(o + nx + 1));
        let o = o + nx * ny;
        let (e, h, k, l) = (g(o), g(o + 1), g(o + nx), g(o + nx + 1));
        let (x0, x1, x2, x3) = (lerp(a, b, f.x), lerp(c, d, f.x), lerp(e, h, f.x), lerp(k, l, f.x));
        let (y0, y1) = (lerp(x0, x1, f.y), lerp(x2, x3, f.y));
        let gx = lerp(lerp(b - a, d - c, f.y), lerp(h - e, l - k, f.y), f.z);
        let gy = lerp(x1 - x0, x3 - x2, f.z);
        Some((lerp(y0, y1, f.z), Vec3A::new(gx, gy, y1 - y0).normalize_or(Vec3A::Y)))
    }
}

// ----------------------------------------------------------------------------------------------- cloth

/// What the cloth falls through and lands on.
struct World<'a> {
    body: Option<&'a Field>,
    /// Height of the floor.
    floor: f32,
    g: Vec3A,
    mu: f32,
    /// Bending stiffness, N m (heavy cotton is about 3e-5).
    bend: f32,
    /// Damp cloth is drawn onto the body: (acceleration, reach in metres).
    cling: (f32, f32),
    /// Extra pull round the head, and a draught that presses the cloth to the face.
    face: Option<Face>,
    /// The body stands this much too high (it then sinks and leaves slack).
    lift: f32,
}
#[derive(Clone, Copy)]
struct Face {
    c: Vec3A,
    r: f32,
    /// Acceleration onto the skin.
    cling: f32,
    /// Acceleration of the draught.
    wind: Vec3A,
}
impl Default for World<'_> {
    fn default() -> Self {
        World { body: None, floor: 0.004, g: Vec3A::new(0.0, -9.81, 0.0), mu: 0.45, bend: 4e-5, cling: (0.0, 0.2), face: None, lift: 0.0 }
    }
}

/// Grid of particles `nu` by `nv`; `wrap` closes it into a tube along u.
#[derive(Clone)]
struct Cloth {
    nu: usize,
    nv: usize,
    wrap: bool,
    /// Rest spacing along u for every row, and along v.
    su: Vec<f32>,
    sv: f32,
    p: Vec<Vec3A>,
    q: Vec<Vec3A>,
    v: Vec<Vec3A>,
    /// 1 free, 0 pinned.
    w: Vec<f32>,
}

/// Areal density of the sheet, kg/m2.
const RHO: f32 = 0.26;

#[inline]
fn link(p: &mut [Vec3A], w: &[f32], a: usize, b: usize, rest: f32, pull: f32, push: f32) {
    let d = p[b] - p[a];
    let l = d.length();
    let c = l - rest;
    let s = w[a] + w[b];
    if s == 0.0 || l < 1e-7 {
        return;
    }
    let k = d * (c / ((s + if c > 0.0 { pull } else { push }) * l));
    p[a] += k * w[a];
    p[b] -= k * w[b];
}
/// One-sided `link`: never longer than `max`.
#[inline]
fn tether(p: &mut [Vec3A], w: &[f32], a: usize, b: usize, max: f32) {
    let d = p[b] - p[a];
    let l2 = d.length_squared();
    let s = w[a] + w[b];
    if l2 > max * max && s > 0.0 {
        let k = d * ((1.0 - max / l2.sqrt()) / s);
        p[a] += k * w[a];
        p[b] -= k * w[b];
    }
}
#[inline]
fn straighten(p: &mut [Vec3A], w: &[f32], a: usize, b: usize, c: usize, soft: f32) {
    let l = (p[a] - p[b] * 2.0 + p[c]) / (w[a] + 4.0 * w[b] + w[c] + soft);
    p[a] -= l * w[a];
    p[b] += l * (2.0 * w[b]);
    p[c] -= l * w[c];
}

impl Cloth {
    /// Sheet of `w` by `h` metres; `f` places rest coordinates measured from the middle.
    fn sheet(w: f32, h: f32, nu: usize, nv: usize, f: impl Fn(Vec2) -> Vec3) -> Cloth {
        let (su, sv) = (w / (nu - 1) as f32, h / (nv - 1) as f32);
        let p: Vec<Vec3A> = (0..nu * nv).map(|k| f(vec2((k % nu) as f32 * su - w * 0.5, (k / nu) as f32 * sv - h * 0.5)).into()).collect();
        Self::from_points(p, nu, nv, false, vec![su; nv], sv)
    }
    fn from_points(p: Vec<Vec3A>, nu: usize, nv: usize, wrap: bool, su: Vec<f32>, sv: f32) -> Cloth {
        let n = p.len();
        Cloth { nu, nv, wrap, su, sv, q: p.clone(), p, v: vec![Vec3A::ZERO; n], w: vec![1.0; n] }
    }
    fn normals(&self) -> Vec<Vec3A> {
        let (nu, nv) = (self.nu, self.nv);
        (0..nu * nv)
            .map(|k| {
                let (i, j) = (k % nu, k / nu);
                let (l, r) = if self.wrap { ((i + nu - 1) % nu, (i + 1) % nu) } else { (i.saturating_sub(1), (i + 1).min(nu - 1)) };
                let (d, u) = (j.saturating_sub(1), (j + 1).min(nv - 1));
                (self.p[u * nu + i] - self.p[d * nu + i]).cross(self.p[j * nu + r] - self.p[j * nu + l]).normalize_or_zero()
            })
            .collect()
    }
    /// Every pair of particles closer than `r` that are not neighbours in the weave.
    fn near(&self, r: f32) -> Vec<(u32, u32)> {
        const N: usize = 1 << 15;
        let key = |c: IVec3| hash3(c.x, c.y, c.z, 5) as usize & (N - 1);
        let cell = |p: Vec3A| (p / r).floor().as_ivec3();
        let mut start = vec![0u32; N + 1];
        let ids: Vec<usize> = self.p.iter().map(|&p| key(cell(p))).collect();
        ids.iter().for_each(|&k| start[k + 1] += 1);
        (0..N).for_each(|k| start[k + 1] += start[k]);
        let mut fill = start.clone();
        let mut sorted = vec![0u32; self.p.len()];
        for (i, &k) in ids.iter().enumerate() {
            sorted[fill[k] as usize] = i as u32;
            fill[k] += 1;
        }
        let nu = self.nu as i32;
        let mut out = vec![];
        for (i, &p) in self.p.iter().enumerate() {
            let c = cell(p);
            for d in 0..27 {
                let k = key(c + IVec3::new(d % 3 - 1, d / 3 % 3 - 1, d / 9 - 1));
                for &j in &sorted[start[k] as usize..start[k + 1] as usize] {
                    if j as usize <= i || self.p[j as usize].distance_squared(p) > r * r {
                        continue;
                    }
                    let mut du = (j as i32 % nu - i as i32 % nu).abs();
                    if self.wrap {
                        du = du.min(nu - du);
                    }
                    if du > 2 || (j as i32 / nu - i as i32 / nu).abs() > 2 {
                        out.push((i as u32, j));
                    }
                }
            }
        }
        out.sort_unstable();
        out.dedup();
        out
    }
    /// Advance `secs` in steps of `dt`. `damp` is the velocity loss per second at the start and the end;
    /// `hook` runs after every step with the progress 0..1.
    fn run(&mut self, secs: f32, dt: f32, e: &World, damp: (f32, f32), mut hook: impl FnMut(&mut Cloth, f32)) {
        let (nu, nv) = (self.nu, self.nv);
        let h = self.sv;
        let soft = |k: f32| RHO * h * h / (k * dt * dt);
        let (pull, push, shear, bend) = (soft(6000.0), soft(400.0), soft(22.0), RHO * h.powi(4) / (e.bend * dt * dt));
        let thick = 0.95 * h;
        let steps = (secs / dt) as usize;
        let (mut pairs, mut nrm) = (vec![], vec![]);
        let lift = Vec3A::Y * e.lift;
        for s in 0..steps {
            let t = s as f32 / steps as f32;
            if s % 8 == 0 {
                pairs = self.near(thick * 1.4);
                nrm = self.normals();
            }
            let keep = (-lerp(damp.0, damp.1, t) * dt).exp();
            for k in 0..nu * nv {
                if self.w[k] == 0.0 {
                    self.q[k] = self.p[k];
                    continue;
                }
                let mut v = self.v[k] + e.g * dt;
                // air resists the flat of the cloth, not its edge
                let a = v.dot(nrm[k]);
                v -= nrm[k] * (a * (1.0 - 1.0 / (1.0 + 2.6 * a.abs() * dt)));
                if e.cling.0 > 0.0 {
                    if let Some((d, g)) = e.body.and_then(|f| f.get(self.p[k] - lift)) {
                        let mut a = e.cling.0 * (1.0 - d / e.cling.1).clamp(0.0, 1.0);
                        if let Some(f) = e.face {
                            let near = (3.0 - 3.0 * self.p[k].distance(f.c) / f.r).clamp(0.0, 1.0);
                            a += f.cling * near;
                            v += f.wind * (near * dt);
                        }
                        v -= g * (a * dt);
                    }
                }
                v = (v * keep).clamp_length_max(5.0);
                self.q[k] = self.p[k];
                self.p[k] += v * dt;
            }
            self.weave(s % 2 == 1, pull, push, shear, bend);
            for &(a, b) in &pairs {
                let (a, b) = (a as usize, b as usize);
                let d = self.p[b] - self.p[a];
                let l2 = d.length_squared();
                if l2 < thick * thick && l2 > 1e-12 {
                    let l = l2.sqrt();
                    let ws = self.w[a] + self.w[b];
                    if ws > 0.0 {
                        let n = d / l;
                        let rel = (self.p[b] - self.q[b]) - (self.p[a] - self.q[a]);
                        let k = (n * (0.5 * (l - thick)) + (rel - n * rel.dot(n)) * 0.2) / ws;
                        self.p[a] += k * self.w[a];
                        self.p[b] -= k * self.w[b];
                    }
                }
            }
            for k in 0..nu * nv {
                if self.w[k] == 0.0 {
                    continue;
                }
                let (mut p, q) = (self.p[k], self.q[k]);
                if let Some((d, g)) = e.body.and_then(|f| f.get(p - lift)) {
                    if d < 0.006 {
                        p = rub(p + g * (0.006 - d), q, g, (0.006 - d) * e.mu);
                    }
                }
                if p.y < e.floor {
                    let d = e.floor - p.y;
                    p.y = e.floor;
                    p = rub(p, q, Vec3A::Y, d * 0.6);
                }
                self.p[k] = p;
                self.v[k] = (p - q) / dt;
            }
            hook(self, t);
        }
    }
    /// One pass over stretch, shear and bending; direction alternates so no side of the sheet is favoured.
    fn weave(&mut self, rev: bool, pull: f32, push: f32, shear: f32, bend: f32) {
        let (nu, nv) = (self.nu, self.nv);
        let (p, w) = (&mut self.p, &self.w);
        // threads cannot stretch: long-range limits carry the weight of the hanging cloth up to its supports
        for step in [24, 12, 4] {
            for j in 0..nv {
                let j = if rev { nv - 1 - j } else { j };
                let r = j * nu;
                for i in 0..nu {
                    let i = if rev { nu - 1 - i } else { i };
                    if i + step < nu {
                        tether(p, w, r + i, r + i + step, self.su[j] * step as f32);
                    }
                    if j + step < nv {
                        tether(p, w, r + i, r + i + step * nu, self.sv * step as f32);
                    }
                }
            }
        }
        let cols = if self.wrap { nu } else { nu - 1 };
        for j in 0..nv {
            let j = if rev { nv - 1 - j } else { j };
            let (r, su) = (j * nu, self.su[j]);
            let diag = if j + 1 < nv { (0.25 * (su + self.su[j + 1]).powi(2) + self.sv * self.sv).sqrt() } else { 0.0 };
            for i in 0..nu {
                let i = if rev { nu - 1 - i } else { i };
                let i1 = (i + 1) % nu;
                if i < cols {
                    link(p, w, r + i, r + i1, su, pull, push);
                }
                if j + 1 < nv {
                    link(p, w, r + i, r + nu + i, self.sv, pull, push);
                    if i < cols {
                        link(p, w, r + i, r + nu + i1, diag, shear, shear);
                        link(p, w, r + i1, r + nu + i, diag, shear, shear);
                    }
                }
                if i + 2 < nu || self.wrap {
                    straighten(p, w, r + i, r + i1, r + (i + 2) % nu, bend);
                }
                if j + 2 < nv {
                    straighten(p, w, r + i, r + nu + i, r + 2 * nu + i, bend);
                }
            }
        }
    }
    /// Takes the particle-sized saw teeth off sharp folds and leaves the folds: a low-pass that is zero at one
    /// cell, 0.88 at four cells and 1 beyond.
    fn iron(&mut self) {
        let (nu, nv) = (self.nu, self.nv);
        let blur = |p: &[Vec3A]| -> Vec<Vec3A> {
            let along = |p: &[Vec3A], f: &dyn Fn(usize, usize) -> (usize, usize)| -> Vec<Vec3A> {
                (0..nu * nv).map(|k| f(k % nu, k / nu)).zip(p).map(|((a, b), q)| (p[a] + p[b] + *q * 2.0) * 0.25).collect()
            };
            let t = along(p, &|i, j| match i {
                _ if self.wrap => (j * nu + (i + nu - 1) % nu, j * nu + (i + 1) % nu),
                0 => (j * nu, j * nu),
                _ if i == nu - 1 => (j * nu + i, j * nu + i),
                _ => (j * nu + i - 1, j * nu + i + 1),
            });
            along(&t, &|i, j| if j == 0 || j == nv - 1 { (j * nu + i, j * nu + i) } else { ((j - 1) * nu + i, (j + 1) * nu + i) })
        };
        let mut rest = self.p.clone();
        let mut sum = vec![Vec3A::ZERO; rest.len()];
        for _ in 0..3 {
            let soft = blur(&rest);
            for ((r, s), b) in rest.iter_mut().zip(&mut sum).zip(soft) {
                *s += b;
                *r -= b;
            }
        }
        self.p = sum;
    }
    /// The same cloth with `k` times as many cells each way.
    fn refined(&self, k: usize) -> Cloth {
        let nu = if self.wrap { self.nu * k } else { (self.nu - 1) * k + 1 };
        let nv = (self.nv - 1) * k + 1;
        let us: Vec<f32> = (0..nu).map(|i| i as f32 / k as f32).collect();
        let vs: Vec<f32> = (0..nv).map(|i| i as f32 / k as f32).collect();
        let su = vs.iter().map(|&v| self.width(v) / k as f32).collect();
        Cloth::from_points(self.sample(&us, &vs), nu, nv, self.wrap, su, self.sv / k as f32)
    }
    fn width(&self, v: f32) -> f32 {
        let j = (v as usize).min(self.nv - 2);
        lerp(self.su[j], self.su[j + 1], v - j as f32)
    }
    /// Cubic B-spline through the particles at fractional grid lines `us` by `vs`.
    fn sample(&self, us: &[f32], vs: &[f32]) -> Vec<Vec3A> {
        let (nu, nv) = (self.nu as isize, self.nv as isize);
        let row = |i: isize, j: isize| -> Vec3A {
            let at = |i: isize| self.p[(j * nu + i) as usize];
            if self.wrap {
                at(i.rem_euclid(nu))
            } else if i < 0 {
                at(0) * 2.0 - at(1)
            } else if i >= nu {
                at(nu - 1) * 2.0 - at(nu - 2)
            } else {
                at(i)
            }
        };
        let get = |i: isize, j: isize| {
            if j < 0 {
                row(i, 0) * 2.0 - row(i, 1)
            } else if j >= nv {
                row(i, nv - 1) * 2.0 - row(i, nv - 2)
            } else {
                row(i, j)
            }
        };
        let basis = |x: f32, last: isize| {
            let i = (x.floor() as isize).clamp(0, last);
            let t = x - i as f32;
            let (t2, t3) = (t * t, t * t * t);
            (i, [(1.0 - 3.0 * t + 3.0 * t2 - t3) / 6.0, (4.0 - 6.0 * t2 + 3.0 * t3) / 6.0, (1.0 + 3.0 * t + 3.0 * t2 - 3.0 * t3) / 6.0, t3 / 6.0])
        };
        let bu: Vec<_> = us.iter().map(|&u| basis(u, if self.wrap { nu - 1 } else { nu - 2 })).collect();
        let mut out = Vec::with_capacity(us.len() * vs.len());
        for &v in vs {
            let (j, wv) = basis(v, nv - 2);
            for (i, wu) in &bu {
                let mut s = Vec3A::ZERO;
                for (b, y) in wv.iter().enumerate() {
                    for (a, x) in wu.iter().enumerate() {
                        s += get(i + a as isize - 1, j + b as isize - 1) * (x * y);
                    }
                }
                out.push(s);
            }
        }
        out
    }
}

/// Coulomb friction: cancel up to `f` metres of this step's sliding across `n`.
#[inline]
fn rub(p: Vec3A, q: Vec3A, n: Vec3A, f: f32) -> Vec3A {
    let d = p - q;
    let t = d - n * d.dot(n);
    let l = t.length();
    if l < 1e-9 { p } else { p - t * (f / l).min(1.0) }
}

// ----------------------------------------------------------------------------------------------- tailor

/// How a cloth becomes a mesh.
#[derive(Clone, Copy)]
struct Finish {
    m: M,
    /// Target cell size in metres.
    cell: f32,
    /// Hems on u = 0, u = max, v = 0, v = max.
    hem: [bool; 4],
    /// Sharp creases left by years folded in a linen cupboard, 0..1.
    creases: f32,
    seed: u32,
}

/// The features behind the cloth: it is worked onto them after the simulation, finer than its particles are.
struct Relief<'a> {
    skin: &'a Solid,
    c: Vec3,
    r: f32,
}

/// Where grid lines go along one side of `len` metres: regular, plus fine ones at hems and creases.
fn lines(len: f32, cell: f32, hem: (bool, bool), creases: &[f32], dense: Option<(f32, f32)>) -> Vec<f32> {
    let fine = cell < 0.03;
    let mut must: Vec<f32> = vec![];
    for (on, at) in [(hem.0, 0.0), (hem.1, len)] {
        let s = if at == 0.0 { 1.0 } else { -1.0 };
        let h: &[f32] = if !on { &[0.0] } else if fine { &[0.0, 0.002, 0.0135, 0.0155, 0.0175, 0.02] } else { &[0.0, 0.0155, 0.02] };
        must.extend(h.iter().map(|d| at + s * d));
    }
    if fine {
        must.extend(creases.iter().flat_map(|c| [c - 0.006, *c, c + 0.006]));
    }
    must.sort_by(f32::total_cmp);
    let mut out = vec![];
    if let Some((a, b)) = dense {
        must.extend([a, b].iter().filter(|&&x| x > 0.05 && x < len - 0.05));
        must.sort_by(f32::total_cmp);
        must.dedup_by(|a, b| (*a - *b).abs() < 1e-4);
    }
    for w in must.windows(2) {
        let mid = (w[0] + w[1]) * 0.5;
        let cell = if dense.is_some_and(|d| mid > d.0 && mid < d.1) { cell * 0.42 } else { cell };
        let n = ((w[1] - w[0]) / cell).round().max(1.0) as usize;
        out.extend((0..n).map(|k| lerp(w[0], w[1], k as f32 / n as f32)));
    }
    out.push(len);
    out
}

/// Skin the cloth: smooth surface, stitched hems, cupboard creases, uv in metres.
fn tailor(c: &Cloth, f: Finish, relief: Option<Relief>) -> Mesh {
    let mut r = Rng::new(f.seed ^ 0x5e11);
    let wide = c.su.iter().copied().fold(0.0, f32::max);
    let (lu, lv) = (wide * (if c.wrap { c.nu } else { c.nu - 1 }) as f32, c.sv * (c.nv - 1) as f32);
    let folds = |l: f32, n: u32, r: &mut Rng| -> Vec<(f32, f32)> {
        let n = if f.creases > 0.0 { n } else { 0 };
        (1..n).map(|k| (l * k as f32 / n as f32 + r.range(-0.012, 0.012), if r.chance(0.5) { 1.0 } else { -1.0 } * r.range(0.6, 1.2))).collect()
    };
    let (cu, cv) = (folds(lu, 4, &mut r), folds(lv, 4, &mut r));
    let at = |c: &[(f32, f32)]| c.iter().map(|x| x.0).collect::<Vec<_>>();
    let dense = relief.as_ref().filter(|_| f.cell < 0.03).and_then(|r| {
        let near = (0..c.p.len()).min_by(|&a, &b| c.p[a].distance(r.c.into()).total_cmp(&c.p[b].distance(r.c.into())))?;
        Some(((near % c.nu) as f32 * wide, (near / c.nu) as f32 * c.sv, r.r))
    });
    let us = lines(lu, f.cell, (f.hem[0], f.hem[1]), &at(&cu), dense.map(|d| (d.0 - d.2, d.0 + d.2)));
    let vs = lines(lv, f.cell, (f.hem[2], f.hem[3]), &at(&cv), dense.map(|d| (d.1 - d.2, d.1 + d.2)));
    let gu: Vec<f32> = us.iter().map(|u| u / wide).collect();
    let gv: Vec<f32> = vs.iter().map(|v| v / c.sv).collect();
    let mut p = c.sample(&gu, &gv);
    if let Some(r) = &relief {
        for p in &mut p {
            let near = 1.0 - Vec3::from(*p).distance(r.c) / r.r;
            if near > 0.0 {
                // squeeze the air out between skin and cloth without letting layers cross
                let x = Vec3::from(*p);
                let d = r.skin.dist(x) - 0.005;
                let to = if d < 0.0 { 0.0 } else { d * lerp(0.2, 1.0, smoothstep(0.0, 0.04, d)) };
                *p += Vec3A::from(r.skin.normal(x)) * ((to - d) * smoothstep(0.0, 0.45, near));
            }
        }
    }
    let (nu, nv) = (us.len(), vs.len());
    if let Some(r) = &relief {
        // cotton rounds off what it covers
        for _ in 0..2 {
            let old = p.clone();
            for j in 1..nv - 1 {
                for i in 1..nu - 1 {
                    let k = j * nu + i;
                    let w = 0.5 * smoothstep(0.0, 0.3, 1.0 - Vec3::from(old[k]).distance(r.c) / r.r);
                    p[k] = old[k].lerp((old[k - 1] + old[k + 1] + old[k - nu] + old[k + nu]) * 0.25, w);
                }
            }
        }
    }
    let normals = |p: &[Vec3A]| -> Vec<Vec3A> {
        let mut n = vec![Vec3A::ZERO; nu * nv];
        for j in 0..nv - 1 {
            for i in 0..nu - 1 {
                let k = j * nu + i;
                for t in [[k, k + nu, k + 1], [k + 1, k + nu, k + nu + 1]] {
                    let a = (p[t[1]] - p[t[0]]).cross(p[t[2]] - p[t[0]]);
                    t.iter().for_each(|&i| n[i] += a);
                }
            }
        }
        if c.wrap {
            for j in 0..nv {
                let s = n[j * nu] + n[j * nu + nu - 1];
                n[j * nu] = s;
                n[j * nu + nu - 1] = s;
            }
        }
        n.iter().map(|n| n.normalize_or(Vec3A::Y)).collect()
    };
    let n = normals(&p);
    // distance from the nearest hemmed edge
    let edge = |i: usize, j: usize| {
        let d = [us[i], lu - us[i], vs[j], lv - vs[j]];
        (0..4).filter(|&k| f.hem[k]).map(|k| d[k]).fold(9.0, f32::min)
    };
    let mut back = vec![];
    for j in 0..nv {
        for i in 0..nu {
            let mut h = 0.0;
            for (x, folds, run) in [(us[i], &cu, vs[j]), (vs[j], &cv, us[i])] {
                for (k, (at, s)) in folds.iter().enumerate() {
                    // a crease that fades in and out along its length
                    let fade = smoothstep(0.25, 0.6, vnoise2(vec2(run * 1.7, k as f32 * 3.1 + at), 0, f.seed + 9));
                    h += s * fade * 0.0035 * f.creases * (-(x - at).abs() / 0.012).exp();
                }
            }
            let e = edge(i, j);
            if e < 0.03 {
                let pucker = 0.0011 * (vnoise2(vec2((us[i] + vs[j]) * 70.0, 0.5), 0, f.seed + 3) - 0.5);
                h += 0.0013 * (1.0 - smoothstep(0.0165, 0.02, e)) - 0.0011 * (1.0 - ((e - 0.0155) / 0.0018).abs()).max(0.0) + pucker;
            }
            p[j * nu + i] += n[j * nu + i] * h;
            if e < 0.0185 {
                back.push((i, j));
            }
        }
    }
    let n = normals(&p);
    let mut m = Mesh::new();
    for j in 0..nv {
        for i in 0..nu {
            m.vert(p[j * nu + i].into(), n[j * nu + i].into(), vec2(us[i], vs[j]));
        }
    }
    for j in 0..nv - 1 {
        for i in 0..nu - 1 {
            let k = (j * nu + i) as u32;
            let s = nu as u32;
            // split along the shorter diagonal
            let d = |a: u32, b: u32| p[a as usize].distance_squared(p[b as usize]);
            if d(k, k + s + 1) < d(k + 1, k + s) {
                m.tri(k, k + s, k + s + 1, f.m);
                m.tri(k, k + s + 1, k + 1, f.m);
            } else {
                m.tri(k, k + s, k + 1, f.m);
                m.tri(k + 1, k + s, k + s + 1, f.m);
            }
        }
    }
    // the turned-under layer of the hem
    let mut twin = vec![u32::MAX; nu * nv];
    for &(i, j) in &back {
        let k = j * nu + i;
        let off = if edge(i, j) < 1e-5 { 0.0006 } else { 0.0028 };
        twin[k] = m.vert((p[k] - n[k] * off).into(), (-n[k]).into(), vec2(us[i], vs[j]));
    }
    for j in 0..nv - 1 {
        for i in 0..nu - 1 {
            let k = j * nu + i;
            let q = [twin[k], twin[k + 1], twin[k + nu], twin[k + nu + 1]];
            if q.iter().all(|&x| x != u32::MAX) {
                m.tri(q[0], q[1], q[2], f.m);
                m.tri(q[1], q[3], q[2], f.m);
            }
        }
    }
    m
}

// ----------------------------------------------------------------------------------------------- bodies

/// Head at `c` (centre of the skull), turned by `q`; +Z is the face.
fn head(s: &mut Solid, c: Vec3, q: Quat) {
    let at = |x: f32, y: f32, z: f32| c + q * vec3(x, y, z);
    s.egg(at(0.0, 0.020, -0.014), q, vec3(0.081, 0.102, 0.102), 0.02);
    s.egg(at(0.0, -0.048, 0.022), q, vec3(0.061, 0.088, 0.068), 0.03);
    s.limb(at(-0.036, 0.022, 0.079), at(0.036, 0.022, 0.079), 0.013, 0.013, 0.02);
    s.limb(at(0.0, 0.010, 0.088), at(0.0, -0.034, 0.114), 0.007, 0.013, 0.010);
    s.egg(at(0.0, -0.108, 0.074), q, vec3(0.024, 0.018, 0.020), 0.022);
    for x in [-1.0, 1.0] {
        s.egg(at(x * 0.046, -0.026, 0.062), q, vec3(0.021, 0.016, 0.020), 0.02);
    }
}

/// Joints of a posed body, all in metres. Left is +X (the figure faces +Z).
#[derive(Clone, Copy)]
struct Pose {
    pelvis: Vec3,
    chest: Vec3,
    neck: Vec3,
    head: Vec3,
    /// Orientation of the hips, ribcage and head.
    qp: Quat,
    qc: Quat,
    qh: Quat,
    /// Right then left.
    shoulder: [Vec3; 2],
    elbow: [Vec3; 2],
    hand: [Vec3; 2],
    knee: [Vec3; 2],
    ankle: [Vec3; 2],
    /// Direction the toes point.
    toe: [Vec3; 2],
    /// Overall girth, 1 = a lean adult.
    girth: f32,
}
impl Pose {
    fn solid(&self) -> Solid {
        let mut s = Solid::default();
        let g = self.girth;
        s.egg(self.pelvis, self.qp, vec3(0.165, 0.105, 0.115) * g, 0.02);
        s.egg(self.pelvis.lerp(self.chest, 0.48), self.qp.slerp(self.qc, 0.5), vec3(0.142, 0.15, 0.105) * g, 0.06);
        s.egg(self.chest, self.qc, vec3(0.155, 0.185, 0.112) * g, 0.06);
        s.limb(self.neck, self.head, 0.056 * g, 0.05, 0.03);
        for k in 0..2 {
            let x = if k == 0 { -1.0 } else { 1.0 };
            let hip = self.pelvis + self.qp * vec3(x * 0.088, 0.0, 0.0);
            s.limb(self.neck + self.qc * vec3(0.0, -0.035, 0.0), self.shoulder[k], 0.05 * g, 0.052 * g, 0.04);
            s.limb(self.shoulder[k], self.elbow[k], 0.050 * g, 0.038 * g, 0.02);
            s.limb(self.elbow[k], self.hand[k], 0.039 * g, 0.027 * g, 0.015);
            let d = (self.hand[k] - self.elbow[k]).normalize_or(Vec3::NEG_Y);
            s.limb(self.hand[k], self.hand[k] + d * 0.10, 0.030, 0.017, 0.02);
            s.limb(hip, self.knee[k], 0.080 * g, 0.058 * g, 0.04);
            s.limb(self.knee[k], self.ankle[k], 0.060 * g, 0.052 * g, 0.02);
            s.limb(self.ankle[k] - self.toe[k] * 0.03, self.ankle[k] + self.toe[k] * 0.17 - Vec3::Y * 0.035, 0.048, 0.044, 0.02);
        }
        head(&mut s, self.head, self.qh);
        s
    }
    /// Trouser legs up to `top` and shoes: what shows where the hem lifts.
    fn feet(&self, top: f32) -> Mesh {
        let (mut legs, mut shoes) = (Solid::default(), Solid::default());
        for k in 0..2 {
            let (a, t) = (self.ankle[k], self.toe[k].normalize_or(Vec3::Z));
            let up = (self.knee[k] - a) * ((top - a.y) / (self.knee[k].y - a.y)).clamp(0.1, 1.0);
            legs.limb(a + Vec3::Y * 0.012, a + up, 0.041, 0.043, 0.0);
            let q = Quat::from_rotation_arc(Vec3::Z, t);
            let at = |z: f32, y: f32| vec3(a.x, 0.0, a.z) + t * z + Vec3::Y * y;
            // heel counter, instep, vamp, toe cap, then the welted sole and the heel block
            shoes.limb(at(-0.035, 0.070), at(-0.030, 0.035), 0.029, 0.032, 0.0);
            shoes.limb(at(-0.005, 0.078), at(0.085, 0.046), 0.032, 0.030, 0.03);
            shoes.limb(at(0.09, 0.040), at(0.165, 0.032), 0.037, 0.027, 0.02);
            shoes.slab(at(0.115, 0.016), q, vec3(0.044, 0.005, 0.082), 0.004, 0.003);
            shoes.slab(at(-0.030, 0.012), q, vec3(0.034, 0.011, 0.036), 0.003, 0.003);
        }
        let mut m = legs.mesh(0.012, M::ClothDark, |p| 0.006 * (vnoise3(p * vec3(16.0, 45.0, 16.0), 4) - 0.8));
        m.add(&shoes.mesh(0.009, M::Leather, |_| 0.0), Affine3A::IDENTITY);
        m
    }
}
/// Pitch (nod forward), yaw (turn left), roll (tip towards the left shoulder), in degrees.
fn turn(pitch: f32, yaw: f32, roll: f32) -> Quat {
    Quat::from_rotation_y(yaw.to_radians()) * Quat::from_rotation_x(pitch.to_radians()) * Quat::from_rotation_z(-roll.to_radians())
}

/// A person on a 0.45 m chair.
struct Sitting {
    /// Torso pitch, yaw, roll.
    torso: [f32; 3],
    /// Head relative to the world: pitch, yaw, roll.
    head: [f32; 3],
    /// Spine curl: chest dropped forward, metres.
    slump: f32,
    /// How far the hips have slid forward.
    slide: f32,
    knees: [Vec2; 2],
    /// Hands in world space, right then left.
    hands: [Vec3; 2],
    rests: bool,
}
impl Sitting {
    fn pose(&self) -> Pose {
        let q = turn(self.torso[0], self.torso[1], self.torso[2]);
        let pelvis = vec3(0.0, 0.55, -0.07 + self.slide);
        let chest = pelvis + q * vec3(0.0, 0.33 - self.slump * 0.4, self.slump * 0.3 - 0.01);
        let neck = pelvis + q * vec3(0.0, 0.535 - self.slump, self.slump * 1.1 - 0.02);
        let qh = turn(self.head[0], self.head[1], self.head[2]);
        let skull = neck + q * vec3(0.0, 0.055, 0.012) + qh * vec3(0.0, 0.10, 0.018);
        let qc = q * turn(self.slump * 160.0, 0.0, 0.0);
        let sh = |x: f32| neck + qc * vec3(x * 0.182, -0.075, 0.0);
        let shoulder = [sh(-1.0), sh(1.0)];
        let elbow = std::array::from_fn(|k| bend_joint(shoulder[k], self.hands[k], 0.29, 0.25, vec3(if k == 0 { -0.6 } else { 0.6 }, -0.5, -0.7)));
        let knee = std::array::from_fn(|k| vec3(self.knees[k].x, 0.505, self.knees[k].y));
        let ankle = std::array::from_fn(|k| vec3(self.knees[k].x * 1.02, 0.085, self.knees[k].y - 0.03));
        Pose { pelvis, chest, neck, head: skull, qp: turn(0.0, 0.0, 0.0), qc, qh, shoulder, elbow, hand: self.hands, knee, ankle, toe: [vec3(-0.12, 0.0, 1.0), vec3(0.14, 0.0, 1.0)], girth: 1.0 }
    }
    /// `stretch` lengthens the neck: the cloth falls over the taller body and keeps the slack.
    fn solid(&self, stretch: f32) -> Solid {
        let mut p = self.pose();
        p.head.y += stretch;
        let mut s = p.solid();
        let id = Quat::IDENTITY;
        s.slab(vec3(0.0, 0.43, -0.03), id, vec3(0.205, 0.02, 0.205), 0.012, 0.0);
        s.slab(vec3(0.0, 0.70, -0.245), Quat::from_rotation_x(-0.12), vec3(0.195, 0.15, 0.011), 0.01, 0.0);
        for (x, z) in [(-1.0, 0.16), (1.0, 0.16), (-1.0, -0.23), (1.0, -0.23)] {
            s.limb(vec3(x * 0.185, 0.43, z), vec3(x * 0.195, 0.0, z * 1.06), 0.014, 0.014, 0.0);
        }
        if self.rests {
            for x in [-0.275, 0.275] {
                s.slab(vec3(x, 0.665, -0.03), id, vec3(0.026, 0.014, 0.23), 0.012, 0.0);
                s.limb(vec3(x, 0.66, 0.18), vec3(x, 0.0, 0.2), 0.014, 0.014, 0.0);
            }
        }
        s
    }
}
/// Two-bone elbow: middle joint between `a` and `b` for bone lengths `l`, `m`, bulging along `hint`.
fn bend_joint(a: Vec3, b: Vec3, l: f32, m: f32, hint: Vec3) -> Vec3 {
    let d = b - a;
    let r = d.length().clamp((l - m).abs() + 1e-3, l + m - 1e-3);
    let u = d.normalize_or(Vec3::NEG_Y);
    let x = (l * l - m * m + r * r) / (2.0 * r);
    let side = (hint - u * hint.dot(u)).normalize_or(u.any_orthonormal_vector());
    a + u * x + side * (l * l - x * x).max(0.0).sqrt()
}

/// Level of detail to cell size: 0 for close-ups, 1 for the middle distance, 2 for the back row.
fn cell(lod: u32) -> f32 {
    [0.018, 0.025, 0.045][lod.min(2) as usize]
}

/// A sheet let fall over a body.
struct Drop<'a> {
    body: &'a Solid,
    /// The body while the cloth is falling: a little taller, so that slack is left when it settles.
    before: &'a Solid,
    /// Collision sampling, metres.
    cell: f32,
    size: Vec2,
    /// Where the middle of the sheet is relative to `top`, in its own axes.
    off: Vec2,
    top: Vec3,
    yaw: f32,
    /// Neck of the figure and the direction it faces.
    face: Option<(Vec3, Vec3)>,
    /// Pull onto the body, m/s2.
    cling: f32,
    /// Particle spacing of the finished cloth.
    grain: f32,
    fall: f32,
    seed: u32,
}
fn env(k: &str, d: f32) -> f32 { std::env::var(k).ok().and_then(|s| s.parse().ok()).unwrap_or(d) }
impl Drop<'_> {
    fn run(&self) -> Cloth {
        let (body, high) = (Field::bake(self.body, self.cell), Field::bake(self.before, self.cell * 1.2));
        let q = Quat::from_rotation_y(self.yaw);
        let count = |l: f32| ((l / (2.0 * self.grain)).round() as usize).max(8) + 1;
        let mut c = Cloth::sheet(self.size.x, self.size.y, count(self.size.x), count(self.size.y), |p| {
            let o = p + self.off;
            let n = fbm2(p * 2.3 + 7.7, 0, 3, self.seed) - 0.5;
            self.top + q * vec3(o.x, 0.06 + 0.10 * n, o.y)
        });
        let mut e = World { body: Some(&high), bend: 2.5e-4, lift: 0.08, ..World::default() };
        // the cloth is heavier the nearer it is to its support: the solver then carries a long drop without stretching
        let weigh = |c: &mut Cloth| {
            for k in 0..c.p.len() {
                let o = vec2((k % c.nu) as f32 * c.su[0], (k / c.nu) as f32 * c.sv) - self.size * 0.5 + self.off;
                c.w[k] = lerp(0.12, 1.0, smoothstep(0.0, 1.3, o.length()));
            }
        };
        weigh(&mut c);
        c.run(self.fall, 1.0 / 420.0, &e, (0.4, 2.0), |_, _| ());
        let face = |cling: f32| self.face.map(|f| Face { c: f.0.into(), r: 0.35, cling, wind: (f.1 * -env("W", 10.0)).into() });
        e = World { body: Some(&body), bend: 2.5e-4, cling: (self.cling * env("CL", 0.4), 0.2), face: face(env("FA", 25.0)), mu: 0.7, ..World::default() };
        c.run(0.8, 1.0 / 420.0, &e, (1.0, 3.0), |_, _| ());
        c.iron();
        c = c.refined(2);
        weigh(&mut c);
        e = World { bend: env("B", 1.2e-4), cling: (env("CF", 4.0), 0.2), face: face(env("FF", 15.0)), ..e };
        c.run(0.75, 1.0 / 640.0, &e, (2.0, 14.0), |_, _| ());
        c.iron();
        c
    }
}
/// Neck and facing of a pose, for `Drop::face`.
fn facing(p: &Pose) -> Option<(Vec3, Vec3)> {
    Some((p.head + p.qh * vec3(0.0, -0.03, 0.05), p.qh * Vec3::Z))
}
fn relief<'a>(skin: &'a Solid, p: &Pose) -> Option<Relief<'a>> {
    Some(Relief { skin, c: p.head + p.qh * vec3(0.0, -0.03, 0.09), r: 0.13 })
}

/// Somebody sitting on a 0.45 m chair under one sheet that reaches the floor, facing +Z.
pub fn sheeted_sitting(variant: u32) -> Mesh {
    sheeted_sitting_lod(variant, 1)
}
/// `lod` 0 close (65k triangles), 1 middle distance (35k), 2 far (12k).
pub fn sheeted_sitting_lod(variant: u32, lod: u32) -> Mesh {
    let lap = [vec3(-0.07, 0.62, 0.17), vec3(0.06, 0.63, 0.19)];
    let k = |a: f32, b: f32, c: f32, d: f32| [vec2(-a, b), vec2(c, d)];
    let s = match variant % 6 {
        // bolt upright, face lifted
        0 => Sitting { torso: [-3.0, 0.0, 0.0], head: [-6.0, 0.0, 0.0], slump: 0.0, slide: 0.0, knees: k(0.10, 0.36, 0.10, 0.37), hands: [vec3(-0.12, 0.60, 0.24), vec3(0.12, 0.60, 0.25)], rests: false },
        // head hanging on the chest
        1 => Sitting { torso: [9.0, 0.0, -2.0], head: [52.0, 4.0, 3.0], slump: 0.07, slide: 0.0, knees: k(0.13, 0.36, 0.15, 0.35), hands: lap, rests: false },
        // head tipped onto the shoulder, listening
        2 => Sitting { torso: [2.0, 0.0, 4.0], head: [8.0, -6.0, 31.0], slump: 0.02, slide: 0.01, knees: k(0.09, 0.37, 0.12, 0.35), hands: [vec3(-0.10, 0.61, 0.2), vec3(0.03, 0.62, 0.2)], rests: false },
        // fallen sideways, one arm hanging
        3 => Sitting { torso: [8.0, 6.0, -15.0], head: [22.0, 10.0, -30.0], slump: 0.05, slide: 0.02, knees: k(0.17, 0.35, 0.09, 0.38), hands: [vec3(-0.40, 0.47, 0.02), vec3(0.08, 0.62, 0.18)], rests: false },
        // enthroned, arms along the rests
        4 => Sitting { torso: [-5.0, 0.0, 0.0], head: [2.0, 16.0, 0.0], slump: 0.0, slide: 0.0, knees: k(0.13, 0.36, 0.13, 0.36), hands: [vec3(-0.275, 0.705, 0.17), vec3(0.275, 0.705, 0.17)], rests: true },
        // slid down, head thrown back
        _ => Sitting { torso: [-13.0, 0.0, 3.0], head: [-42.0, 5.0, 5.0], slump: 0.01, slide: 0.08, knees: k(0.17, 0.46, 0.19, 0.44), hands: [vec3(-0.27, 0.52, 0.12), vec3(0.10, 0.63, 0.22)], rests: false },
    };
    let mut r = Rng::new(variant * 7 + 100);
    let pose = s.pose();
    let solid = s.solid(0.0);
    let c = Drop {
        body: &solid,
        before: &s.solid(0.1),
        cell: 0.014,
        size: vec2(r.range(2.6, 2.8), r.range(2.75, 2.95)),
        off: vec2(r.range(-0.1, 0.1), 0.10 + r.range(-0.05, 0.08)),
        top: pose.head + Vec3::Y * 0.24,
        yaw: r.range(-0.35, 0.35),
        face: facing(&pose),
        cling: 25.0,
        grain: 0.0205,
        fall: 1.3,
        seed: 300 + variant,
    }
    .run();
    let mut m = tailor(&c, Finish { m: M::Sheet, cell: cell(lod), hem: [true; 4], creases: 1.0, seed: 40 + variant }, relief(&solid, &pose));
    m.add(&pose.feet(0.42), Affine3A::IDENTITY);
    for (x, z) in [(-1.0, 0.16), (1.0, 0.16), (-1.0, -0.23), (1.0, -0.23)] {
        m.tube(&[vec3(x * 0.185, 0.42, z), vec3(x * 0.195, 0.0, z * 1.06)], 0.012, 8, M::WoodDark);
    }
    m
}

/// Joints of somebody standing `h` metres tall; `sway` moves the hips off the feet, hands are in world space.
fn standing(h: f32, head: [f32; 3], sway: f32, hands: [Vec3; 2], arm: f32, girth: f32) -> Pose {
    let k = h / 1.75;
    let qc = turn(3.0, 0.0, -sway * 60.0);
    let pelvis = vec3(sway, 0.93 * k, 0.0);
    let neck = vec3(sway * 0.4, 1.47 * k, 0.005);
    let qh = turn(head[0], head[1], head[2]);
    let skull = neck + vec3(0.0, 0.055 * k, 0.012) + qh * vec3(0.0, 0.105, 0.018);
    let shoulder = [-1.0, 1.0].map(|x| neck + qc * vec3(x * 0.182 * girth.max(0.86), -0.075, -0.01));
    let elbow = std::array::from_fn(|i| bend_joint(shoulder[i], hands[i], 0.29 * k * arm, 0.25 * k * arm, vec3(if i == 0 { -0.5 } else { 0.5 }, 0.0, -1.0)));
    let foot = [-1.0f32, 1.0].map(|x| vec3(x * 0.105, 0.085, -0.02 - x * 0.015));
    let knee = std::array::from_fn(|i| foot[i].lerp(pelvis, 0.48) * vec3(1.0, 0.0, 1.0) + vec3(if i == 0 { -0.045 } else { 0.045 }, 0.49 * k, 0.03));
    Pose { pelvis, chest: vec3(sway * 0.6, 1.235 * k, 0.0), neck, head: skull, qp: Quat::IDENTITY, qc, qh, shoulder, elbow, hand: hands, knee, ankle: foot, toe: [vec3(-0.2, 0.0, 1.0), vec3(0.2, 0.0, 1.0)], girth }
}

/// Somebody standing under a dust sheet, facing +Z: 0 arms down, 1.78 m; 1 one arm raised under the cloth, 1.85 m;
/// 2 head tipped over, 1.9 m; 3 head bowed, both hands a little forward, 1.75 m.
pub fn sheeted_standing(variant: u32) -> Mesh {
    let (h, head, sway, hands) = match variant % 4 {
        0 => (1.78, [4.0, 0.0, 0.0], 0.01, [vec3(-0.25, 0.86, 0.03), vec3(0.25, 0.86, 0.05)]),
        1 => (1.85, [-2.0, 8.0, -4.0], -0.02, [vec3(-0.40, 1.28, 0.36), vec3(0.26, 0.89, 0.03)]),
        2 => (1.90, [10.0, -5.0, 27.0], 0.03, [vec3(-0.25, 0.90, 0.04), vec3(0.27, 0.92, 0.0)]),
        _ => (1.75, [44.0, 0.0, 4.0], 0.0, [vec3(-0.17, 0.98, 0.26), vec3(0.16, 0.99, 0.27)]),
    };
    let pose = standing(h, head, sway, hands, 1.0, 1.0);
    let solid = pose.solid();
    let mut r = Rng::new(variant * 13 + 900);
    let c = Drop {
        body: &solid,
        before: &Pose { head: pose.head + Vec3::Y * 0.1, ..pose }.solid(),
        cell: 0.015,
        size: vec2(3.35, 3.45),
        off: vec2(r.range(-0.08, 0.08), 0.05 + r.range(-0.05, 0.08)),
        top: pose.head + Vec3::Y * 0.24,
        yaw: r.range(-0.5, 0.5),
        face: facing(&pose),
        cling: 20.0,
        grain: 0.0225,
        fall: 1.6,
        seed: 700 + variant,
    }
    .run();
    let mut m = tailor(&c, Finish { m: M::Sheet, cell: 0.021, hem: [true; 4], creases: 1.0, seed: 60 + variant }, relief(&solid, &pose));
    m.add(&pose.feet(0.6), Affine3A::IDENTITY);
    m
}

/// Name -> builder, for the preview tool.
pub const LIST: &[(&str, fn() -> Mesh)] = &[
    ("sheeted_sitting0", || sheeted_sitting(0)),
    ("sheeted_sitting1", || sheeted_sitting(1)),
    ("sheeted_sitting2", || sheeted_sitting(2)),
    ("sheeted_sitting3", || sheeted_sitting(3)),
    ("sheeted_sitting4", || sheeted_sitting(4)),
    ("sheeted_sitting5", || sheeted_sitting(5)),
    ("sheeted_standing0", || sheeted_standing(0)),
    ("sheeted_standing1", || sheeted_standing(1)),
    ("sheeted_standing2", || sheeted_standing(2)),
    ("sheeted_standing3", || sheeted_standing(3)),
];

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn timing() {
        let only = std::env::var("ONLY").unwrap_or_default();
        for (n, f) in LIST.iter().filter(|x| x.0.contains(&only)) {
            let t = std::time::Instant::now();
            let m = f();
            println!("{n}: {:.2?}, {} tris, {:?}", t.elapsed(), m.t.len(), m.bounds());
        }
    }
}
// ---- stand-ins until the figure stream delivers the real ones ----
fn stand_in(lo: Vec3, hi: Vec3, m: M) -> Mesh {
    let mut o = Mesh::new();
    o.bevel_box(lo, hi, 0.12, m);
    o
}
/// Body on its back under a sheet; bed origin, head at -Z, mattress top 0.58.
pub fn sheeted_lying() -> Mesh {
    stand_in(vec3(-0.3, 0.58, -0.85), vec3(0.3, 0.85, 0.85), M::Sheet)
}
/// The same bed, sheet flat and empty.
pub fn sheet_flat() -> Mesh {
    stand_in(vec3(-0.45, 0.58, -0.95), vec3(0.45, 0.62, 0.95), M::Sheet)
}
/// Like `sheeted_lying`, for beds fixed to a ceiling (cloth sags away from the body once flipped).
pub fn sheeted_hanging() -> Mesh {
    sheeted_lying()
}
/// The presence, 2.35 m, front +Z.
pub fn tall_figure(_variant: u32) -> Mesh {
    stand_in(vec3(-0.25, 0.0, -0.18), vec3(0.25, 2.35, 0.18), M::ClothDark)
}
/// The player, facing -Z.
pub fn explorer() -> Mesh {
    stand_in(vec3(-0.25, 0.0, -0.18), vec3(0.25, 1.78, 0.18), M::ClothDark)
}
/// Sheet hung from its top edge, hem near y = 0, in the plane z = 0.
pub fn hanging_sheet(w: f32, h: f32, _seed: u32) -> Mesh {
    stand_in(vec3(-w * 0.5, 0.05, -0.02), vec3(w * 0.5, h, 0.02), M::Sheet)
}
/// Sheet over a camera at the origin looking up; k = 0..1 drawn.
pub fn sheet_over_lens(k: f32) -> Mesh {
    let mut o = Mesh::new();
    o.quad(vec3(-0.8, 0.25, -1.4 + 2.8 * k), vec3(1.6, 0.0, 0.0), vec3(0.0, 0.0, -2.4), 0.05, M::CleanSheet);
    o
}
