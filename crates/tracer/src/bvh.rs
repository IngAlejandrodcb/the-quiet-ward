//! Eight-wide bounding volume hierarchy with AVX2 box and triangle tests.
use glam::Vec3;
use rayon::prelude::*;
use std::arch::x86_64::*;

const EMPTY: u32 = u32::MAX;
const LEAF: u32 = 1 << 31;

#[repr(C, align(64))]
#[derive(Clone)]
struct Node {
    /// lo.x, lo.y, lo.z, hi.x, hi.y, hi.z for eight children
    b: [[f32; 8]; 6],
    child: [u32; 8],
}
#[repr(C, align(32))]
#[derive(Clone)]
struct Tri8 {
    v0: [[f32; 8]; 3],
    e1: [[f32; 8]; 3],
    e2: [[f32; 8]; 3],
    id: [u32; 8],
}

#[derive(Clone, Copy, Debug)]
pub struct Ray {
    pub o: Vec3,
    pub d: Vec3,
    pub tmin: f32,
    pub tmax: f32,
}
#[derive(Clone, Copy, Debug)]
pub struct Hit {
    pub t: f32,
    pub u: f32,
    pub v: f32,
    pub prim: u32,
    pub inst: u32,
}

#[derive(Clone, Copy)]
pub struct Aabb(pub Vec3, pub Vec3);
impl Aabb {
    pub const NONE: Aabb = Aabb(Vec3::INFINITY, Vec3::NEG_INFINITY);
    #[inline]
    pub fn grow(&mut self, o: Aabb) {
        self.0 = self.0.min(o.0);
        self.1 = self.1.max(o.1);
    }
    #[inline]
    fn area(&self) -> f32 {
        let d = (self.1 - self.0).max(Vec3::ZERO);
        d.x * d.y + d.y * d.z + d.z * d.x
    }
}

struct Tree {
    nodes: Vec<Node>,
    leaves: Vec<[u32; 8]>,
}

/// Split ids into two by binned SAH; returns the split point.
fn split(ids: &mut [u32], bx: &[Aabb], leaf_max: usize) -> usize {
    let mut cb = Aabb::NONE;
    for &i in ids.iter() {
        let c = bx[i as usize].0 + bx[i as usize].1;
        cb.grow(Aabb(c, c));
    }
    const B: usize = 16;
    let ext = cb.1 - cb.0;
    let mut best = (f32::MAX, 0usize, 0usize);
    let cost = |n: usize| n.div_ceil(leaf_max) as f32;
    for ax in 0..3 {
        if ext[ax] < 1e-9 {
            continue;
        }
        let k = B as f32 * 0.9999 / ext[ax];
        let mut bins = [(Aabb::NONE, 0usize); B];
        for &i in ids.iter() {
            let b = bx[i as usize];
            let j = ((b.0[ax] + b.1[ax] - cb.0[ax]) * k) as usize;
            bins[j].0.grow(b);
            bins[j].1 += 1;
        }
        let mut right = [(0.0f32, 0usize); B];
        let (mut a, mut n) = (Aabb::NONE, 0);
        for j in (1..B).rev() {
            a.grow(bins[j].0);
            n += bins[j].1;
            right[j] = (a.area(), n);
        }
        let (mut a, mut n) = (Aabb::NONE, 0);
        for j in 0..B - 1 {
            a.grow(bins[j].0);
            n += bins[j].1;
            let r = right[j + 1];
            if n > 0 && r.1 > 0 {
                let c = a.area() * cost(n) + r.0 * cost(r.1);
                if c < best.0 {
                    best = (c, ax, j);
                }
            }
        }
    }
    if best.0 == f32::MAX {
        return ids.len() / 2;
    }
    let (_, ax, j) = best;
    let k = B as f32 * 0.9999 / ext[ax];
    let mut m = 0;
    for i in 0..ids.len() {
        let b = bx[ids[i] as usize];
        if ((b.0[ax] + b.1[ax] - cb.0[ax]) * k) as usize <= j {
            ids.swap(i, m);
            m += 1;
        }
    }
    m
}

fn bound(ids: &[u32], bx: &[Aabb]) -> Aabb {
    ids.iter().fold(Aabb::NONE, |mut a, &i| {
        a.grow(bx[i as usize]);
        a
    })
}

