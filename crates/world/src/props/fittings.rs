//! Joinery, ironmongery, services and electrical fittings: everything screwed to the building.
//! Wall-mounted things have their back on z = 0 and face +Z; ceiling things hang from y = 0.
use crate::geom::*;
use crate::noise::*;
use crate::signs::{self, Sign, cell};
use crate::*;
use std::f32::consts::{FRAC_PI_2, PI, TAU};

// Coats of paint without a built-in peeling layer: the chips here are cut as geometry, where hands,
// boots and trolleys would make them.
const GREEN: M = M::FlakeGreen;
const CREAM: M = M::FlakeCream;
const WHITE: M = M::WoodPainted;
/// Wood laid bare by a chip.
const BARE: M = M::Floorboards;
/// Milky glass, porcelain, white plastic.
const OPAL: M = M::CleanWall;

// ================================================================ toolbox

const ID: Affine3A = Affine3A::IDENTITY;

fn turn(p: Vec3, q: Quat) -> Affine3A {
    Affine3A::from_rotation_translation(q, p)
}
/// Stand something built along +Y on a surface at `p` with normal `n`.
fn on(p: Vec3, n: Vec3) -> Affine3A {
    turn(p, Quat::from_rotation_arc(Vec3::Y, n))
}
fn rx(a: f32) -> Quat {
    Quat::from_rotation_x(a)
}
fn ry(a: f32) -> Quat {
    Quat::from_rotation_y(a)
}
fn rz(a: f32) -> Quat {
    Quat::from_rotation_z(a)
}
/// 1 at the source, fading over `r` metres.
fn near(d: f32, r: f32) -> f32 {
    (-d.max(0.0) / r).exp()
}
/// How far a normal is from the nearest axis: 0 on faces, about 0.3 on rounded edges.
fn edge(n: Vec3) -> f32 {
    smoothstep(0.015, 0.22, 1.0 - n.abs().max_element())
}

/// Board with eased edges whose grain (texture v) runs along Y, or along X if `across`.
fn board(m: &mut Mesh, lo: Vec3, hi: Vec3, r: f32, across: bool, mat: M) {
    let mut b = Mesh::new();
    b.bevel_box(lo, hi, r, mat);
    let h = lo * 7.31 + hi * 3.17;
    let o = vec2((h.x + h.z * 5.0).fract(), (h.y + h.x * 3.0).fract());
    for v in &mut b.v {
        v.uv = if across { vec2(v.uv.y, v.uv.x) } else { v.uv } + o;
    }
    m.add(&b, ID);
}

/// Smooth, then drop triangles without area (they carry no usable normal).
fn finish(mut b: Mesh, angle: f32) -> Mesh {
    let flat = |t: &[u32; 3]| {
        let [p, q, r] = t.map(|i| b.v[i as usize].p);
        (q - p).cross(r - p).length_squared() < 1e-19
    };
    let keep: Vec<bool> = b.t.iter().map(|t| !flat(t)).collect();
    let mut k = keep.iter();
    b.t.retain(|_| *k.next().unwrap_or(&true));
    let mut k = keep.iter();
    b.m.retain(|_| *k.next().unwrap_or(&true));
    b.smooth(angle);
    b
}
/// Give a one-sided sheet a reverse of material `mat`, a hair behind it.
fn backed(mut m: Mesh, mat: M) -> Mesh {
    let mut b = m.clone().painted(mat);
    for v in &mut b.v {
        v.p -= v.n * 0.00025;
        v.n = -v.n;
        v.uv = vec2(v.p.x + v.p.z, v.p.y);
    }
    b.t.iter_mut().for_each(|t| t.swap(1, 2));
    m.add(&b, ID);
    m
}

/// Sweep an open profile along a path lying in a plane with normal `n`, mitred at the corners.
/// Profile points are (outwards to the left of travel, up along `n`), listed with x increasing.
fn sweep(m: &mut Mesh, path: &[Vec3], closed: bool, n: Vec3, prof: &[Vec2], mat: M) {
    let k = path.len();
    let mut b = Mesh::new();
    let segs = if closed { k } else { k - 1 };
    let dir = |i: usize| (path[(i + 1) % k] - path[i % k]).normalize_or_zero();
    let mut run = 0.0;
    for s in 0..segs {
        let (d, a, e) = (dir(s), path[s], path[(s + 1) % k]);
        let side = n.cross(d);
        // offset vector at a corner so that both neighbours meet in a mitre
        let mitre = |other: Vec3| (side + other) / (1.0 + side.dot(other)).max(0.2);
        let o0 = if s > 0 || closed { mitre(n.cross(dir((s + k - 1) % k))) } else { side };
        let o1 = if s + 1 < segs || closed { mitre(n.cross(dir((s + 1) % k))) } else { side };
        let base = b.v.len() as u32;
        let mut w = 0.0;
        for (j, p) in prof.iter().enumerate() {
            if j > 0 {
                w += p.distance(prof[j - 1]);
            }
            for (q, o) in [(a, o0), (e, o1)] {
                let v = q + o * p.x + n * p.y;
                b.vert(v, n, vec2(w, run + (v - a).dot(d)));
            }
        }
        for j in 0..prof.len() as u32 - 1 {
            let i = base + j * 2;
            b.tri(i, i + 1, i + 3, mat);
            b.tri(i, i + 3, i + 2, mat);
        }
        if !closed {
            for (end, q, o, flip) in [(s == 0, a, o0, true), (s + 1 == segs, e, o1, false)] {
                if end {
                    let c = prof.iter().copied().sum::<Vec2>() / prof.len() as f32;
                    let nn = if flip { -d } else { d };
                    let ci = b.vert(q + o * c.x + n * c.y, nn, c);
                    let r: Vec<u32> = prof.iter().map(|p| b.vert(q + o * p.x + n * p.y, nn, *p)).collect();
                    for j in 0..r.len() {
                        let (x, y) = (r[j], r[(j + 1) % r.len()]);
                        if flip { b.tri(ci, x, y, mat) } else { b.tri(ci, y, x, mat) }
                    }
                }
            }
        }
        run += a.distance(e);
    }
    m.add(&finish(b, 38.0), ID);
}
/// Corners of a rectangle in the plane z, in the order `sweep` wants for "outwards = away from the middle".
fn loop_xy(lo: Vec2, hi: Vec2, z: f32) -> [Vec3; 4] {
    [vec3(lo.x, lo.y, z), vec3(lo.x, hi.y, z), vec3(hi.x, hi.y, z), vec3(hi.x, lo.y, z)]
}
/// Points on an arc, for profiles.
fn arc(c: Vec2, r: f32, a0: f32, a1: f32, n: usize) -> impl Iterator<Item = Vec2> {
    (0..=n).map(move |i| c + Vec2::from_angle(lerp(a0, a1, i as f32 / n as f32)) * r)
}

/// Skin a stack of closed rings (each anticlockwise round the direction of travel).
fn loft(m: &mut Mesh, rings: &[Vec<Vec3>], caps: [bool; 2], angle: f32, mat: M) {
    let n = rings[0].len();
    let mut b = Mesh::new();
    let girth = |r: &Vec<Vec3>| (0..n).map(|i| r[i].distance(r[(i + 1) % n])).sum::<f32>();
    let big = rings.iter().max_by(|a, b| girth(a).total_cmp(&girth(b))).unwrap_or(&rings[0]);
    let mut around = vec![0.0; n + 1];
    for i in 0..n {
        around[i + 1] = around[i] + big[i].distance(big[(i + 1) % n]);
    }
    let mut len = 0.0;
    for (k, r) in rings.iter().enumerate() {
        if k > 0 {
            len += (0..n).map(|i| r[i].distance(rings[k - 1][i])).sum::<f32>() / n as f32;
        }
        for i in 0..=n {
            b.vert(r[i % n], Vec3::Y, vec2(around[i], len));
        }
    }
    let w = n as u32 + 1;
    for k in 0..rings.len() as u32 - 1 {
        for i in 0..n as u32 {
            let a = k * w + i;
            b.tri(a, a + 1, a + w + 1, mat);
            b.tri(a, a + w + 1, a + w, mat);
        }
    }
    for (on, r, end) in [(caps[0], &rings[0], false), (caps[1], &rings[rings.len() - 1], true)] {
        if on {
            let c = r.iter().copied().sum::<Vec3>() / n as f32;
            let ci = b.vert(c, Vec3::Y, Vec2::ZERO);
            let nn = (r[0] - c).cross(r[n / 4] - c).normalize_or(Vec3::Y);
            let (x, y) = nn.any_orthonormal_pair();
            let e: Vec<u32> = r.iter().map(|p| b.vert(*p, Vec3::Y, vec2((*p - c).dot(x), (*p - c).dot(y)))).collect();
            for i in 0..n {
                let (p, q) = (e[i], e[(i + 1) % n]);
                if end { b.tri(ci, p, q, mat) } else { b.tri(ci, q, p, mat) }
            }
        }
    }
    m.add(&finish(b, angle), ID);
}
/// Ellipse with half-axes `x`, `y`.
fn oval(c: Vec3, x: Vec3, y: Vec3, n: usize) -> Vec<Vec3> {
    (0..n).map(|i| i as f32 / n as f32 * TAU).map(|a| c + x * a.cos() + y * a.sin()).collect()
}
/// Rounded rectangle in the plane of unit vectors `x`, `y`, `k` segments per corner.
fn round_rect(c: Vec3, x: Vec3, y: Vec3, half: Vec2, r: f32, k: usize) -> Vec<Vec3> {
    let r = r.min(half.min_element() * 0.999);
    let mut o = vec![];
    for (q, (sx, sy)) in [(1.0, 1.0), (-1.0, 1.0), (-1.0, -1.0), (1.0, -1.0)].into_iter().enumerate() {
        for i in 0..=k {
            let a = (q as f32 + i as f32 / k as f32) * FRAC_PI_2;
            o.push(c + x * (sx * (half.x - r) + r * a.cos()) + y * (sy * (half.y - r) + r * a.sin()));
        }
    }
    o
}
/// Limb of varying oval section along `pts`; `r` gives (sideways, along `up`) half-widths.
fn limb(m: &mut Mesh, pts: &[Vec3], r: &[Vec2], up: Vec3, seg: usize, mat: M) {
    let n = pts.len();
    let rings: Vec<Vec<Vec3>> = (0..n)
        .map(|i| {
            let d = (pts[(i + 1).min(n - 1)] - pts[i.saturating_sub(1)]).normalize_or(Vec3::Y);
            let x = up.cross(d).normalize_or(d.any_orthonormal_vector());
            oval(pts[i], x * r[i].x, d.cross(x) * r[i].y, seg)
        })
        .collect();
    loft(m, &rings, [true, true], 50.0, mat);
}
/// Torus of major radius `r` round axis `n`.
fn ring(m: &mut Mesh, c: Vec3, n: Vec3, r: f32, wire: f32, seg: usize, mat: M) {
    let (x, y) = n.any_orthonormal_pair();
    let pts: Vec<Vec3> = (0..=seg).map(|i| i as f32 / seg as f32 * TAU).map(|a| c + (x * a.cos() + y * a.sin()) * r).collect();
    m.tube(&pts, wire, 8, mat);
}
fn spin(m: &mut Mesh, x: Affine3A, prof: &[(f32, f32)], seg: u32, mat: M) {
    let mut b = Mesh::new();
    b.lathe(prof, seg, mat);
    m.add(&b, x);
}
/// Slotted screw head of radius `r`, slot at a random angle.
fn screw(m: &mut Mesh, p: Vec3, n: Vec3, r: f32, mat: M) {
    let mut b = Mesh::new();
    b.lathe(&[(r, -r * 0.3), (r, r * 0.12), (r * 0.72, r * 0.36), (0.0, r * 0.46)], 12, mat);
    b.cuboid(vec3(-r * 0.86, r * 0.1, -r * 0.12), vec3(r * 0.86, r * 0.468, r * 0.12), M::Void);
    let a = unit(hash3((p.x * 1e4) as i32, (p.y * 1e4) as i32, (p.z * 1e4) as i32, 5)) * PI;
    m.add(&b, on(p, n) * Affine3A::from_quat(ry(a)));
}
fn rivet(m: &mut Mesh, p: Vec3, n: Vec3, r: f32, mat: M) {
    spin(m, on(p, n), &[(r, -r * 0.2), (r * 0.94, r * 0.25), (r * 0.62, r * 0.56), (0.0, r * 0.7)], 8, mat);
}
/// Hexagonal nut or bolt head standing on `p`.
fn hex(m: &mut Mesh, p: Vec3, n: Vec3, r: f32, h: f32, mat: M) {
    let mut b = Mesh::new();
    let o = |r: f32, y: f32| oval(Vec3::Y * y, Vec3::Z * r, Vec3::X * r, 6);
    loft(&mut b, &[o(r, 0.0), o(r, h * 0.85), o(r * 0.86, h)], [false, true], 20.0, mat);
    m.add(&b, on(p, n));
}
/// Hair-thin gouge lying on a surface.
fn scratch(m: &mut Mesh, pts: &[Vec3], n: Vec3, w: f32, mat: M) {
    let k = pts.len();
    let base = m.v.len() as u32;
    for (i, p) in pts.iter().enumerate() {
        let t = i as f32 / (k - 1) as f32;
        let d = (pts[(i + 1).min(k - 1)] - pts[i.saturating_sub(1)]).normalize_or(Vec3::Y);
        let s = n.cross(d) * w * 0.5 * (4.0 * t * (1.0 - t)).max(0.02).powf(0.4);
        for v in [*p - s, *p + s] {
            m.vert(v + n * 0.00025, n, vec2(v.x + v.z, -v.y));
        }
    }
    for i in 0..k as u32 - 1 {
        let a = base + i * 2;
        m.tri(a, a + 3, a + 1, mat);
        m.tri(a, a + 2, a + 3, mat);
    }
    // whichever way the stroke ran, face the reader
    let t = m.t.len() - 2 * (k - 1);
    let f = m.t[t].map(|i| m.v[i as usize].p);
    if (f[1] - f[0]).cross(f[2] - f[0]).dot(n) < 0.0 {
        m.t[t..].iter_mut().for_each(|t| t.swap(1, 2));
    }
}

/// Slab between two corners with rectangular holes really cut through it.
fn holed(m: &mut Mesh, lo: Vec3, hi: Vec3, holes: &[(Vec2, Vec2)], mat: M) {
    let cuts = |a: f32, b: f32, h: Vec<f32>| {
        let mut v = vec![a, b];
        v.extend(h.into_iter().filter(|x| *x > a && *x < b));
        v.sort_by(f32::total_cmp);
        v
    };
    let xs = cuts(lo.x, hi.x, holes.iter().flat_map(|h| [h.0.x, h.1.x]).collect());
    let ys = cuts(lo.y, hi.y, holes.iter().flat_map(|h| [h.0.y, h.1.y]).collect());
    let open = |x: f32, y: f32| x < lo.x || y < lo.y || x > hi.x || y > hi.y || holes.iter().any(|h| x > h.0.x && x < h.1.x && y > h.0.y && y < h.1.y);
    let d = hi.z - lo.z;
    for y in ys.windows(2) {
        for x in xs.windows(2) {
            let (w, h) = (x[1] - x[0], y[1] - y[0]);
            let (cx, cy) = (x[0] + w * 0.5, y[0] + h * 0.5);
            if open(cx, cy) {
                continue;
            }
            m.quad(vec3(x[0], y[0], hi.z), Vec3::X * w, Vec3::Y * h, 9.0, mat);
            m.quad(vec3(x[1], y[0], lo.z), Vec3::NEG_X * w, Vec3::Y * h, 9.0, mat);
            if open(x[1] + 1e-4, cy) {
                m.quad(vec3(x[1], y[0], hi.z), Vec3::NEG_Z * d, Vec3::Y * h, 9.0, mat);
            }
            if open(x[0] - 1e-4, cy) {
                m.quad(vec3(x[0], y[0], lo.z), Vec3::Z * d, Vec3::Y * h, 9.0, mat);
            }
            if open(cx, y[1] + 1e-4) {
                m.quad(vec3(x[0], y[1], hi.z), Vec3::X * w, Vec3::NEG_Z * d, 9.0, mat);
            }
            if open(cx, y[0] - 1e-4) {
                m.quad(vec3(x[0], y[0], lo.z), Vec3::X * w, Vec3::Z * d, 9.0, mat);
            }
        }
    }
}

/// Chip paint off as real geometry. Triangles of material `from` are refined where the noise may
/// beat the threshold `thr(position, normal)` (0.5 bares half the paint, 0.79 one hundredth, 0.86 or more nothing) and cut along the contour.
/// `coats` lists what shows as the chip deepens: (depth in noise units, material), shallowest first.
fn wear(m: &mut Mesh, from: M, coats: &[(f32, M)], freq: f32, size: f32, seed: u32, thr: impl Fn(Vec3, Vec3) -> f32) {
    type Tv = (Vertex, f32);
    struct Cx<'a, F> {
        thr: F,
        coats: &'a [(f32, M)],
        freq: f32,
        size: f32,
        seed: u32,
        out: Vec<([Vertex; 3], M)>,
    }
    fn mix(a: &Tv, b: &Tv, t: f32) -> Vertex {
        Vertex { p: a.0.p.lerp(b.0.p, t), n: a.0.n.lerp(b.0.n, t).normalize_or(a.0.n), uv: a.0.uv.lerp(b.0.uv, t) }
    }
    impl<F: Fn(Vec3, Vec3) -> f32> Cx<'_, F> {
        fn field(&self, v: Vertex) -> Tv {
            let t = (self.thr)(v.p, v.n);
            (v, if t > 0.97 { -1.0 } else { fbm3(v.p * self.freq, 4, self.seed) - t })
        }
        /// Emits the pieces of one triangle, or returns the material (emitting nothing) if it is all one.
        fn go(&mut self, t: [Tv; 3], from: M) -> Option<M> {
            let len = |i: usize| t[i].0.p.distance_squared(t[(i + 1) % 3].0.p);
            let i = (0..3).max_by(|a, b| len(*a).total_cmp(&len(*b))).unwrap_or(0);
            let l = len(i).sqrt();
            let mid = mix(&t[i], &t[(i + 1) % 3], 0.5);
            let deep = l > self.size && (l > 0.07 || [t[0].0, t[1].0, t[2].0, mid].iter().any(|v| (self.thr)(v.p, v.n) < 0.85));
            if deep {
                let m = self.field(mid);
                let (a, b, c) = (t[i], t[(i + 1) % 3], t[(i + 2) % 3]);
                let (p, q) = ([a, m, c], [m, b, c]);
                let (x, y) = (self.go(p, from), self.go(q, from));
                if x.is_some() && x == y {
                    return x;
                }
                for (mat, t) in [(x, p), (y, q)] {
                    self.out.extend(mat.map(|m| (t.map(|v| v.0), m)));
                }
                return None;
            }
            // number of coats gone at each corner
            let gone = t.map(|v| self.coats.iter().filter(|c| v.1 > c.0).count());
            if gone[0] == gone[1] && gone[1] == gone[2] {
                return Some(if gone[0] == 0 { from } else { self.coats[gone[0] - 1].1 });
            }
            let mut poly = vec![t];
            let mut mat = from;
            for (lvl, next) in self.coats.iter().copied() {
                let mut above = vec![];
                for t in poly {
                    let (mut lo, mut hi) = (vec![], vec![]);
                    for i in 0..3 {
                        let (a, b) = (t[i], t[(i + 1) % 3]);
                        if a.1 > lvl { hi.push(a) } else { lo.push(a) }
                        if (a.1 > lvl) != (b.1 > lvl) {
                            let k = (lvl - a.1) / (b.1 - a.1);
                            let c = (mix(&a, &b, k), lvl);
                            lo.push(c);
                            hi.push(c);
                        }
                    }
                    for i in 2..lo.len() {
                        self.out.push(([lo[0].0, lo[i - 1].0, lo[i].0], mat));
                    }
                    for i in 2..hi.len() {
                        above.push([hi[0], hi[i - 1], hi[i]]);
                    }
                }
                poly = above;
                mat = next;
            }
            self.out.extend(poly.into_iter().map(|t| (t.map(|v| v.0), mat)));
            None
        }
    }
    impl<F: Fn(Vec3, Vec3) -> f32> Cx<'_, F> {
        /// Long thin triangles (bevels, beads) are sliced across: bisecting them would go quadratic.
        fn sliver(&mut self, v: [Vertex; 3], from: M) -> Option<M> {
            let len = |i: usize| v[i].p.distance_squared(v[(i + 1) % 3].p);
            let i = (0..3).max_by(|a, b| len(*a).total_cmp(&len(*b))).unwrap_or(0);
            let (a, b, c) = (v[i], v[(i + 1) % 3], v[(i + 2) % 3]);
            let (l, ab) = (len(i).sqrt(), b.p - a.p);
            let tc = ((c.p - a.p).dot(ab) / (l * l).max(1e-12)).clamp(0.0, 1.0);
            let h = c.p.distance(a.p + ab * tc);
            if l < 2.0 * self.size || h * 5.0 > l {
                let t = v.map(|v| self.field(v));
                return self.go(t, from);
            }
            let lerp = |a: &Vertex, b: &Vertex, t: f32| mix(&(*a, 0.0), &(*b, 0.0), t);
            let lo = |s: f32| lerp(&a, &b, s);
            let up = |s: f32| if s < tc { lerp(&a, &c, s / tc) } else { lerp(&c, &b, (s - tc) / (1.0 - tc).max(1e-6)) };
            let n = (l / self.size).ceil() as usize;
            let mut cuts: Vec<f32> = (0..=n).map(|i| i as f32 / n as f32).chain([tc]).collect();
            cuts.sort_by(f32::total_cmp);
            // runs of slices that came out all one material are put back together
            let mut runs: Vec<(f32, f32, M)> = vec![];
            for w in cuts.windows(2).filter(|w| w[1] - w[0] > 1e-5) {
                let q = [lo(w[0]), lo(w[1]), up(w[1]), up(w[0])].map(|v| self.field(v));
                let (x, y) = (self.go([q[0], q[1], q[2]], from), self.go([q[0], q[2], q[3]], from));
                match (x, y) {
                    (Some(p), Some(q)) if p == q => match runs.last_mut() {
                        Some(r) if r.1 == w[0] && r.2 == p && w[0] != tc => r.1 = w[1],
                        _ => runs.push((w[0], w[1], p)),
                    },
                    _ => {
                        self.out.extend(x.map(|m| ([q[0].0, q[1].0, q[2].0], m)));
                        self.out.extend(y.map(|m| ([q[0].0, q[2].0, q[3].0], m)));
                    }
                }
            }
            if runs.iter().all(|r| r.2 == from) && runs.iter().map(|r| r.1 - r.0).sum::<f32>() > 0.9999 {
                return Some(from);
            }
            for (s, e, m) in runs {
                let q = [lo(s), lo(e), up(e), up(s)];
                self.out.extend([([q[0], q[1], q[2]], m), ([q[0], q[2], q[3]], m)].into_iter().filter(|(t, _)| (t[1].p - t[0].p).cross(t[2].p - t[0].p).length_squared() > 1e-18));
            }
            None
        }
    }
    let mut cx = Cx { thr, coats, freq, size, seed, out: vec![] };
    let (mut kt, mut km) = (vec![], vec![]);
    for (t, mat) in m.t.iter().zip(&m.m) {
        let whole = if *mat == from {
            cx.sliver(t.map(|i| m.v[i as usize]), from)
        } else {
            Some(*mat)
        };
        if let Some(mat) = whole {
            kt.push(*t);
            km.push(mat);
        }
    }
    (m.t, m.m) = (kt, km);
    for (t, mat) in cx.out {
        let i = t.map(|v| m.vert(v.p, v.n, v.uv));
        m.tri(i[0], i[1], i[2], mat);
    }
    m.weld();
}

