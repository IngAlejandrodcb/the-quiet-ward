//! Human shapes under old bed sheets. Bodies are signed-distance solids, sheets are a small deterministic
//! cloth solver (XPBD, one iteration per substep) dropped over them and then skinned with a cubic B-spline.
use crate::geom::*;
use crate::noise::*;
use crate::*;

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
    /// Distance kept between layers, in cells.
    thick: f32,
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
        World { body: None, floor: 0.004, g: Vec3A::new(0.0, -9.81, 0.0), mu: 0.45, bend: 4e-5, cling: (0.0, 0.2), face: None, lift: 0.0, thick: 0.95 }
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
        let (lo, hi) = self.p.iter().fold((Vec3A::MAX, Vec3A::MIN), |(a, b), &p| (a.min(p), b.max(p)));
        // a sheet that has flown apart must not eat the memory
        let side = r.max((hi - lo).max_element() / 200.0);
        let lo = lo - 1.5 * side;
        let n = ((hi - lo) / side).as_uvec3().to_array().map(|k| k as usize + 3);
        let cell = |p: Vec3A| {
            let c = ((p - lo) / side).as_uvec3().to_array().map(|k| k as usize);
            (c[2] * n[1] + c[1]) * n[0] + c[0]
        };
        let mut start = vec![0u32; n[0] * n[1] * n[2] + 1];
        let ids: Vec<usize> = self.p.iter().map(|&p| cell(p)).collect();
        ids.iter().for_each(|&k| start[k + 1] += 1);
        (1..start.len()).for_each(|k| start[k] += start[k - 1]);
        let mut fill = start.clone();
        let mut sorted = vec![(Vec3A::ZERO, 0u32); self.p.len()];
        for (i, &k) in ids.iter().enumerate() {
            sorted[fill[k] as usize] = (self.p[i], i as u32);
            fill[k] += 1;
        }
        let nu = self.nu as i32;
        let mut out = vec![];
        for (i, &p) in self.p.iter().enumerate() {
            for d in 0..9 {
                let k = ids[i] + (d / 3) * n[0] * n[1] + (d % 3) * n[0] - n[0] * n[1] - n[0];
                for &(q, j) in &sorted[start[k - 1] as usize..start[k + 2] as usize] {
                    if j as usize <= i || q.distance_squared(p) > r * r {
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
        out
    }
    /// Advance `secs` in steps of `dt`. `damp` is the velocity loss per second at the start and the end;
    /// `hook` runs after every step with the progress 0..1.
    fn run(&mut self, secs: f32, dt: f32, e: &World, damp: (f32, f32), mut hook: impl FnMut(&mut Cloth, f32)) {
        let (nu, nv) = (self.nu, self.nv);
        let h = self.sv;
        let soft = |k: f32| RHO * h * h / (k * dt * dt);
        let (pull, push, shear, bend) = (soft(6000.0), soft(400.0), soft(22.0), RHO * h.powi(4) / (e.bend * dt * dt));
        let thick = e.thick * h;
        let steps = (secs / dt) as usize;
        let (mut pairs, mut nrm) = (vec![], vec![]);
        let lift = Vec3A::Y * e.lift;
        let mut clear = vec![false; nu * nv];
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
                // particles well clear of the body look for it only now and then
                let beat = if clear[k] { 4.0 } else { 1.0 };
                if e.cling.0 > 0.0 && (!clear[k] || (k + s) % 4 == 0) {
                    let near = e.body.and_then(|f| f.get(self.p[k] - lift));
                    clear[k] = near.is_none_or(|n| n.0 > 0.05);
                    if let Some((d, g)) = near {
                        let mut a = e.cling.0 * (1.0 - d / e.cling.1).clamp(0.0, 1.0);
                        if let Some(f) = e.face {
                            let near = (3.0 - 3.0 * self.p[k].distance(f.c) / f.r).clamp(0.0, 1.0);
                            a += f.cling * near;
                            v += f.wind * (near * beat * dt);
                        }
                        v -= g * (a * beat * dt);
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
                if let Some((d, g)) = e.body.filter(|_| !clear[k]).and_then(|f| f.get(p - lift)) {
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
        for step in if rev { &[24, 8][..] } else { &[] } {
            let step = *step;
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
                let i1 = if i + 1 == nu { 0 } else { i + 1 };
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
                    straighten(p, w, r + i, r + i1, r + if i + 2 < nu { i + 2 } else { i + 2 - nu }, bend);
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
                let to = if d < 0.0 { 0.0 } else { d * lerp(0.15, 1.0, smoothstep(0.0, 0.055, d)) };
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
            // the small rumple of cotton that has been washed too often
            let q = vec2(us[i], vs[j]) + 0.05 * vec2(vnoise2(vec2(vs[j], us[i]) * 9.0, 0, f.seed), vnoise2(vec2(us[i], vs[j]) * 9.0, 0, f.seed + 1));
            let patch = smoothstep(0.35, 0.75, vnoise2(q * 2.6, 0, f.seed + 2));
            h += f.creases * (0.0032 * patch * (ridge2(q * 5.0, 0, 2, f.seed + 4) - 0.4) + 0.0016 * (vnoise2(q * 16.0, 0, f.seed + 5) - 0.5));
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
            // split along the fold: the diagonal whose ends face the same way
            let d = |a: u32, b: u32| n[a as usize].dot(n[b as usize]);
            if d(k, k + s + 1) > d(k + 1, k + s) {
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
        let mut s = self.trunk();
        (0..2).for_each(|k| self.arm(&mut s, k));
        head(&mut s, self.head, self.qh);
        s
    }
    /// Torso, shoulders and legs.
    fn trunk(&self) -> Solid {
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
            s.limb(hip, self.knee[k], 0.080 * g, 0.058 * g, 0.04);
            s.limb(self.knee[k], self.ankle[k], 0.060 * g, 0.052 * g, 0.02);
            s.limb(self.ankle[k] - self.toe[k] * 0.03, self.ankle[k] + self.toe[k] * 0.17 - Vec3::Y * 0.035, 0.048, 0.044, 0.02);
        }
        s
    }
    fn arm(&self, s: &mut Solid, k: usize) {
        let g = self.girth;
        s.limb(self.shoulder[k], self.elbow[k], 0.050 * g, 0.038 * g, 0.02);
        s.limb(self.elbow[k], self.hand[k], 0.039 * g, 0.027 * g, 0.015);
        let d = (self.hand[k] - self.elbow[k]).normalize_or(Vec3::NEG_Y);
        s.limb(self.hand[k], self.hand[k] + d * 0.10, 0.030, 0.017, 0.02);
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
        // no gap between the sitter and the back of the chair, or the cloth would tuck itself into it
        let b = self.pose();
        s.slab(b.pelvis.lerp(b.chest, 0.42) + b.qc * vec3(0.0, 0.0, -0.105), b.qc, vec3(0.165, 0.20, 0.055), 0.05, 0.07);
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
    [0.0145, 0.023, 0.045][lod.min(2) as usize]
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
        let face = |cling: f32| self.face.map(|f| Face { c: f.0.into(), r: 0.21, cling, wind: (f.1 * -10.0).into() });
        e = World { body: Some(&body), bend: 2.5e-4, cling: (self.cling, 0.2), face: face(70.0), mu: 0.7, ..World::default() };
        c.run(0.8, 1.0 / 420.0, &e, (1.0, 3.0), |_, _| ());
        c.iron();
        c = c.refined(2);
        weigh(&mut c);
        e = World { bend: 1.2e-4, cling: (4.0, 0.2), face: face(40.0), ..e };
        c.run(0.65, 1.0 / 640.0, &e, (2.0, 14.0), |_, _| ());
        c.iron();
        c
    }
}
/// Neck and facing of a pose, for `Drop::face`.
fn facing(p: &Pose) -> Option<(Vec3, Vec3)> {
    Some((p.head + p.qh * vec3(0.0, -0.03, 0.10), p.qh * Vec3::Z))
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
        cling: 10.0,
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
        cling: 8.0,
        grain: 0.0225,
        fall: 1.6,
        seed: 700 + variant,
    }
    .run();
    let mut m = tailor(&c, Finish { m: M::Sheet, cell: 0.021, hem: [true; 4], creases: 1.0, seed: 60 + variant }, relief(&solid, &pose));
    m.add(&pose.feet(0.6), Affine3A::IDENTITY);
    m
}

// ------------------------------------------------------------------------------------------------ beds

/// Mattress top of the ward beds.
const BED: f32 = 0.58;

/// A body on its back on a ward bed, head at -Z. The feet fall outwards.
fn supine() -> Pose {
    let y = BED + 0.105;
    let pelvis = vec3(0.01, y, 0.02);
    let neck = vec3(-0.005, y + 0.005, -0.55);
    let qp = turn(-90.0, 0.0, 0.0);
    let qh = turn(-78.0, 9.0, 0.0);
    let shoulder = [vec3(-0.18, y - 0.01, -0.47), vec3(0.18, y - 0.01, -0.47)];
    let hand = [vec3(-0.27, BED + 0.045, 0.06), vec3(0.10, BED + 0.235, -0.13)];
    Pose {
        pelvis,
        chest: vec3(0.0, y + 0.015, -0.31),
        neck,
        head: vec3(-0.01, y + 0.055, -0.715),
        qp,
        qc: qp,
        qh,
        shoulder,
        elbow: [vec3(-0.27, BED + 0.05, -0.19), vec3(0.27, BED + 0.07, -0.21)],
        hand,
        knee: [vec3(-0.11, BED + 0.085, 0.43), vec3(0.10, BED + 0.10, 0.43)],
        ankle: [vec3(-0.10, BED + 0.06, 0.80), vec3(0.09, BED + 0.06, 0.80)],
        toe: [vec3(-0.42, 0.98, 0.16), vec3(0.34, 1.02, 0.18)],
        girth: 0.98,
    }
}
/// Mattress, and walls where the iron ends of the bed stop the sheet.
fn mattress() -> Solid {
    let mut s = Solid::default();
    s.slab(vec3(0.0, BED - 0.105, 0.0), Quat::IDENTITY, vec3(0.438, 0.105, 0.95), 0.035, 0.0);
    for z in [-1.0, 1.0] {
        s.slab(vec3(0.0, BED + 0.1, z * 1.055), Quat::IDENTITY, vec3(0.75, 0.55, 0.1), 0.02, 0.0);
    }
    s
}
/// Mattress, thin pillow and the body on them.
fn bed_with(p: &Pose) -> Solid {
    let mut s = mattress();
    s.slab(vec3(0.0, BED + 0.02, -0.74), Quat::IDENTITY, vec3(0.31, 0.045, 0.19), 0.044, 0.05);
    s.0.extend(p.solid().0);
    s
}
/// The sheet falling over the bed, as the lying figure wears it.
fn bed_sheet(solid: &Solid, p: &Pose, seed: u32) -> Cloth {
    Drop {
        body: solid,
        before: solid,
        cell: 0.015,
        size: vec2(1.90, 2.16),
        off: vec2(0.02, -0.02),
        top: vec3(0.0, BED + 0.30, 0.0),
        yaw: 0.025,
        face: facing(p),
        cling: 6.0,
        grain: 0.0175,
        fall: 1.0,
        seed,
    }
    .run()
}

/// A body on its back under a sheet. Bed convention: head at -Z, mattress top at 0.58, the bed itself is not included.
pub fn sheeted_lying() -> Mesh {
    let p = supine();
    let solid = bed_with(&p);
    let c = bed_sheet(&solid, &p, 501);
    tailor(&c, Finish { m: M::Sheet, cell: 0.0165, hem: [true; 4], creases: 0.8, seed: 81 }, relief(&solid, &p))
}

/// The same bed a moment later: nobody in it. The sheet has sunk into the hollow the body left.
pub fn sheet_flat() -> Mesh {
    let p = supine();
    let mut c = bed_sheet(&bed_with(&p), &p, 501);
    let mut s = mattress();
    // the dent: the body pressed a little into the mattress
    let sink = Vec3::Y * -0.068;
    s.1 = p.solid().0.iter().map(|(x, _)| match *x {
        Shape::Limb { a, b, ra, rb } => Shape::Limb { a: vec3(a.x, a.y.min(BED + 0.12), a.z) + sink, b: vec3(b.x, b.y.min(BED + 0.12), b.z) + sink, ra, rb },
        Shape::Egg { c, q, r } => Shape::Egg { c: c + sink, q, r },
        Shape::Slab { c, q, h, r } => Shape::Slab { c: c + sink, q, h, r },
    }).collect();
    let f = Field::bake(&s, 0.013);
    let e = World { body: Some(&f), bend: 0.9e-4, cling: (3.0, 0.2), mu: 0.55, thick: 0.6, ..World::default() };
    c.run(0.9, 1.0 / 560.0, &e, (0.6, 10.0), |_, _| ());
    c.iron();
    tailor(&c, Finish { m: M::Sheet, cell: 0.0165, hem: [true; 4], creases: 1.0, seed: 82 }, None)
}

/// The ceiling bed: the set turns this prop upside down, so down is +Y here. The sheet is tucked under the
/// mattress along both sides and hangs off it with the weight of the body in it; one corner has come loose.
pub fn sheeted_hanging() -> Mesh {
    let mut p = supine();
    // the body has dropped off the mattress into the sheet
    let drop = Vec3::Y * 0.10;
    for v in [&mut p.pelvis, &mut p.chest, &mut p.neck, &mut p.head] {
        *v += drop;
    }
    for a in [&mut p.shoulder, &mut p.elbow, &mut p.hand, &mut p.knee, &mut p.ankle] {
        a.iter_mut().for_each(|v| *v += drop);
    }
    p.hand[0].y += 0.12;
    p.elbow[0].y += 0.05;
    let mut solid = mattress();
    solid.0.truncate(1);
    solid.0.extend(p.solid().0);
    let body = Field::bake(&solid, 0.015);
    let (w, l) = (1.62f32, 2.2f32);
    let (nu, nv) = (47, 63);
    let place = |q: Vec2| {
        // tucked edges sit under the sides of the mattress; the slack arches between them
        let t = q.x / w * 2.0;
        let x = 0.445 * (t * 1.3).clamp(-1.0, 1.0);
        let side = ((t.abs() - 0.77) / 0.23).clamp(0.0, 1.0);
        let n = fbm2(q * 3.1 + 4.4, 0, 3, 77) - 0.5;
        vec3(x + side * 0.012 * t.signum(), BED + 0.42 * (1.0 - t * t).max(0.0) - 0.16 * side + 0.05 * n, q.y / l * 2.0 * 0.955)
    };
    let mut c = Cloth::sheet(w, l, nu, nv, place);
    let pin = |c: &mut Cloth, every: f32| {
        for k in 0..c.p.len() {
            let (i, j) = (k % c.nu, k / c.nu);
            let z = j as f32 / (c.nv - 1) as f32;
            let loose = i == c.nu - 1 && z > 0.70;
            let tuck = (i == 0 || i == c.nu - 1) && ((z * l / every).fract() < 0.55);
            let end = (j == 0 || j == c.nv - 1 && i < c.nu * 2 / 3) && ((i as f32 / c.nu as f32 * w / every).fract() < 0.4);
            c.w[k] = if (tuck || end) && !loose { 0.0 } else { 1.0 };
        }
    };
    pin(&mut c, 0.24);
    let up = Vec3A::new(0.0, 9.81, 0.0);
    let mut e = World { body: Some(&body), g: up, floor: -9.0, bend: 2.5e-4, ..World::default() };
    c.run(1.6, 1.0 / 420.0, &e, (0.4, 3.0), |_, _| ());
    c.iron();
    c = c.refined(2);
    pin(&mut c, 0.24);
    e.bend = 1.1e-4;
    c.run(0.7, 1.0 / 600.0, &e, (2.0, 14.0), |_, _| ());
    c.iron();
    tailor(&c, Finish { m: M::Sheet, cell: 0.017, hem: [true; 4], creases: 0.8, seed: 83 }, None)
}

// ------------------------------------------------------------------------------------------ the presence

/// Long-fingered hand from the wrist `w` along `d`, back of the hand towards `up`; `curl` bends the fingers.
fn hand(w: Vec3, d: Vec3, up: Vec3, curl: f32, size: f32, thumb: f32) -> Mesh {
    let side = d.cross(up).normalize_or(Vec3::X);
    let up = side.cross(d);
    let mut s = Solid::default();
    let at = |x: f32, y: f32, z: f32| w + (side * x + up * y + d * z) * size;
    s.limb(at(0.0, 0.0, -0.05), at(0.0, 0.0, 0.03), 0.021 * size, 0.024 * size, 0.0);
    for (k, x) in [-0.027f32, -0.009, 0.010, 0.027].into_iter().enumerate() {
        let len = [0.92, 1.0, 0.95, 0.78][k];
        let c = curl * (0.8 + 0.25 * k as f32);
        s.limb(at(x * 0.55, 0.0, 0.0), at(x, 0.004, 0.092), 0.013 * size, 0.0115 * size, 0.012 * size);
        let (mut q, mut a) = (at(x, 0.004, 0.092), 0.35 * c);
        for (l, r) in [(0.050, 0.0098), (0.036, 0.0086), (0.029, 0.0072)] {
            let n = q + (d * a.cos() - up * a.sin() + side * x * 2.2) * (l * len * size);
            s.limb(q, n, r * size, r * 0.9 * size, 0.004 * size);
            (q, a) = (n, a + 0.75 * c);
        }
    }
    let t = thumb;
    s.limb(at(0.012 * t, -0.004, 0.0), at(0.038 * t, -0.014, 0.05), 0.014 * size, 0.0115 * size, 0.012 * size);
    s.limb(at(0.038 * t, -0.014, 0.05), at(0.052 * t, -0.022, 0.092), 0.0105 * size, 0.0088 * size, 0.004 * size);
    s.limb(at(0.052 * t, -0.022, 0.092), at(0.057 * t, -0.031, 0.122), 0.0088 * size, 0.007 * size, 0.004 * size);
    s.mesh(0.0052, M::Sheet, |p| 0.0012 * (vnoise3(p * 110.0, 3) - 0.5))
}

/// Sleeve from the shoulder to just past the wrist, wide at the cuff.
fn sleeve(p: &Pose, k: usize, seed: u32) -> Mesh {
    let mut arm = Solid::default();
    p.arm(&mut arm, k);
    let f = Field::bake(&arm, 0.012);
    let d = (p.hand[k] - p.elbow[k]).normalize_or(Vec3::NEG_Y);
    let top = p.shoulder[k].lerp(p.neck, 0.16) + Vec3::Y * 0.012;
    let axis = curve(&[top, p.shoulder[k].lerp(p.elbow[k], 0.5), p.elbow[k], p.hand[k] + d * 0.035], 12);
    let len: f32 = axis.windows(2).map(|w| w[0].distance(w[1])).sum();
    let (nu, nv) = (26usize, ((len / 0.021) as usize).max(12));
    let (mut pts, mut su) = (Vec::with_capacity(nu * nv), vec![]);
    for j in 0..nv {
        let t = j as f32 / (nv - 1) as f32;
        let x = t * (axis.len() - 1) as f32;
        let i = (x as usize).min(axis.len() - 2);
        let c = axis[i].lerp(axis[i + 1], x - i as f32);
        let dir = (axis[i + 1] - axis[i]).normalize_or(Vec3::NEG_Y);
        let r = lerp(0.066, 0.083, t);
        let a = (Vec3::X - dir * dir.x).normalize_or(Vec3::Z);
        let b = dir.cross(a);
        su.push(std::f32::consts::TAU * r * 1.12 / nu as f32);
        pts.extend((0..nu).map(|i| {
            let q = i as f32 / nu as f32 * std::f32::consts::TAU;
            let n = 1.0 + 0.16 * (vnoise2(vec2(q * 1.6, t * 9.0), 0, seed) - 0.5);
            Vec3A::from(c + (a * q.cos() + b * q.sin()) * r * n)
        }));
    }
    // a little too long, so that it rucks above the wrist
    let mut c = Cloth::from_points(pts, nu, nv, true, su, len * 1.07 / (nv - 1) as f32);
    c.w[..nu].fill(0.0);
    let e = World { body: Some(&f), bend: 2.4e-4, mu: 0.6, thick: 0.6, floor: 0.01, ..World::default() };
    c.run(1.1, 1.0 / 480.0, &e, (0.6, 10.0), |_, _| ());
    c.iron();
    tailor(&c, Finish { m: M::ClothDark, cell: 0.0135, hem: [false, false, false, true], creases: 0.0, seed }, None)
}

/// Floor-length coat hanging from the neck: a tube of cloth flared towards the hem.
fn gown(p: &Pose, seed: u32) -> Mesh {
    let f = Field::bake(&p.trunk(), 0.016);
    let half = p.shoulder[1].distance(p.shoulder[0]) * 0.5 + 0.035;
    let drop = p.neck.y - 0.02;
    let (nu, nv) = (64usize, 60usize);
    // distance down the cloth: 0.24 m across the yoke, then straight to the floor and a little more
    let yoke = 0.24;
    let len = yoke + drop - 0.10 + 0.07;
    let sv = len / (nv - 1) as f32;
    let mut pts = Vec::with_capacity(nu * nv);
    let mut su = vec![];
    for j in 0..nv {
        let s = j as f32 * sv;
        let y = smoothstep(0.0, yoke, s);
        let down = ((s - yoke) / (len - yoke)).max(0.0);
        let (a, b) = (lerp(0.072, half, y) + 0.20 * down, lerp(0.072, 0.135, y) + 0.22 * down);
        let round = std::f32::consts::PI * (3.0 * (a + b) - ((3.0 * a + b) * (a + 3.0 * b)).sqrt());
        su.push(round * lerp(1.0, 1.22, smoothstep(0.0, 0.5, down)) / nu as f32);
        let mid = p.neck.lerp(vec3(0.0, 0.0, 0.01), (s / len).powf(0.8));
        let h = (p.neck.y - 0.02 - 0.11 * y - (s - yoke).max(0.0)).max(0.02);
        pts.extend((0..nu).map(|i| {
            let q = i as f32 / nu as f32 * std::f32::consts::TAU;
            let n = 1.0 + down * (0.16 * (q * 9.0 + 2.0 * vnoise2(vec2(q, 0.3), 0, seed)).sin() + 0.2 * (vnoise2(vec2(q * 2.3, s * 2.0), 0, seed + 1) - 0.5));
            Vec3A::new(mid.x + a * n * q.cos(), h, mid.z + b * n * q.sin())
        }));
    }
    let mut c = Cloth::from_points(pts, nu, nv, true, su, sv);
    let hang = |c: &mut Cloth| {
        for j in 0..c.nv {
            let w = if j == 0 { 0.0 } else { lerp(0.15, 1.0, j as f32 / c.nv as f32) };
            c.w[j * c.nu..(j + 1) * c.nu].fill(w);
        }
    };
    hang(&mut c);
    let mut e = World { body: Some(&f), bend: 4e-4, mu: 0.4, ..World::default() };
    c.run(1.7, 1.0 / 400.0, &e, (0.5, 4.0), |_, _| ());
    c.iron();
    c = c.refined(2);
    hang(&mut c);
    e.bend = 2.2e-4;
    c.run(0.55, 1.0 / 600.0, &e, (2.0, 14.0), |_, _| ());
    c.iron();
    tailor(&c, Finish { m: M::ClothDark, cell: 0.019, hem: [false, false, false, true], creases: 0.0, seed }, None)
}

/// Pale sheet over the head, tied round the neck with cord, its corners lying on the shoulders.
fn hood(p: &Pose, seed: u32) -> Mesh {
    let mut solid = p.solid();
    // room for the coat that is already there
    solid.limb(p.shoulder[0], p.shoulder[1], 0.062, 0.062, 0.05);
    let f = Field::bake(&solid, 0.0125);
    let axis = (p.head - p.neck).normalize_or(Vec3::Y);
    let knot = p.neck + axis * 0.045;
    let mut r = Rng::new(seed);
    let (size, yaw) = (1.34f32, r.range(0.5, 0.95));
    let q = Quat::from_rotation_y(yaw);
    let top = p.head + Vec3::Y * 0.125;
    let mut c = Cloth::sheet(size, size, 40, 40, |o| {
        let n = fbm2(o * 3.0 + 2.2, 0, 3, seed) - 0.5;
        top + q * vec3(o.x + 0.03, 0.05 + 0.06 * n, o.y - 0.02)
    });
    let (kn, ax) = (Vec3A::from(knot), Vec3A::from(axis));
    // the cord tightens: anything that crosses the plane of the knot is drawn in to the neck
    let tie = move |c: &mut Cloth, reach: f32| {
        for k in 0..c.p.len() {
            let d = c.p[k] - kn;
            let h = d.dot(ax);
            let flat = d - ax * h;
            let l = flat.length();
            let max = reach + (h.abs() * 1.1).powf(1.3);
            if h.abs() < 0.10 && l > max {
                c.p[k] -= flat * ((l - max) / l * 0.35);
            }
        }
    };
    let mut e = World { body: Some(&f), bend: 2.2e-4, mu: 0.5, thick: 0.7, ..World::default() };
    c.run(0.8, 1.0 / 420.0, &e, (0.4, 2.0), |_, _| ());
    let face = |cling: f32| facing(p).map(|f| Face { c: f.0.into(), r: 0.21, cling, wind: (f.1 * -10.0).into() });
    e = World { cling: (6.0, 0.15), face: face(50.0), thick: 0.45, ..e };
    c.run(0.9, 1.0 / 420.0, &e, (1.0, 4.0), |c, t| tie(c, lerp(0.26, 0.080, smoothstep(0.0, 0.6, t))));
    c.iron();
    c = c.refined(2);
    e = World { bend: 1.1e-4, face: face(30.0), ..e };
    c.run(0.6, 1.0 / 640.0, &e, (2.0, 14.0), |c, _| tie(c, 0.078));
    c.iron();
    let mut m = tailor(&c, Finish { m: M::Sheet, cell: 0.0115, hem: [true; 4], creases: 1.0, seed }, relief(&solid, p));
    // three turns of cord laid on what is really there, a knot, two tails
    let (sx, sz) = { let s = axis.any_orthonormal_vector(); (s, axis.cross(s)) };
    let mut turns = vec![];
    for i in 0..=108 {
        let a = i as f32 / 36.0 * std::f32::consts::TAU;
        let dir = sx * a.cos() + sz * a.sin();
        let y = 0.006 * (i as f32 / 36.0 - 1.5) + 0.003 * (a * 2.0).sin();
        let out = c.p.iter().fold(0.075f32, |m, q| {
            let d = Vec3::from(*q) - knot;
            let h = d.dot(axis);
            let o = d.dot(dir);
            if (h - y).abs() < 0.014 && (d - axis * h - dir * o).length() < 0.018 { m.max(o) } else { m }
        });
        turns.push(knot + axis * y + dir * (out.min(0.105) + 0.003));
    }
    for _ in 0..2 {
        let o = turns.clone();
        (1..o.len() - 1).for_each(|i| turns[i] = (o[i - 1] + o[i] * 2.0 + o[i + 1]) * 0.25);
    }
    m.tube(&turns, 0.0032, 6, M::Mattress);
    let front = (p.qh * Vec3::Z - axis * axis.dot(p.qh * Vec3::Z)).normalize_or(Vec3::Z);
    let k = turns.iter().copied().max_by(|a, b| (*a - knot).dot(front).total_cmp(&(*b - knot).dot(front))).unwrap_or(knot);
    m.sphere(k + front * 0.004, 0.009, 10, M::Mattress);
    for s in [-1.0f32, 1.0] {
        let side = axis.cross(front) * s;
        let l = r.range(0.13, 0.22);
        let t = curve(&[k + front * 0.006, k + front * 0.016 + side * 0.014 - Vec3::Y * 0.02, k + front * 0.018 + side * 0.022 - Vec3::Y * l * 0.55, k + front * 0.022 + side * 0.018 - Vec3::Y * l], 6);
        m.tube(&t, 0.0028, 6, M::Mattress);
    }
    m
}

/// The presence: 2.35 m, thin, arms too long, dark floor-length coat, pale sheet tied over the head. Faces +Z.
/// 0 waiting, head tilted; 1 one arm reaching towards +Z; 2 stooped, head hanging.
pub fn tall_figure(variant: u32) -> Mesh {
    let (head, sway, hands) = match variant % 3 {
        0 => ([9.0, 0.0, 19.0], 0.015, [vec3(-0.30, 0.79, 0.06), vec3(0.31, 0.76, 0.04)]),
        1 => ([6.0, -4.0, -14.0], -0.01, [vec3(-0.13, 1.72, 0.93), vec3(0.30, 0.78, 0.0)]),
        _ => ([38.0, 6.0, 9.0], 0.02, [vec3(-0.27, 0.72, 0.22), vec3(0.29, 0.74, 0.20)]),
    };
    let mut p = standing(2.33, head, sway, hands, 1.18, 0.80);
    if variant % 3 == 2 {
        // stoop: neck and shoulders come forward over the feet
        let lean = |v: Vec3| v + vec3(0.0, -0.05, 0.17) * smoothstep(1.2, 2.0, v.y);
        for v in [&mut p.chest, &mut p.neck, &mut p.head] {
            *v = lean(*v);
        }
        p.shoulder = p.shoulder.map(lean);
        p.head += vec3(0.0, -0.03, 0.05);
    }
    let seed = 1200 + 10 * variant;
    let mut m = gown(&p, seed);
    for k in 0..2 {
        m.add(&sleeve(&p, k, seed + 1 + k as u32), Affine3A::IDENTITY);
        let d = (p.hand[k] - p.elbow[k]).normalize_or(Vec3::NEG_Y);
        let reach = variant % 3 == 1 && k == 0;
        let up = if reach { Vec3::Y } else { vec3(if k == 0 { -1.0 } else { 1.0 }, 0.0, 0.25) };
        let d = if reach { (d + Vec3::Y * 0.12).normalize() } else { (d + Vec3::NEG_Y * 0.7).normalize() };
        let thumb = if k == 0 { -1.0 } else { 1.0 };
        m.add(&hand(p.hand[k] + d * 0.02, d, up, if reach { 0.32 } else { 0.42 }, 1.28, thumb), Affine3A::IDENTITY);
    }
    m.add(&hood(&p, seed + 5), Affine3A::IDENTITY);
    m
}

// ------------------------------------------------------------------------------------------ the explorer

/// Lens of the torch in the explorer's hand (it shines along -Z, a little down).
pub const EXPLORER_LAMP: Vec3 = vec3(0.235, 1.085, -0.60);

/// The player as the television sees them: 1.78 m, hooded rain jacket, pack, boots, mid-step, facing -Z.
pub fn explorer() -> Mesh {
    // built facing +Z and turned at the end; the right hand is at -X here
    let lamp = vec3(-EXPLORER_LAMP.x, EXPLORER_LAMP.y, -EXPLORER_LAMP.z);
    let grip = lamp - vec3(0.0, -0.022, 0.155);
    let mut p = standing(1.74, [6.0, 0.0, 0.0], 0.0, [grip - vec3(0.0, 0.0, 0.07), vec3(0.29, 0.83, -0.05)], 1.0, 1.04);
    p.knee = [vec3(-0.10, 0.50, 0.14), vec3(0.11, 0.49, -0.01)];
    p.ankle = [vec3(-0.10, 0.095, 0.27), vec3(0.11, 0.16, -0.31)];
    p.toe = [vec3(-0.1, 0.05, 1.0), vec3(0.12, -0.62, 0.8)];
    p.qc = turn(8.0, 0.0, 0.0);
    let mut m = Mesh::new();
    let folds = |p: Vec3, f: Vec3, a: f32| a * (ridge(p * f) - 0.45);

    // jacket: boxy body, skirt below the waist, sleeves, hood up
    let mut j = Solid::default();
    let (n, c) = (p.neck, p.chest);
    j.egg(c + vec3(0.0, 0.03, 0.0), p.qc, vec3(0.215, 0.25, 0.155), 0.0);
    j.limb(p.shoulder[0] + vec3(0.02, -0.01, 0.0), p.shoulder[1] + vec3(-0.02, -0.01, 0.0), 0.076, 0.076, 0.07);
    j.slab(vec3(0.0, 0.94, 0.0), Quat::IDENTITY, vec3(0.205, 0.20, 0.145), 0.13, 0.10);
    j.slab(vec3(0.0, 0.775, 0.005), Quat::IDENTITY, vec3(0.222, 0.06, 0.165), 0.055, 0.08);
    for k in 0..2 {
        j.limb(p.shoulder[k], p.elbow[k], 0.078, 0.066, 0.05);
        j.limb(p.elbow[k], p.hand[k], 0.067, 0.052, 0.03);
    }
    let q = p.qh;
    let h = p.head;
    j.egg(h + q * vec3(0.0, 0.015, -0.022), q, vec3(0.122, 0.148, 0.148), 0.03);
    j.egg(h + q * vec3(0.0, 0.10, -0.10), q, vec3(0.05, 0.055, 0.07), 0.07);
    j.limb(n + vec3(0.0, -0.03, -0.02), h + q * vec3(0.0, -0.06, -0.02), 0.115, 0.108, 0.05);
    j.1.push(Shape::Egg { c: h + q * vec3(0.0, -0.005, 0.12), q: q.inverse(), r: vec3(0.088, 0.115, 0.13) });
    let (e0, e1) = (p.elbow[0], p.elbow[1]);
    let jacket = j.mesh(0.0105, M::Leather, |x| {
        let bent = (-(x.distance(e0).min(x.distance(e1)) / 0.13).powi(2)).exp();
        let hem = smoothstep(0.80, 0.72, x.y) * smoothstep(0.3, 0.18, x.x.abs());
        folds(x, vec3(7.0, 5.0, 7.0), 0.022) + folds(x + 3.0, vec3(9.0, 26.0, 9.0), 0.010 + 0.016 * bent) + folds(x, vec3(16.0, 1.5, 16.0), 0.014 * hem) + folds(x, vec3(30.0, 30.0, 30.0), 0.003)
    });
    m.add(&jacket, Affine3A::IDENTITY);
    m.add(&{
        let mut s = Solid::default();
        head(&mut s, h - q * vec3(0.0, 0.0, 0.012), q);
        s.mesh(0.014, M::ClothDark, |_| 0.0)
    }, Affine3A::IDENTITY);

    // trousers, soaked and bagging at the knee and over the boots
    let mut t = Solid::default();
    t.egg(p.pelvis - vec3(0.0, 0.05, 0.0), Quat::IDENTITY, vec3(0.175, 0.13, 0.135), 0.0);
    for k in 0..2 {
        let hip = p.pelvis + vec3(if k == 0 { -0.092 } else { 0.092 }, -0.03, 0.0);
        t.limb(hip, p.knee[k], 0.098, 0.074, 0.05);
        t.limb(p.knee[k], p.ankle[k] + (p.knee[k] - p.ankle[k]) * 0.22, 0.073, 0.068, 0.03);
    }
    let (k0, k1) = (p.knee[0], p.knee[1]);
    m.add(&t.mesh(0.011, M::ClothDark, |x| {
        let bent = (-(x.distance(k0).min(x.distance(k1)) / 0.15).powi(2)).exp();
        folds(x, vec3(9.0, 6.0, 9.0), 0.012) + folds(x, vec3(10.0, 34.0, 10.0), 0.007 + 0.010 * bent + 0.012 * smoothstep(0.38, 0.2, x.y))
    }), Affine3A::IDENTITY);

    // boots: shaft, upper, toe, lugged sole
    for k in 0..2 {
        let a = p.ankle[k];
        let f = p.toe[k].normalize_or(Vec3::Z);
        let shin = (p.knee[k] - a).normalize_or(Vec3::Y);
        let up = (shin - f * shin.dot(f)).normalize_or(Vec3::Y);
        let rot = Quat::from_mat3(&Mat3::from_cols(up.cross(f), up, f));
        let at = |x: f32, y: f32, z: f32| a + rot * vec3(x, y, z);
        let mut b = Solid::default();
        b.limb(at(0.0, 0.02, -0.02), a + shin * 0.17, 0.052, 0.058, 0.0);
        b.limb(at(0.0, -0.035, -0.035), at(0.0, -0.02, 0.08), 0.046, 0.046, 0.03);
        b.limb(at(0.0, -0.042, 0.09), at(0.0, -0.048, 0.165), 0.050, 0.041, 0.02);
        b.slab(at(0.0, -0.082, 0.052), rot, vec3(0.052, 0.013, 0.150), 0.010, 0.004);
        b.1.push(Shape::Slab { c: at(0.0, -0.095, 0.035), q: rot.inverse(), h: vec3(0.08, 0.012, 0.016), r: 0.002 });
        m.add(&b.mesh(0.0095, M::Rubber, |x| folds(x, vec3(30.0, 30.0, 30.0), 0.004)), Affine3A::IDENTITY);
        for i in 0..5 {
            let (y, z) = (0.055 - 0.02 * i as f32, 0.036 + 0.012 * i as f32);
            m.tube(&[at(-0.024, y, z), at(0.0, y + 0.003, z + 0.008), at(0.024, y, z)], 0.0028, 5, M::Mattress);
        }
    }

    // pack: main bag, lid, pocket, side pouches, bedroll on straps
    let back = p.qc;
    let pc = c + back * vec3(0.0, -0.03, -0.245);
    let at = |x: f32, y: f32, z: f32| pc + back * vec3(x, y, z);
    let mut b = Solid::default();
    b.slab(at(0.0, -0.02, 0.0), back, vec3(0.155, 0.225, 0.098), 0.055, 0.0);
    b.slab(at(0.0, 0.215, -0.004), back, vec3(0.160, 0.052, 0.112), 0.045, 0.012);
    b.slab(at(0.0, -0.095, -0.105), back, vec3(0.115, 0.115, 0.042), 0.034, 0.012);
    for x in [-1.0, 1.0] {
        b.slab(at(x * 0.168, -0.12, 0.005), back, vec3(0.036, 0.098, 0.062), 0.032, 0.010);
    }
    m.add(&b.mesh(0.0100, M::Leaf, |x| folds(x, vec3(8.0, 11.0, 8.0), 0.020) + folds(x, vec3(22.0, 22.0, 22.0), 0.006)), Affine3A::IDENTITY);
    let mut roll = Solid::default();
    roll.limb(at(-0.20, -0.305, -0.005), at(0.20, -0.300, -0.005), 0.066, 0.063, 0.0);
    m.add(&roll.mesh(0.011, M::ClothDark, |x| folds(x, vec3(40.0, 12.0, 12.0), 0.008)), Affine3A::IDENTITY);
    for x in [-0.10f32, 0.10] {
        // straps over the lid, down the front and round the roll
        m.add(&strap(&curve(&[at(x, 0.10, 0.09), at(x, 0.262, 0.05), at(x, 0.262, -0.07), at(x, 0.19, -0.128), at(x, 0.05, -0.118), at(x, 0.02, -0.112)], 6), back * Vec3::X, 0.024), Affine3A::IDENTITY);
        let ring: Vec<Vec3> = (0..=20).map(|i| { let a = i as f32 / 20.0 * std::f32::consts::TAU; at(x * 1.15, -0.303 + 0.072 * a.sin(), -0.005 + 0.072 * a.cos()) }).collect();
        m.add(&strap(&ring, back * Vec3::X, 0.022), Affine3A::IDENTITY);
        m.bevel_box(Vec3::splat(-0.5) * vec3(0.030, 0.024, 0.008), Vec3::splat(0.5) * vec3(0.030, 0.024, 0.008), 0.002, M::Steel);
        let n = m.v.len();
        let start = n - 6 * 36;
        m.v[start..].iter_mut().for_each(|v| (v.p, v.n) = (at(x, 0.075, -0.124) + back * v.p, back * v.n));
        // shoulder straps
        let s = if x < 0.0 { -1.0 } else { 1.0 };
        let sh = if s < 0.0 { p.shoulder[0] } else { p.shoulder[1] };
        let over = sh.lerp(n_mid(&p), 0.42);
        m.add(&strap(&curve(&[at(s * 0.07, 0.17, 0.09), over + vec3(0.0, 0.083, -0.03), over + vec3(0.0, 0.055, 0.085), over + vec3(s * 0.03, -0.12, 0.165), over + vec3(s * 0.085, -0.26, 0.09), at(s * 0.13, -0.16, 0.08)], 8), Vec3::X, 0.045), Affine3A::IDENTITY);
    }

    // hands in gloves, and the torch
    let fwd = vec3(0.0, -0.05, 1.0).normalize();
    let body = |z: f32| lamp + fwd * z;
    let mut g = Solid::default();
    let w = p.hand[0];
    g.limb(w - vec3(0.0, 0.0, 0.03), w + vec3(0.0, 0.0, 0.05), 0.034, 0.036, 0.0);
    g.limb(body(-0.17) + vec3(0.02, -0.020, 0.0), body(-0.11) + vec3(0.02, -0.022, 0.0), 0.026, 0.024, 0.03);
    g.limb(body(-0.17) + vec3(-0.022, 0.012, 0.0), body(-0.10) + vec3(-0.012, 0.022, 0.0), 0.022, 0.015, 0.03);
    let l = p.hand[1];
    let ld = (l - p.elbow[1]).normalize_or(Vec3::NEG_Y);
    g.limb(l - ld * 0.03, l + ld * 0.075, 0.034, 0.036, 0.0);
    g.limb(l + ld * 0.075, l + ld * 0.14 + vec3(-0.02, 0.0, 0.02), 0.032, 0.021, 0.02);
    g.limb(l + ld * 0.02 + vec3(0.0, 0.0, 0.03), l + ld * 0.09 + vec3(-0.01, 0.0, 0.05), 0.016, 0.012, 0.015);
    m.add(&g.mesh(0.0075, M::ClothDark, |x| folds(x, vec3(45.0, 45.0, 45.0), 0.003)), Affine3A::IDENTITY);
    let mut tr = Mesh::new();
    tr.lathe(&[(0.0, -0.215), (0.017, -0.215), (0.019, -0.212), (0.019, -0.075), (0.021, -0.070), (0.031, -0.042), (0.033, -0.036), (0.033, -0.002), (0.031, 0.0), (0.028, 0.0), (0.027, -0.006), (0.0, -0.007)], 24, M::Bakelite);
    m.add(&tr, Affine3A::from_rotation_translation(Quat::from_rotation_arc(Vec3::Y, fwd), lamp));
    m.transformed(Affine3A::from_rotation_y(std::f32::consts::PI))
}
fn n_mid(p: &Pose) -> Vec3 {
    p.neck + p.qc * vec3(0.0, -0.075, 0.0)
}
/// Ridged 3D noise 0..1, for folds in modelled cloth.
fn ridge(p: Vec3) -> f32 {
    let v = |q: Vec3, s: u32| 1.0 - (2.0 * vnoise3(q, s) - 1.0).abs();
    0.7 * v(p, 21) + 0.3 * v(p * 2.1, 22)
}
/// Flat webbing `w` wide along a line, with a little thickness.
fn strap(line: &[Vec3], side: Vec3, w: f32) -> Mesh {
    let mut m = Mesh::new();
    let mut len = 0.0;
    for (k, &p) in line.iter().enumerate() {
        let d = line[(k + 1).min(line.len() - 1)] - line[k.saturating_sub(1)];
        let s = (side - d * (side.dot(d) / d.length_squared().max(1e-9))).normalize_or(side);
        let n = s.cross(d).normalize_or(Vec3::Y) * 0.0014;
        len += if k > 0 { p.distance(line[k - 1]) } else { 0.0 };
        for (x, y) in [(-0.5, -1.0), (0.5, -1.0), (0.5, 1.0), (-0.5, 1.0), (-0.5, -1.0)] {
            m.vert(p + s * (x * w) + n * y, Vec3::ZERO, vec2(x * w + y * 0.001, len));
        }
        if k > 0 {
            let b = m.v.len() as u32 - 10;
            for i in 0..4 {
                m.tri(b + i, b + i + 5, b + i + 6, M::Mattress);
                m.tri(b + i, b + i + 6, b + i + 1, M::Mattress);
            }
        }
    }
    m.smooth(35.0);
    m
}

// --------------------------------------------------------------------------------------- loose sheets

/// Bed curtain made of a sheet: `w` metres wide, hung from hooks at height `h`, hem just off the floor.
/// Faces +Z, centred on x. The rail is not included.
pub fn hanging_sheet(w: f32, h: f32, seed: u32) -> Mesh {
    let mut r = Rng::new(seed ^ 0x4a6);
    let full = w * r.range(1.32, 1.5);
    let len = h - 0.03;
    let nu = ((full / 0.046) as usize).clamp(12, 90) + 1;
    let nv = ((len / 0.046) as usize).clamp(12, 80) + 1;
    let hooks = ((full / 0.19).round() as usize).max(3);
    // hooks are bunched unevenly along the rail
    let mut at: Vec<f32> = vec![0.0];
    for _ in 0..hooks {
        let step = r.range(0.55, 1.45);
        at.push(at.last().copied().unwrap_or(0.0) + step);
    }
    let total = at.last().copied().unwrap_or(1.0);
    let rail = |u: f32| {
        let x = (u / full + 0.5) * hooks as f32;
        let i = (x as usize).min(hooks - 1);
        lerp(at[i], at[i + 1], x - i as f32) / total * w - w * 0.5
    };
    let mut c = Cloth::sheet(full, len, nu, nv, |p| {
        let v = p.y / len + 0.5;
        let f = ((p.x / full + 0.5) * hooks as f32).fract();
        let side = if (((p.x / full + 0.5) * hooks as f32) as u32).is_multiple_of(2) { 1.0 } else { -1.0 };
        let n = fbm2(p * 2.7 + 9.0, 0, 3, seed) - 0.5;
        vec3(rail(p.x) + 0.05 * n * v, h - v * len, side * (f * std::f32::consts::PI).sin() * 0.055 + 0.09 * n * v)
    });
    let pin = |c: &mut Cloth| {
        let nu = c.nu;
        for k in 0..c.p.len() {
            c.w[k] = lerp(0.2, 1.0, (k / nu) as f32 / c.nv as f32);
        }
        for i in 0..=hooks {
            c.w[(i * (nu - 1) + hooks / 2) / hooks] = 0.0;
        }
    };
    pin(&mut c);
    let mut e = World { bend: 2.2e-4, ..World::default() };
    c.run(1.5, 1.0 / 400.0, &e, (0.5, 4.0), |_, _| ());
    c.iron();
    c = c.refined(2);
    // the hem has shrunk in the wash and one edge hangs a little lower
    pin(&mut c);
    e.bend = 1.1e-4;
    c.run(0.5, 1.0 / 600.0, &e, (2.0, 14.0), |_, _| ());
    c.iron();
    let mut m = tailor(&c, Finish { m: M::Sheet, cell: 0.021, hem: [true; 4], creases: 1.0, seed }, None);
    // wire hooks through the hem
    for i in 0..=hooks {
        let p = Vec3::from(c.p[(i * (c.nu - 1) + hooks / 2) / hooks]);
        let pts: Vec<Vec3> = (0..=14).map(|k| { let a = k as f32 / 14.0 * 5.4 - 0.9; p + vec3(0.0, 0.006 + 0.016 * a.cos(), 0.016 * a.sin()) }).collect();
        m.tube(&pts, 0.0014, 5, M::Steel);
    }
    m
}

/// The last shot: a clean sheet being pulled over a lens at the origin that looks up. The cloth lies near y = 0.25,
/// 1.6 m wide (x), 2.4 m long; its leading edge is at z = lerp(-1.4, 1.4, k) and the rest trails towards -Z.
pub fn sheet_over_lens(k: f32) -> Mesh {
    const W: f32 = 1.6;
    const L: f32 = 2.4;
    let lead = lerp(-1.4, 1.4, k);
    let (nu, nv) = (81usize, 121usize);
    let f = |u: f32, v: f32| {
        // v is the distance behind the leading edge; two hands hold the corners and the middle lags
        let x = u / (W * 0.5);
        let lag = 0.085 * (1.0 - x * x) * (-v / 0.55).exp();
        let mut y = -0.030 * (1.0 - x * x) * (1.0 - (-v / 0.8).exp());
        // tension creases fan out from the hands
        for s in [-1.0f32, 1.0] {
            let d = vec2(W * 0.5 - s * u, v + 0.03);
            let a = d.y.atan2(d.x);
            let r = d.length();
            y += 0.011 * (a * 17.0 + 5.0 * vnoise2(vec2(a * 3.0, 0.7), 0, 5) + s).sin() * smoothstep(0.05, 0.3, r) * (-r / 0.62).exp();
        }
        // air under the cloth: slow billows that run back from the edge as it moves
        let run = v * 2.6 + k * 7.0;
        y += (0.030 * (vnoise2(vec2(u * 1.7 + 3.0, run), 0, 31) - 0.5) + 0.012 * (vnoise2(vec2(u * 4.6, run * 2.3), 0, 32) - 0.5)) * smoothstep(0.0, 0.5, v);
        y += 0.004 * (ridge2(vec2(u * 5.0 + 0.3 * v, v * 1.6 + 4.0), 0, 2, 33) - 0.4);
        // laundry creases: folded in four, and in eight
        for c in [-0.4f32, 0.0, 0.4] {
            y += 0.0022 * (-(u - c).abs() / 0.010).exp() * if c == 0.0 { 1.0 } else { -1.0 };
        }
        for c in [0.6f32, 1.2, 1.8] {
            y += 0.0022 * (-(v - c).abs() / 0.010).exp() * if c == 1.2 { -1.0 } else { 1.0 };
        }
        vec3(u, 0.25 + y, lead - v - lag)
    };
    let c = Cloth::sheet(W, L, nu, nv, |p| f(p.x, p.y + L * 0.5));
    tailor(&c, Finish { m: M::CleanSheet, cell: 0.0125, hem: [true; 4], creases: 0.0, seed: 90 }, None)
}

/// Name -> builder, for the preview tool.
pub const LIST: &[(&str, fn() -> Mesh)] = &[
    ("sheeted_sitting0", || sheeted_sitting(0)),
    ("sheeted_sitting1", || sheeted_sitting(1)),
    ("sheeted_sitting2", || sheeted_sitting(2)),
    ("sheeted_sitting3", || sheeted_sitting(3)),
    ("sheeted_sitting4", || sheeted_sitting(4)),
    ("sheeted_sitting5", || sheeted_sitting(5)),
    ("sheeted_sitting_close", || sheeted_sitting_lod(0, 0)),
    ("sheeted_sitting_far", || sheeted_sitting_lod(0, 2)),
    ("sheeted_standing0", || sheeted_standing(0)),
    ("sheeted_standing1", || sheeted_standing(1)),
    ("sheeted_standing2", || sheeted_standing(2)),
    ("sheeted_standing3", || sheeted_standing(3)),
    ("sheeted_lying", sheeted_lying),
    ("sheet_flat", sheet_flat),
    ("sheeted_hanging", sheeted_hanging),
    ("tall_figure0", || tall_figure(0)),
    ("tall_figure1", || tall_figure(1)),
    ("tall_figure2", || tall_figure(2)),
    ("explorer", explorer),
    ("hanging_sheet", || hanging_sheet(1.9, 2.1, 1)),
    ("hanging_sheet2", || hanging_sheet(1.4, 2.0, 2)),
    ("sheet_over_lens", || sheet_over_lens(0.6)),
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