/// Node 0 of the returned tree is the root of `ids`.
fn build(ids: &mut [u32], bx: &[Aabb], leaf: usize) -> Tree {
    let mut parts: Vec<(&mut [u32], Aabb)> = vec![];
    let b = bound(ids, bx);
    parts.push((ids, b));
    while parts.len() < 8 {
        let Some(i) = (0..parts.len()).filter(|&i| parts[i].0.len() > leaf).max_by(|&a, &b| parts[a].1.area().total_cmp(&parts[b].1.area())) else { break };
        let (s, _) = parts.swap_remove(i);
        let m = split(s, bx, leaf);
        let (l, r) = s.split_at_mut(m);
        let (bl, br) = (bound(l, bx), bound(r, bx));
        parts.push((l, bl));
        parts.push((r, br));
    }
    let mut node = Node { b: [[f32::INFINITY; 8], [f32::INFINITY; 8], [f32::INFINITY; 8], [f32::NEG_INFINITY; 8], [f32::NEG_INFINITY; 8], [f32::NEG_INFINITY; 8]], child: [EMPTY; 8] };
    let big = parts.iter().map(|p| p.0.len()).sum::<usize>() > 4096;
    let bounds: Vec<Aabb> = parts.iter().map(|p| p.1).collect();
    let sub = |p: (&mut [u32], Aabb)| -> Result<Tree, [u32; 8]> {
        if p.0.len() <= leaf {
            let mut l = [EMPTY; 8];
            l[..p.0.len()].copy_from_slice(p.0);
            Err(l)
        } else {
            Ok(build(p.0, bx, leaf))
        }
    };
    let subs: Vec<_> = if big { parts.into_par_iter().map(sub).collect() } else { parts.into_iter().map(sub).collect() };
    let mut t = Tree { nodes: vec![node.clone()], leaves: vec![] };
    for (i, s) in subs.into_iter().enumerate() {
        for ax in 0..3 {
            node.b[ax][i] = bounds[i].0[ax];
            node.b[ax + 3][i] = bounds[i].1[ax];
        }
        match s {
            Err(l) => {
                node.child[i] = LEAF | t.leaves.len() as u32;
                t.leaves.push(l);
            }
            Ok(c) => {
                let (nb, lb) = (t.nodes.len() as u32, t.leaves.len() as u32);
                node.child[i] = nb;
                t.nodes.extend(c.nodes.into_iter().map(|mut n| {
                    for x in &mut n.child {
                        if *x != EMPTY {
                            *x += if *x & LEAF != 0 { lb } else { nb };
                        }
                    }
                    n
                }));
                t.leaves.extend(c.leaves);
            }
        }
    }
    t.nodes[0] = node;
    t
}

/// A ray prepared for box and triangle tests.
#[derive(Clone, Copy)]
struct Pre {
    o: [f32; 3],
    d: [f32; 3],
    inv: [f32; 3],
    tmin: f32,
    /// Row of `Node::b` holding the near plane of each axis; the far plane is three rows off.
    near: [u8; 3],
}
#[inline]
fn pre(o: Vec3, d: Vec3, tmin: f32) -> Pre {
    let inv = |x: f32| if x.abs() < 1e-12 { 1e12f32.copysign(x) } else { 1.0 / x };
    let near = [if d.x < 0.0 { 3 } else { 0 }, if d.y < 0.0 { 4 } else { 1 }, if d.z < 0.0 { 5 } else { 2 }];
    Pre { o: [o.x, o.y, o.z], d: [d.x, d.y, d.z], inv: [inv(d.x), inv(d.y), inv(d.z)], tmin, near }
}
/// Bitmask of children hit, and their entry distances.
#[inline]
#[target_feature(enable = "avx2,fma")]
fn boxes(n: &Node, p: &Pre, tmax: f32) -> (u32, [f32; 8]) {
    let plane = |row: u8, ax: usize| {
        // SAFETY: a row is eight floats.
        let x = unsafe { _mm256_loadu_ps(n.b[(row % 6) as usize].as_ptr()) };
        _mm256_mul_ps(_mm256_sub_ps(x, _mm256_set1_ps(p.o[ax])), _mm256_set1_ps(p.inv[ax]))
    };
    let (a, b, c) = (plane(p.near[0], 0), plane(p.near[1], 1), plane(p.near[2], 2));
    let near = _mm256_max_ps(_mm256_max_ps(a, b), _mm256_max_ps(c, _mm256_set1_ps(p.tmin)));
    let (a, b, c) = (plane(p.near[0] + 3, 0), plane(p.near[1] + 3, 1), plane(p.near[2] + 3, 2));
    let far = _mm256_min_ps(_mm256_min_ps(a, b), _mm256_min_ps(c, _mm256_set1_ps(tmax)));
    let m = _mm256_movemask_ps(_mm256_cmp_ps::<_CMP_LE_OQ>(near, _mm256_mul_ps(far, _mm256_set1_ps(1.0000004)))) as u32;
    let mut t = [0f32; 8];
    // SAFETY: eight floats.
    unsafe { _mm256_storeu_ps(t.as_mut_ptr(), near) };
    (m, t)
}