/// Straight-grained uv for things turned from one board and seen from the front.
fn sawn(m: &mut Mesh, mat: M) {
    for (t, k) in m.t.iter().zip(&m.m) {
        if *k == mat {
            for i in t {
                let v = &mut m.v[*i as usize];
                v.uv = vec2(v.p.x + v.p.z * 0.3, v.p.y + v.p.z * 0.3);
            }
        }
    }
}
/// Shrink the texture pattern: small painted things need finer brushwork than walls.
fn fine(m: &mut Mesh, k: f32) {
    m.v.iter_mut().for_each(|v| v.uv *= k);
}

// ================================================================ doors

/// Thickness of `door_frame`'s lining: cut the hole in the wall this much wider on each side, and higher.
pub const LINING: f32 = 0.032;
const ARCH: f32 = 0.092;

/// Moulded architrave section: x from the opening outwards, y off the wall.
fn architrave() -> Vec<Vec2> {
    let mut p = vec![vec2(0.004, 0.0), vec2(0.004, 0.010)];
    p.extend(arc(vec2(0.0085, 0.0105), 0.0045, PI, FRAC_PI_2, 4)); // staff bead
    p.extend([vec2(0.013, 0.012), vec2(0.016, 0.0115), vec2(0.040, 0.0135)]);
    p.extend(arc(vec2(0.040, 0.0215), 0.008, -FRAC_PI_2, -0.25, 4)); // cavetto
    p.extend(arc(vec2(0.0565, 0.0185), 0.0085, 2.7, 1.2, 5)); // ovolo
    p.extend([vec2(0.063, 0.0255), vec2(0.064, 0.0235), vec2(0.082, 0.0245)]);
    p.extend(arc(vec2(0.086, 0.0205), 0.006, 1.9, 0.0, 4));
    p.extend([vec2(ARCH, 0.0)]);
    p
}

/// Architrave on both sides, lining, stop and worn threshold for a wall `depth` thick, centred on
/// z = 0. `w` x `h` is the clear opening. Hang a leaf at `door_hang(w, depth)`.
pub fn door_frame(w: f32, h: f32, depth: f32) -> Mesh {
    let mut m = Mesh::new();
    let (x, d) = (w * 0.5, depth * 0.5);
    let l = LINING;
    // lining: jambs run past the head, as they do
    for s in [-1.0f32, 1.0] {
        let (a, b) = (x * s, (x + l) * s);
        board(&mut m, vec3(a.min(b), 0.0, -d), vec3(a.max(b), h + l, d), 0.0025, false, WHITE);
    }
    board(&mut m, vec3(-x + 0.0005, h, -d), vec3(x - 0.0005, h + l, d), 0.0025, true, WHITE);
    // planted stop, just behind the leaf
    let z1 = d - 0.050;
    let z0 = (z1 - 0.038).max(-d + 0.004);
    if z1 - z0 > 0.01 {
        for s in [-1.0f32, 1.0] {
            let (a, b) = (x * s, (x - 0.013) * s);
            board(&mut m, vec3(a.min(b), 0.004, z0), vec3(a.max(b), h, z1), 0.003, false, WHITE);
        }
        board(&mut m, vec3(-x + 0.013, h - 0.013, z0), vec3(x - 0.013, h, z1), 0.003, true, WHITE);
    }
    let prof = architrave();
    for s in [1.0f32, -1.0] {
        let mut a = Mesh::new();
        let foot = 0.205;
        sweep(&mut a, &[vec3(-x, foot, d), vec3(-x, h, d), vec3(x, h, d), vec3(x, foot, d)], false, Vec3::Z, &prof, WHITE);
        for q in [-1.0f32, 1.0] {
            // plinth blocks take the kicks
            let (u, v) = ((x + 0.002) * q, (x + ARCH + 0.004) * q);
            board(&mut a, vec3(u.min(v), 0.0, d - 0.002), vec3(u.max(v), foot, d + 0.030), 0.004, false, WHITE);
        }
        m.add(&a, Affine3A::from_quat(ry(if s > 0.0 { 0.0 } else { PI })));
    }
    // threshold, dished by eighty years of feet
    let mut t = Mesh::new();
    t.cuboid_cells(vec3(-x, -0.012, -d - 0.004), vec3(x, 0.012, d + 0.004), 0.045, BARE);
    t.deform(|p| {
        let worn = 0.0065 * (1.0 - (p.x / x).powi(2)).max(0.0) + 0.004 * smoothstep(d - 0.02, d + 0.004, p.z.abs());
        p - Vec3::Y * worn * smoothstep(0.0, 0.012, p.y)
    });
    m.add(&t, ID);
    // brass strike plate let into the jamb
    let z = d - 0.024;
    m.bevel_box(vec3(x - 0.0008, 0.94, z - 0.013), vec3(x + 0.001, 1.09, z + 0.013), 0.0004, M::Brass);
    m.cuboid(vec3(x - 0.0011, 1.030, z - 0.007), vec3(x, 1.062, z + 0.007), M::Void);
    m.cuboid(vec3(x - 0.0011, 0.965, z - 0.006), vec3(x, 1.000, z + 0.006), M::Void);
    for y in [0.950, 1.080] {
        screw(&mut m, vec3(x - 0.0008, y, z), Vec3::NEG_X, 0.0035, M::Brass);
    }
    fine(&mut m, 2.0);
    wear(&mut m, WHITE, &[(0.0, CREAM), (0.045, BARE)], 38.0, 0.010, 11, |p, n| {
        let low = 0.17 * near(p.y - 0.02, 0.16);
        let lock = 0.20 * near((vec2(p.x, p.y) - vec2(x, 1.02)).length() - 0.05, 0.05);
        // trolleys strike at 0.75 m
        let bump = 0.10 * near(((p.y - 0.75).abs() - 0.07).max(0.0), 0.05);
        // only the proud arrises: inner members of the moulding are out of harm's way
        let e = edge(n) * smoothstep(0.018, 0.022, p.z.abs() - d).max(near((p.x.abs() - x).abs(), 0.004));
        0.93 - 0.08 * e - (low + lock + bump) * (0.30 + 0.70 * e)
    });
    m
}
/// Where to put the origin of a leaf hung on the left jamb of `door_frame(w, _, depth)`, flush with the +Z face.
pub fn door_hang(w: f32, depth: f32) -> Vec3 {
    vec3(-w * 0.5 + 0.003, 0.0, depth * 0.5 - 0.026)
}

const DW: f32 = 0.92;
const DH: f32 = 2.1;
const DT: f32 = 0.045;

/// Recessed panel filling the frame opening `lo`..`hi` of a door `t` thick, moulded on both faces;
/// either raised and fielded or with a window hole.
fn panel(m: &mut Mesh, lo: Vec2, hi: Vec2, t: f32, hole: Option<(Vec2, Vec2)>, mat: M) {
    let zp = t * 0.2;
    holed(m, lo.extend(-zp), hi.extend(zp), hole.as_slice(), mat);
    let mut f = Mesh::new();
    let h = t * 0.5;
    let mut mould = vec![vec2(-0.021, zp), vec2(-0.0205, zp + 0.0025)];
    mould.extend(arc(vec2(-0.0175, zp + 0.0025), 0.003, PI, 0.6, 4));
    mould.extend(arc(vec2(-0.0055, zp + 0.0035), 0.0085, PI * 0.97, FRAC_PI_2, 5));
    mould.extend([vec2(-0.0035, zp + 0.0118), vec2(-0.003, h - 0.0008), vec2(0.0, h - 0.0005)]);
    sweep(&mut f, &loop_xy(lo, hi, 0.0), true, Vec3::Z, &mould, mat);
    match hole {
        Some((a, b)) => {
            let mut bead = vec![vec2(0.0, -0.0005), vec2(0.0, zp + 0.006)];
            bead.extend(arc(vec2(0.005, zp + 0.006), 0.005, PI, FRAC_PI_2, 4));
            bead.extend([vec2(0.012, zp + 0.010), vec2(0.0125, zp + 0.007)]);
            bead.extend(arc(vec2(0.0165, zp + 0.003), 0.004, 2.0, 0.0, 4));
            bead.push(vec2(0.0205, zp - 0.0002));
            sweep(&mut f, &loop_xy(a, b, 0.0), true, Vec3::Z, &bead, mat);
        }
        None => {
            let k = 0.042f32.min((hi - lo).min_element() * 0.2);
            let (a, b) = (lo + 0.021 + k, hi - 0.021 - k);
            let e = [vec2(0.0, zp + 0.0075), vec2(0.0012, zp + 0.0045), vec2(k, zp - 0.0002)];
            sweep(&mut f, &loop_xy(a, b, 0.0), true, Vec3::Z, &e, mat);
            m.quad(a.extend(zp + 0.0075), Vec3::X * (b.x - a.x), Vec3::Y * (b.y - a.y), 9.0, mat);
            m.quad(vec3(b.x, a.y, -zp - 0.0075), Vec3::NEG_X * (b.x - a.x), Vec3::Y * (b.y - a.y), 9.0, mat);
        }
    }
    m.add(&f, ID);
    m.add(&f, turn(vec3(lo.x + hi.x, 0.0, 0.0), ry(PI)));
}

/// Lever handle on a long plate with a keyhole; the spindle is at the origin, the lever points to -X.
fn lever(droop: f32) -> Mesh {
    let mut m = Mesh::new();
    let b = M::Brass;
    let mut plate = Mesh::new();
    loft(
        &mut plate,
        &[(0.0, 0.0), (0.0018, 0.0), (0.0030, -0.0016)].map(|(z, e)| round_rect(vec3(0.0, -0.045, z), Vec3::X, Vec3::Y, vec2(0.021 + e, 0.088 + e), 0.012, 5)),
        [false, true],
        30.0,
        b,
    );
    m.add(&plate, ID);
    for y in [0.034, -0.124] {
        screw(&mut m, vec3(0.0, y, 0.0028), Vec3::Z, 0.0036, b);
    }
    spin(&mut m, on(vec3(0.0, 0.0, 0.002), Vec3::Z), &[(0.0145, 0.0), (0.0140, 0.004), (0.0105, 0.006), (0.0090, 0.010), (0.0085, 0.030), (0.0, 0.0315)], 20, b);
    // lever: a cranked, flattened arm with a returned end
    let mut arm = Mesh::new();
    let pts = curve(&[vec3(0.004, 0.0, 0.034), vec3(-0.012, 0.0005, 0.037), vec3(-0.045, 0.0015, 0.039), vec3(-0.085, -0.001, 0.041), vec3(-0.112, -0.006, 0.038), vec3(-0.122, -0.012, 0.030)], 5);
    let n = pts.len() as f32;
    let r: Vec<Vec2> = (0..pts.len()).map(|i| i as f32 / (n - 1.0)).map(|t| vec2(lerp(0.0052, 0.0042, t), lerp(0.0105, 0.0078, t) * (1.0 - 0.45 * smoothstep(0.86, 1.0, t)))).collect();
    limb(&mut arm, &pts, &r, Vec3::Y, 14, b);
    m.add(&arm, Affine3A::from_quat(rz(droop)));
    // keyhole with its worn lip
    let mut k = Mesh::new();
    let hole: Vec<Vec2> = arc(vec2(0.0, -0.078), 0.0048, -1.15, PI + 1.15, 12).chain([vec2(-0.0034, -0.094), vec2(0.0034, -0.094)]).collect();
    k.extrude(&hole, 0.0002, M::Void);
    m.add(&k, at(0.0, 0.0, 0.0030));
    ring(&mut m, vec3(0.0, -0.078, 0.0031), Vec3::Z, 0.0062, 0.0008, 20, b);
    m
}

/// Three-knuckle butt hinges on the hinge edge, pins on the +Z side.
fn hinges(m: &mut Mesh, ys: &[f32], t: f32, h: f32, mat: M) {
    for &y in ys {
        let (x, z) = (-0.002, t * 0.5 + 0.0045);
        for k in 0..3 {
            let y0 = y - h * 0.5 + h / 3.0 * k as f32;
            m.cylinder(vec3(x, y0 + 0.0006, z), vec3(x, y0 + h / 3.0 - 0.0006, z), 0.0068, 14, mat);
        }
        for (s, yy) in [(-1.0, y - h * 0.5), (1.0, y + h * 0.5)] {
            spin(m, on(vec3(x, yy, z), Vec3::Y * s), &[(0.0062, 0.0), (0.0066, 0.002), (0.0030, 0.005), (0.0042, 0.008), (0.0, 0.011)], 12, mat);
        }
        m.cuboid(vec3(-0.0014, y - h * 0.5, -t * 0.5 + 0.004), vec3(0.0002, y + h * 0.5, t * 0.5 + 0.002), mat);
    }
}
/// Sheet-metal kick plate on the +Z face, one corner sprung from its screws.
fn kick_plate(x0: f32, x1: f32, y0: f32, y1: f32, z: f32, mat: M) -> Mesh {
    let mut m = Mesh::new();
    m.cuboid_cells(vec3(x0, y0, z), vec3(x1, y1, z + 0.0014), 0.035, mat);
    let sprung = vec2(x1, y0);
    m.deform(|p| {
        let k = 1.0 - smoothstep(0.0, 0.13, vec2(p.x, p.y).distance(sprung));
        let dent = 0.0016 * (vnoise2(vec2(p.x, p.y) * 14.0, 0, 6) - 0.5);
        p + Vec3::Z * (0.016 * k * k + dent.max(0.0))
    });
    let n = ((x1 - x0) / 0.13).round() as i32;
    for i in 0..=n {
        let x = lerp(x0 + 0.014, x1 - 0.014, i as f32 / n as f32);
        for y in [y0 + 0.014, y1 - 0.014] {
            if vec2(x, y).distance(sprung) > 0.05 {
                screw(&mut m, vec3(x, y, z + 0.0014), Vec3::Z, 0.0036, mat);
            }
        }
    }
    m
}

/// Observation openings: (centre x, y, half width, half height).
fn spy_hole(variant: u32) -> (f32, f32, f32, f32) {
    match variant % 3 {
        0 => (0.46, 1.590, 0.115, 0.155),
        1 => (0.46, 1.585, 0.145, 0.040),
        _ => (0.46, 1.560, 0.085, 0.030),
    }
}
/// Where to put the back of a `sign_plate(Sign::Door(n))` on each variant.
pub fn door_number_at(variant: u32) -> Vec3 {
    match variant % 3 {
        0 => vec3(0.46, 1.850, DT * 0.2),
        1 => vec3(0.46, 1.780, DT * 0.2),
        _ => vec3(0.46, 1.800, DT * 0.5 + 0.0035),
    }
}

/// Heavy hospital door 0.92 x 2.1 x 0.045 m. Hinge edge on the Y axis, leaf to +X, front +Z.
/// 0 green with a wired-glass window, 1 cream with an observation slot and slide, 2 iron-clad seclusion
/// door with bolts, spy slot and food hatch. The panes are in `ward_door_glass`.
pub fn ward_door(variant: u32) -> Mesh {
    match variant % 3 {
        2 => iron_door(),
        v => panel_door(v),
    }
}

fn panel_door(v: u32) -> Mesh {
    let mut m = Mesh::new();
    let (coat, under) = if v == 0 { (GREEN, CREAM) } else { (CREAM, GREEN) };
    let h = DT * 0.5;
    let st = 0.112;
    let (x0, x1) = (st, DW - st);
    let stile = |m: &mut Mesh, a: f32, b: f32, y0: f32, y1: f32| board(m, vec3(a, y0, -h), vec3(b, y1, h), 0.0022, false, coat);
    stile(&mut m, 0.0, x0, 0.008, DH);
    stile(&mut m, x1, DW, 0.008, DH);
    let g = 0.0004; // open joints
    let rail = |m: &mut Mesh, y0: f32, y1: f32| board(m, vec3(x0 + g, y0, -h + 0.0002), vec3(x1 - g, y1, h - 0.0002), 0.0016, true, coat);
    let (cx, cy, hw, hh) = spy_hole(v);
    let hole = Some((vec2(cx - hw, cy - hh), vec2(cx + hw, cy + hh)));
    let columns = |m: &mut Mesh, n: usize, y0: f32, y1: f32| {
        let mw = 0.092;
        let w = (x1 - x0 - mw * (n - 1) as f32) / n as f32;
        for i in 0..n {
            let a = x0 + (w + mw) * i as f32;
            panel(m, vec2(a, y0), vec2(a + w, y1), DT, None, coat);
            if i > 0 {
                board(m, vec3(a - mw, y0 + g, -h + 0.0003), vec3(a, y1 - g, h - 0.0003), 0.0016, false, coat);
            }
        }
    };
    if v == 0 {
        rail(&mut m, 0.008, 0.235);
        rail(&mut m, 0.880, 1.085);
        rail(&mut m, 1.975, DH);
        columns(&mut m, 2, 0.235, 0.880);
        panel(&mut m, vec2(x0, 1.085), vec2(x1, 1.975), DT, hole, coat);
        // Georgian wire in the pane
        let (a, b) = (vec2(cx - hw, cy - hh), vec2(cx + hw, cy + hh));
        let wire = 0.00033;
        let (nx, ny) = ((hw * 2.0 / 0.0127) as i32, (hh * 2.0 / 0.0127) as i32);
        for i in 1..=nx {
            let x = a.x + i as f32 * 0.0127 - 0.004;
            m.cuboid(vec3(x - wire, a.y, -wire), vec3(x + wire, b.y, wire), M::Steel);
        }
        for i in 1..=ny {
            let y = a.y + i as f32 * 0.0127 - 0.003;
            m.cuboid(vec3(a.x, y - wire, -wire), vec3(b.x, y + wire, wire), M::Steel);
        }
    } else {
        rail(&mut m, 0.008, 0.235);
        rail(&mut m, 0.780, 0.905);
        rail(&mut m, 1.365, 1.470);
        rail(&mut m, 1.975, DH);
        columns(&mut m, 3, 0.235, 0.780);
        columns(&mut m, 3, 0.905, 1.365);
        panel(&mut m, vec2(x0, 1.470), vec2(x1, 1.975), DT, hole, coat);
        // brass slide in two channels, left half open by the last person on duty
        let z = DT * 0.2 + 0.0105;
        for (s, y) in [(1.0, cy + hh + 0.014), (-1.0, cy - hh - 0.014)] {
            m.bevel_box(vec3(cx - hw - 0.050, y - 0.005, z - 0.004), vec3(cx + hw + 0.050, y + 0.005, z + 0.0055), 0.0012, M::Brass);
            for x in [cx - hw - 0.040, cx, cx + hw + 0.040] {
                screw(&mut m, vec3(x, y + 0.0005 * s, z + 0.0055), Vec3::Z, 0.0028, M::Brass);
            }
        }
        m.bevel_box(vec3(cx - 0.045, cy - hh - 0.012, z), vec3(cx + hw + 0.118, cy + hh + 0.012, z + 0.0022), 0.0006, M::Brass);
        spin(&mut m, on(vec3(cx - 0.020, cy, z + 0.002), Vec3::Z), &[(0.0040, 0.0), (0.0036, 0.006), (0.0085, 0.010), (0.0092, 0.014), (0.0070, 0.0175), (0.0, 0.0185)], 18, M::Brass);
    }
    let (lx, ly) = (DW - 0.056, 1.030);
    let drop = if v == 0 { 0.05 } else { 0.11 };
    m.add(&lever(drop), at(lx, ly, h));
    m.add(&lever(0.02), at(lx, ly, -h) * Affine3A::from_scale(vec3(1.0, 1.0, -1.0)));
    if v == 0 {
        // finger plate above the lock
        let mut f = Mesh::new();
        loft(&mut f, &[(0.0, 0.0), (0.0012, 0.0), (0.0020, -0.0012)].map(|(z, e)| round_rect(vec3(lx, 1.265, h + z), Vec3::X, Vec3::Y, vec2(0.036 + e, 0.140 + e), 0.006, 3)), [false, true], 30.0, M::Brass);
        for (x, y) in [(-1.0, -1.0), (1.0, -1.0), (-1.0, 1.0), (1.0, 1.0)] {
            screw(&mut f, vec3(lx + 0.028 * x, 1.265 + 0.131 * y, h + 0.0018), Vec3::Z, 0.0030, M::Brass);
        }
        m.add(&f, ID);
    }
    // mortice lock forend and bolt in the closing edge
    m.bevel_box(vec3(DW - 0.0005, 0.920, -0.011), vec3(DW + 0.0009, 1.075, 0.011), 0.0004, M::Brass);
    m.bevel_box(vec3(DW, ly - 0.012, -0.0055), vec3(DW + 0.0085, ly + 0.012, 0.0055), 0.002, M::Brass);
    hinges(&mut m, &[0.22, 1.05, 1.88], DT, 0.102, M::Steel);
    m.add(&kick_plate(0.022, DW - 0.022, 0.022, 0.222, h, M::Steel), ID);
    fine(&mut m, 2.0);
    chip_door(&mut m, coat, under, 31 + v, vec2(lx, ly));
    door_scars(&mut m, h, under, 71 + v);
    m
}

/// Chips where a hospital door gets them: closing edge, lock, trolley height, above the kick plate.
fn chip_door(m: &mut Mesh, coat: M, under: M, seed: u32, lock: Vec2) {
    wear(m, coat, &[(0.0, under), (0.035, BARE)], 15.0, 0.0125, seed, move |p, n| {
        let q = vec2(p.x, p.y);
        // behind the kick plate, on an edge nobody sees, or down in the mouldings where nothing strikes
        if (p.z > 0.0 && p.y < 0.215 && p.x > 0.03) || n.y.abs() > 0.8 || (p.z.abs() < 0.0205 && p.x > 0.004 && p.x < DW - 0.004) {
            return 1.0;
        }
        let e = edge(n) * smoothstep(0.019, 0.021, p.z.abs());
        let shut = 0.33 * near(DW - p.x, 0.012) * (0.45 + 0.55 * near((p.y - 1.0).abs() - 0.22, 0.20)).max(near(p.y - 0.05, 0.14));
        let grab = 0.26 * near(q.distance(lock) - 0.090, 0.030);
        let kick = 0.27 * near((p.y - 0.236).abs(), 0.020) + if p.z < 0.0 { 0.25 * near(p.y - 0.02, 0.07) } else { 0.0 };
        let cart = 0.26 * near((p.y - 0.735).abs() - 0.012, 0.018) * smoothstep(0.02, 0.2, p.x);
        let hung = 0.18 * near(p.x, 0.006);
        // damp has lifted a few patches of their own accord
        let lift = 0.16 * smoothstep(0.60, 0.75, vnoise2(q * 3.1 + seed as f32, 0, seed));
        0.95 - 0.05 * e - shut - grab - kick - cart - hung - lift
    });
}

/// Scrapes from trolleys on the front; on the back, four fingers wide, something else.
fn door_scars(m: &mut Mesh, h: f32, mat: M, seed: u32) {
    let mut r = Rng::new(seed);
    for i in 0..26 {
        let y = if i % 3 == 0 { r.range(0.25, 1.3) } else { 0.735 + r.gauss() * 0.030 };
        let (x, l) = (r.range(0.03, 0.75), r.range(0.03, 0.22));
        let s = r.gauss() * 0.05;
        let (a, b) = (x, (x + l).min(DW - 0.01));
        let pts: Vec<Vec3> = (0..=5).map(|k| k as f32 / 5.0).map(|t| vec3(lerp(a, b, t), y + s * l * t + 0.0010 * (t * 9.0 + i as f32).sin(), h)).collect();
        // only where the frame is flush: panels are set back
        if a > DW - 0.112 || b < 0.112 || (0.89..1.07).contains(&y) || y < 0.23 {
            scratch(m, &pts, Vec3::Z, r.range(0.0005, 0.0014), mat);
        }
    }
    for g in 0..3 {
        let (x, y) = (DW - r.range(0.070, 0.100), 0.86 - 0.05 * g as f32 + r.range(-0.02, 0.02));
        let (lean, l) = (r.range(-0.12, 0.05), r.range(0.10, 0.24));
        for f in 0..4 {
            let x = x + f as f32 * 0.0165 + r.range(-0.002, 0.002);
            let (y, l) = (y - 0.006 * (f as f32 - 1.5).abs(), l * r.range(0.7, 1.0));
            let pts: Vec<Vec3> = (0..=8).map(|k| k as f32 / 8.0).map(|t| vec3(x + lean * l * t + 0.0012 * wobble(t * 5.0, seed + f), y - l * t, -h)).collect();
            if pts.iter().all(|p| p.x < DW - 0.004 && p.x > DW - 0.110) {
                scratch(m, &pts, Vec3::NEG_Z, r.range(0.0014, 0.0026), BARE);
            }
        }
    }
}

