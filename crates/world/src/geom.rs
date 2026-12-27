//! Mesh building blocks. UVs are always in metres so materials tile at real-world scale.
use crate::material::M;
use glam::{Affine3A, Quat, Vec2, Vec3, vec2, vec3};
use std::collections::HashMap;

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Vertex {
    pub p: Vec3,
    pub n: Vec3,
    pub uv: Vec2,
}

/// Indexed triangle mesh with one material per triangle. Counter-clockwise is the front.
#[derive(Clone, Debug, Default)]
pub struct Mesh {
    pub v: Vec<Vertex>,
    pub t: Vec<[u32; 3]>,
    pub m: Vec<M>,
}

pub fn xf(pos: Vec3, rot: Quat, scale: f32) -> Affine3A {
    Affine3A::from_scale_rotation_translation(Vec3::splat(scale), rot, pos)
}
pub fn at(x: f32, y: f32, z: f32) -> Affine3A {
    Affine3A::from_translation(vec3(x, y, z))
}
/// Translate then yaw (radians, counter-clockwise seen from above).
pub fn at_yaw(x: f32, y: f32, z: f32, yaw: f32) -> Affine3A {
    Affine3A::from_rotation_translation(Quat::from_rotation_y(yaw), vec3(x, y, z))
}

impl Mesh {
    pub fn new() -> Self {
        Self::default()
    }
    pub fn is_empty(&self) -> bool {
        self.t.is_empty()
    }
    pub fn bounds(&self) -> (Vec3, Vec3) {
        self.v.iter().fold((Vec3::splat(f32::MAX), Vec3::splat(f32::MIN)), |(a, b), v| (a.min(v.p), b.max(v.p)))
    }
    pub fn vert(&mut self, p: Vec3, n: Vec3, uv: Vec2) -> u32 {
        self.v.push(Vertex { p, n, uv });
        self.v.len() as u32 - 1
    }
    pub fn tri(&mut self, a: u32, b: u32, c: u32, m: M) {
        self.t.push([a, b, c]);
        self.m.push(m);
    }
    /// Append `o`, transformed.
    pub fn add(&mut self, o: &Mesh, x: Affine3A) -> &mut Self {
        let base = self.v.len() as u32;
        let nm = glam::Mat3A::from(x.matrix3.inverse().transpose());
        let flip = x.matrix3.determinant() < 0.0;
        self.v.extend(o.v.iter().map(|v| Vertex {
            p: x.transform_point3(v.p),
            n: Vec3::from(nm * glam::Vec3A::from(v.n)).normalize_or_zero(),
            uv: v.uv,
        }));
        self.t.extend(o.t.iter().map(|t| {
            let t = if flip { [t[0], t[2], t[1]] } else { *t };
            t.map(|i| i + base)
        }));
        self.m.extend_from_slice(&o.m);
        self
    }
    pub fn transformed(&self, x: Affine3A) -> Mesh {
        let mut m = Mesh::new();
        m.add(self, x);
        m
    }
    /// Repaint every triangle.
    pub fn painted(mut self, m: M) -> Mesh {
        self.m.iter_mut().for_each(|x| *x = m);
        self
    }
    /// Move every vertex through `f`, then rebuild normals.
    pub fn deform(&mut self, f: impl Fn(Vec3) -> Vec3) {
        // Transport normals with finite differences so hard edges stay hard.
        for v in &mut self.v {
            let e = 1e-3;
            let t = v.n.any_orthonormal_vector();
            let b = v.n.cross(t);
            let p = f(v.p);
            let n = (f(v.p + t * e) - p).cross(f(v.p + b * e) - p);
            v.n = n.normalize_or(v.n);
            v.p = p;
        }
    }
    /// Cut every triangle of material `m` into four, `times` over. A bend applied afterwards then shows no facets.
    pub fn finer(&mut self, m: M, times: u32) {
        for _ in 0..times {
            let mut mid = HashMap::new();
            for k in 0..self.t.len() {
                if self.m[k] != m {
                    continue;
                }
                let [a, b, c] = self.t[k];
                let [d, e, f] = [(a, b), (b, c), (c, a)].map(|(i, j)| {
                    *mid.entry((i.min(j), i.max(j))).or_insert_with(|| {
                        let (p, q) = (self.v[i as usize], self.v[j as usize]);
                        self.vert((p.p + q.p) * 0.5, (p.n + q.n).normalize_or(p.n), (p.uv + q.uv) * 0.5)
                    })
                });
                self.t[k] = [d, e, f];
                for t in [[a, d, f], [d, b, e], [f, e, c]] {
                    self.tri(t[0], t[1], t[2], m);
                }
            }
        }
    }
    /// Recompute normals. Vertices at the same position whose faces meet at less than
    /// `angle_deg` share a smooth normal; sharper edges are split.
    pub fn smooth(&mut self, angle_deg: f32) {
        let cos = angle_deg.to_radians().cos();
        let key = |p: Vec3| ((p.x * 8192.0).round() as i32, (p.y * 8192.0).round() as i32, (p.z * 8192.0).round() as i32);
        let fnrm: Vec<Vec3> = self
            .t
            .iter()
            .map(|t| {
                let [a, b, c] = t.map(|i| self.v[i as usize].p);
                (b - a).cross(c - a)
            })
            .collect();
        let mut at: HashMap<(i32, i32, i32), Vec<u32>> = HashMap::new();
        for (f, t) in self.t.iter().enumerate() {
            for &i in t {
                at.entry(key(self.v[i as usize].p)).or_default().push(f as u32);
            }
        }
        let mut nv = Vec::with_capacity(self.t.len() * 3);
        for (f, t) in self.t.iter_mut().enumerate() {
            let fu = fnrm[f].normalize_or_zero();
            for i in t.iter_mut() {
                let mut v = self.v[*i as usize];
                let mut n = Vec3::ZERO;
                for &g in &at[&key(v.p)] {
                    if fnrm[g as usize].normalize_or_zero().dot(fu) >= cos {
                        n += fnrm[g as usize];
                    }
                }
                v.n = n.normalize_or(fu);
                *i = nv.len() as u32;
                nv.push(v);
            }
        }
        self.v = nv;
        self.weld();
    }
    /// Merge identical vertices.
    pub fn weld(&mut self) {
        let mut map: HashMap<[i32; 8], u32> = HashMap::with_capacity(self.v.len());
        let mut nv: Vec<Vertex> = Vec::with_capacity(self.v.len() / 2);
        let mut re = Vec::with_capacity(self.v.len());
        for v in &self.v {
            let q = |x: f32, s: f32| (x * s).round() as i32;
            let k = [
                q(v.p.x, 16384.0), q(v.p.y, 16384.0), q(v.p.z, 16384.0),
                q(v.n.x, 512.0), q(v.n.y, 512.0), q(v.n.z, 512.0),
                q(v.uv.x, 8192.0), q(v.uv.y, 8192.0),
            ];
            re.push(*map.entry(k).or_insert_with(|| {
                nv.push(*v);
                nv.len() as u32 - 1
            }));
        }
        for t in &mut self.t {
            *t = t.map(|i| re[i as usize]);
        }
        self.v = nv;
    }
    /// Replace UVs with a box projection in metres (good for blocky or irregular shapes).
    pub fn box_uv(&mut self) {
        for v in &mut self.v {
            let a = v.n.abs();
            v.uv = if a.y > a.x && a.y > a.z {
                vec2(v.p.x, v.p.z)
            } else if a.x > a.z {
                vec2(v.p.z, -v.p.y)
            } else {
                vec2(v.p.x, -v.p.y)
            };
        }
    }