/// Eight triangles against one ray.
#[inline]
#[target_feature(enable = "avx2,fma")]
fn tri8<const ANY: bool>(t: &Tri8, p: &Pre, hit: &mut Hit) -> bool {
    let mut found = false;
    // SAFETY: arrays are eight floats long.
    let l = |a: &[f32; 8]| unsafe { _mm256_loadu_ps(a.as_ptr()) };
    let (e1, e2) = ([l(&t.e1[0]), l(&t.e1[1]), l(&t.e1[2])], [l(&t.e2[0]), l(&t.e2[1]), l(&t.e2[2])]);
    let cross = |a: &[__m256; 3], b: &[__m256; 3]| {
        [
            _mm256_fmsub_ps(a[1], b[2], _mm256_mul_ps(a[2], b[1])),
            _mm256_fmsub_ps(a[2], b[0], _mm256_mul_ps(a[0], b[2])),
            _mm256_fmsub_ps(a[0], b[1], _mm256_mul_ps(a[1], b[0])),
        ]
    };
    let dot = |a: &[__m256; 3], b: &[__m256; 3]| _mm256_fmadd_ps(a[0], b[0], _mm256_fmadd_ps(a[1], b[1], _mm256_mul_ps(a[2], b[2])));
    let s = |x: f32| _mm256_set1_ps(x);
    let tv = [_mm256_sub_ps(s(p.o[0]), l(&t.v0[0])), _mm256_sub_ps(s(p.o[1]), l(&t.v0[1])), _mm256_sub_ps(s(p.o[2]), l(&t.v0[2]))];
    let d = [s(p.d[0]), s(p.d[1]), s(p.d[2])];
    let pv = cross(&d, &e2);
    let det = dot(&e1, &pv);
    let inv = _mm256_div_ps(_mm256_set1_ps(1.0), det);
    let u = _mm256_mul_ps(dot(&tv, &pv), inv);
    let qv = cross(&tv, &e1);
    let v = _mm256_mul_ps(dot(&d, &qv), inv);
    let tt = _mm256_mul_ps(dot(&e2, &qv), inv);
    let z = _mm256_set1_ps(-1e-6);
    let mut ok = _mm256_and_ps(_mm256_cmp_ps::<_CMP_GE_OQ>(u, z), _mm256_cmp_ps::<_CMP_GE_OQ>(v, z));
    ok = _mm256_and_ps(ok, _mm256_cmp_ps::<_CMP_LE_OQ>(_mm256_add_ps(u, v), _mm256_set1_ps(1.000001)));
    ok = _mm256_and_ps(ok, _mm256_cmp_ps::<_CMP_GT_OQ>(tt, _mm256_set1_ps(p.tmin)));
    ok = _mm256_and_ps(ok, _mm256_cmp_ps::<_CMP_LT_OQ>(tt, _mm256_set1_ps(hit.t)));
    let mut m = _mm256_movemask_ps(ok) as u32;
    if m != 0 && ANY {
        return true;
    }
    if m != 0 {
        let (mut tu, mut tw, mut tl) = ([0f32; 8], [0f32; 8], [0f32; 8]);
        // SAFETY: eight floats each.
        unsafe {
            _mm256_storeu_ps(tl.as_mut_ptr(), tt);
            _mm256_storeu_ps(tu.as_mut_ptr(), u);
            _mm256_storeu_ps(tw.as_mut_ptr(), v);
        }
        while m != 0 {
            let i = m.trailing_zeros() as usize & 7;
            m &= m - 1;
            if tl[i] < hit.t {
                found = true;
                (hit.t, hit.u, hit.v, hit.prim) = (tl[i], tu[i], tw[i], t.id[i]);
            }
        }
    }
    found
}