/// Seclusion door: oak faced both sides with riveted sheet, strap hinges, two bolts, hatch.
fn iron_door() -> Mesh {
    let mut m = Mesh::new();
    let iron = M::MetalPaint;
    let h = DT * 0.5;
    let (cx, cy, hw, hh) = spy_hole(2);
    let spy = (vec2(cx - hw, cy - hh), vec2(cx + hw, cy + hh));
    let hatch = (vec2(0.285, 0.965), vec2(0.635, 1.165));
    holed(&mut m, vec3(0.0, 0.008, -h), vec3(DW, DH, h), &[spy, hatch], M::WoodDark);
    // three lapped sheets a side, each slightly buckled
    let sheets = [(0.008f32, 0.730f32), (0.690, 1.400), (1.360, DH)];
    for s in [1.0f32, -1.0] {
        let mut f = Mesh::new();
        for (i, (y0, y1)) in sheets.iter().enumerate() {
            let z = h + if i == 1 { 0.0022 } else { 0.0 };
            holed(&mut f, vec3(0.0, *y0, z), vec3(DW, *y1, z + 0.0020), &[spy, hatch], iron);
            // rivets on the laps and margins, one or two gone
            let mut r = Rng::new(i as u32 * 17 + 3);
            let mut row = |a: Vec2, b: Vec2| {
                let n = (a.distance(b) / 0.092).round().max(1.0);
                for k in 0..=n as i32 {
                    let p = a.lerp(b, k as f32 / n);
                    if r.chance(0.94) && !(p.x > spy.0.x - 0.02 && p.x < spy.1.x + 0.02 && p.y > spy.0.y - 0.02 && p.y < spy.1.y + 0.02) {
                        rivet(&mut f, p.extend(z + 0.0020), Vec3::Z, 0.0068, iron);
                    }
                }
            };
            row(vec2(0.022, y0 + 0.020), vec2(DW - 0.022, y0 + 0.020));
            row(vec2(0.022, y1 - 0.020), vec2(DW - 0.022, y1 - 0.020));
            row(vec2(0.022, y0 + 0.112), vec2(0.022, y1 - 0.112));
            row(vec2(DW - 0.022, y0 + 0.112), vec2(DW - 0.022, y1 - 0.112));
        }
        let x = if s > 0.0 { ID } else { Affine3A::from_scale(vec3(1.0, 1.0, -1.0)) };
        m.add(&f, x);
    }
    let z = h + 0.0042;
    // strap hinges tapering to a spear
    for y in [0.330, 1.250, 1.905] {
        let mut s = Mesh::new();
        let p = [vec2(-0.004, -0.028), vec2(0.10, -0.027), vec2(0.42, -0.015), vec2(0.44, -0.024), vec2(0.485, 0.0), vec2(0.44, 0.024), vec2(0.42, 0.015), vec2(0.10, 0.027), vec2(-0.004, 0.028)];
        s.extrude(&p, 0.0065, iron);
        for x in [0.045, 0.145, 0.255, 0.365, 0.440] {
            rivet(&mut s, vec3(x, 0.0, 0.0065), Vec3::Z, 0.0085, iron);
        }
        m.add(&s, at(0.0, y, z - 0.001));
        m.cylinder(vec3(-0.003, y - 0.042, z + 0.006), vec3(-0.003, y + 0.042, z + 0.006), 0.0115, 16, iron);
    }
    // spy slot: raised frame and a pivoted cover swung aside
    let mut fr = vec![vec2(0.0, -DT * 0.5), vec2(0.0, 0.006)];
    fr.extend(arc(vec2(0.003, 0.006), 0.003, PI, FRAC_PI_2, 3));
    fr.extend(arc(vec2(0.017, 0.006), 0.003, FRAC_PI_2, 0.0, 3));
    fr.push(vec2(0.020, -0.001));
    sweep(&mut m, &loop_xy(spy.0, spy.1, z), true, Vec3::Z, &fr, iron);
    let mut cover = Mesh::new();
    loft(&mut cover, &[(0.0, 0.0), (0.0030, 0.0), (0.0042, -0.0014)].map(|(d, e)| round_rect(vec3(-0.090, 0.0, d), Vec3::X, Vec3::Y, vec2(0.108 + e, 0.043 + e), 0.012, 4)), [true, true], 30.0, iron);
    spin(&mut cover, on(vec3(-0.170, 0.0, 0.004), Vec3::Z), &[(0.006, 0.0), (0.005, 0.008), (0.010, 0.012), (0.009, 0.018), (0.0, 0.020)], 14, M::Steel);
    rivet(&mut cover, vec3(0.004, 0.0, 0.0040), Vec3::Z, 0.0085, M::Steel);
    m.add(&cover, turn(vec3(cx + hw + 0.034, cy, z + 0.0095), rz(1.18)));
    // food hatch: drop flap standing a little open, shelf angle, turn-buckle
    let (a, b) = hatch;
    let mut hf = vec![vec2(-0.001, -DT - 0.004), vec2(-0.001, 0.005)];
    hf.extend(arc(vec2(0.004, 0.005), 0.005, PI, FRAC_PI_2, 3));
    hf.extend([vec2(0.024, 0.010), vec2(0.0265, 0.008), vec2(0.0265, -0.001)]);
    sweep(&mut m, &loop_xy(a, b, z), true, Vec3::Z, &hf, iron);
    let mut flap = Mesh::new();
    let (w, fh) = (b.x - a.x, b.y - a.y);
    flap.bevel_box(vec3(0.003, 0.004, -0.004), vec3(w - 0.003, fh - 0.003, 0.004), 0.0015, iron);
    flap.bevel_box(vec3(0.030, 0.028, 0.003), vec3(w - 0.030, fh - 0.030, 0.0065), 0.002, iron);
    for x in [0.06, w - 0.06] {
        flap.cylinder(vec3(x - 0.028, 0.0, 0.006), vec3(x + 0.028, 0.0, 0.006), 0.0070, 12, iron);
        flap.bevel_box(vec3(x - 0.022, 0.002, 0.004), vec3(x + 0.022, 0.050, 0.0085), 0.0012, iron);
        for y in [0.018, 0.038] {
            rivet(&mut flap, vec3(x, y, 0.0085), Vec3::Z, 0.0050, iron);
        }
    }
    limb(&mut flap, &curve(&[vec3(w * 0.5 - 0.045, fh * 0.60, 0.004), vec3(w * 0.5 - 0.040, fh * 0.60, 0.028), vec3(w * 0.5, fh * 0.60, 0.034), vec3(w * 0.5 + 0.040, fh * 0.60, 0.028), vec3(w * 0.5 + 0.045, fh * 0.60, 0.004)], 5), &[vec2(0.0045, 0.0055); 21], Vec3::Y, 10, M::Steel);
    m.add(&flap, turn(vec3(a.x, a.y, z + 0.0035), rx(0.16)));
    for x in [a.x + 0.05, b.x - 0.05] {
        let mut t = Mesh::new();
        t.bevel_box(vec3(-0.009, -0.012, 0.0), vec3(0.009, 0.042, 0.005), 0.0018, M::Steel);
        rivet(&mut t, vec3(0.0, 0.0, 0.005), Vec3::Z, 0.0070, M::Steel);
        m.add(&t, turn(vec3(x, b.y + 0.018, z + 0.0095), rz(if x < 0.4 { 2.7 } else { 0.35 })));
    }
    // two tower bolts, drawn
    for (y, out) in [(1.330, 0.018), (0.560, 0.002)] {
        let x1 = DW - 0.004;
        m.bevel_box(vec3(x1 - 0.235, y - 0.030, z), vec3(x1, y + 0.030, z + 0.0045), 0.0012, iron);
        m.cylinder(vec3(x1 - 0.215, y, z + 0.0170), vec3(x1 + out, y, z + 0.0170), 0.0098, 18, M::Steel);
        for k in [0.018, 0.115, 0.205] {
            let mut st = Mesh::new();
            let strap: Vec<Vec3> = bend(&[vec3(0.0, -0.028, 0.0045), vec3(0.0, -0.0135, 0.0045), vec3(0.0, -0.0135, 0.0290), vec3(0.0, 0.0135, 0.0290), vec3(0.0, 0.0135, 0.0045), vec3(0.0, 0.028, 0.0045)], 0.009, 4);
            let n = strap.len();
            limb(&mut st, &strap, &vec![vec2(0.0100, 0.0022); n], Vec3::X.cross(Vec3::Y), 8, iron);
            m.add(&st, at(x1 - k, y, z));
        }
        m.tube(&bend(&[vec3(x1 - 0.160, y, z + 0.0170), vec3(x1 - 0.160, y - 0.004, z + 0.052), vec3(x1 - 0.160, y - 0.040, z + 0.056)], 0.012, 5), 0.0062, 10, M::Steel);
        for (dx, dy) in [(0.225, 0.022), (0.225, -0.022), (0.065, 0.022), (0.065, -0.022), (0.160, 0.022)] {
            screw(&mut m, vec3(x1 - dx, y + dy, z + 0.0045), Vec3::Z, 0.0048, iron);
        }
    }
    // rim lock case with a drop ring and an open keyway
    let (lx, ly) = (DW - 0.098, 1.020);
    m.bevel_box(vec3(lx - 0.090, ly - 0.072, z), vec3(DW - 0.003, ly + 0.072, z + 0.024), 0.0035, iron);
    for (dx, dy) in [(-0.078, 0.060), (0.080, 0.060), (-0.078, -0.060), (0.080, -0.060)] {
        rivet(&mut m, vec3(lx + dx, ly + dy, z + 0.024), Vec3::Z, 0.0060, M::Steel);
    }
    let mut k = Mesh::new();
    let hole: Vec<Vec2> = arc(vec2(0.0, 0.0), 0.0085, -1.2, PI + 1.2, 12).chain([vec2(-0.0052, -0.030), vec2(0.0052, -0.030)]).collect();
    k.extrude(&hole, 0.0002, M::Void);
    m.add(&k, at(lx - 0.045, ly + 0.012, z + 0.0241));
    ring(&mut m, vec3(lx - 0.045, ly + 0.012, z + 0.0245), Vec3::Z, 0.0112, 0.0018, 20, M::Steel);
    spin(&mut m, on(vec3(lx + 0.030, ly + 0.018, z + 0.022), Vec3::Z), &[(0.020, 0.0), (0.019, 0.004), (0.010, 0.007), (0.009, 0.016), (0.0, 0.018)], 18, M::Steel);
    ring(&mut m, vec3(lx + 0.030, ly - 0.012, z + 0.041), vec3(0.0, 0.18, 1.0).normalize(), 0.030, 0.0046, 28, M::Steel);
    m
}

/// Panes for `ward_door`: put them in an object with `vis::NO_SHADOW`.
pub fn ward_door_glass(variant: u32) -> Mesh {
    let (x, y, hw, hh) = spy_hole(variant);
    let mut m = Mesh::new();
    m.quad(vec3(x - hw, y - hh, 0.0012), Vec3::X * 2.0 * hw, Vec3::Y * 2.0 * hh, 9.0, M::Glass);
    m
}

// ================================================================ glazing

/// Depth of the wall that `window` lines, from the room face (z = 0) to the outside face.
pub const REVEAL: f32 = 0.34;

#[derive(Clone, Copy, PartialEq)]
enum Pane {
    Whole,
    Cracked,
    Jagged,
    Gone,
}
/// One pane opening.
#[derive(Clone, Copy)]
struct Light {
    lo: Vec2,
    hi: Vec2,
    z: f32,
    state: Pane,
    seed: u32,
}
/// A framed rectangle of panes.
#[derive(Clone, Copy)]
struct Sash {
    lo: Vec2,
    hi: Vec2,
    z: f32,
    t: f32,
    /// Stile, top rail and bottom rail widths.
    rim: Vec3,
    grid: (usize, usize),
    /// Width of a glazing bar.
    bar: f32,
    seed: u32,
    /// Chance that a pane has suffered.
    broken: f32,
}
impl Sash {
    fn lights(&self) -> Vec<Light> {
        let (nx, ny) = self.grid;
        let (a, b) = (vec2(self.lo.x + self.rim.x, self.lo.y + self.rim.z), vec2(self.hi.x - self.rim.x, self.hi.y - self.rim.y));
        let s = vec2((b.x - a.x - self.bar * (nx - 1) as f32) / nx as f32, (b.y - a.y - self.bar * (ny - 1) as f32) / ny as f32);
        let mut r = Rng::new(self.seed);
        let mut o = vec![];
        for j in 0..ny {
            for i in 0..nx {
                let lo = a + (s + self.bar) * vec2(i as f32, j as f32);
                let state = if r.chance(self.broken) { [Pane::Jagged, Pane::Jagged, Pane::Gone, Pane::Cracked][r.below(4)] } else { Pane::Whole };
                o.push(Light { lo, hi: lo + s, z: self.z, state, seed: r.u() });
            }
        }
        o
    }
    /// Stiles, rails, bars and the putty or bead round every pane.
    fn frame(&self, m: &mut Mesh, mat: M) {
        let (z, h) = (self.z, self.t * 0.5);
        let (a, b, k) = (self.lo, self.hi, self.rim);
        let e = 0.0018;
        board(m, vec3(a.x, a.y, z - h), vec3(a.x + k.x, b.y, z + h), e, false, mat);
        board(m, vec3(b.x - k.x, a.y, z - h), vec3(b.x, b.y, z + h), e, false, mat);
        board(m, vec3(a.x + k.x, a.y, z - h + 0.0003), vec3(b.x - k.x, a.y + k.z, z + h - 0.0003), e, true, mat);
        board(m, vec3(a.x + k.x, b.y - k.y, z - h + 0.0003), vec3(b.x - k.x, b.y, z + h - 0.0003), e, true, mat);
        let ls = self.lights();
        let fillet = self.bar * 0.34;
        for (i, l) in ls.iter().enumerate() {
            if i % self.grid.0 + 1 < self.grid.0 {
                board(m, vec3(l.hi.x + fillet, l.lo.y - self.bar * 0.5, z - h), vec3(l.hi.x + self.bar - fillet, l.hi.y + self.bar * 0.5, z + h * 0.94), 0.001, false, mat);
            }
            if i / self.grid.0 + 1 < self.grid.1 {
                board(m, vec3(l.lo.x - self.bar * 0.5, l.hi.y + fillet, z - h), vec3(l.hi.x + self.bar * 0.5, l.hi.y + self.bar - fillet, z + h * 0.93), 0.001, true, mat);
            }
            let mut f = Mesh::new();
            let mut p = vec![vec2(0.0, -0.001), vec2(0.0, 0.0035), vec2(0.0012, 0.005)];
            p.extend(arc(vec2(fillet, h * 0.25), fillet * 0.8, PI, FRAC_PI_2, 3));
            p.extend([vec2(fillet, h * 0.92), vec2(fillet + 0.001, h * 0.92)]);
            sweep(&mut f, &loop_xy(l.lo, l.hi, 0.0), true, Vec3::Z, &p, mat);
            m.add(&f, at(0.0, 0.0, z));
            m.add(&f, turn(vec3(l.lo.x + l.hi.x, 0.0, z), ry(PI)));
        }
    }
}

/// Fracture face of a broken edge: white, a couple of millimetres wide, catching any light.
fn edge_strip(m: &mut Mesh, a: Vec2, b: Vec2, z: f32) {
    let d = (b - a).normalize_or(Vec2::X).perp() * 0.00032;
    for s in [1.0f32, -1.0] {
        let zz = z + s * 0.0011;
        let q = [a - d, b - d, b + d, a + d].map(|p| m.vert(p.extend(zz), Vec3::Z * s, p));
        if s > 0.0 {
            m.tri(q[0], q[1], q[2], OPAL);
            m.tri(q[0], q[2], q[3], OPAL);
        } else {
            m.tri(q[0], q[2], q[1], OPAL);
            m.tri(q[0], q[3], q[2], OPAL);
        }
    }
}
/// Old drawn glass for a set of panes: slightly wavy, cracked, or down to the shards.
fn glaze(lights: &[Light]) -> Mesh {
    let mut m = Mesh::new();
    let g = M::Glass;
    for l in lights {
        let (lo, hi) = (l.lo - 0.003, l.hi + 0.003);
        let s = hi - lo;
        let mut r = Rng::new(l.seed);
        let wave = |p: Vec2| {
            let q = p * 9.0 + l.seed as f32 % 97.0;
            vec3((vnoise2(q, 0, 3) - 0.5) * 0.014, (vnoise2(q, 0, 4) - 0.5) * 0.014, 1.0).normalize()
        };
        if l.state == Pane::Gone {
            continue;
        }
        if l.state == Pane::Whole {
            let base = m.v.len() as u32;
            let n = 5;
            for j in 0..=n {
                for i in 0..=n {
                    let uv = vec2(i as f32, j as f32) / n as f32;
                    let p = lo + s * uv;
                    m.vert(p.extend(l.z), wave(p), p);
                }
            }
            for j in 0..n {
                for i in 0..n {
                    let a = base + j * (n + 1) + i;
                    m.tri(a, a + 1, a + n + 2, g);
                    m.tri(a, a + n + 2, a + n + 1, g);
                }
            }
            continue;
        }
        // walk the edge of the pane, corners included
        let hit = lo + s * vec2(r.range(0.25, 0.75), r.range(0.25, 0.75));
        let mut rim = vec![];
        for (a, b) in [(lo, vec2(hi.x, lo.y)), (vec2(hi.x, lo.y), hi), (hi, vec2(lo.x, hi.y)), (vec2(lo.x, hi.y), lo)] {
            rim.push(a);
            let step = if l.state == Pane::Cracked { 0.16 } else { 0.034 };
            let k = (a.distance(b) / step) as i32;
            for i in 1..k {
                rim.push(a.lerp(b, (i as f32 + r.range(-0.3, 0.3)) / k as f32));
            }
        }
        let n = rim.len();
        if l.state == Pane::Cracked {
            for i in 0..n {
                let tilt = vec3(r.gauss() * 0.008, r.gauss() * 0.008, 1.0).normalize();
                let dz = r.range(-0.0005, 0.0005);
                let q = [hit, rim[i], rim[(i + 1) % n]].map(|p| m.vert(p.extend(l.z + dz), tilt, p));
                m.tri(q[0], q[1], q[2], g);
                edge_strip(&mut m, hit, rim[i], l.z);
            }
            continue;
        }
        // how far each stretch of edge still reaches towards the blow
        let reach: Vec<(f32, f32)> = (0..n)
            .map(|i| {
                let base = (vnoise2(rim[i] * 11.0, 0, l.seed) * 1.5 - 0.38).clamp(0.0, 0.85);
                let j = if r.chance(0.35) { r.range(-0.30, 0.22) } else { 0.0 };
                (base.max(0.03), (base + j).clamp(0.02, 0.88))
            })
            .collect();
        for i in 0..n {
            let k = (i + 1) % n;
            let (p, q) = (rim[i], rim[k]);
            let (a, b) = (p.lerp(hit, reach[i].1), q.lerp(hit, reach[k].0));
            let v = [p, q, b, a].map(|p| m.vert(p.extend(l.z), wave(p), p));
            m.tri(v[0], v[1], v[2], g);
            m.tri(v[0], v[2], v[3], g);
            edge_strip(&mut m, a, b, l.z);
        }
    }
    m
}

fn sashes(w: f32, h: f32, variant: u32) -> Vec<Sash> {
    let x = w * 0.5;
    let seed = 400 + variant * 37 + (w * 100.0) as u32 * 3 + (h * 100.0) as u32;
    let n = |l: f32, s: f32, lo: usize| ((l / s).round() as usize).max(lo);
    match variant % 3 {
        0 => {
            // double-hung: the lower sash slides in front, and has dropped on one side
            let (a, b) = (vec2(-x + 0.052, 0.045), vec2(x - 0.052, h - 0.055));
            let mid = h * 0.5;
            let grid = (n(w - 0.2, 0.27, 2), n(mid, 0.36, 1));
            let k = Sash { lo: a, hi: b, z: 0.0, t: 0.044, rim: vec3(0.050, 0.042, 0.088), grid, bar: 0.024, seed, broken: 0.30 };
            vec![Sash { hi: vec2(b.x, mid + 0.021), z: -0.178, ..k }, Sash { lo: vec2(a.x, mid - 0.021), z: -0.226, rim: vec3(0.050, 0.052, 0.042), seed: seed + 9, broken: 0.24, ..k }]
        }
        1 => {
            // pair of casements under fixed lights
            let (a, b) = (vec2(-x + 0.050, 0.050), vec2(x - 0.050, h - 0.050));
            let tr = h * 0.70;
            let k = Sash { lo: a, hi: b, z: -0.200, t: 0.044, rim: vec3(0.048, 0.048, 0.070), grid: (n(x - 0.13, 0.26, 1), n(tr, 0.38, 2)), bar: 0.024, seed, broken: 0.28 };
            let top = (k.grid.0, n(h - tr, 0.40, 1));
            vec![
                Sash { hi: vec2(-0.032, tr - 0.030), ..k },
                Sash { lo: vec2(0.032, a.y), hi: vec2(b.x, tr - 0.030), seed: seed + 5, ..k },
                Sash { lo: vec2(a.x, tr + 0.030), hi: vec2(-0.032, b.y), rim: vec3(0.040, 0.040, 0.040), grid: top, seed: seed + 11, ..k },
                Sash { lo: vec2(0.032, tr + 0.030), rim: vec3(0.040, 0.040, 0.040), grid: top, seed: seed + 17, ..k },
            ]
        }
        // asylum pattern: one iron grid of panes too small to climb through
        _ => vec![Sash { lo: vec2(-x + 0.030, 0.030), hi: vec2(x - 0.030, h - 0.030), z: -0.205, t: 0.030, rim: vec3(0.030, 0.030, 0.036), grid: (n(w - 0.12, 0.205, 2), n(h - 0.12, 0.275, 3)), bar: 0.019, seed, broken: 0.26 }],
    }
}