    /// Flat quad from corner `o` along `u` and `v`, facing u x v, split so no cell exceeds `cell` metres.
    pub fn quad(&mut self, o: Vec3, u: Vec3, v: Vec3, cell: f32, m: M) -> &mut Self {
        let n = u.cross(v).normalize_or_zero();
        let (lu, lv) = (u.length(), v.length());
        let nu = ((lu / cell).ceil() as u32).max(1);
        let nv = ((lv / cell).ceil() as u32).max(1);
        let base = self.v.len() as u32;
        for j in 0..=nv {
            for i in 0..=nu {
                let (a, b) = (i as f32 / nu as f32, j as f32 / nv as f32);
                let p = o + u * a + v * b;
                let an = n.abs();
                // world-anchored uv so neighbouring panels line up
                let uv = if an.y > 0.7 { vec2(p.x, p.z) } else if an.x > an.z { vec2(p.z, -p.y) } else { vec2(p.x, -p.y) };
                self.vert(p, n, uv);
            }
        }
        for j in 0..nv {
            for i in 0..nu {
                let a = base + j * (nu + 1) + i;
                let (b, c, d) = (a + 1, a + nu + 2, a + nu + 1);
                self.tri(a, b, c, m);
                self.tri(a, c, d, m);
            }
        }
        self
    }
    /// Sharp box between two corners.
    pub fn cuboid(&mut self, lo: Vec3, hi: Vec3, m: M) -> &mut Self {
        self.cuboid_cells(lo, hi, 1e9, m)
    }
    pub fn cuboid_cells(&mut self, lo: Vec3, hi: Vec3, cell: f32, m: M) -> &mut Self {
        let d = hi - lo;
        let (x, y, z) = (vec3(d.x, 0.0, 0.0), vec3(0.0, d.y, 0.0), vec3(0.0, 0.0, d.z));
        self.quad(lo + z, x, y, cell, m); // +z
        self.quad(lo + x, -x, y, cell, m); // -z
        self.quad(lo + x + z, -z, y, cell, m); // +x
        self.quad(lo, z, y, cell, m); // -x
        self.quad(lo + y + z, x, -z, cell, m); // +y
        self.quad(lo, x, z, cell, m); // -y
        self
    }
    /// Box with rounded edges of radius `r`: catches highlights the way real objects do.
    pub fn bevel_box(&mut self, lo: Vec3, hi: Vec3, r: f32, m: M) -> &mut Self {
        let r = r.min((hi - lo).min_element() * 0.499);
        let (ilo, ihi) = (lo + r, hi - r);
        let seg = if r > 0.02 { 3 } else { 2 };
        let axes = [(Vec3::X, Vec3::Y, Vec3::Z), (Vec3::Y, Vec3::Z, Vec3::X), (Vec3::Z, Vec3::X, Vec3::Y)];
        let mut b = Mesh::new();
        for (u, v, w) in axes {
            for s in [-1.0f32, 1.0] {
                let mut coords = vec![];
                for k in 0..=seg {
                    coords.push(-1.0 + 0.0 * k as f32);
                }
                coords.clear();
                // parametric coordinate per axis: corner arc, flat, corner arc
                let ang: Vec<f32> = (0..=seg).map(|k| -std::f32::consts::FRAC_PI_4 + std::f32::consts::FRAC_PI_4 * k as f32 / seg as f32).collect();
                let line: Vec<(f32, f32)> = ang.iter().map(|a| (0.0, a.tan())).chain(ang.iter().rev().map(|a| (1.0, -a.tan()))).collect();
                let base = b.v.len() as u32;
                let nn = line.len() as u32;
                for &(tv, av) in &line {
                    for &(tu, au) in &line {
                        let dir = (w * s + u * au + v * av).normalize();
                        let c = u * lerp3(ilo, ihi, u, tu) + v * lerp3(ilo, ihi, v, tv) + w * if s > 0.0 { ihi.dot(w) } else { ilo.dot(w) };
                        b.vert(c + dir * r, dir, Vec2::ZERO);
                    }
                }
                for j in 0..nn - 1 {
                    for i in 0..nn - 1 {
                        let a = base + j * nn + i;
                        if s > 0.0 {
                            b.tri(a, a + 1, a + nn + 1, m);
                            b.tri(a, a + nn + 1, a + nn, m);
                        } else {
                            b.tri(a, a + nn + 1, a + 1, m);
                            b.tri(a, a + nn, a + nn + 1, m);
                        }
                    }
                }
            }
        }
        b.box_uv();
        self.add(&b, Affine3A::IDENTITY)
    }
    /// Surface of revolution round Y. `prof` is (radius, y) from bottom to top.
    pub fn lathe(&mut self, prof: &[(f32, f32)], seg: u32, m: M) -> &mut Self {
        let mut b = Mesh::new();
        let mut len = 0.0;
        let rmax = prof.iter().fold(0.0f32, |a, p| a.max(p.0));
        for (k, &(r, y)) in prof.iter().enumerate() {
            if k > 0 {
                len += vec2(r - prof[k - 1].0, y - prof[k - 1].1).length();
            }
            for i in 0..=seg {
                let a = i as f32 / seg as f32 * std::f32::consts::TAU;
                b.vert(vec3(a.cos() * r, y, a.sin() * r), Vec3::Y, vec2(a * rmax, len));
            }
        }
        let n = seg + 1;
        for k in 0..prof.len() as u32 - 1 {
            for i in 0..seg {
                let a = k * n + i;
                if prof[k as usize].0 > 1e-6 {
                    b.tri(a, a + n + 1, a + 1, m);
                }
                if prof[k as usize + 1].0 > 1e-6 {
                    b.tri(a, a + n, a + n + 1, m);
                }
            }
        }
        b.smooth(40.0);
        self.add(&b, Affine3A::IDENTITY)
    }
    /// Capped cylinder from a to b.
    pub fn cylinder(&mut self, a: Vec3, b: Vec3, r: f32, seg: u32, m: M) -> &mut Self {
        let l = a.distance(b);
        let mut c = Mesh::new();
        c.lathe(&[(0.0, 0.0), (r, 0.0), (r, l), (0.0, l)], seg, m);
        let q = Quat::from_rotation_arc(Vec3::Y, (b - a).normalize_or(Vec3::Y));
        self.add(&c, Affine3A::from_rotation_translation(q, a))
    }
    pub fn sphere(&mut self, c: Vec3, r: f32, seg: u32, m: M) -> &mut Self {
        let k = seg / 2;
        let prof: Vec<(f32, f32)> = (0..=k)
            .map(|i| {
                let a = std::f32::consts::PI * (i as f32 / k as f32 - 0.5);
                (if i == 0 || i == k { 0.0 } else { a.cos() * r }, a.sin() * r)
            })
            .collect();
        let mut s = Mesh::new();
        s.lathe(&prof, seg, m);
        s.v.iter_mut().for_each(|v| v.n = v.p.normalize());
        self.add(&s, Affine3A::from_translation(c))
    }
    /// Round tube through `pts` (already smooth, or use `curve` first), radius `r`, capped.
    pub fn tube(&mut self, pts: &[Vec3], r: f32, seg: u32, m: M) -> &mut Self {
        if pts.len() < 2 {
            return self;
        }
        let base = self.v.len() as u32;
        let mut side = (pts[1] - pts[0]).normalize().any_orthonormal_vector();
        let (mut len, n) = (0.0, seg + 1);
        for (k, &p) in pts.iter().enumerate() {
            let d = if k == 0 { pts[1] - p } else if k == pts.len() - 1 { p - pts[k - 1] } else { (pts[k + 1] - p).normalize_or_zero() + (p - pts[k - 1]).normalize_or_zero() }.normalize_or(Vec3::Y);
            side = (side - d * side.dot(d)).normalize_or(d.any_orthonormal_vector());
            let up = d.cross(side);
            if k > 0 {
                len += p.distance(pts[k - 1]);
            }
            for i in 0..=seg {
                let a = i as f32 / seg as f32 * std::f32::consts::TAU;
                let dir = side * a.cos() + up * a.sin();
                self.vert(p + dir * r, dir, vec2(a * r, len));
            }
        }
        for k in 0..pts.len() as u32 - 1 {
            for i in 0..seg {
                let a = base + k * n + i;
                self.tri(a, a + 1, a + n + 1, m);
                self.tri(a, a + n + 1, a + n, m);
            }
        }
        for (k, s) in [(0usize, -1.0f32), (pts.len() - 1, 1.0)] {
            let q = if k == 0 { pts[0] - pts[1] } else { pts[k] - pts[k - 1] }.normalize_or(Vec3::Y);
            let c = self.vert(pts[k], q, Vec2::ZERO);
            for i in 0..seg {
                let (a, b) = (base + k as u32 * n + i, base + k as u32 * n + i + 1);
                let (va, vb) = (self.v[a as usize], self.v[b as usize]);
                let (a, b) = (self.vert(va.p, q, va.uv), self.vert(vb.p, q, vb.uv));
                if s > 0.0 { self.tri(c, a, b, m) } else { self.tri(c, b, a, m) }
            }
        }
        self
    }
    /// Polygon in the XY plane (counter-clockwise, convex or star-shaped round its centroid) extruded to z = 0..depth.
    pub fn extrude(&mut self, poly: &[Vec2], depth: f32, m: M) -> &mut Self {
        let c = poly.iter().copied().sum::<Vec2>() / poly.len() as f32;
        for (z, s) in [(0.0, -1.0f32), (depth, 1.0)] {
            let n = Vec3::Z * s;
            let ci = self.vert(c.extend(z), n, c * vec2(1.0, -1.0));
            let base = self.v.len() as u32;
            for p in poly {
                self.vert(p.extend(z), n, *p * vec2(1.0, -1.0));
            }
            let k = poly.len() as u32;
            for i in 0..k {
                let (a, b) = (base + i, base + (i + 1) % k);
                if s > 0.0 { self.tri(ci, a, b, m) } else { self.tri(ci, b, a, m) }
            }
        }
        let mut len = 0.0;
        for i in 0..poly.len() {
            let (a, b) = (poly[i], poly[(i + 1) % poly.len()]);
            let n = vec2(b.y - a.y, a.x - b.x).normalize_or_zero().extend(0.0);
            let l2 = len + a.distance(b);
            let q = [
                self.vert(a.extend(0.0), n, vec2(len, 0.0)),
                self.vert(b.extend(0.0), n, vec2(l2, 0.0)),
                self.vert(b.extend(depth), n, vec2(l2, depth)),
                self.vert(a.extend(depth), n, vec2(len, depth)),
            ];
            self.tri(q[0], q[1], q[2], m);
            self.tri(q[0], q[2], q[3], m);
            len = l2;
        }
        self
    }
}