/// Bottom level: one mesh.
pub struct Blas {
    nodes: Vec<Node>,
    tris: Vec<Tri8>,
    pub bounds: Aabb,
}
impl Blas {
    pub fn new(tri: &[[Vec3; 3]]) -> Blas {
        let bx: Vec<Aabb> = tri.par_iter().map(|t| Aabb(t[0].min(t[1]).min(t[2]), t[0].max(t[1]).max(t[2]))).collect();
        let mut ids: Vec<u32> = (0..tri.len() as u32).collect();
        let t = build(&mut ids, &bx, 8);
        let tris = t
            .leaves
            .iter()
            .map(|l| {
                let mut b = Tri8 { v0: [[0.0; 8]; 3], e1: [[0.0; 8]; 3], e2: [[0.0; 8]; 3], id: *l };
                for (k, &i) in l.iter().enumerate().filter(|x| *x.1 != EMPTY) {
                    let [p, q, r] = tri[i as usize];
                    for ax in 0..3 {
                        b.v0[ax][k] = p[ax];
                        b.e1[ax][k] = q[ax] - p[ax];
                        b.e2[ax][k] = r[ax] - p[ax];
                    }
                }
                b
            })
            .collect();
        let bounds = bx.iter().fold(Aabb::NONE, |mut a, b| {
            a.grow(*b);
            a
        });
        if tri.len() > 1000000 { let f: usize = t.leaves.iter().map(|l| l.iter().filter(|i| **i != EMPTY).count()).sum(); let k: usize = t.nodes.iter().map(|n| n.child.iter().filter(|c| **c != EMPTY).count()).sum(); eprintln!("nodes {} kids {:.2} leaves {} fill {:.2}", t.nodes.len(), k as f64 / t.nodes.len() as f64, t.leaves.len(), f as f64 / t.leaves.len() as f64); }
        Blas { nodes: t.nodes, tris, bounds }
    }
}

/// Placed mesh.
pub struct Inst {
    pub blas: usize,
    pub to_local: glam::Affine3A,
    pub to_world: glam::Affine3A,
    pub vis: u8,
    pub glow: f32,
    /// Emission of this object is also sampled as a light, so diffuse bounces skip it.
    pub has_light: bool,
}