/// Window in a deep reveal: 0 sash, 1 casements with top lights, 2 iron asylum grid. `w` x `h` is the
/// hole in the wall, centred on x, sill board top at y = 0, room face of the wall at z = 0, outside
/// face at z = -REVEAL. Panes are in `window_glass`.
pub fn window(w: f32, h: f32, variant: u32) -> Mesh {
    let mut m = Mesh::new();
    let x = w * 0.5;
    let v = variant % 3;
    let mat = if v == 2 { M::MetalPaint } else { WHITE };
    let ss = sashes(w, h, variant);
    for (i, s) in ss.iter().enumerate() {
        let mut f = Mesh::new();
        s.frame(&mut f, mat);
        // the glass goes with the frame, so any settling must stay inside the putty line
        let lean = if v == 0 && i == 0 { 0.0012 } else { 0.0 };
        m.add(&f, Affine3A::from_quat(rz(lean)));
    }
    // plaster reveal inside, brick outside, box frame between
    let (z1, z0) = (-0.145, -0.262);
    for (a, b, mt) in [(0.0f32, z1, M::PaintCream), (z0, -REVEAL, M::Brick)] {
        let d = a - b;
        m.quad(vec3(-x, 0.0, a), Vec3::NEG_Z * d, Vec3::Y * h, 0.4, mt);
        m.quad(vec3(x, 0.0, b), Vec3::Z * d, Vec3::Y * h, 0.4, mt);
        m.quad(vec3(-x, h, b), Vec3::Z * d, Vec3::X * w, 0.4, mt);
    }
    let t = if v == 2 { 0.032 } else { 0.056 };
    board(&mut m, vec3(-x, 0.0, z0), vec3(-x + t, h, z1), 0.002, false, mat);
    board(&mut m, vec3(x - t, 0.0, z0), vec3(x, h, z1), 0.002, false, mat);
    board(&mut m, vec3(-x + t, h - t, z0), vec3(x - t, h, z1), 0.002, true, mat);
    board(&mut m, vec3(-x + t, -0.010, z0), vec3(x - t, t * 0.85, z1), 0.004, true, mat);
    if v == 0 {
        // staff and parting beads that keep the sashes in their channels
        for s in [-1.0f32, 1.0] {
            for (z, k) in [(-0.150, 0.014), (-0.202, 0.009)] {
                let (a, b) = ((x - t) * s, (x - t - k) * s);
                board(&mut m, vec3(a.min(b), t * 0.8, z - 0.008), vec3(a.max(b), h - t, z + 0.006), 0.002, false, mat);
            }
        }
    }
    if v == 1 {
        board(&mut m, vec3(-0.030, t * 0.8, z0 + 0.02), vec3(0.030, h - t, z1 - 0.01), 0.003, false, mat);
        board(&mut m, vec3(-x + t, h * 0.70 - 0.028, z0 + 0.02), vec3(x - t, h * 0.70 + 0.028, z1 - 0.012), 0.003, true, mat);
    }
    // window board with a rounded nosing and returned horns, an apron below, a weathered sill outside
    board(&mut m, vec3(-x + 0.0005, -0.028, z1 - 0.01), vec3(x - 0.0005, 0.0, 0.004), 0.002, true, WHITE);
    let mut nose = vec![vec2(-0.028, 0.0), vec2(-0.028, 0.034)];
    nose.extend(arc(vec2(-0.014, 0.034), 0.014, PI, 0.0, 7));
    nose.push(vec2(0.0, 0.0));
    sweep(&mut m, &[vec3(-x - 0.045, 0.0, 0.0), vec3(x + 0.045, 0.0, 0.0)], false, Vec3::Z, &nose, WHITE);
    let apron = [vec2(-0.075, 0.0), vec2(-0.075, 0.010), vec2(-0.068, 0.014), vec2(-0.040, 0.014), vec2(-0.034, 0.020), vec2(-0.028, 0.020)];
    sweep(&mut m, &[vec3(-x - 0.025, 0.0, 0.0), vec3(x + 0.025, 0.0, 0.0)], false, Vec3::Z, &apron, WHITE);
    let mut sill = Mesh::new();
    sill.bevel_box(vec3(-x - 0.05, -0.085, -0.07), vec3(x + 0.05, 0.0, 0.07), 0.008, M::Concrete);
    sill.deform(|p| p + Vec3::Y * if p.y > -0.04 { p.z * 0.22 } else { 0.0 });
    m.add(&sill, at(0.0, -0.010, -REVEAL + 0.012));
    // ironmongery
    let zf = ss[0].z + ss[0].t * 0.5;
    match v {
        0 => {
            let y = h * 0.5 + 0.021;
            // fitch fastener on the meeting rail
            m.bevel_box(vec3(-0.032, y, zf - 0.032), vec3(0.032, y + 0.004, zf - 0.008), 0.001, M::Brass);
            spin(&mut m, at(0.0, y + 0.004, zf - 0.020), &[(0.011, 0.0), (0.009, 0.006), (0.006, 0.011), (0.0, 0.012)], 14, M::Brass);
            limb(&mut m, &curve(&[vec3(0.0, y + 0.010, zf - 0.020), vec3(0.022, y + 0.011, zf - 0.026), vec3(0.044, y + 0.012, zf - 0.040)], 4), &[vec2(0.0040, 0.0030); 9], Vec3::Y, 8, M::Brass);
            for s in [-1.0, 1.0] {
                // hook lifts
                let c = vec3(s * (x * 0.45), 0.090, zf);
                m.bevel_box(c - vec3(0.017, 0.012, 0.0), c + vec3(0.017, 0.024, 0.003), 0.001, M::Brass);
                limb(&mut m, &curve(&[c + vec3(0.0, 0.012, 0.002), c + vec3(0.0, 0.004, 0.014), c + vec3(0.0, 0.004, 0.026), c + vec3(0.0, 0.014, 0.030)], 4), &[vec2(0.013, 0.0024); 13], Vec3::Y, 10, M::Brass);
            }
            // sash cords: one still taut, the other parted long ago
            let top = h - 0.075;
            let xc = x - t - 0.010;
            m.tube(&[vec3(-xc, top, zf - 0.030), vec3(-xc, h * 0.5 + 0.03, zf - 0.030)], 0.0032, 7, M::Sheet);
            let cord = curve(&[vec3(xc, top, zf - 0.026), vec3(xc - 0.004, top - 0.10, zf - 0.020), vec3(xc - 0.014, top - 0.21, zf - 0.010), vec3(xc - 0.010, top - 0.30, zf - 0.012)], 6);
            m.tube(&cord, 0.0032, 7, M::Sheet);
            for k in 0..5 {
                let e = cord[cord.len() - 1];
                m.tube(&[e, e + vec3((k as f32 - 2.0) * 0.0025, -0.016 - 0.003 * (k % 3) as f32, 0.001 * k as f32)], 0.0006, 4, M::Sheet);
            }
            for s in [-1.0, 1.0] {
                let c = vec3(s * (x - t), top + 0.012, zf - 0.028);
                m.bevel_box(c - vec3(0.002, 0.040, 0.011), c + vec3(0.002, 0.020, 0.011), 0.0006, M::Brass);
                spin(&mut m, on(c - vec3(s * 0.014, 0.0, 0.0), Vec3::X * s), &[(0.0, 0.0), (0.015, 0.0), (0.012, 0.004), (0.015, 0.008), (0.0, 0.008)], 16, M::Brass);
            }
        }
        1 => {
            // cockspur fastener and stays on pins
            let y = h * 0.33;
            m.bevel_box(vec3(0.040, y - 0.045, zf), vec3(0.066, y + 0.045, zf + 0.004), 0.0012, M::Brass);
            limb(&mut m, &curve(&[vec3(0.053, y + 0.004, zf + 0.004), vec3(0.053, y - 0.010, zf + 0.018), vec3(0.050, y - 0.055, zf + 0.022), vec3(0.048, y - 0.098, zf + 0.016)], 5), &[vec2(0.0062, 0.0048); 16], Vec3::X, 10, M::Brass);
            for s in [-1.0f32, 1.0] {
                let a = vec3(s * 0.10, 0.092, zf + 0.012);
                let b = vec3(s * (x - 0.16), 0.074, zf + 0.030);
                limb(&mut m, &[a, a.lerp(b, 0.5), b], &[vec2(0.0065, 0.0022), vec2(0.0065, 0.0022), vec2(0.0050, 0.0022)], Vec3::Z, 8, M::Brass);
                for k in 1..5 {
                    spin(&mut m, on(a.lerp(b, k as f32 * 0.2) + vec3(0.0, 0.0, 0.0020), Vec3::Z), &[(0.0022, 0.0), (0.0, 0.0003)], 8, M::Void);
                }
                m.cylinder(vec3(a.x, a.y, zf), a, 0.004, 8, M::Brass);
                ring(&mut m, b + vec3(s * 0.010, 0.0, 0.0), Vec3::Z, 0.0095, 0.0024, 16, M::Brass);
            }
        }
        _ => {
            // a hopper of four panes let into the grid, with its pull and quadrant stays
            let l = ss[0].lights();
            let (nx, ny) = ss[0].grid;
            let i = (ny / 2) * nx + nx / 2 - 1;
            let (a, b) = (l[i].lo - 0.011, l[(i + nx + 1).min(l.len() - 1)].hi + 0.011);
            let p = [vec2(0.0, 0.0), vec2(0.0, 0.011), vec2(0.0015, 0.0125), vec2(0.0165, 0.0125), vec2(0.018, 0.011), vec2(0.018, 0.0)];
            sweep(&mut m, &loop_xy(a, b, zf - 0.001), true, Vec3::Z, &p, mat);
            let c = vec3((a.x + b.x) * 0.5, b.y + 0.010, zf + 0.010);
            m.bevel_box(c - vec3(0.011, 0.018, 0.0), c + vec3(0.011, 0.018, 0.005), 0.0015, M::Brass);
            ring(&mut m, c + vec3(0.0, -0.026, 0.008), vec3(0.0, 0.25, 1.0).normalize(), 0.017, 0.0028, 20, M::Brass);
        }
    }
    m
}
/// The panes that go with `window(w, h, variant)`, same origin. Give the object `vis::NO_SHADOW`.
pub fn window_glass(w: f32, h: f32, variant: u32) -> Mesh {
    glaze(&sashes(w, h, variant).iter().flat_map(|s| s.lights()).collect::<Vec<_>>())
}
/// Wrought bars for an opening `w` x `h`, y from 0, centred on x and z = 0. Set them at about z = -0.07
/// in a `window`, inside, or z = -0.30, outside.
pub fn window_bars(w: f32, h: f32) -> Mesh {
    let mut m = Mesh::new();
    let n = (w / 0.125).round().max(2.0) as i32;
    let mut r = Rng::new((w * 131.0 + h * 17.0) as u32);
    for i in 0..n {
        let x = (i as f32 + 0.5) / n as f32 * w - w * 0.5;
        // one has been worked at
        let bow = if i == n * 2 / 3 { 0.016 } else { 0.0 };
        let (dx, k) = (r.gauss() * 0.0012, r.range(0.0092, 0.0104));
        let pts: Vec<Vec3> = (0..=16).map(|j| j as f32 / 16.0).map(|t| vec3(x + dx + bow * (-((t - 0.36) * 9.0) * ((t - 0.36) * 9.0)).exp(), t * h, bow * 0.7 * (-((t - 0.36) * 9.0) * ((t - 0.36) * 9.0)).exp())).collect();
        m.tube(&pts, k, 10, M::Rust);
        for y in [0.0, h] {
            // run in with lead
            spin(&mut m, on(vec3(x, y, 0.0), if y > 0.0 { Vec3::NEG_Y } else { Vec3::Y }), &[(0.022, 0.0), (0.019, 0.003), (0.0115, 0.0055)], 12, M::Steel);
        }
    }
    let straps = if h > 1.5 { 3 } else { 2 };
    for j in 0..straps {
        let y = h * (j as f32 + 0.75) / (straps as f32 + 0.5);
        m.bevel_box(vec3(-w * 0.5, y - 0.020, -0.0045), vec3(w * 0.5, y + 0.020, 0.0045), 0.0015, M::Rust);
        for i in 0..n {
            let x = (i as f32 + 0.5) / n as f32 * w - w * 0.5;
            // the eye is swelled where the bar passes through
            spin(&mut m, at(x, y - 0.021, 0.0), &[(0.0108, 0.0), (0.0160, 0.004), (0.0168, 0.021), (0.0160, 0.038), (0.0108, 0.042)], 14, M::Rust);
        }
    }
    m
}

const FW: f32 = 1.0;
const FH: f32 = 2.4;
const FT: f32 = 0.050;
fn leaf_sash(left: bool) -> Sash {
    Sash { lo: vec2(0.0, 1.020), hi: vec2(FW, FH), z: 0.0, t: FT, rim: vec3(0.118, 0.122, 0.150), grid: (3, 4), bar: 0.026, seed: if left { 523 } else { 535 }, broken: 0.42 }
}
/// Front-door leaf 1.0 x 2.4 m, glazed above, panelled below, push bar on the +Z side and a pull on
/// the other. Hinge edge on the Y axis; the left leaf runs to +X, the right one to -X.
pub fn double_door_leaf(left: bool) -> Mesh {
    let mut m = Mesh::new();
    let h = FT * 0.5;
    let mat = GREEN;
    let s = leaf_sash(left);
    s.frame(&mut m, mat);
    let st = s.rim.x;
    // the stiles run on down past the sash
    board(&mut m, vec3(0.0, 0.010, -h), vec3(st, 1.021, h), 0.0018, false, mat);
    board(&mut m, vec3(FW - st, 0.010, -h), vec3(FW, 1.021, h), 0.0018, false, mat);
    board(&mut m, vec3(st, 0.010, -h + 0.0003), vec3(FW - st, 0.270, h - 0.0003), 0.0018, true, mat);
    let mid = 0.105;
    let c = FW * 0.5;
    board(&mut m, vec3(c - mid * 0.5, 0.270, -h + 0.0004), vec3(c + mid * 0.5, 1.021, h - 0.0004), 0.0016, false, mat);
    panel(&mut m, vec2(st, 0.270), vec2(c - mid * 0.5, 1.020), FT, None, mat);
    panel(&mut m, vec2(c + mid * 0.5, 0.270), vec2(FW - st, 1.020), FT, None, mat);
    // rebated meeting stile with a cover bead
    m.bevel_box(vec3(FW - 0.004, 0.012, if left { 0.002 } else { -h + 0.001 }), vec3(FW + 0.010, FH - 0.004, if left { h - 0.001 } else { -0.002 }), 0.0015, mat);
    let y = 1.095;
    // push bar: brass tube in cast brackets, polished by a century of palms in the middle
    for x in [0.105, FW - 0.105] {
        let mut b = Mesh::new();
        loft(&mut b, &[(0.0, 0.0), (0.004, 0.0), (0.006, -0.003)].map(|(z, e)| round_rect(Vec3::Z * z, Vec3::X, Vec3::Y, vec2(0.022 + e, 0.040 + e), 0.012, 4)), [false, true], 30.0, M::Brass);
        limb(&mut b, &curve(&[vec3(0.0, 0.0, 0.004), vec3(0.0, 0.002, 0.030), vec3(0.0, 0.0, 0.058)], 4), &[vec2(0.013, 0.013), vec2(0.011, 0.011), vec2(0.010, 0.010), vec2(0.010, 0.010), vec2(0.010, 0.010), vec2(0.011, 0.011), vec2(0.013, 0.013), vec2(0.016, 0.016), vec2(0.018, 0.018)], Vec3::Y, 12, M::Brass);
        for dy in [-0.029, 0.029] {
            screw(&mut b, vec3(0.0, dy, 0.0055), Vec3::Z, 0.0040, M::Brass);
        }
        m.add(&b, at(x, y, h));
    }
    let sag = |t: f32| -0.004 * (1.0 - (2.0 * t - 1.0) * (2.0 * t - 1.0));
    let bar: Vec<Vec3> = (0..=12).map(|i| i as f32 / 12.0).map(|t| vec3(lerp(0.062, FW - 0.062, t), y + sag(t), h + 0.060)).collect();
    m.tube(&bar, 0.0140, 16, M::Brass);
    for (x, s) in [(0.062, -1.0), (FW - 0.062, 1.0)] {
        spin(&mut m, on(vec3(x, y, h + 0.060), Vec3::X * s), &[(0.0155, -0.004), (0.0165, 0.001), (0.0130, 0.007), (0.0, 0.010)], 16, M::Brass);
    }
    // pull handle outside
    let px = FW - 0.060;
    let pull = bend(&[vec3(px, 1.05, -h), vec3(px, 1.05, -h - 0.052), vec3(px, 1.33, -h - 0.052), vec3(px, 1.33, -h)], 0.030, 6);
    m.tube(&pull, 0.0095, 14, M::Brass);
    for y in [1.05, 1.33] {
        spin(&mut m, on(vec3(px, y, -h), Vec3::NEG_Z), &[(0.024, 0.0), (0.023, 0.003), (0.013, 0.007), (0.0105, 0.012)], 18, M::Brass);
    }
    hinges(&mut m, &[0.24, 1.20, 2.16], FT, 0.127, M::Steel);
    m.add(&kick_plate(0.020, FW - 0.020, 0.024, 0.262, h, M::Steel), ID);
    fine(&mut m, 2.0);
    wear(&mut m, mat, &[(0.0, CREAM), (0.035, BARE)], 14.0, 0.0170, if left { 61 } else { 67 }, |p, n| {
        let glazed = p.y > 1.175 && p.x > 0.112 && p.x < FW - 0.112;
        if glazed || (p.z > 0.0 && p.y < 0.255 && p.x > 0.03) || n.y.abs() > 0.8 || p.z.abs() < 0.0238 && p.x > 0.004 && p.x < FW - 0.004 {
            return 1.0;
        }
        let shut = 0.32 * near(FW - p.x, 0.012) * (0.4 + 0.6 * near((p.y - 1.15).abs() - 0.25, 0.2));
        let kick = 0.27 * near((p.y - 0.275).abs(), 0.022) + if p.z < 0.0 { 0.24 * near(p.y - 0.02, 0.07) } else { 0.0 };
        let hand = 0.20 * near((p.y - y).abs() - 0.03, 0.03) * near((p.x - 0.5).abs() - 0.25, 0.1);
        let sill = 0.17 * near((p.y - 1.165).abs(), 0.012);
        let lift = 0.17 * smoothstep(0.55, 0.75, vnoise2(vec2(p.x * 2.7, p.y * 1.9) + 5.0, 0, 8));
        0.94 - 0.05 * edge(n) - shut - kick - hand - sill - lift
    });
    if left { m } else { m.transformed(Affine3A::from_scale(vec3(-1.0, 1.0, 1.0))) }
}
/// Glass for `double_door_leaf(left)`; give the object `vis::NO_SHADOW`.
pub fn double_door_glass(left: bool) -> Mesh {
    let g = glaze(&leaf_sash(left).lights());
    if left { g } else { g.transformed(Affine3A::from_scale(vec3(-1.0, 1.0, 1.0))) }
}

// ================================================================ heating and services

/// Cast-iron four-column radiator, 0.76 m high, about 0.062 m per section plus valves, standing on y = 0.
/// Long axis X, centred; 0.2 m deep. Feed pipe drops through the floor at the +X end.
pub fn radiator(sections: u32) -> Mesh {
    let n = sections.clamp(3, 40);
    let iron = M::MetalPaint;
    let pitch = 0.062;
    let mut s = Mesh::new();
    // one section: four slim columns between a crowned head and a foot
    let zs = [-0.069f32, -0.023, 0.023, 0.069];
    for z in zs {
        let ys = [0.085f32, 0.110, 0.150, 0.230, 0.420, 0.600, 0.660, 0.700, 0.722];
        let rs = [0.0225f32, 0.0190, 0.0160, 0.0148, 0.0143, 0.0148, 0.0162, 0.0195, 0.0225];
        let pts: Vec<Vec3> = ys.iter().map(|y| vec3(0.0, *y, z)).collect();
        let r: Vec<Vec2> = rs.iter().map(|r| vec2(*r, r * 1.08)).collect();
        limb(&mut s, &pts, &r, Vec3::Z, 9, iron);
    }
    for (y, sgn) in [(0.722f32, 1.0f32), (0.088, -1.0)] {
        // head: a ridge that dips between the columns
        let pts: Vec<Vec3> = (0..=14).map(|i| i as f32 / 14.0 * 0.176 - 0.088).map(|z| vec3(0.0, y + sgn * (0.006 * (z / 0.046 * TAU).cos().max(-0.6) - 0.012 * (z / 0.088).powi(4)), z)).collect();
        let r: Vec<Vec2> = pts.iter().map(|p| (1.0 - (p.z / 0.0925).powi(6)).max(0.06).sqrt()).map(|k| vec2(0.0262 * k, 0.0225 * k)).collect();
        limb(&mut s, &pts, &r, Vec3::Y, 10, iron);
        // nipple boss that joins it to its neighbours
        spin(&mut s, turn(vec3(-pitch * 0.5, y - sgn * 0.004, 0.0), rz(-FRAC_PI_2)), &[(0.0265, 0.0), (0.0275, 0.004), (0.0245, 0.012), (0.0245, pitch - 0.012), (0.0275, pitch - 0.004), (0.0265, pitch)], 12, iron);
    }
    let mut m = Mesh::new();
    let x0 = -pitch * (n - 1) as f32 * 0.5;
    let mut r = Rng::new(n * 91);
    for i in 0..n {
        // castings never line up exactly
        m.add(&s, turn(vec3(x0 + pitch * i as f32, 0.0, r.gauss() * 0.0008), ry(r.gauss() * 0.006)));
    }
    for i in [0, n - 1] {
        for z in [-0.069f32, 0.069] {
            let x = x0 + pitch * i as f32;
            limb(&mut m, &curve(&[vec3(x, 0.095, z), vec3(x, 0.050, z * 1.06), vec3(x, 0.018, z * 1.22), vec3(x, 0.004, z * 1.26)], 4), &(0..13).map(|k| k as f32 / 12.0).map(|t| Vec2::splat(lerp(0.0215, 0.0165, (t * 1.5).min(1.0)) + 0.008 * smoothstep(0.75, 1.0, t))).collect::<Vec<_>>(), Vec3::Z, 10, iron);
        }
    }
    let (xl, xr) = (x0 - pitch * 0.5, -x0 + pitch * 0.5);
    // blank plugs, air vent
    for (x, y, d) in [(xl, 0.092, -1.0f32), (xl, 0.718, -1.0), (xr, 0.718, 1.0)] {
        hex(&mut m, vec3(x, y, 0.0), Vec3::X * d, 0.0215, 0.009, iron);
    }
    m.cylinder(vec3(xl - 0.008, 0.718, 0.0), vec3(xl - 0.022, 0.718, 0.0), 0.0050, 8, M::Brass);
    // angle valve: union, body, bonnet, spoked wheel
    let c = vec3(xr + 0.062, 0.092, 0.0);
    hex(&mut m, vec3(xr, 0.092, 0.0), Vec3::X, 0.0225, 0.010, iron);
    m.cylinder(vec3(xr + 0.008, 0.092, 0.0), c, 0.0125, 14, M::Brass);
    hex(&mut m, vec3(xr + 0.020, 0.092, 0.0), Vec3::X, 0.0200, 0.017, M::Brass);
    m.sphere(c, 0.0215, 16, M::Brass);
    spin(&mut m, Affine3A::from_translation(c), &[(0.0130, 0.008), (0.0150, 0.022), (0.0190, 0.026), (0.0190, 0.034), (0.0120, 0.036), (0.0075, 0.052), (0.0065, 0.074), (0.0, 0.075)], 14, M::Brass);
    ring(&mut m, c + Vec3::Y * 0.074, vec3(0.05, 1.0, 0.03).normalize(), 0.030, 0.0056, 28, iron);
    for k in 0..4 {
        let a = 0.4 + k as f32 * FRAC_PI_2;
        limb(&mut m, &[c + Vec3::Y * 0.070, c + vec3(a.cos() * 0.016, 0.071, a.sin() * 0.016), c + vec3(a.cos() * 0.030, 0.074, a.sin() * 0.030)], &[vec2(0.0042, 0.0032); 3], Vec3::Y, 7, iron);
    }
    // tail through the floor, with its plate
    pipe(&mut m, &[c, vec3(c.x, -0.02, 0.0)], 0.0135, M::Rust);
    hex(&mut m, c - Vec3::Y * 0.040, Vec3::Y, 0.0195, 0.018, M::Brass);
    spin(&mut m, at(c.x, 0.0, 0.0), &[(0.036, 0.0), (0.035, 0.003), (0.022, 0.008), (0.0145, 0.009)], 20, M::Steel);
    m
}