fn lerp3(lo: Vec3, hi: Vec3, axis: Vec3, t: f32) -> f32 {
    lo.dot(axis) + (hi - lo).dot(axis) * t
}

/// Catmull-Rom through `pts`, `per` samples per span.
pub fn curve(pts: &[Vec3], per: usize) -> Vec<Vec3> {
    let g = |i: isize| pts[i.clamp(0, pts.len() as isize - 1) as usize];
    let mut o = vec![];
    for i in 0..pts.len() as isize - 1 {
        let (a, b, c, d) = (g(i - 1), g(i), g(i + 1), g(i + 2));
        for k in 0..per {
            let t = k as f32 / per as f32;
            o.push(0.5 * (2.0 * b + (c - a) * t + (2.0 * a - 5.0 * b + 4.0 * c - d) * t * t + (3.0 * b - a - 3.0 * c + d) * t * t * t));
        }
    }
    o.push(*pts.last().unwrap());
    o
}
/// Polyline whose corners are rounded with radius `r`: bent pipes and bed frames.
pub fn bend(pts: &[Vec3], r: f32, seg: usize) -> Vec<Vec3> {
    let mut o = vec![pts[0]];
    for w in pts.windows(3) {
        let (a, b, c) = (w[0], w[1], w[2]);
        let (u, v) = ((a - b).normalize_or_zero(), (c - b).normalize_or_zero());
        let k = r.min(a.distance(b) * 0.49).min(c.distance(b) * 0.49);
        let (p, q) = (b + u * k, b + v * k);
        for i in 0..=seg {
            let t = i as f32 / seg as f32;
            o.push(p.lerp(b, t).lerp(b.lerp(q, t), t));
        }
    }
    o.push(*pts.last().unwrap());
    o
}

impl Mesh {
    /// `lathe` with its axis standing at `p`.
    pub fn lathe_at(&mut self, prof: &[(f32, f32)], seg: u32, m: M, p: Vec3) -> &mut Self {
        let mut l = Mesh::new();
        l.lathe(prof, seg, m);
        self.add(&l, Affine3A::from_translation(p))
    }
}