/// Top level over instances. Rebuilt every frame. Its leaves are the parts just under each mesh's root, so that
/// overlapping objects are told apart early.
pub struct Tlas {
    nodes: Vec<Node>,
    /// (instance, node in its mesh)
    parts: Vec<(u32, u32)>,
}
impl Tlas {
    pub fn new(inst: &[Inst], blas: &[Blas]) -> Tlas {
        let (mut parts, mut bx) = (vec![], vec![]);
        for (k, i) in inst.iter().enumerate().filter(|i| i.1.vis != 0) {
            let root = &blas[i.blas].nodes[0];
            for c in (0..8).filter(|&c| root.child[c] != EMPTY) {
                let mut a = Aabb::NONE;
                for j in 0..8usize {
                    let q = i.to_world.transform_point3(Vec3::from_array(std::array::from_fn(|ax| root.b[ax + 3 * (j >> ax & 1)][c])));
                    a.grow(Aabb(q, q));
                }
                parts.push((k as u32, root.child[c]));
                bx.push(a);
            }
        }
        if parts.is_empty() {
            return Tlas { nodes: vec![], parts };
        }
        let mut ids: Vec<u32> = (0..parts.len() as u32).collect();
        let t = build(&mut ids, &bx, 1);
        Tlas { nodes: t.nodes, parts: t.leaves.iter().map(|l| parts[l[0] as usize]).collect() }
    }
    #[target_feature(enable = "avx2,fma")]
    fn walk<const ANY: bool>(&self, inst: &[Inst], blas: &[Blas], r: &Ray, mask: u8) -> Option<Hit> {
        const D: usize = 128;
        let mut hit = Hit { t: r.tmax, u: 0.0, v: 0.0, prim: 0, inst: EMPTY };
        if self.nodes.is_empty() {
            return None;
        }
        let top = pre(r.o, r.d, r.tmin);
        let mut low = Pre { ..top };
        // node code and entry distance; entries below `base` belong to the top level
        let mut stack = [(0u32, 0f32); D];
        let (mut n, mut base, mut c) = (0usize, 0usize, 0u32);
        // mesh being walked and its instance
        let mut mesh: Option<&Blas> = None;
        let (mut cur, mut loaded) = (EMPTY, EMPTY);
        let (mut nodes, mut p) = (&self.nodes[..], &top);
        loop {
            if c & LEAF == 0 {
                let node = &nodes[c as usize];
                let (mut m, t) = boxes(node, p, hit.t);
                if m != 0 {
                    let i = m.trailing_zeros() as usize & 7;
                    m &= m - 1;
                    c = node.child[i];
                    if m != 0 {
                        let mut tc = t[i];
                        let s0 = n;
                        while m != 0 {
                            let i = m.trailing_zeros() as usize & 7;
                            m &= m - 1;
                            let mut e = (node.child[i], t[i]);
                            if e.1 < tc {
                                std::mem::swap(&mut e.0, &mut c);
                                std::mem::swap(&mut e.1, &mut tc);
                            }
                            // nearest stays on top; any-hit rays do not care
                            let mut j = n;
                            while !ANY && j > s0 && stack[(j - 1) % D].1 < e.1 {
                                stack[j % D] = stack[(j - 1) % D];
                                j -= 1;
                            }
                            stack[j % D] = e;
                            n += 1;
                        }
                    }
                    continue;
                }
            } else if let Some(m) = mesh {
                if tri8::<ANY>(&m.tris[(c & !LEAF) as usize], &low, &mut hit) {
                    hit.inst = cur;
                    if ANY {
                        return Some(hit);
                    }
                }
            } else {
                let (k, node) = self.parts[(c & !LEAF) as usize];
                let q = &inst[k as usize];
                if q.vis & mask != 0 {
                    if loaded != k {
                        low = pre(q.to_local.transform_point3(r.o), q.to_local.transform_vector3(r.d), r.tmin);
                    }
                    (cur, loaded, c, base) = (k, k, node, n);
                    let m = &blas[q.blas];
                    (mesh, nodes) = (Some(m), &m.nodes[..]);
                    p = &low;
                    continue;
                }
            }
            loop {
                if n == base {
                    if mesh.take().is_none() || n == 0 {
                        return (hit.inst != EMPTY).then_some(hit);
                    }
                    (base, nodes, p) = (0, &self.nodes[..], &top);
                }
                n -= 1;
                let e = stack[n % D];
                if e.1 <= hit.t {
                    c = e.0;
                    break;
                }
            }
        }
    }
    /// Nearest hit among instances visible to `mask`.
    #[inline]
    pub fn hit(&self, inst: &[Inst], blas: &[Blas], r: &Ray, mask: u8) -> Option<Hit> {
        // SAFETY: AVX2 and FMA are checked once in `Tracer::new`.
        unsafe { self.walk::<false>(inst, blas, r, mask) }
    }
    /// Is anything in the way?
    #[inline]
    pub fn blocked(&self, inst: &[Inst], blas: &[Blas], r: &Ray, mask: u8) -> bool {
        // SAFETY: as above.
        unsafe { self.walk::<true>(inst, blas, r, mask).is_some() }
    }
    /// A bundle of similar rays at once: camera rays of neighbouring samples, or their shadow rays to one lamp.
    /// Returns the rays that hit something as bits; `out` is only filled for `ANY = false`.
    pub fn bundle<const ANY: bool>(&self, inst: &[Inst], blas: &[Blas], rays: &[Ray], mask: u8, out: &mut [Hit; 16]) -> u16 {
        // SAFETY: compiled only for machines that have AVX-512.
        #[cfg(target_feature = "avx512f")]
        return unsafe { wide::walk::<ANY>(self, inst, blas, rays, mask, out) };
        #[cfg(not(target_feature = "avx512f"))]
        rays.iter().zip(out).enumerate().fold(0, |m, (i, (r, o))| {
            let h = unsafe { self.walk::<ANY>(inst, blas, r, mask) };
            if let Some(h) = h {
                *o = h;
            }
            m | (h.is_some() as u16) << i
        })
    }
}