/// Cut long straights into spans of at most `step`, so a run can be warped (the `twist` set).
fn split(pts: &[Vec3], step: f32) -> Vec<Vec3> {
    let spans = pts.windows(2).flat_map(|w| {
        let n = (w[0].distance(w[1]) / step).ceil().max(1.0) as usize;
        (0..n).map(move |i| w[0].lerp(w[1], i as f32 / n as f32))
    });
    spans.chain(pts.last().copied()).collect()
}

/// Pipe of radius `r` along `pts` with rounded bends and a socket at both ends of every straight.
pub fn pipe(m: &mut Mesh, pts: &[Vec3], r: f32, mat: M) {
    let seg = if r > 0.03 { 18 } else { 12 };
    m.tube(&split(&bend(pts, r * 3.0, 6), 0.5), r, seg, mat);
    let sock = |m: &mut Mesh, p: Vec3, d: Vec3| {
        spin(m, on(p, d), &[(r, -0.001), (r * 1.22, 0.001), (r * 1.26, r * 0.35), (r * 1.17, r * 0.5), (r * 1.17, r * 1.7), (r * 1.26, r * 1.85), (r * 1.22, r * 2.2), (r, r * 2.25)], seg, mat);
    };
    for (i, w) in pts.windows(2).enumerate() {
        let l = w[0].distance(w[1]);
        let d = (w[1] - w[0]) / l.max(1e-6);
        if i > 0 {
            sock(m, w[0] + d * (r * 3.0).min(l * 0.49), d);
        }
        if i + 2 < pts.len() {
            sock(m, w[1] - d * (r * 3.0).min(l * 0.49), -d);
        }
        let n = (l / 2.9) as i32;
        for k in 1..=n {
            sock(m, w[0] + d * (l * (k as f32 - 0.35) / n as f32), d);
        }
    }
}

/// Bandaged and plastered lagging round a straight pipe along Z, torn open between `gap.0` and `gap.1`.
fn lagging(c: Vec2, r: f32, z0: f32, z1: f32, gap: (f32, f32), seed: u32) -> Mesh {
    let mut m = Mesh::new();
    let seg = 20;
    let part = |m: &mut Mesh, a: f32, b: f32, rag_a: bool, rag_b: bool| {
        let n = ((b - a) / 0.034).ceil().max(2.0) as usize;
        let rings: Vec<Vec<Vec3>> = (0..=n)
            .map(|k| {
                let t = k as f32 / n as f32;
                (0..seg)
                    .map(|i| {
                        let th = i as f32 / seg as f32 * TAU;
                        let dir = vec2(th.cos(), th.sin());
                        // frayed ends run back unevenly
                        let f = 0.050 * vnoise2(dir * 1.1 + seed as f32, 0, seed) + 0.012 * vnoise2(dir * 4.0, 0, seed + 3);
                        let z = lerp(a, b, t) + if rag_a { f * near(t * (b - a), 0.06) } else { 0.0 } - if rag_b { f * near((1.0 - t) * (b - a), 0.06) } else { 0.0 };
                        let wrap = (z / 0.085 + i as f32 / seg as f32).rem_euclid(1.0);
                        let lump = fbm3(vec3(dir.x, dir.y, z * 3.0) * 1.7, 3, seed + 1) - 0.5;
                        // water has pulled it down at the belly
                        let sag = 0.010 * (-dir.y).max(0.0) * vnoise2(vec2(z * 1.3, 0.0), 0, seed + 2);
                        // plaster crumbles thin towards the tear
                        let end = if rag_a { near(t * (b - a), 0.030) } else { 0.0 } + if rag_b { near((1.0 - t) * (b - a), 0.030) } else { 0.0 };
                        let q = c + dir * (r * (1.0 - 0.22 * end) + 0.0035 * wrap + 0.012 * lump + sag);
                        q.extend(z)
                    })
                    .collect()
            })
            .collect();
        loft(m, &rings, [true, true], 60.0, M::Plaster);
    };
    part(&mut m, z0, gap.0, false, true);
    part(&mut m, gap.1, z1, true, false);
    // strips that have let go
    let mut strips = Mesh::new();
    let mut g = Rng::new(seed + 5);
    for k in 0..3 {
        let z = if k % 2 == 0 { gap.0 - 0.02 } else { gap.1 + 0.02 } + g.range(-0.03, 0.03);
        let (l, x) = (g.range(0.07, 0.24), g.range(-0.6, 0.6) * r);
        let w = g.range(0.030, 0.055);
        let sw = g.range(-0.05, 0.05);
        let y0 = c.y - r * 0.80;
        let pts = curve(&[vec3(c.x + x, y0 + 0.004, z), vec3(c.x + x * 1.1, y0 - l * 0.35, z + sw * 0.3), vec3(c.x + x + sw * 0.4, y0 - l * 0.7, z + sw), vec3(c.x + x + sw * 0.2, y0 - l, z + sw * 0.7)], 4);
        let base = strips.v.len() as u32;
        for (i, p) in pts.iter().enumerate() {
            let a = k as f32 + i as f32 * 0.22 * sw.signum();
            let d = vec3(a.cos(), 0.0, a.sin()) * w * 0.5 * (1.0 - 0.6 * (i as f32 / pts.len() as f32));
            strips.vert(*p - d, Vec3::Z, vec2(0.0, i as f32 * 0.03));
            strips.vert(*p + d, Vec3::Z, vec2(w, i as f32 * 0.03));
        }
        for i in 0..pts.len() as u32 - 1 {
            let a = base + i * 2;
            strips.tri(a, a + 1, a + 3, M::Mattress);
            strips.tri(a, a + 3, a + 2, M::Mattress);
        }
    }
    strips.smooth(60.0);
    m.add(&backed(strips, M::Mattress), ID);
    m
}

/// Services along a corridor ceiling: runs along Z, centred, hanging from y = 0 to about -0.33, 0.42 m
/// wide. A lagged main, a rusted branch, a small gas pipe and a conduit on trapeze hangers.
pub fn ceiling_pipes(len: f32) -> Mesh {
    let mut m = Mesh::new();
    let l = len * 0.5;
    let mut r = Rng::new((len * 100.0) as u32);
    let main = vec2(-0.105, -0.205);
    m.tube(&split(&[main.extend(-l), main.extend(l)], 0.5), 0.030, 14, M::Rust);
    let g = -l + len * r.range(0.35, 0.6);
    m.add(&lagging(main, 0.057, -l, l, (g, g + r.range(0.22, 0.45)), 800 + len as u32), ID);
    let mut z = -l + 0.25;
    while z < l {
        // tin bands with a folded clip
        if (z - g).abs() > 0.5 {
            spin(&mut m, turn(main.extend(z), rx(FRAC_PI_2)), &[(0.0605, -0.011), (0.0645, -0.010), (0.0645, 0.010), (0.0605, 0.011)], 22, M::Steel);
            m.bevel_box(vec3(main.x - 0.007, main.y + 0.062, z - 0.012), vec3(main.x + 0.007, main.y + 0.070, z + 0.012), 0.002, M::Steel);
        }
        z += r.range(0.55, 0.75);
    }
    let mut branch = Mesh::new();
    pipe(&mut branch, &[vec3(0.030, -0.236, -l), vec3(0.030, -0.236, l)], 0.0215, M::Rust);
    pipe(&mut branch, &[vec3(0.100, -0.243, -l), vec3(0.100, -0.243, l)], 0.0135, M::MetalPaint);
    pipe(&mut branch, &[vec3(0.150, -0.247, -l), vec3(0.150, -0.247, l)], 0.0100, M::Steel);
    m.add(&branch, ID);
    let n = (len / 1.7).ceil().max(1.0);
    let step = len / n;
    for i in 0..n as i32 {
        let z = -l + (i as f32 + 0.5) * step;
        // angle iron on two drop rods
        let y = -0.258;
        m.bevel_box(vec3(-0.205, y - 0.0045, z - 0.018), vec3(0.205, y, z + 0.018), 0.001, M::Rust);
        m.bevel_box(vec3(-0.205, y - 0.036, z + 0.0135), vec3(0.205, y, z + 0.018), 0.001, M::Rust);
        for x in [-0.190, 0.190] {
            m.cylinder(vec3(x, y - 0.030, z), vec3(x, 0.0, z), 0.0050, 8, M::Rust);
            hex(&mut m, vec3(x, y - 0.0045, z), Vec3::NEG_Y, 0.0105, 0.008, M::Rust);
            hex(&mut m, vec3(x, y, z), Vec3::Y, 0.0105, 0.008, M::Rust);
            m.bevel_box(vec3(x - 0.030, -0.006, z - 0.022), vec3(x + 0.030, 0.0, z + 0.022), 0.0015, M::Rust);
        }
        // saddles over the small pipes
        for (x, r) in [(0.030, 0.0215), (0.100, 0.0135), (0.150, 0.0100f32)] {
            let yy = y + r;
            let u: Vec<Vec3> = (0..=10).map(|k| k as f32 / 10.0 * PI).map(|a| vec3(x + a.cos() * (r + 0.002), yy + a.sin() * (r + 0.002), z)).collect();
            m.tube(&[vec![vec3(x + r + 0.002, y - 0.014, z)], u, vec![vec3(x - r - 0.002, y - 0.014, z)]].concat(), 0.0026, 6, M::Rust);
        }
    }
    m
}
/// Two heating pipes along X on a wall: backs on z = 0, lower pipe at y = 0, upper at y = 0.115.
pub fn wall_pipes(len: f32) -> Mesh {
    let mut m = Mesh::new();
    let l = len * 0.5;
    for (y, r) in [(0.0, 0.0215), (0.115, 0.0170f32)] {
        let z = 0.052;
        pipe(&mut m, &[vec3(-l, y, z), vec3(l, y, z)], r, M::MetalPaint);
        let n = (len / 1.25).ceil().max(1.0) as i32;
        for i in 0..n {
            // school-board bracket: rose, stem, hinged ring
            let x = -l + (i as f32 + 0.5) / n as f32 * len + 0.03 * (y * 40.0).sin();
            spin(&mut m, on(vec3(x, y, 0.0), Vec3::Z), &[(0.024, 0.0), (0.023, 0.003), (0.010, 0.006), (0.0065, 0.010), (0.0065, z - r)], 14, M::MetalPaint);
            spin(&mut m, turn(vec3(x, y, z), rz(-FRAC_PI_2)), &[(r, -0.0095), (r + 0.0045, -0.0090), (r + 0.0045, 0.0090), (r, 0.0095)], 18, M::MetalPaint);
            for s in [-1.0, 1.0] {
                m.bevel_box(vec3(x - 0.008, y + s * (r + 0.009) - 0.006, z - 0.006), vec3(x + 0.008, y + s * (r + 0.009) + 0.006, z + 0.006), 0.001, M::MetalPaint);
                screw(&mut m, vec3(x, y + s * (r + 0.009), z + 0.006), Vec3::Z, 0.0040, M::Rust);
            }
        }
    }
    m
}
/// Lead-sheathed cables clipped along a wall: along X, centred, backs on z = 0, about y = -0.06..0.06,
/// with a junction box a third of the way along and one dead tail hanging from it.
pub fn cable_run(len: f32) -> Mesh {
    let mut m = Mesh::new();
    let l = len * 0.5;
    let mut r = Rng::new((len * 77.0) as u32 + 3);
    let bx = -l + len / 3.0;
    let clips: Vec<f32> = (0..=(len / 0.42) as i32).map(|i| -l + 0.10 + i as f32 * 0.42 + r.range(-0.05, 0.05)).filter(|x| *x < l - 0.03 && (x - bx).abs() > 0.12).collect();
    for (k, (y, rad)) in [(0.030, 0.0062), (0.014, 0.0050), (-0.003, 0.0068f32)].into_iter().enumerate() {
        let mut pts = vec![vec3(-l, y, rad + 0.001)];
        for (i, x) in clips.iter().enumerate() {
            pts.push(vec3(*x, y, rad + 0.001));
            if let Some(n) = clips.get(i + 1) {
                // hangs off the wall between clips, one span badly
                let d = if i == 2 && k == 2 { 0.055 } else { r.range(0.002, 0.011) };
                pts.push(vec3((x + n) * 0.5, y - d, rad + 0.001 + d * 0.35));
            }
        }
        pts.push(vec3(l, y, rad + 0.001));
        m.tube(&curve(&pts, 5), rad, 9, if k == 1 { M::Rubber } else { M::Steel });
        for x in &clips {
            let w = 0.0060;
            let u: Vec<Vec3> = (0..=8).map(|j| j as f32 / 8.0 * PI).map(|a| vec3(*x, y + a.cos() * (rad + 0.0012), 0.001 + a.sin() * (2.0 * rad + 0.001))).collect();
            let n = u.len();
            limb(&mut m, &u, &vec![vec2(w, 0.0008); n], Vec3::X.cross(Vec3::Y), 6, M::Steel);
            m.bevel_box(vec3(x - w, y - rad - 0.014, 0.0), vec3(x + w, y - rad, 0.0016), 0.0004, M::Steel);
            screw(&mut m, vec3(*x, y - rad - 0.008, 0.0014), Vec3::Z, 0.0028, M::Brass);
        }
    }
    spin(&mut m, on(vec3(bx, 0.014, 0.0), Vec3::Z), &[(0.044, 0.0), (0.044, 0.026), (0.0435, 0.027), (0.0455, 0.028), (0.0450, 0.033), (0.0400, 0.0365), (0.0, 0.038)], 28, M::Bakelite);
    for s in [-1.0, 1.0] {
        screw(&mut m, vec3(bx + s * 0.033, 0.014, 0.0368), Vec3::Z, 0.0036, M::Brass);
    }
    let tail = curve(&[vec3(bx + 0.006, -0.026, 0.014), vec3(bx + 0.010, -0.080, 0.016), vec3(bx + 0.026, -0.190, 0.024), vec3(bx + 0.012, -0.280, 0.040)], 6);
    m.tube(&tail, 0.0040, 8, M::Rubber);
    let e = tail[tail.len() - 1];
    for (a, c) in [(-0.004, M::Brass), (0.004, M::Brass)] {
        m.tube(&curve(&[e, e + vec3(a, -0.014, 0.003), e + vec3(a * 2.4, -0.026, 0.002)], 3), 0.0010, 5, c);
    }
    m
}

// ================================================================ lamps

/// Centre of the glass of `ceiling_lamp_bulb`, from the ceiling point.
pub const LAMP_BULB: Vec3 = vec3(0.0, -0.862, 0.0);
/// Enamelled dome shade on a flex, hanging 0.9 m from the origin. Green outside, white inside, chipped.
pub fn ceiling_lamp() -> Mesh {
    let mut m = Mesh::new();
    // rose
    spin(&mut m, turn(Vec3::ZERO, rx(PI)), &[(0.043, 0.0), (0.043, 0.006), (0.036, 0.012), (0.036, 0.022), (0.030, 0.030), (0.010, 0.036), (0.006, 0.044), (0.0, 0.044)], 24, M::Bakelite);
    // twisted flex, not quite straight
    let top = -0.040;
    let end = -0.735;
    for s in [0.0, PI] {
        let pts: Vec<Vec3> = (0..=90)
            .map(|i| i as f32 / 90.0)
            .map(|t| {
                let a = t * 58.0 + s;
                let w = 0.0016 * (t * PI).sin();
                vec3(w + a.cos() * 0.0024, lerp(top, end, t), a.sin() * 0.0024)
            })
            .collect();
        m.tube(&pts, 0.0023, 6, M::ClothDark);
    }
    // lampholder: bakelite skirt, brass cap and shade ring
    spin(&mut m, at(0.0, end - 0.052, 0.0), &[(0.0, 0.002), (0.0140, 0.002), (0.0165, 0.0), (0.0175, 0.004), (0.0175, 0.024), (0.0140, 0.030), (0.0140, 0.042), (0.0100, 0.050), (0.0045, 0.054), (0.0040, 0.064), (0.0, 0.064)], 20, M::Bakelite);
    for k in 0..2 {
        let y = end - 0.024 - 0.016 * k as f32;
        spin(&mut m, at(0.0, y, 0.0), &[(0.0130, 0.0), (0.0225, 0.002), (0.0225, 0.007), (0.0130, 0.009)], 20, if k == 0 { M::Brass } else { M::Bakelite });
    }
    spin(&mut m, at(0.0, end - 0.080, 0.0), &[(0.0125, 0.0), (0.0130, 0.028)], 16, M::Brass);
    // shade, spun from sheet iron: gallery, dome, flared brim with a rolled edge
    let y = end - 0.032;
    let out = [(0.1720, -0.1290), (0.1700, -0.1255), (0.1500, -0.1150), (0.1330, -0.1010), (0.1180, -0.0800), (0.1010, -0.0560), (0.0790, -0.0350), (0.0560, -0.0200), (0.0400, -0.0120), (0.0360, -0.0040), (0.0345, 0.0080), (0.0290, 0.0125), (0.0170, 0.0130)];
    let inn: Vec<(f32, f32)> = out.iter().rev().map(|(r, y)| (r - 0.0008, y - 0.0016)).collect();
    let mut shade = Mesh::new();
    spin(&mut shade, ID, &out, 48, M::MetalPaint);
    spin(&mut shade, ID, &inn, 48, M::Enamel);
    ring(&mut shade, vec3(0.0, -0.1290, 0.0), Vec3::Y, 0.1715, 0.0024, 48, M::Enamel);
    // knocked by a ladder once
    shade.deform(|p| {
        let k = (-(p - vec3(0.13, -0.10, 0.10)).length_squared() / 0.0020).exp();
        p - vec3(0.010, -0.004, 0.008) * k
    });
    m.add(&shade, turn(vec3(0.0, y, 0.0), rz(0.035) * rx(-0.02)));
    m
}
/// The lamp's 60 W bulb, lit. Put it in its own object with a `glow` light and `vis::NO_SHADOW`.
pub fn ceiling_lamp_bulb() -> Mesh {
    let mut m = Mesh::new();
    let c = LAMP_BULB.y;
    let mut prof: Vec<(f32, f32)> = (0..=10).map(|i| -FRAC_PI_2 + i as f32 / 10.0 * (FRAC_PI_2 + 0.65)).map(|a| (a.cos().max(0.0) * 0.0300, c + a.sin() * 0.0300)).collect();
    prof[0].0 = 0.0;
    prof.extend([(0.0190, c + 0.0285), (0.0150, c + 0.0400), (0.0128, c + 0.0500), (0.0125, c + 0.0560), (0.0, c + 0.0560)]);
    m.lathe(&prof, 24, M::BulbWarm);
    m
}

/// Twin 1.2 m tube fitting along Z, hanging from y = 0 to -0.11. `broken`: one end has come down, a
/// tube is missing and the ballast hangs out.
pub fn fluorescent(broken: bool) -> Mesh {
    let mut m = Mesh::new();
    let l = 0.625;
    let e = M::Enamel;
    // folded steel spine and reflector wings, as one section extruded along Z
    let sec = [vec2(-0.105, -0.034), vec2(-0.107, -0.030), vec2(-0.050, -0.020), vec2(-0.044, -0.003), vec2(-0.040, 0.0), vec2(0.040, 0.0), vec2(0.044, -0.003), vec2(0.050, -0.020), vec2(0.107, -0.030), vec2(0.105, -0.034), vec2(0.046, -0.026), vec2(0.040, -0.044), vec2(-0.040, -0.044), vec2(-0.046, -0.026)];
    let rings: Vec<Vec<Vec3>> = (0..=10).map(|i| i as f32 / 10.0 * 2.0 * l - l).map(|z| sec.iter().rev().map(|p| p.extend(z)).collect()).collect();
    let mut body = Mesh::new();
    loft(&mut body, &rings, [false, false], 25.0, e);
    for s in [-1.0f32, 1.0] {
        // end caps and lampholders
        body.bevel_box(vec3(-0.046, -0.045, s * l - 0.0015), vec3(0.046, 0.0, s * l + 0.0015), 0.001, e);
        for x in [-0.052, 0.052] {
            let z = s * (l - 0.010);
            body.bevel_box(vec3(x - 0.011, -0.079, z - 0.0055), vec3(x + 0.011, -0.022, z + 0.0055), 0.003, OPAL);
            spin(&mut body, on(vec3(x, -0.066, z - s * 0.005), Vec3::Z * -s), &[(0.0130, 0.0), (0.0125, 0.004), (0.0, 0.0045)], 14, OPAL);
        }
    }
    for x in [-0.052, 0.052] {
        // starters
        spin(&mut body, turn(vec3(x * 0.42, -0.044, -0.30 + x), rx(PI)), &[(0.0105, 0.0), (0.0105, 0.026), (0.0090, 0.029), (0.0, 0.029)], 14, if x < 0.0 { OPAL } else { M::Steel });
    }
    for z in [-0.42, 0.0, 0.42] {
        screw(&mut body, vec3(0.0, -0.044, z), Vec3::NEG_Y, 0.0042, M::Steel);
    }
    // the fitting's own tubes are elsewhere; these are the metal end caps they seat in
    let caps = |m: &mut Mesh, x: f32| {
        for s in [-1.0f32, 1.0] {
            spin(m, on(vec3(x, -0.066, s * (l - 0.012)), Vec3::Z * -s), &[(0.0, 0.0), (0.0180, 0.0), (0.0193, 0.002), (0.0193, 0.018), (0.0188, 0.020)], 18, M::Steel);
        }
    };
    if !broken {
        caps(&mut body, -0.052);
        caps(&mut body, 0.052);
        m.add(&body, ID);
        for z in [-0.40, 0.40] {
            m.cylinder(vec3(0.0, -0.001, z), vec3(0.0, 0.004, z), 0.030, 16, M::Steel);
        }
        return m;
    }
    // a dead tube still clings to one side, blackened at the ends
    caps(&mut body, -0.052);
    let z = l - 0.032;
    body.cylinder(vec3(-0.052, -0.066, -z), vec3(-0.052, -0.066, z), 0.0188, 18, OPAL);
    for s in [-1.0f32, 1.0] {
        spin(&mut body, on(vec3(-0.052, -0.066, s * z), Vec3::Z * -s), &[(0.0190, 0.0), (0.0190, 0.030)], 18, M::Bakelite);
    }
    // ballast swung out on its wires
    let mut wires = |a: Vec3, b: Vec3, d: f32, mat: M| body.tube(&curve(&[a, a.lerp(b, 0.35) - Vec3::Y * d, b], 8), 0.0016, 6, mat).is_empty();
    wires(vec3(0.030, -0.030, 0.34), vec3(0.010, -0.215, 0.29), 0.05, M::Rubber);
    wires(vec3(0.020, -0.030, 0.10), vec3(0.016, -0.215, 0.27), 0.09, M::Brass);
    wires(vec3(-0.010, -0.030, 0.42), vec3(0.055, -0.330, 0.47), 0.02, M::Rubber);
    let mut b = Mesh::new();
    b.bevel_box(vec3(-0.021, -0.017, -0.075), vec3(0.021, 0.017, 0.075), 0.003, M::MetalPaint);
    for s in [-1.0, 1.0] {
        b.bevel_box(vec3(-0.010, -0.0015, s * 0.085 - 0.012), vec3(0.010, 0.0015, s * 0.085 + 0.012), 0.0006, M::Steel);
    }
    body.add(&b, turn(vec3(0.012, -0.245, 0.235), rx(-0.75) * rz(0.3)));
    // hinge about the +Z end, which still holds
    m.add(&body, at(0.0, 0.0, l) * Affine3A::from_quat(rx(-0.34) * rz(0.09)) * at(0.0, -0.004, -l));
    // what is left at the end that let go
    m.bevel_box(vec3(-0.030, -0.004, -0.44), vec3(0.030, 0.0, -0.36), 0.001, M::Steel);
    m.tube(&curve(&[vec3(0.0, -0.002, -0.40), vec3(0.012, -0.10, -0.42), vec3(-0.006, -0.22, -0.40), vec3(0.010, -0.36, -0.44)], 7), 0.0040, 8, M::Rubber);
    m
}
/// The two lit tubes of `fluorescent(false)`. Own object, `glow` light, `vis::NO_SHADOW`.
pub fn fluorescent_tubes() -> Mesh {
    let mut m = Mesh::new();
    for x in [-0.052, 0.052] {
        m.cylinder(vec3(x, -0.066, -0.594), vec3(x, -0.066, 0.594), 0.0188, 20, M::BulbCold);
    }
    m
}

// ================================================================ television

/// Centre of the picture surface of `crt_tv` (its foremost point).
pub const TV_SCREEN: Vec3 = vec3(-0.072, 1.0245, 0.194);
/// Half width and half height of the visible picture.
pub const TV_HALF: Vec2 = vec2(0.200, 0.156);
/// Superellipse in the plane z; the corners tighten as `e` grows.
fn squircle(c: Vec3, half: Vec2, e: f32, n: usize) -> Vec<Vec3> {
    (0..n)
        .map(|i| {
            let (s, k) = ((i as f32 + 0.5) / n as f32 * TAU).sin_cos();
            c + vec3(half.x * k.signum() * k.abs().powf(2.0 / e), half.y * s.signum() * s.abs().powf(2.0 / e), 0.0)
        })
        .collect()
}
/// Forward bulge of the tube face at an offset from its centre, relative to TV_SCREEN.z.
fn tube_z(d: Vec2) -> f32 {
    -0.034 * d.length_squared() / TV_HALF.length_squared()
}
/// Convex picture surface of `crt_tv` (M::Screen; uv 0..1, v downwards), same origin as the set.
pub fn crt_screen() -> Mesh {
    let mut m = Mesh::new();
    let (rings, n) = (14u32, 64u32);
    let uv = |d: Vec2| (vec2(d.x, -d.y) / (TV_HALF * 2.0) + 0.5).clamp(Vec2::ZERO, Vec2::ONE);
    let put = |m: &mut Mesh, d: Vec2| {
        let g = -2.0 * 0.034 / TV_HALF.length_squared();
        let nrm = vec3(-g * d.x, -g * d.y, 1.0).normalize();
        m.vert(TV_SCREEN + d.extend(tube_z(d)), nrm, uv(d))
    };
    let c = put(&mut m, Vec2::ZERO);
    let rim: Vec<Vec2> = squircle(Vec3::ZERO, TV_HALF + 0.004, 5.0, n as usize).iter().map(|p| p.truncate()).collect();
    for r in 1..=rings {
        let t = r as f32 / rings as f32;
        for p in &rim {
            put(&mut m, *p * t);
        }
        for i in 0..n {
            let j = (i + 1) % n;
            let o = |r: u32, i: u32| c + 1 + (r - 1) * n + i;
            if r == 1 {
                m.tri(c, o(1, i), o(1, j), M::Screen);
            } else {
                m.tri(o(r - 1, i), o(r, i), o(r, j), M::Screen);
                m.tri(o(r - 1, i), o(r, j), o(r - 1, j), M::Screen);
            }
        }
    }
    m
}

/// Fluted knob on a panel: radius `r`, axis +Z, brass inlay, pointer turned by `a`.
fn knob(r: f32, h: f32, a: f32) -> Mesh {
    let mut m = Mesh::new();
    let flutes = if r > 0.015 { 26.0 } else { 16.0 };
    let n = if r > 0.015 { 78 } else { 32 };
    let round = |rr: f32, z: f32, f: f32| -> Vec<Vec3> { (0..n).map(|i| i as f32 / n as f32 * TAU).map(|t| (Vec2::from_angle(t) * rr * (1.0 + f * (t * flutes).cos())).extend(z)).collect() };
    let k = M::Bakelite;
    loft(&mut m, &[round(r, 0.0, 0.0), round(r, h * 0.12, 0.0), round(r * 0.94, h * 0.20, 0.0), round(r * 0.84, h * 0.24, 0.020), round(r * 0.80, h * 0.88, 0.020), round(r * 0.75, h, 0.006), round(r * 0.62, h, 0.0), round(r * 0.60, h * 0.94, 0.0)], [false, true], 34.0, k);
    spin(&mut m, on(vec3(0.0, 0.0, h * 0.94), Vec3::Z), &[(r * 0.595, 0.0), (r * 0.56, r * 0.03), (r * 0.10, r * 0.05), (0.0, r * 0.05)], 24, M::Brass);
    let mut p = Mesh::new();
    p.bevel_box(vec3(-r * 0.045, r * 0.64, h * 0.97), vec3(r * 0.045, r * 0.80, h * 1.03), r * 0.02, OPAL);
    m.add(&p, Affine3A::from_quat(rz(a)));
    m
}
/// Castor with its wheel swivelled by `a`; top plate at y = 0.075.
fn castor(a: f32) -> Mesh {
    let mut m = Mesh::new();
    m.cylinder(vec3(0.0, 0.058, 0.0), vec3(0.0, 0.080, 0.0), 0.0075, 10, M::Steel);
    let mut w = Mesh::new();
    let x = 0.012;
    spin(&mut w, turn(vec3(-0.0085, 0.030, x), rz(-FRAC_PI_2)), &[(0.010, 0.0), (0.0240, 0.0), (0.0285, 0.002), (0.0300, 0.0055), (0.0300, 0.0115), (0.0285, 0.015), (0.0240, 0.017), (0.010, 0.017)], 22, M::Rubber);
    spin(&mut w, turn(vec3(-0.0100, 0.030, x), rz(-FRAC_PI_2)), &[(0.0, 0.0), (0.0105, 0.0), (0.0105, 0.020), (0.0, 0.020)], 12, M::Steel);
    for s in [-1.0f32, 1.0] {
        let p = [vec3(s * 0.0125, 0.059, 0.0), vec3(s * 0.0135, 0.050, 0.004), vec3(s * 0.0135, 0.030, x)];
        limb(&mut w, &p, &[vec2(0.0095, 0.0015), vec2(0.0095, 0.0015), vec2(0.0060, 0.0015)], Vec3::X, 8, M::Steel);
    }
    w.bevel_box(vec3(-0.0145, 0.0565, -0.011), vec3(0.0145, 0.0600, 0.014), 0.001, M::Steel);
    m.add(&w, Affine3A::from_quat(ry(a)));
    m
}

/// 1960s console television, veneered cabinet 0.62 m wide on a ward trolley, front +Z, screen centre
/// about y = 1.02 (`TV_SCREEN`). The picture is `crt_screen()`.
pub fn crt_tv() -> Mesh {
    let mut m = Mesh::new();
    let wood = M::WoodDark;
    let c = vec3(0.0, 0.985, 0.0);
    let half = vec2(0.310, 0.240);
    // bent-ply shell, one sheet of veneer wrapped round the box
    let mut shell = Mesh::new();
    let rr = |z: f32, e: f32| round_rect(c + Vec3::Z * z, Vec3::X, Vec3::Y, half - e, 0.030 - e * 0.8, 6);
    loft(&mut shell, &[rr(-0.140, 0.0190), rr(-0.1680, 0.0190), rr(-0.1700, 0.0170), rr(-0.1700, 0.0020), rr(-0.1680, 0.0), rr(0.020, 0.0), rr(0.1980, 0.0), rr(0.2032, 0.0014), rr(0.2058, 0.0048), rr(0.2060, 0.0130), rr(0.2040, 0.0164), rr(0.1990, 0.0180), rr(0.1800, 0.0180)], [false, false], 40.0, wood);
    for v in &mut shell.v {
        v.uv = vec2(v.uv.y, v.uv.x);
    }
    wear(&mut shell, wood, &[(0.0, BARE)], 30.0, 0.011, 77, |p, n| {
        let corner = near((half - vec2(p.x, p.y - c.y).abs()).length() - 0.035, 0.05);
        // veneer goes first at the front corners and along the bottom
        0.91 - near(0.206 - p.z, 0.010) * (0.15 + 0.24 * corner + 0.14 * near(p.y - 0.745, 0.01)) - 0.22 * corner * near(p.z + 0.17, 0.03) - 0.02 * edge(n)
    });
    m.add(&shell, ID);
    // fascia with the tube's hole
    let s = TV_SCREEN.truncate();
    holed(&mut m, vec3(-0.293, 0.762, 0.176), vec3(0.293, 1.208, 0.184), &[(s - TV_HALF - 0.006, s + TV_HALF + 0.006)], M::Bakelite);
    // deep moulded mask: near-rectangular outside, following the tube inside
    let mask = |hw: f32, hh: f32, e: f32, z: f32, bow: f32| -> Vec<Vec3> {
        squircle(s.extend(0.0), vec2(hw, hh), e, 72).into_iter().map(|p| p.with_z(z + bow * (TV_SCREEN.z + tube_z(p.truncate() - s) - z))).collect()
    };
    let rings = [
        mask(0.2195, 0.1825, 16.0, 0.182, 0.0),
        mask(0.2195, 0.1825, 16.0, 0.1975, 0.0),
        mask(0.2180, 0.1810, 16.0, 0.2005, 0.0),
        mask(0.2145, 0.1775, 14.0, 0.2015, 0.0),
        mask(0.2110, 0.1735, 11.0, 0.2000, 0.0),
        mask(0.2060, 0.1650, 7.5, 0.1930, 0.25),
        mask(0.2015, 0.1585, 5.4, 0.1850, 0.70),
        mask(0.2002, 0.1562, 5.0, 0.1800, 0.96),
        mask(0.1996, 0.1556, 5.0, 0.1750, 1.05),
    ];
    loft(&mut m, &rings, [false, false], 50.0, M::Bakelite);
    // gilt slip round the mask and the control panel
    let slip = [vec2(0.0, 0.0), vec2(0.0, 0.0022), vec2(0.0010, 0.0032), vec2(0.0026, 0.0032), vec2(0.0036, 0.0022), vec2(0.0036, 0.0)];
    sweep(&mut m, &loop_xy(vec2(-0.2920, 0.8405), vec2(0.1484, 1.2076), 0.1835), true, Vec3::Z, &slip.map(|p| p - vec2(0.0036, 0.0)), M::Brass);
    let (pc, ps) = (vec2(0.2200, 1.0240), cell(Sign::TvPanel).size);
    let (a, b) = (pc - ps * 0.5, pc + ps * 0.5);
    sweep(&mut m, &loop_xy(a, b, 0.1835), true, Vec3::Z, &slip, M::Brass);
    decal(&mut m, Sign::TvPanel, pc.extend(0.1865), Vec3::X, Vec3::Y);
    for (k, (x, y, r)) in signs::TV_KNOBS.into_iter().enumerate() {
        let p = vec3(a.x + x * ps.x, b.y - y * ps.y, 0.1866);
        if k == 4 {
            // one has gone, leaving its split spindle
            m.cylinder(p, p + Vec3::Z * 0.0110, 0.0028, 10, M::Brass);
            m.cuboid(p + vec3(-0.0004, -0.003, 0.007), p + vec3(0.0004, 0.003, 0.0112), M::Void);
            continue;
        }
        let turn_by = [0.42, 1.9, 0.3, -1.1, 0.0, 2.2][k];
        m.add(&knob(r, if r > 0.015 { 0.021 } else { 0.013 }, turn_by), Affine3A::from_translation(p));
    }
    // speaker: cloth, slack behind a row of turned slats
    let (x0, x1, y0, y1) = (-0.2915f32, 0.2915f32, 0.7640f32, 0.8330f32);
    let mut cloth = Mesh::new();
    cloth.quad(vec3(x0, y0, 0.1855), Vec3::X * (x1 - x0), Vec3::Y * (y1 - y0), 0.012, M::Leaf);
    cloth.deform(|p| p + Vec3::Z * (0.0035 * ((p.x * 9.0).sin() * 0.5 + 0.5) * ((p.y - y0) / (y1 - y0) * PI).sin()));
    fine(&mut cloth, 3.0);
    m.add(&cloth, ID);
    let slats = 32;
    for i in 0..slats {
        let x = lerp(x0 + 0.012, x1 - 0.012, i as f32 / (slats - 1) as f32);
        let lean = if i == 21 { 0.06 } else { 0.0 };
        if i == 22 {
            continue;
        }
        let mut sl = Mesh::new();
        board(&mut sl, vec3(-0.0032, y0 - 0.001, 0.0), vec3(0.0032, y1 + 0.001, 0.0095), 0.0014, false, wood);
        m.add(&sl, turn(vec3(x + lean * -0.8, 0.0, 0.1900), rz(lean)));
    }
    sweep(&mut m, &[vec3(x0, y1 + 0.002, 0.1835), vec3(x1, y1 + 0.002, 0.1835)], false, Vec3::Z, &[vec2(-0.0005, 0.0), vec2(-0.0005, 0.0120), vec2(0.0005, 0.0132), vec2(0.0035, 0.0132), vec2(0.0045, 0.0120), vec2(0.0045, 0.0)], M::Brass);
    // hardboard back, stepped over the neck of the tube, with rows of vents
    let bk = |hx: f32, hy: f32, z: f32, dy: f32| round_rect(c + vec3(0.0, dy, z), Vec3::NEG_X, Vec3::Y, vec2(hx, hy), 0.03, 4);
    loft(&mut m, &[bk(0.2915, 0.2215, -0.150, 0.0), bk(0.2915, 0.2215, -0.168, 0.0), bk(0.2840, 0.2140, -0.172, 0.0), bk(0.2150, 0.1650, -0.176, 0.005), bk(0.1950, 0.1480, -0.246, 0.005), bk(0.1880, 0.1410, -0.250, 0.005)], [false, true], 30.0, M::Bakelite);
    for j in 0..6 {
        for i in 0..5 {
            let (x, y) = (-0.132 + i as f32 * 0.066, 0.905 + j as f32 * 0.030);
            m.bevel_box(vec3(x - 0.026, y - 0.004, -0.2506), vec3(x + 0.026, y + 0.004, -0.2496), 0.0002, M::Void);
        }
    }
    for (x, y) in [(-0.25, 0.79), (0.25, 0.79), (-0.25, 1.18), (0.25, 1.18)] {
        screw(&mut m, vec3(x, y, -0.1735), Vec3::NEG_Z, 0.0050, M::Steel);
    }
    // indoor aerial: weighted dish and two telescopic rods, one of them bent
    let av = vec3(-0.115, 1.2250, -0.035);
    spin(&mut m, Affine3A::from_translation(av), &[(0.0520, 0.0), (0.0530, 0.003), (0.0500, 0.009), (0.0330, 0.017), (0.0170, 0.024), (0.0150, 0.034), (0.0, 0.038)], 28, M::Bakelite);
    for (s, lean, l, kink) in [(-1.0f32, 0.62f32, 0.52f32, 0.0f32), (1.0, 0.40, 0.44, 0.35)] {
        let d = vec3(s * lean.sin(), lean.cos(), -0.10).normalize();
        let mut p = av + vec3(s * 0.007, 0.030, 0.0);
        m.sphere(p, 0.0062, 10, M::Brass);
        let mut dir = d;
        for k in 0..5 {
            let q = p + dir * l * 0.2;
            let r = 0.0030 - 0.00045 * k as f32;
            m.cylinder(p, q, r, 8, M::Chrome);
            spin(&mut m, on(q, dir), &[(r, -0.004), (r + 0.0004, -0.0038), (r + 0.0004, -0.0004), (r * 0.8, 0.0)], 8, M::Chrome);
            p = q;
            if k == 2 {
                dir = (dir + vec3(kink * 0.8, -kink, kink * 0.3)).normalize();
            }
        }
        m.sphere(p, 0.0034, 8, M::Chrome);
    }
    trolley(&mut m, c.y - half.y);
    // mains lead: down the back, along the floor, and the plug lying in front of the wheels
    let lead = curve(&[vec3(0.12, 0.800, -0.176), vec3(0.135, 0.770, -0.225), vec3(0.150, 0.560, -0.235), vec3(0.175, 0.240, -0.215), vec3(0.215, 0.030, -0.240), vec3(0.300, 0.0045, -0.215), vec3(0.385, 0.0045, -0.090), vec3(0.370, 0.0045, 0.080), vec3(0.420, 0.0045, 0.200), vec3(0.375, 0.0050, 0.300), vec3(0.300, 0.0100, 0.318)], 9);
    m.tube(&lead, 0.0040, 8, M::Rubber);
    let mut plug = Mesh::new();
    loft(&mut plug, &[(0.0, 0.006), (0.012, 0.0085), (0.018, 0.0190), (0.040, 0.0215), (0.0440, 0.0205)].map(|(z, r)| oval(Vec3::Z * z, Vec3::X * r, Vec3::Y * r * 0.86, 20)), [true, true], 40.0, M::Bakelite);
    for (x, y, r) in [(-0.0095, -0.005, 0.0035), (0.0095, -0.005, 0.0035), (0.0, 0.0095, 0.0043)] {
        plug.cylinder(vec3(x, y, 0.044), vec3(x, y, 0.062), r, 12, M::Brass);
    }
    m.add(&plug, turn(vec3(0.306, 0.0185, 0.317), ry(-1.85) * rz(0.4)));
    m
}
/// Tubular ward trolley under the television: top frame at height `y`.
fn trolley(m: &mut Mesh, y: f32) {
    let (x, z, r) = (0.262, 0.135, 0.0110);
    let (st, wood) = (M::MetalPaint, M::WoodDark);
    for s in [-1.0f32, 1.0] {
        // each side is one bent tube: up, across under the set, down
        m.tube(&bend(&[vec3(s * x, 0.078, z), vec3(s * x, y - r - 0.001, z), vec3(s * x, y - r - 0.001, -z), vec3(s * x, 0.078, -z)], 0.040, 8), r, 14, st);
        m.cylinder(vec3(s * x, 0.232, -z), vec3(s * x, 0.232, z), 0.0085, 12, st);
        for (k, zz) in [z, -z].into_iter().enumerate() {
            spin(m, at(s * x, 0.072, zz), &[(0.0095, 0.0), (0.0130, 0.002), (0.0130, 0.020), (0.0110, 0.022)], 14, M::Rubber);
            m.add(&castor(0.6 + s * 0.9 + k as f32 * 1.7), at(s * x, 0.0, zz));
        }
    }
    for zz in [-z, z] {
        for yy in [y - r - 0.002, 0.232] {
            m.cylinder(vec3(-x, yy, zz), vec3(x, yy, zz), 0.0085, 12, st);
            for s in [-1.0f32, 1.0] {
                // brazed collars
                spin(m, turn(vec3(s * (x - 0.020), yy, zz), rz(-s * FRAC_PI_2)), &[(0.0086, 0.0), (0.0112, 0.004), (0.0125, 0.012)], 12, st);
            }
        }
    }
    let mut shelf = Mesh::new();
    board(&mut shelf, vec3(-x + 0.012, 0.2405, -z + 0.004), vec3(x - 0.012, 0.2540, z - 0.004), 0.003, true, wood);
    m.add(&shelf, ID);
    m.bevel_box(vec3(-0.30, y - 0.0015, -0.165), vec3(0.30, y + 0.002, 0.190), 0.001, M::Rubber);
}

// ================================================================ small wall things

/// Rectangle of `M::Sign` showing the whole cell, centred on `c`, `x` to the right and `y` up, real size.
fn decal(m: &mut Mesh, s: Sign, c: Vec3, x: Vec3, y: Vec3) {
    let k = cell(s);
    let b = m.v.len() as u32;
    for (u, v) in [(0.0, 1.0), (1.0, 1.0), (1.0, 0.0), (0.0, 0.0)] {
        m.vert(c + x * (u - 0.5) * k.size.x + y * (0.5 - v) * k.size.y, x.cross(y), k.uv(vec2(u, v)));
    }
    m.tri(b, b + 1, b + 2, M::Sign);
    m.tri(b, b + 2, b + 3, M::Sign);
}
/// Disc of `M::Sign` cut from the middle of a square cell, radius `r`, facing +Z.
fn decal_disc(m: &mut Mesh, s: Sign, c: Vec3, r: f32, hole: f32) {
    let k = cell(s);
    let n = 48;
    let b = m.v.len() as u32;
    for i in 0..n {
        let d = Vec2::from_angle(i as f32 / n as f32 * TAU);
        for q in [d * hole, d * r] {
            m.vert(c + q.extend(0.0), Vec3::Z, k.uv(vec2(0.5 + q.x / k.size.x, 0.5 - q.y / k.size.y)));
        }
    }
    for i in 0..n {
        let (a, j) = (b + i * 2, b + (i + 1) % n * 2);
        m.tri(a, a + 1, j + 1, M::Sign);
        m.tri(a, j + 1, j, M::Sign);
    }
}