/// Sixteen rays walk the tree together.
#[cfg(target_feature = "avx512f")]
mod wide {
    use super::*;
    type F = __m512;
    #[derive(Clone, Copy)]
    struct Rays {
        o: [F; 3],
        d: [F; 3],
        inv: [F; 3],
    }
    #[inline]
    #[target_feature(enable = "avx512f")]
    fn load(f: impl Fn(usize) -> f32) -> F {
        let a: [f32; 16] = std::array::from_fn(f);
        // SAFETY: sixteen floats.
        unsafe { _mm512_loadu_ps(a.as_ptr()) }
    }
    #[inline]
    #[target_feature(enable = "avx512f")]
    fn invert(d: [F; 3]) -> [F; 3] {
        let one = _mm512_set1_ps(1.0);
        let f = |x: F| {
            let tiny = _mm512_cmp_ps_mask::<_CMP_LT_OQ>(_mm512_abs_ps(x), _mm512_set1_ps(1e-12));
            _mm512_mask_mov_ps(_mm512_div_ps(one, x), tiny, _mm512_set1_ps(1e12))
        };
        [f(d[0]), f(d[1]), f(d[2])]
    }
    #[inline]
    #[target_feature(enable = "avx512f")]
    fn affine(m: &glam::Affine3A, v: &[F; 3], w: f32) -> [F; 3] {
        let (x, y, z, t) = (m.x_axis, m.y_axis, m.z_axis, m.translation * w);
        let f = |a: f32, b: f32, c: f32, d: f32| {
            let s = |x: f32| _mm512_set1_ps(x);
            _mm512_fmadd_ps(v[0], s(a), _mm512_fmadd_ps(v[1], s(b), _mm512_fmadd_ps(v[2], s(c), s(d))))
        };
        [f(x.x, y.x, z.x, t.x), f(x.y, y.y, z.y, t.y), f(x.z, y.z, z.z, t.z)]
    }
    #[target_feature(enable = "avx512f,avx2,fma")]
    pub fn walk<const ANY: bool>(tlas: &Tlas, inst: &[Inst], blas: &[Blas], rays: &[Ray], mask: u8, out: &mut [Hit; 16]) -> u16 {
        const D: usize = 160;
        let count = rays.len().min(16);
        if tlas.nodes.is_empty() || count == 0 {
            return 0;
        }
        let r = |i: usize| &rays[i.min(count - 1)];
        let (o, d) = ([load(|i| r(i).o.x), load(|i| r(i).o.y), load(|i| r(i).o.z)], [load(|i| r(i).d.x), load(|i| r(i).d.y), load(|i| r(i).d.z)]);
        let top = Rays { o, d, inv: invert(d) };
        let mut low = top;
        let tmin = load(|i| r(i).tmin);
        let mut tmax = load(|i| r(i).tmax);
        // rays still looking for something
        let mut live = (0xffffu32 >> (16 - count)) as u16;
        let mut found = 0u16;
        let mut stack = [(0u32, 0u16, 0f32); D];
        let (mut n, mut base, mut c, mut m) = (0usize, 0usize, 0u32, live);
        let mut mesh: Option<&Blas> = None;
        let (mut cur, mut loaded) = (EMPTY, EMPTY);
        loop {
            if c & LEAF == 0 {
                let (nodes, p) = match mesh {
                    Some(b) => (&b.nodes, &low),
                    None => (&tlas.nodes, &top),
                };
                let node = &nodes[c as usize];
                let s0 = n;
                let mut best = (EMPTY, 0u16, f32::INFINITY);
                for k in 0..8 {
                    if node.child[k] == EMPTY {
                        continue;
                    }
                    let (mut a, mut b) = (tmin, tmax);
                    for ax in 0..3 {
                        let lo = _mm512_mul_ps(_mm512_sub_ps(_mm512_set1_ps(node.b[ax][k]), p.o[ax]), p.inv[ax]);
                        let hi = _mm512_mul_ps(_mm512_sub_ps(_mm512_set1_ps(node.b[ax + 3][k]), p.o[ax]), p.inv[ax]);
                        a = _mm512_max_ps(a, _mm512_min_ps(lo, hi));
                        b = _mm512_min_ps(b, _mm512_max_ps(lo, hi));
                    }
                    let h = _mm512_mask_cmp_ps_mask::<_CMP_LE_OQ>(m, a, _mm512_mul_ps(b, _mm512_set1_ps(1.0000004)));
                    if h == 0 {
                        continue;
                    }
                    let mut e = (node.child[k], h, _mm512_mask_reduce_min_ps(h, a));
                    if e.2 < best.2 {
                        std::mem::swap(&mut e, &mut best);
                    }
                    if e.0 != EMPTY {
                        let mut j = n;
                        while !ANY && j > s0 && stack[(j - 1) % D].2 < e.2 {
                            stack[j % D] = stack[(j - 1) % D];
                            j -= 1;
                        }
                        stack[j % D] = e;
                        n += 1;
                    }
                }
                if best.0 != EMPTY {
                    (c, m) = (best.0, best.1);
                    continue;
                }
            } else if let Some(b) = mesh {
                let t = &b.tris[(c & !LEAF) as usize];
                for k in 0..8 {
                    if t.id[k] == EMPTY {
                        break;
                    }
                    let s = |a: &[[f32; 8]; 3]| [_mm512_set1_ps(a[0][k]), _mm512_set1_ps(a[1][k]), _mm512_set1_ps(a[2][k])];
                    let cross = |a: &[F; 3], b: &[F; 3]| {
                        [
                            _mm512_fmsub_ps(a[1], b[2], _mm512_mul_ps(a[2], b[1])),
                            _mm512_fmsub_ps(a[2], b[0], _mm512_mul_ps(a[0], b[2])),
                            _mm512_fmsub_ps(a[0], b[1], _mm512_mul_ps(a[1], b[0])),
                        ]
                    };
                    let dot = |a: &[F; 3], b: &[F; 3]| _mm512_fmadd_ps(a[0], b[0], _mm512_fmadd_ps(a[1], b[1], _mm512_mul_ps(a[2], b[2])));
                    let (v0, e1, e2) = (s(&t.v0), s(&t.e1), s(&t.e2));
                    let pv = cross(&low.d, &e2);
                    let inv = _mm512_div_ps(_mm512_set1_ps(1.0), dot(&e1, &pv));
                    let tv = [_mm512_sub_ps(low.o[0], v0[0]), _mm512_sub_ps(low.o[1], v0[1]), _mm512_sub_ps(low.o[2], v0[2])];
                    let u = _mm512_mul_ps(dot(&tv, &pv), inv);
                    let qv = cross(&tv, &e1);
                    let v = _mm512_mul_ps(dot(&low.d, &qv), inv);
                    let tt = _mm512_mul_ps(dot(&e2, &qv), inv);
                    let z = _mm512_set1_ps(-1e-6);
                    let mut h = _mm512_mask_cmp_ps_mask::<_CMP_GE_OQ>(m & live, u, z);
                    h = _mm512_mask_cmp_ps_mask::<_CMP_GE_OQ>(h, v, z);
                    h = _mm512_mask_cmp_ps_mask::<_CMP_LE_OQ>(h, _mm512_add_ps(u, v), _mm512_set1_ps(1.000001));
                    h = _mm512_mask_cmp_ps_mask::<_CMP_GT_OQ>(h, tt, tmin);
                    h = _mm512_mask_cmp_ps_mask::<_CMP_LT_OQ>(h, tt, tmax);
                    if h == 0 {
                        continue;
                    }
                    found |= h;
                    if ANY {
                        live &= !h;
                        if live == 0 {
                            return found;
                        }
                        continue;
                    }
                    tmax = _mm512_mask_mov_ps(tmax, h, tt);
                    let (mut at, mut au, mut av) = ([0f32; 16], [0f32; 16], [0f32; 16]);
                    // SAFETY: sixteen floats each.
                    unsafe {
                        _mm512_storeu_ps(at.as_mut_ptr(), tt);
                        _mm512_storeu_ps(au.as_mut_ptr(), u);
                        _mm512_storeu_ps(av.as_mut_ptr(), v);
                    }
                    while h != 0 {
                        let i = h.trailing_zeros() as usize & 15;
                        h &= h - 1;
                        out[i] = Hit { t: at[i], u: au[i], v: av[i], prim: t.id[k], inst: cur };
                    }
                }
            } else {
                let (k, node) = tlas.parts[(c & !LEAF) as usize];
                let q = &inst[k as usize];
                if q.vis & mask != 0 {
                    if loaded != k {
                        let d = affine(&q.to_local, &top.d, 0.0);
                        low = Rays { o: affine(&q.to_local, &top.o, 1.0), d, inv: invert(d) };
                    }
                    (cur, loaded, c, base, mesh) = (k, k, node, n, Some(&blas[q.blas]));
                    continue;
                }
            }
            loop {
                if n == base {
                    if mesh.take().is_none() || n == 0 {
                        return found;
                    }
                    base = 0;
                }
                n -= 1;
                let e = stack[n % D];
                m = _mm512_mask_cmp_ps_mask::<_CMP_LE_OQ>(e.1 & live, _mm512_set1_ps(e.2), tmax);
                if m != 0 {
                    c = e.0;
                    break;
                }
            }
        }
    }
}