/// Enamelled iron plate with rolled edge, screws and washers, centred on the origin, back on z = 0,
/// facing +Z. Size from `signs::cell(kind).size`. `Sign::Name` gives the 6 m stone tablet, papers
/// fall through to `notice`.
pub fn sign_plate(kind: Sign) -> Mesh {
    use Sign::*;
    let k = cell(kind);
    let (hx, hy) = (k.size.x * 0.5, k.size.y * 0.5);
    let mut m = Mesh::new();
    match kind {
        Admission | Rounds | Orders | Visiting | PhoneCard | OutOfUse | Records => return notice(kind),
        Name => {
            let t = 0.14;
            m.bevel_box(vec3(-hx, -hy, 0.0), vec3(hx, hy, t), 0.018, M::Concrete);
            let c = 0.022;
            let b = m.v.len() as u32;
            for (x, y) in [(-1.0, -1.0), (1.0, -1.0), (1.0, 1.0), (-1.0, 1.0)] {
                let p = vec2(x * (hx - c), y * (hy - c));
                m.vert(p.extend(t + 0.0005), Vec3::Z, k.uv(vec2(0.5 + p.x / k.size.x, 0.5 - p.y / k.size.y)));
            }
            m.tri(b, b + 1, b + 2, M::Sign);
            m.tri(b, b + 2, b + 3, M::Sign);
            // drip moulding above
            let drip = [vec2(0.0, 0.0), vec2(0.0, t + 0.020), vec2(0.018, t + 0.050), vec2(0.060, t + 0.060), vec2(0.085, t + 0.020), vec2(0.110, 0.0)];
            sweep(&mut m, &[vec3(-hx - 0.08, hy, 0.0), vec3(hx + 0.08, hy, 0.0)], false, Vec3::Z, &drip, M::Concrete);
            return m;
        }
        _ => {}
    }
    let seed = hash(rect_seed(k));
    let holes = signs::holes(kind);
    // one corner has lost its screw and lifted
    let loose = if holes.len() == 4 && seed % 3 != 0 { Some(holes[seed as usize % 4]) } else { None };
    let rc = 0.006;
    let (nx, ny) = (((hx * 2.0 / 0.022) as u32).clamp(6, 32), ((hy * 2.0 / 0.022) as u32).clamp(6, 16));
    let lift = |p: Vec2| {
        let q = p / vec2(hx, hy);
        let dome = 0.0042 * (1.0 - q.x.powi(4)) * (1.0 - q.y.powi(4));
        let bent = loose.map_or(0.0, |l| 0.011 * (1.0 - smoothstep(0.0, hy * 1.7, l.distance(p))).powi(2));
        0.0016 + dome + bent
    };
    let base = m.v.len() as u32;
    for j in 0..=ny {
        for i in 0..=nx {
            let s = vec2(i as f32 / nx as f32, j as f32 / ny as f32);
            let mut p = vec2(lerp(-hx, hx, s.x), lerp(hy, -hy, s.y));
            // pull the corners onto their radius
            let q = p.abs() - vec2(hx, hy) + rc;
            if q.x > 0.0 && q.y > 0.0 && q.length() > rc {
                p = (p.abs() - q + q.normalize() * rc) * p.signum();
            }
            m.vert(p.extend(lift(p)), Vec3::Z, k.uv(vec2(0.5 + p.x / k.size.x, 0.5 - p.y / k.size.y)));
        }
    }
    let w = nx + 1;
    for j in 0..ny {
        for i in 0..nx {
            let a = base + j * w + i;
            m.tri(a, a + w, a + w + 1, M::Sign);
            m.tri(a, a + w + 1, a + 1, M::Sign);
        }
    }
    // turned-down rim
    let rim: Vec<Vec3> = round_rect(Vec3::ZERO, Vec3::X, Vec3::Y, vec2(hx, hy), rc, 3);
    let skirt: Vec<Vec<Vec3>> = [(0.0014, -0.0010), (0.0002, -0.0002), (-0.0001, 0.0)].iter().map(|(out, dz)| rim.iter().map(|p| (p.truncate() * (1.0 + out / hx.max(hy))).extend(lift(p.truncate()) + dz)).collect()).collect();
    let back: Vec<Vec3> = rim.iter().map(|p| p.with_z((lift(p.truncate()) - 0.0030).max(0.0))).collect();
    loft(&mut m, &[back, skirt[0].clone(), skirt[2].clone()], [false, false], 60.0, M::Rust);
    m.smooth(50.0);
    for h in holes {
        let p = h.extend(lift(h));
        if loose == Some(h) {
            m.cylinder(p - Vec3::Z * 0.0005, p + Vec3::Z * 0.0004, 0.0032, 10, M::Void);
            continue;
        }
        spin(&mut m, on(p - Vec3::Z * 0.0004, Vec3::Z), &[(0.0072, 0.0), (0.0068, 0.0011), (0.0042, 0.0018)], 16, M::Brass);
        screw(&mut m, p + Vec3::Z * 0.0012, Vec3::Z, 0.0042, if unit(hash(seed ^ (h.x * 1e4) as i32 as u32)) < 0.5 { M::Rust } else { M::Brass });
    }
    m
}
/// The hospital's name in cast letters on pins, `width` metres across, baseline on y = 0, centred on x,
/// pins reaching back to z = 0. One L has lost a fixing and swung.
pub fn name_letters(width: f32) -> Mesh {
    let glyphs = signs::outlines("GREYHOLLOW PSYCHIATRIC HOSPITAL");
    let all = || glyphs.iter().flatten().flatten();
    let (x0, x1) = all().fold((f32::MAX, f32::MIN), |a, p| (a.0.min(p.x), a.1.max(p.x)));
    let k = width / (x1 - x0).max(1e-3);
    let mut m = Mesh::new();
    for (i, g) in glyphs.iter().enumerate().filter(|g| !g.1.is_empty()) {
        let own: Vec<Vec<Vec2>> = g.iter().map(|c| c.iter().map(|p| (*p - vec2((x0 + x1) * 0.5, 0.0)) * k).collect()).collect();
        let mut l = cast(&own, 0.030, 0.034 * k.min(1.0).max(0.3), M::Brass);
        let (lo, hi) = l.bounds();
        // pins behind the top and foot of the letter
        for c in [vec2(lerp(lo.x, hi.x, 0.35), lerp(lo.y, hi.y, 0.93)), vec2(lerp(lo.x, hi.x, 0.35), lerp(lo.y, hi.y, 0.05))] {
            l.cylinder(vec3(c.x, c.y, 0.0), vec3(c.x, c.y, 0.032), 0.006, 8, M::Rust);
        }
        let hang = if i == 7 { turn(vec3(lo.x, hi.y, 0.0), rz(-0.30)) * at(-lo.x, -hi.y, 0.0) } else { ID };
        m.add(&l, hang);
    }
    m
}
/// Turn closed contours (outers and holes) into a bevelled casting from z = `z0`, `t` thick, facing +Z.
fn cast(contours: &[Vec<Vec2>], z0: f32, t: f32, mat: M) -> Mesh {
    let area = |c: &[Vec2]| (0..c.len()).map(|i| c[i].perp_dot(c[(i + 1) % c.len()])).sum::<f32>() * 0.5;
    let inside = |c: &[Vec2], p: Vec2| {
        (0..c.len()).filter(|&i| {
            let (a, b) = (c[i], c[(i + 1) % c.len()]);
            (a.y > p.y) != (b.y > p.y) && p.x < a.x + (p.y - a.y) / (b.y - a.y) * (b.x - a.x)
        }).count() % 2 == 1
    };
    let mut m = Mesh::new();
    // a contour is a hole if it lies inside an odd number of others; wind outers anticlockwise
    let mut outers: Vec<(Vec<Vec2>, Vec<Vec<Vec2>>)> = vec![];
    let mut holes = vec![];
    for (i, c) in contours.iter().enumerate().filter(|c| c.1.len() > 2) {
        let deep = contours.iter().enumerate().filter(|(j, o)| *j != i && inside(o, c[0])).count();
        let mut c = c.clone();
        if (area(&c) > 0.0) != (deep % 2 == 0) {
            c.reverse();
        }
        if deep % 2 == 0 { outers.push((c, vec![])) } else { holes.push(c) }
    }
    for h in holes {
        if let Some(o) = outers.iter_mut().find(|o| inside(&o.0, h[0])) {
            o.1.push(h);
        }
    }
    let b = t * 0.13;
    let inset = |c: &[Vec2]| -> Vec<Vec2> {
        let n = c.len();
        (0..n)
            .map(|i| {
                let (a, p, q) = (c[(i + n - 1) % n], c[i], c[(i + 1) % n]);
                let (u, v) = ((p - a).normalize_or_zero().perp(), (q - p).normalize_or_zero().perp());
                p + (u + v) / (1.0 + u.dot(v)).max(0.5) * b
            })
            .collect()
    };
    for (o, hs) in &outers {
        for c in std::iter::once(o).chain(hs) {
            let top = inset(c);
            let rings: Vec<Vec<Vec3>> = vec![c.iter().map(|p| p.extend(z0)).collect(), c.iter().map(|p| p.extend(z0 + t - b)).collect(), top.iter().map(|p| p.extend(z0 + t)).collect()];
            loft(&mut m, &rings, [false, false], 35.0, mat);
        }
        let poly = bridge(inset(o), hs.iter().map(|h| inset(h)).collect());
        let base = m.v.len() as u32;
        for p in &poly {
            m.vert(p.extend(z0 + t), Vec3::Z, vec2(p.x, -p.y));
        }
        for t in ears(&poly) {
            m.tri(base + t[0], base + t[1], base + t[2], mat);
        }
    }
    m
}
/// Join holes to their outline through the shortest clear cut, giving one simple polygon.
fn bridge(mut o: Vec<Vec2>, holes: Vec<Vec<Vec2>>) -> Vec<Vec2> {
    for h in holes {
        let mut pairs: Vec<(f32, usize, usize)> = (0..o.len()).flat_map(|i| (0..h.len()).map(move |j| (i, j))).map(|(i, j)| (o[i].distance_squared(h[j]), i, j)).collect();
        pairs.sort_by(|a, b| a.0.total_cmp(&b.0));
        let clear = |a: Vec2, b: Vec2, c: &[Vec2]| {
            (0..c.len()).all(|i| {
                let (p, q) = (c[i], c[(i + 1) % c.len()]);
                let s = |a: Vec2, b: Vec2, c: Vec2| (b - a).perp_dot(c - a);
                s(a, b, p) * s(a, b, q) >= 0.0 || s(p, q, a) * s(p, q, b) >= 0.0
            })
        };
        if let Some(&(_, i, j)) = pairs.iter().find(|(_, i, j)| clear(o[*i], h[*j], &o) && clear(o[*i], h[*j], &h)) {
            let cut: Vec<Vec2> = (0..=h.len()).map(|k| h[(j + k) % h.len()]).chain([o[i]]).collect();
            o.splice(i + 1..i + 1, cut);
        }
    }
    o
}
/// Ear clipping for a simple anticlockwise polygon.
fn ears(p: &[Vec2]) -> Vec<[u32; 3]> {
    let mut idx: Vec<usize> = (0..p.len()).collect();
    let mut out = vec![];
    while idx.len() > 3 {
        let n = idx.len();
        let ear = (0..n).find(|&i| {
            let (a, b, c) = (p[idx[(i + n - 1) % n]], p[idx[i]], p[idx[(i + 1) % n]]);
            let s = |a: Vec2, b: Vec2, c: Vec2| (b - a).perp_dot(c - a);
            s(a, b, c) > 1e-12 && idx.iter().map(|&k| p[k]).filter(|q| *q != a && *q != b && *q != c).all(|q| s(a, b, q) < 0.0 || s(b, c, q) < 0.0 || s(c, a, q) < 0.0)
        });
        // a flat run has no ear with area: drop a point of it
        let i = ear.unwrap_or(0);
        if ear.is_some() {
            out.push([idx[(i + n - 1) % n], idx[i], idx[(i + 1) % n]].map(|k| k as u32));
        }
        idx.remove(i);
    }
    if idx.len() == 3 {
        out.push([idx[0], idx[1], idx[2]].map(|k| k as u32));
    }
    out
}
fn rect_seed(c: signs::Cell) -> u32 {
    (c.lo.x * 4096.0) as u32 * 31 + (c.lo.y * 4096.0) as u32 * 7
}

/// A sheet of paper with the print facing +Z, centred, just off z = 0; corners roll by `curl` (0..1 each:
/// top left, top right, bottom left, bottom right).
fn sheet(kind: Sign, curl: [f32; 4], cockle: f32, seed: u32) -> Mesh {
    let k = cell(kind);
    let (hx, hy) = (k.size.x * 0.5, k.size.y * 0.5);
    let mut m = Mesh::new();
    let nx = 18u32;
    let ny = ((nx as f32 * hy / hx) as u32).clamp(8, 36);
    let place = |p: Vec2| {
        let q = p * 9.0 + seed as f32 * 0.37;
        let mut v = p.extend(0.0012 + cockle * (fbm2(q, 0, 2, seed) * 0.016 + 0.004 * (p.y * 40.0 + 3.0 * vnoise2(q, 0, 1)).sin().max(0.0)));
        for (i, c) in curl.iter().enumerate() {
            let corner = vec2(if i % 2 == 0 { -hx } else { hx }, if i < 2 { hy } else { -hy });
            // fold line runs across the corner, a little off 45 degrees
            let d = Vec2::from_angle(corner.y.atan2(corner.x) * 0.3 + (corner.y.signum()).atan2(corner.x.signum()) * 0.7);
            let reach = c * hx * 1.25;
            let t = (p - corner).dot(d) + reach;
            if t > 0.0 && reach > 0.0 {
                let r = 0.45 * reach + 0.010;
                let a = (t / r).min(2.6);
                let flat = r * a.sin() - t;
                v += (d * flat).extend(r * (1.0 - a.cos()));
            }
        }
        v
    };
    for j in 0..=ny {
        for i in 0..=nx {
            let s = vec2(i as f32 / nx as f32, j as f32 / ny as f32);
            // hand-cut edges are never quite straight
            let e = 0.0006 * vec2(vnoise2(vec2(s.y * 9.0, 0.0), 0, seed) - 0.5, vnoise2(vec2(s.x * 9.0, 5.0), 0, seed) - 0.5);
            let p = vec2(lerp(-hx, hx, s.x), lerp(hy, -hy, s.y));
            m.vert(place(p + e), Vec3::Z, k.uv(s));
        }
    }
    for j in 0..ny {
        for i in 0..nx {
            let a = j * (nx + 1) + i;
            m.tri(a, a + nx + 1, a + nx + 2, M::Sign);
            m.tri(a, a + nx + 2, a + 1, M::Sign);
        }
    }
    m.smooth(70.0);
    backed(m, M::Paper)
}
/// Paper pinned to a wall: centred on the origin, facing +Z, size `signs::cell(kind).size`. The bottom
/// corners have come loose and rolled.
pub fn notice(kind: Sign) -> Mesh {
    let k = cell(kind);
    let seed = hash(rect_seed(k));
    let mut r = Rng::new(seed);
    let c = [r.range(0.0, 0.14), r.range(0.0, 0.10), r.range(0.10, 0.45), r.range(0.35, 0.70)];
    let mut m = sheet(kind, c, 0.45, seed & 1023);
    let (hx, hy) = (k.size.x * 0.5, k.size.y * 0.5);
    for (x, y) in [(-1.0, 1.0), (1.0, 1.0), (0.05, -1.0)] {
        let p = vec3(x * (hx - 0.011 - r.range(0.0, 0.006)), y * (hy - 0.009), 0.0070);
        if y < 0.0 && r.chance(0.5) {
            continue;
        }
        spin(&mut m, on(p, (Vec3::Z + vec3(r.gauss(), r.gauss(), 0.0) * 0.05).normalize()), &[(0.0012, -0.007), (0.0012, 0.0), (0.0050, 0.0002), (0.0050, 0.0008), (0.0034, 0.0019), (0.0, 0.0023)], 14, M::Brass);
    }
    m
}
/// The same papers lying about: print up, top of the page towards -Z, on y = 0.
pub fn loose_sheet(kind: Sign, seed: u32) -> Mesh {
    let mut r = Rng::new(seed);
    let c = std::array::from_fn(|_| if r.chance(0.4) { r.range(0.05, 0.4) } else { 0.0 });
    sheet(kind, c, r.range(0.2, 0.8), seed & 1023).transformed(Affine3A::from_quat(rx(-FRAC_PI_2)))
}

/// Round ward clock 0.36 m across, centred on the origin, back on z = 0, stopped at 3:07.
pub fn wall_clock() -> Mesh {
    let mut m = Mesh::new();
    let f = Affine3A::from_quat(rx(FRAC_PI_2));
    spin(&mut m, f, &[(0.176, 0.0), (0.176, 0.040), (0.180, 0.044), (0.180, 0.052), (0.174, 0.060), (0.166, 0.0625), (0.160, 0.0600)], 64, M::WoodDark);
    spin(&mut m, f, &[(0.1605, 0.0595), (0.1600, 0.0645), (0.1560, 0.0665), (0.1510, 0.0640), (0.1490, 0.0560), (0.1485, 0.0460)], 64, M::Brass);
    decal_disc(&mut m, Sign::Clock, vec3(0.0, 0.0, 0.0465), 0.1492, 0.004);
    let hand = |len: f32, wide: f32, tail: f32| -> Vec<Vec2> {
        let mut p = vec![vec2(-0.0035, -tail), vec2(0.0035, -tail), vec2(0.0030, 0.0)];
        // a spade a little short of the tip
        p.extend([vec2(0.0022, len * 0.62), vec2(wide, len * 0.76), vec2(wide * 0.7, len * 0.84), vec2(0.0014, len * 0.90), vec2(0.0004, len)]);
        let left: Vec<Vec2> = p[2..].iter().rev().map(|q| vec2(-q.x, q.y)).collect();
        p.extend(left);
        p
    };
    let minute = 7.0 / 60.0 * TAU;
    let hour = (3.0 + 7.0 / 60.0) / 12.0 * TAU;
    for (len, wide, tail, a, z) in [(0.082, 0.0085, 0.012, hour, 0.0505), (0.122, 0.0062, 0.026, minute, 0.0535)] {
        let mut h = Mesh::new();
        h.extrude(&hand(len, wide, tail), 0.0008, M::Bakelite);
        m.add(&h, turn(vec3(0.0, 0.0, z), rz(-a)));
    }
    spin(&mut m, on(vec3(0.0, 0.0, 0.0465), Vec3::Z), &[(0.0070, 0.0), (0.0065, 0.004), (0.0040, 0.0045), (0.0038, 0.0090), (0.0, 0.0098)], 16, M::Brass);
    // winding arbor and case catch
    spin(&mut m, on(vec3(0.0, -0.052, 0.0465), Vec3::Z), &[(0.0062, 0.0), (0.0055, 0.0012), (0.0036, 0.0012), (0.0036, 0.0002), (0.0, 0.0002)], 16, M::Brass);
    m.bevel_box(vec3(0.171, -0.010, 0.046), vec3(0.186, 0.010, 0.058), 0.002, M::Brass);
    sawn(&mut m, M::WoodDark);
    m
}
/// Domed glass for `wall_clock`; give the object `vis::NO_SHADOW`.
pub fn wall_clock_glass() -> Mesh {
    let mut m = Mesh::new();
    let p: Vec<(f32, f32)> = (0..=8).map(|i| i as f32 / 8.0).map(|t| (0.1505 * (1.0 - t), 0.0610 + 0.0110 * (1.0 - (1.0 - t) * (1.0 - t)))).collect();
    spin(&mut m, Affine3A::from_quat(rx(FRAC_PI_2)), &p, 48, M::Glass);
    m
}

/// Round bakelite dolly switch on a turned wooden block, 0.09 m across, centred, back on z = 0.
pub fn light_switch() -> Mesh {
    let mut m = Mesh::new();
    let f = Affine3A::from_quat(rx(FRAC_PI_2));
    spin(&mut m, f, &[(0.0455, 0.0), (0.0455, 0.0090), (0.0430, 0.0130), (0.0395, 0.0150), (0.0385, 0.0165), (0.0, 0.0165)], 40, M::WoodDark);
    spin(&mut m, f, &[(0.0320, 0.0160), (0.0322, 0.0230), (0.0300, 0.0300), (0.0240, 0.0350), (0.0150, 0.0375), (0.0125, 0.0380), (0.0115, 0.0405), (0.0090, 0.0410), (0.0075, 0.0385), (0.0, 0.0380)], 36, M::Bakelite);
    // milled ring that holds the cover down
    ring(&mut m, vec3(0.0, 0.0, 0.0245), Vec3::Z, 0.0325, 0.0012, 36, M::Bakelite);
    // brass dolly, down: on
    let d = vec3(0.0, -0.55, 1.0).normalize();
    spin(&mut m, on(vec3(0.0, 0.0010, 0.0370), d), &[(0.0030, 0.0), (0.0034, 0.006), (0.0050, 0.014), (0.0058, 0.0175), (0.0046, 0.0215), (0.0, 0.0228)], 16, M::Brass);
    for x in [-0.0405, 0.0405] {
        screw(&mut m, vec3(x, 0.0, 0.0135), vec3(x.signum() * 0.4, 0.0, 1.0).normalize(), 0.0030, M::Brass);
    }
    sawn(&mut m, M::WoodDark);
    m
}

/// Telephone handset: grip along X, 0.215 m, cups facing -Y.
fn handset() -> Mesh {
    let mut m = Mesh::new();
    let b = M::Bakelite;
    let pts = curve(&[vec3(-0.086, 0.008, 0.0), vec3(-0.070, 0.024, 0.0), vec3(-0.036, 0.0335, 0.0), vec3(0.0, 0.0350, 0.0), vec3(0.036, 0.0335, 0.0), vec3(0.070, 0.024, 0.0), vec3(0.086, 0.008, 0.0)], 5);
    let n = pts.len() as f32 - 1.0;
    let r: Vec<Vec2> = (0..pts.len()).map(|i| (2.0 * i as f32 / n - 1.0).abs()).map(|t| vec2(0.0118 + 0.0062 * t * t, 0.0100 + 0.0045 * t * t)).collect();
    limb(&mut m, &pts, &r, Vec3::Y, 16, b);
    for s in [-1.0f32, 1.0] {
        let d = vec3(-s * 0.22, -1.0, 0.0).normalize();
        let c = vec3(s * 0.0850, 0.0150, 0.0);
        spin(&mut m, on(c, d), &[(0.0, -0.012), (0.0110, -0.0095), (0.0190, -0.002), (0.0235, 0.008), (0.0245, 0.015), (0.0252, 0.0155), (0.0252, 0.0230), (0.0235, 0.0262), (0.0150, 0.0252), (0.0, 0.0240)], 26, b);
        for k in 0..7 {
            let a = k as f32 / 6.0 * TAU;
            let q = if k == 6 { Vec2::ZERO } else { Vec2::from_angle(a) * 0.0080 };
            let (x, y) = d.any_orthonormal_pair();
            spin(&mut m, on(c + d * 0.0249 + x * q.x + y * q.y, d), &[(0.0015, 0.0), (0.0, 0.0002)], 7, M::Void);
        }
    }
    m
}
fn phone(off_hook: bool) -> Mesh {
    let mut m = Mesh::new();
    let b = M::Bakelite;
    let body = |hx: f32, hy: f32, z: f32, y: f32| round_rect(vec3(0.0, y, z), Vec3::X, Vec3::Y, vec2(hx, hy), 0.020, 6);
    loft(&mut m, &[body(0.0740, 0.1010, 0.0, 0.0), body(0.0745, 0.1015, 0.0060, 0.0), body(0.0720, 0.0990, 0.0090, 0.0), body(0.0705, 0.0970, 0.0250, 0.0), body(0.0640, 0.0880, 0.0660, -0.004), body(0.0600, 0.0830, 0.0770, -0.006), body(0.0530, 0.0750, 0.0820, -0.007)], [false, true], 32.0, b);
    // dial: number plate, finger wheel with ten real holes, stop, centre label
    let c = vec3(0.0, -0.012, 0.0822);
    spin(&mut m, on(c, Vec3::Z), &[(0.0450, 0.0), (0.0450, 0.004), (0.0430, 0.006), (0.0410, 0.0062)], 40, M::Chrome);
    decal_disc(&mut m, Sign::Dial, c + Vec3::Z * 0.0056, 0.0412, 0.0);
    let (rh, rc, z) = (0.0062f32, 0.0290f32, c.z + 0.0105);
    let half = |p: f32| ((p * p + rc * rc - rh * rh) / (2.0 * p * rc)).clamp(-1.0, 1.0).acos();
    let steps: Vec<f32> = (0..=8).map(|i| rc - rh + 2.0 * rh * i as f32 / 8.0).collect();
    for k in 0..12 {
        // number seven has been dialled and never came back round
        let a0 = (60.0 + 30.0 * k as f32 - 22.0f32).to_radians();
        let (l, r) = (if k < 10 { 1.0 } else { 0.0 }, if (k + 1) % 12 < 10 { 1.0 } else { 0.0 });
        let row = |p: f32| {
            let h = half(p);
            (0..=3).map(|i| lerp(a0 + h * l, a0 + 30f32.to_radians() - h * r, i as f32 / 3.0)).map(|a| Vec2::from_angle(a) * p).collect::<Vec<_>>()
        };
        for w in steps.windows(2) {
            let (p, q) = (row(w[0]), row(w[1]));
            for i in 0..3 {
                let v = [p[i], q[i], q[i + 1], p[i + 1]].map(|v| m.vert(vec3(c.x + v.x, c.y + v.y, z), Vec3::Z, v));
                m.tri(v[0], v[1], v[2], M::Chrome);
                m.tri(v[0], v[2], v[3], M::Chrome);
            }
        }
    }
    for k in 0..10 {
        let a = (60.0 + 30.0 * k as f32 - 22.0f32).to_radians();
        spin(&mut m, on(vec3(c.x + a.cos() * rc, c.y + a.sin() * rc, z - 0.0022), Vec3::Z), &[(rh * 1.02, 0.0022), (rh * 1.02, 0.0)], 14, M::Chrome);
    }
    spin(&mut m, on(vec3(c.x, c.y, 0.0), Vec3::Z), &[(rc + rh, z), (0.0372, z), (0.0385, z - 0.0008), (0.0388, z - 0.0026)], 48, M::Chrome);
    spin(&mut m, on(vec3(c.x, c.y, 0.0), Vec3::Z), &[(0.0190, z + 0.0006), (rc - rh, z)], 40, M::Chrome);
    decal_disc(&mut m, Sign::Dial, vec3(c.x, c.y, z + 0.0004), 0.0190 * 0.92, 0.0);
    ring(&mut m, vec3(c.x, c.y, z + 0.0004), Vec3::Z, 0.0184, 0.0012, 36, M::Chrome);
    let fs = (-52.0f32).to_radians();
    let fd = vec3(fs.cos(), fs.sin(), 0.0);
    limb(&mut m, &[c + fd * 0.0435 + Vec3::Z * 0.005, c + fd * 0.0425 + Vec3::Z * 0.0130, c + fd * 0.0335 + Vec3::Z * 0.0136, c + fd * 0.0270 + Vec3::Z * 0.0128], &[vec2(0.0032, 0.0010); 4], Vec3::Z, 8, M::Chrome);
    // cradle horns
    for s in [-1.0f32, 1.0] {
        let x = s * 0.046;
        limb(&mut m, &curve(&[vec3(x, 0.086, 0.028), vec3(x, 0.108, 0.032), vec3(x, 0.113, 0.052), vec3(x, 0.121, 0.066)], 4), &[vec2(0.0100, 0.0052); 13], Vec3::X, 10, b);
        m.cylinder(vec3(s * 0.020, 0.094, 0.040), vec3(s * 0.020, if off_hook { 0.108 } else { 0.101 }, 0.040), 0.0042, 10, M::Chrome);
    }
    screw(&mut m, vec3(0.0, -0.070, 0.0820), Vec3::Z, 0.0032, M::Steel);
    // handset and its coiled cord
    let root = vec3(-0.046, -0.094, 0.030);
    let (hx, path) = if off_hook {
        let x = turn(vec3(-0.085, -0.560, 0.045), ry(0.7) * rz(FRAC_PI_2 + 0.10));
        let tail = x.transform_point3(vec3(0.096, 0.020, 0.0));
        (x, curve(&[root, vec3(-0.050, -0.150, 0.036), vec3(-0.066, -0.290, 0.042), tail + vec3(0.004, 0.050, 0.0), tail], 40))
    } else {
        let x = at(0.0, 0.1065, 0.047);
        let tail = x.transform_point3(vec3(-0.098, 0.004, 0.0));
        (x, curve(&[root, vec3(-0.055, -0.150, 0.034), vec3(-0.088, -0.215, 0.040), vec3(-0.128, -0.160, 0.044), vec3(-0.132, -0.010, 0.046), tail + vec3(-0.012, -0.018, 0.0), tail], 40))
    };
    m.add(&handset(), hx);
    let total: f32 = path.windows(2).map(|w| w[0].distance(w[1])).sum();
    let pitch = if off_hook { 0.0068 } else { 0.0050 };
    let turns = (total / pitch) as usize;
    let n = turns * 8;
    let (mut i, mut acc) = (0, 0.0);
    let mut coil = Vec::with_capacity(n + 1);
    for k in 0..=n {
        let s = total * k as f32 / n as f32;
        while i + 2 < path.len() && acc + path[i].distance(path[i + 1]) < s {
            acc += path[i].distance(path[i + 1]);
            i += 1;
        }
        let (a, b) = (path[i], path[i + 1]);
        let d = (b - a).normalize_or(Vec3::Y);
        let x = Vec3::Z.cross(d).normalize_or(Vec3::X);
        let t = k as f32 / 8.0 * TAU;
        let r = 0.0052 * smoothstep(0.0, 0.03, s) * smoothstep(0.0, 0.03, total - s);
        coil.push(a.lerp(b, ((s - acc) / a.distance(b).max(1e-6)).min(1.0)) + (x * t.cos() + d.cross(x) * t.sin()) * r);
    }
    m.tube(&coil, 0.0016, 5, b);
    m
}
/// Black bakelite wall telephone 0.15 x 0.24 m, centred on the origin, back on z = 0, handset on its rest.
pub fn wall_phone() -> Mesh {
    phone(false)
}
/// The same with the handset hanging 0.6 m below on its cord.
pub fn wall_phone_off_hook() -> Mesh {
    phone(true)
}

/// Red fire bucket of sand, 0.29 m across, standing on y = 0, lettering to +Z.
pub fn fire_bucket() -> Mesh {
    let mut m = Mesh::new();
    let k = cell(Sign::Bucket);
    let (h, n, rows) = (0.262, 56u32, 14u32);
    let (r0, r1) = (0.098, 0.143);
    let dent = |a: f32, y: f32| {
        let p = Vec2::from_angle(a);
        -0.010 * (-((a - 0.9) * (a - 0.9) * 9.0 + (y - 0.10) * (y - 0.10) * 260.0)).exp() + 0.0025 * (vnoise3(vec3(p.x, p.y, y * 6.0) * 1.8, 9) - 0.5)
    };
    let b = m.v.len() as u32;
    for j in 0..=rows {
        let t = j as f32 / rows as f32;
        let bead = 0.0022 * (-((t - 0.86) * 30.0) * ((t - 0.86) * 30.0)).exp();
        for i in 0..=n {
            // seen from the front, u runs left to right
            let a = (i as f32 / n as f32 - 0.5) * TAU;
            let y = 0.006 + t * h;
            let r = lerp(r0, r1, t) + bead + dent(a, y);
            m.vert(vec3(a.sin() * r, y, a.cos() * r), Vec3::Y, k.uv(vec2(i as f32 / n as f32, 1.0 - t)));
        }
    }
    for j in 0..rows {
        for i in 0..n {
            let a = b + j * (n + 1) + i;
            m.tri(a, a + 1, a + n + 2, M::Sign);
            m.tri(a, a + n + 2, a + n + 1, M::Sign);
        }
    }
    m.smooth(60.0);
    let top = h + 0.006;
    ring(&mut m, vec3(0.0, top, 0.0), Vec3::Y, r1 + 0.001, 0.0038, 44, M::Rust);
    ring(&mut m, vec3(0.0, 0.005, 0.0), Vec3::Y, r0, 0.0048, 36, M::Rust);
    spin(&mut m, ID, &[(0.1390, top), (0.1235, 0.190)], 40, M::Rust);
    spin(&mut m, ID, &[(0.0, 0.010), (r0 - 0.001, 0.010)], 36, M::Rust);
    // sand, sunk and pitted, with the night staff's cigarette ends
    let mut s = Mesh::new();
    let (rs, cells) = (0.1240, 20);
    for j in 0..=cells {
        for i in 0..=36 {
            let (a, r) = (i as f32 / 36.0 * TAU, rs * j as f32 / cells as f32);
            let p = vec2(a.cos(), a.sin()) * r;
            s.vert(vec3(p.x, 0.200 + 0.020 * (fbm2(p * 22.0 + 4.0, 0, 4, 12) - 0.5) + 0.010 * (1.0 - r / rs), p.y), Vec3::Y, p);
        }
    }
    for j in 0..cells as u32 {
        for i in 0..36u32 {
            let a = j * 37 + i;
            s.tri(a, a + 1, a + 38, M::Ground);
            s.tri(a, a + 38, a + 37, M::Ground);
        }
    }
    m.add(&finish(s, 80.0), ID);
    let mut g = Rng::new(44);
    for _ in 0..9 {
        let p = Vec2::from_angle(g.f() * TAU) * g.range(0.01, 0.10);
        let d = vec3(g.gauss() * 0.7, g.range(0.05, 0.9), g.gauss() * 0.7).normalize();
        let a = vec3(p.x, 0.203, p.y);
        m.cylinder(a, a + d * g.range(0.012, 0.022), 0.0039, 9, if g.chance(0.4) { M::Floorboards } else { M::Sheet });
    }
    // ears and the bail, dropped to one side
    for s in [-1.0f32, 1.0] {
        let x = s * (r1 - 0.001);
        m.bevel_box(vec3(x - 0.004, top - 0.040, -0.016), vec3(x + 0.004, top + 0.006, 0.016), 0.0018, M::Rust);
        ring(&mut m, vec3(x + s * 0.006, top - 0.010, 0.0), Vec3::X, 0.0075, 0.0024, 14, M::Rust);
    }
    let bail: Vec<Vec3> = (0..=28).map(|i| i as f32 / 28.0 * PI).map(|a| vec3(a.cos() * (r1 + 0.008), a.sin() * (r1 + 0.012), 0.0)).collect();
    let mut hd = Mesh::new();
    hd.tube(&bail, 0.0036, 8, M::Rust);
    m.add(&hd, turn(vec3(0.0, top - 0.010, 0.0), rx(-2.10)));
    m
}

/// Nurse-call indicator: glazed oak case 0.80 x 0.24 m with ten windows and a pair of gongs above,
/// centred on the origin, back on z = 0. Number nine is calling.
pub fn call_board() -> Mesh {
    let mut m = Mesh::new();
    let k = cell(Sign::CallBoard).size;
    let (hx, hy, d) = (0.400, 0.118, 0.066);
    let wood = M::WoodDark;
    let z = d - 0.014;
    m.bevel_box(vec3(-hx, -hy, 0.0), vec3(hx, hy, z - 0.001), 0.002, wood);
    // door frame, moulded, mitred
    let mut p = vec![vec2(-0.002, 0.0), vec2(-0.002, 0.006)];
    p.extend(arc(vec2(0.007, 0.007), 0.009, PI, FRAC_PI_2, 5));
    p.extend([vec2(0.012, 0.0145), vec2(0.030, 0.0145)]);
    p.extend(arc(vec2(0.034, 0.0085), 0.006, FRAC_PI_2, 0.0, 4));
    p.push(vec2(0.040, 0.0));
    sweep(&mut m, &loop_xy(-k * 0.5, k * 0.5, z - 0.001), true, Vec3::Z, &p, wood);
    decal(&mut m, Sign::CallBoard, vec3(0.0, 0.0, z), Vec3::X, Vec3::Y);
    for x in signs::CALL_WINDOWS {
        let c = vec3((x - 0.5) * k.x, (0.5 - signs::CALL_WINDOW_Y) * k.y, z);
        spin(&mut m, on(c, Vec3::Z), &[(0.0275, 0.0), (0.0272, 0.0022), (0.0255, 0.0032), (0.0240, 0.0020), (0.0236, 0.0003)], 32, M::Brass);
    }
    // cornice and base moulds
    let cor = [vec2(0.0, 0.0), vec2(0.0, d - 0.004), vec2(0.003, d + 0.004), vec2(0.010, d + 0.010), vec2(0.016, d + 0.010), vec2(0.018, d + 0.006), vec2(0.018, 0.0)];
    sweep(&mut m, &[vec3(-hx - 0.012, hy, 0.0), vec3(hx + 0.012, hy, 0.0)], false, Vec3::Z, &cor, wood);
    sweep(&mut m, &[vec3(-hx - 0.006, -hy - 0.010, 0.0), vec3(hx + 0.006, -hy - 0.010, 0.0)], false, Vec3::Z, &[vec2(0.0, 0.0), vec2(0.0, d - 0.002), vec2(0.004, d + 0.004), vec2(0.010, d + 0.004), vec2(0.010, 0.0)], wood);
    // hinges, catch and keyhole
    for y in [-0.07, 0.07] {
        m.cylinder(vec3(-hx - 0.002, y - 0.018, z + 0.004), vec3(-hx - 0.002, y + 0.018, z + 0.004), 0.0034, 10, M::Brass);
    }
    spin(&mut m, on(vec3(hx - 0.016, 0.0, d - 0.001), Vec3::Z), &[(0.0075, 0.0), (0.0068, 0.0014), (0.0030, 0.0016), (0.0, 0.0010)], 16, M::Brass);
    m.cuboid(vec3(hx - 0.0168, -0.005, d), vec3(hx - 0.0152, 0.001, d + 0.0009), M::Void);
    // gongs on a backboard with the hammer between them
    let y = hy + 0.062;
    board(&mut m, vec3(-0.095, hy + 0.016, 0.0), vec3(0.095, hy + 0.108, 0.016), 0.004, true, wood);
    for x in [-0.046f32, 0.046] {
        m.cylinder(vec3(x, y, 0.014), vec3(x, y, 0.040), 0.0050, 10, M::Steel);
        spin(&mut m, on(vec3(x, y, 0.018), Vec3::Z), &[(0.0355, 0.0), (0.0365, 0.001), (0.0350, 0.007), (0.0290, 0.016), (0.0180, 0.0225), (0.0060, 0.0255), (0.0, 0.0258)], 36, M::Brass);
        screw(&mut m, vec3(x, y, 0.0435), Vec3::Z, 0.0055, M::Brass);
    }
    m.tube(&curve(&[vec3(0.004, hy + 0.020, 0.024), vec3(0.001, hy + 0.045, 0.026), vec3(0.003, y + 0.006, 0.026)], 5), 0.0014, 6, M::Steel);
    m.sphere(vec3(0.003, y + 0.010, 0.026), 0.0068, 14, M::Brass);
    // cables in at the top
    m.tube(&curve(&[vec3(0.150, hy + 0.012, 0.018), vec3(0.150, hy + 0.060, 0.010), vec3(0.151, hy + 0.150, 0.008)], 5), 0.0050, 8, M::Rubber);
    m
}

/// Moulded skirting 0.18 m high along X, centred, standing on y = 0 against z = 0.
pub fn skirting(len: f32) -> Mesh {
    let mut p = vec![vec2(0.0, 0.0), vec2(0.0, 0.0200), vec2(0.0020, 0.0220), vec2(0.128, 0.0215), vec2(0.130, 0.0190)];
    p.extend(arc(vec2(0.1385, 0.0190), 0.0050, -2.4, 0.3, 5).map(|v| vec2(v.x, 0.0190 + (v.y - 0.0190) * -0.8)));
    p.extend(arc(vec2(0.160, 0.0165), 0.0150, PI, FRAC_PI_2 + 0.1, 5).map(|v| vec2(v.x, 0.0190 - (v.y - 0.0165) * 0.72)));
    p.extend([vec2(0.166, 0.0085), vec2(0.176, 0.0080), vec2(0.180, 0.0055), vec2(0.180, 0.0)]);
    rail_run(len, &p, 501, |p, n| {
        // mops, boots and beds
        0.93 - 0.06 * edge(n) - 0.22 * near(p.y, 0.014) - 0.15 * near((p.y - 0.075).abs() - 0.02, 0.025) * vnoise2(vec2(p.x * 2.3, 0.0), 0, 4)
    })
}
/// Dado rail 0.064 m high, 0.03 m proud, along X, centred on x and y, back on z = 0.
pub fn dado_rail(len: f32) -> Mesh {
    let mut p = vec![vec2(-0.032, 0.0), vec2(-0.032, 0.008)];
    p.extend(arc(vec2(-0.018, 0.0080), 0.0120, PI, FRAC_PI_2, 5));
    p.extend([vec2(-0.014, 0.0205), vec2(-0.012, 0.0240)]);
    p.extend(arc(vec2(0.002, 0.0200), 0.0105, 2.6, 0.5, 7));
    p.extend([vec2(0.0125, 0.0215), vec2(0.0140, 0.0190), vec2(0.026, 0.0130), vec2(0.0315, 0.0120), vec2(0.032, 0.0)]);
    rail_run(len, &p, 517, |p, n| 0.91 - 0.05 * edge(n) - 0.13 * near(0.030 - p.z, 0.006))
}
/// Sweep a section (height, projection) along X in lengths, not quite straight, and chip it.
fn rail_run(len: f32, prof: &[Vec2], seed: u32, thr: impl Fn(Vec3, Vec3) -> f32) -> Mesh {
    let mut m = Mesh::new();
    let l = len * 0.5;
    let n = (len / 2.6).ceil().max(1.0) as usize;
    let mut r = Rng::new(seed + (len * 10.0) as u32);
    for i in 0..n {
        let (a, b) = (-l + len * i as f32 / n as f32, -l + len * (i + 1) as f32 / n as f32);
        // butt joints open a hair, boards ride out from the wall
        let g = if i + 1 < n { 0.0007 } else { 0.0 };
        let k = ((b - a) / 0.65).ceil() as usize;
        let path: Vec<Vec3> = (0..=k).map(|j| vec3(lerp(a, b - g, j as f32 / k as f32), 0.0, if j == 0 || j == k { r.range(0.0, 0.0012) } else { r.range(0.0, 0.0022) })).collect();
        sweep(&mut m, &path, false, Vec3::Z, prof, WHITE);
        if len > 0.5 {
            for x in [a + 0.09, b - 0.10] {
                let (h, z) = prof.iter().fold((0.0, 0.0), |s, p| if p.y > s.1 { (p.x, p.y) } else { s });
                spin(&mut m, on(vec3(x, h * 0.5 + 0.01, z + 0.0008), Vec3::Z), &[(0.0030, 0.0), (0.0, 0.0002)], 8, M::Rust);
            }
        }
    }
    fine(&mut m, 2.0);
    wear(&mut m, WHITE, &[(0.0, CREAM), (0.045, BARE)], 31.0, 0.013, seed, thr);
    m
}

/// Cast-iron ventilation grating `w` x `h`, centred on the origin, back on z = 0, blades tilted, one bent.
pub fn vent(w: f32, h: f32) -> Mesh {
    let mut m = Mesh::new();
    let iron = M::MetalPaint;
    let (x, y) = (w * 0.5 - 0.024, h * 0.5 - 0.024);
    let mut p = vec![vec2(0.0, 0.0), vec2(0.0, 0.010), vec2(0.002, 0.012), vec2(0.010, 0.012)];
    p.extend(arc(vec2(0.012, 0.0045), 0.0075, FRAC_PI_2, 0.4, 3));
    p.extend([vec2(0.0225, 0.0060), vec2(0.024, 0.0045), vec2(0.024, 0.0)]);
    sweep(&mut m, &loop_xy(vec2(-x, -y), vec2(x, y), 0.0), true, Vec3::Z, &p, iron);
    m.quad(vec3(-x, -y, 0.0006), Vec3::X * 2.0 * x, Vec3::Y * 2.0 * y, 9.0, M::Void);
    let n = (2.0 * y / 0.021).round().max(2.0) as i32;
    for i in 0..n {
        let yy = -y + (i as f32 + 0.5) / n as f32 * 2.0 * y;
        let mut b = Mesh::new();
        b.cuboid_cells(vec3(-x, -0.0095, -0.0012), vec3(x, 0.0095, 0.0012), 0.03, iron);
        if i == n / 2 {
            b.deform(|p| p + vec3(0.0, -0.006, 0.007) * (-(p.x - x * 0.3) * (p.x - x * 0.3) * 900.0).exp());
        }
        m.add(&b, turn(vec3(0.0, yy, 0.0072), rx(-0.72)));
    }
    if w > 0.22 {
        m.bevel_box(vec3(-0.004, -y, 0.009), vec3(0.004, y, 0.0135), 0.001, iron);
    }
    for (sx, sy) in [(-1.0, -1.0), (1.0, -1.0), (-1.0, 1.0), (1.0, 1.0)] {
        screw(&mut m, vec3(sx * (x + 0.012), sy * (y + 0.012), 0.0095), Vec3::Z, 0.0042, M::Rust);
    }
    m
}

/// A plastered bit of wall behind a wall-mounted thing, for the preview tool.
fn wall(m: Mesh, y: f32) -> Mesh {
    let (lo, hi) = m.bounds();
    let mut o = m.transformed(at(0.0, y, 0.0));
    let k = 0.10 + 0.70 * (hi - lo).max_element();
    let c = (lo + hi) * 0.5;
    let y0 = (c.y + y - k).max(0.0);
    o.quad(vec3(c.x - k, y0, 0.0), Vec3::X * 2.0 * k, Vec3::Y * (c.y + y + k - y0), 0.5, M::CleanWall);
    o
}
fn with(mut a: Mesh, b: &Mesh) -> Mesh {
    a.add(b, ID);
    a
}
fn glazed_window(v: u32) -> Mesh {
    with(window(1.1, 2.2, v), &window_glass(1.1, 2.2, v)).transformed(at(0.0, 0.8, 0.0))
}

/// Name -> builder, for the preview tool.
pub const LIST: &[(&str, fn() -> Mesh)] = &[
    ("door_frame", || door_frame(0.926, 2.104, 0.24)),
    ("ward_door_green", || with(ward_door(0), &ward_door_glass(0))),
    ("ward_door_cream", || with(ward_door(1), &ward_door_glass(1))),
    ("ward_door_iron", || with(ward_door(2), &ward_door_glass(2))),
    ("door_hung", || {
        let mut m = door_frame(0.926, 2.104, 0.24);
        let mut d = with(ward_door(0), &ward_door_glass(0));
        d.add(&sign_plate(Sign::Door(9)), Affine3A::from_translation(door_number_at(0)));
        m.add(&d, Affine3A::from_translation(door_hang(0.926, 0.24)));
        m
    }),
    ("front_doors", || {
        let mut m = Mesh::new();
        for (l, x) in [(true, -1.004), (false, 1.004)] {
            m.add(&with(double_door_leaf(l), &double_door_glass(l)), at(x, 0.0, 0.0));
        }
        m
    }),
    ("window_sash", || glazed_window(0)),
    ("window_casement", || glazed_window(1)),
    ("window_iron", || glazed_window(2)),
    ("window_barred", || with(glazed_window(0), &window_bars(1.1, 2.2).transformed(at(0.0, 0.8, -0.07)))),
    ("window_bars", || window_bars(1.1, 2.2)),
    ("radiator", || radiator(12)),
    ("ceiling_pipes", || ceiling_pipes(3.4)),
    ("wall_pipes", || wall(wall_pipes(2.4), 0.3)),
    ("cable_run", || wall(cable_run(2.0), 1.6)),
    ("ceiling_lamp", || with(ceiling_lamp(), &ceiling_lamp_bulb().painted(OPAL))),
    ("ceiling_lamp_lit", || with(ceiling_lamp(), &ceiling_lamp_bulb())),
    ("fluorescent", || with(fluorescent(false), &fluorescent_tubes().painted(OPAL))),
    ("fluorescent_lit", || with(fluorescent(false), &fluorescent_tubes())),
    ("fluorescent_broken", || fluorescent(true)),
    ("crt_tv", || with(crt_tv(), &crt_screen())),
    ("wall_clock", || wall(wall_clock(), 1.8)),
    ("name_letters", || name_letters(6.0).transformed(at(0.0, 0.3, 0.0))),
    ("light_switch", || wall(light_switch(), 1.3)),
    ("wall_phone", || wall(wall_phone(), 1.4)),
    ("wall_phone_off_hook", || wall(wall_phone_off_hook(), 1.4)),
    ("fire_bucket", fire_bucket),
    ("call_board", || wall(call_board(), 1.8)),
    ("skirting", || skirting(2.0)),
    ("dado_rail", || wall(dado_rail(1.6), 1.2)),
    ("vent", || wall(vent(0.30, 0.22), 0.5)),
    ("name_tablet", || sign_plate(Sign::Name).transformed(at(0.0, 0.5, 0.0))),
    ("signs", || {
        let mut m = Mesh::new();
        let mut y = 0.12;
        for (a, b) in [(Sign::Ward9, Sign::Hydrotherapy), (Sign::Silence, Sign::DayRoom), (Sign::NoExit, Sign::Reception), (Sign::StaffOnly, Sign::Exit), (Sign::Arrow, Sign::ArrowLeft)] {
            m.add(&sign_plate(a), at(-0.36, y, 0.0));
            m.add(&sign_plate(b), at(0.36, y, 0.0));
            y += 0.23;
        }
        for n in 1..=14 {
            m.add(&sign_plate(Sign::Door(n)), at((n as f32 - 7.5) * 0.115, y - 0.04, 0.0));
        }
        wall(m, 0.4)
    }),
    ("sign_ward9", || wall(sign_plate(Sign::Ward9), 1.5)),
    ("notices", || {
        let mut m = Mesh::new();
        for (i, k) in [Sign::Admission, Sign::Rounds, Sign::Orders, Sign::Visiting, Sign::PhoneCard].into_iter().enumerate() {
            m.add(&notice(k), at(i as f32 * 0.25 - 0.5, 0.0, 0.0));
        }
        wall(m, 1.3)
    }),
    ("notice_admission", || wall(notice(Sign::Admission), 1.3)),
    ("loose_sheet", || loose_sheet(Sign::Admission, 5)),
];
