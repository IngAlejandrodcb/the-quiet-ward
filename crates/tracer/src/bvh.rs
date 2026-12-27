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
fn build(ids: &mut [u32], bx: &[Aabb]) -> Tree {
    let mut parts: Vec<(&mut [u32], Aabb)> = vec![];
    let b = bound(ids, bx);
    parts.push((ids, b));
    while parts.len() < 8 {
        let Some(i) = (0..parts.len()).filter(|&i| parts[i].0.len() > 8).max_by(|&a, &b| parts[a].1.area().total_cmp(&parts[b].1.area())) else { break };
        let (s, _) = parts.swap_remove(i);
        let m = split(s, bx, 8);
        let (l, r) = s.split_at_mut(m);
        let (bl, br) = (bound(l, bx), bound(r, bx));
        parts.push((l, bl));
        parts.push((r, br));
    }
    let mut node = Node { b: [[f32::INFINITY; 8], [f32::INFINITY; 8], [f32::INFINITY; 8], [f32::NEG_INFINITY; 8], [f32::NEG_INFINITY; 8], [f32::NEG_INFINITY; 8]], child: [EMPTY; 8] };
    let big = parts.iter().map(|p| p.0.len()).sum::<usize>() > 4096;
    let bounds: Vec<Aabb> = parts.iter().map(|p| p.1).collect();
    let sub = |p: (&mut [u32], Aabb)| -> Result<Tree, [u32; 8]> {
        if p.0.len() <= 8 {
            let mut l = [EMPTY; 8];
            l[..p.0.len()].copy_from_slice(p.0);
            Err(l)
        } else {
            Ok(build(p.0, bx))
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

struct Pre {
    o: [__m256; 3],
    inv: [__m256; 3],
    near: [usize; 3],
}
#[inline]
#[target_feature(enable = "avx2,fma")]
fn pre(r: &Ray) -> Pre {
    let inv = Vec3::new(safe_inv(r.d.x), safe_inv(r.d.y), safe_inv(r.d.z));
    Pre {
        o: [_mm256_set1_ps(r.o.x), _mm256_set1_ps(r.o.y), _mm256_set1_ps(r.o.z)],
        inv: [_mm256_set1_ps(inv.x), _mm256_set1_ps(inv.y), _mm256_set1_ps(inv.z)],
        near: [if inv.x < 0.0 { 3 } else { 0 }, if inv.y < 0.0 { 4 } else { 1 }, if inv.z < 0.0 { 5 } else { 2 }],
    }
}
#[inline]
fn safe_inv(x: f32) -> f32 {
    if x.abs() < 1e-12 { 1e12f32.copysign(x) } else { 1.0 / x }
}
/// Bitmask of children hit, and their entry distances.
#[inline]
#[target_feature(enable = "avx2,fma")]
fn boxes(n: &Node, p: &Pre, tmin: f32, tmax: f32, out: &mut [f32; 8]) -> u32 {
    let mut a = _mm256_set1_ps(tmin);
    let mut b = _mm256_set1_ps(tmax);
    for ax in 0..3 {
        // SAFETY: arrays are eight floats long.
        let (lo, hi) = unsafe { (_mm256_loadu_ps(n.b[p.near[ax]].as_ptr()), _mm256_loadu_ps(n.b[(p.near[ax] + 3) % 6].as_ptr())) };
        a = _mm256_max_ps(_mm256_mul_ps(_mm256_sub_ps(lo, p.o[ax]), p.inv[ax]), a);
        b = _mm256_min_ps(_mm256_mul_ps(_mm256_sub_ps(hi, p.o[ax]), p.inv[ax]), b);
    }
    let m = _mm256_movemask_ps(_mm256_cmp_ps::<_CMP_LE_OQ>(a, _mm256_mul_ps(b, _mm256_set1_ps(1.0000004)))) as u32;
    unsafe { _mm256_storeu_ps(out.as_mut_ptr(), a) };
    m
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
        let t = build(&mut ids, &bx);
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
        Blas { nodes: t.nodes, tris, bounds }
    }

    #[target_feature(enable = "avx2,fma")]
    fn walk<const ANY: bool>(&self, r: &Ray, tmax: f32, hit: &mut Hit) -> bool {
        let p = pre(r);
        let d = [_mm256_set1_ps(r.d.x), _mm256_set1_ps(r.d.y), _mm256_set1_ps(r.d.z)];
        let (mut tmax, mut found) = (tmax, false);
        let mut stack = [(0u32, 0f32); 96];
        let mut sp = 1;
        stack[0] = (0, r.tmin);
        let mut ts = [0f32; 8];
        while sp > 0 {
            sp -= 1;
            let (n, tn) = stack[sp];
            if tn > tmax {
                continue;
            }
            if n & LEAF == 0 {
                let node = &self.nodes[n as usize];
                let mut m = boxes(node, &p, r.tmin, tmax, &mut ts);
                let s0 = sp;
                while m != 0 {
                    let i = m.trailing_zeros() as usize;
                    m &= m - 1;
                    let e = (node.child[i], ts[i]);
                    // keep nearest on top
                    let mut j = sp;
                    while j > s0 && stack[j - 1].1 < e.1 {
                        stack[j] = stack[j - 1];
                        j -= 1;
                    }
                    stack[j] = e;
                    sp += 1;
                }
                continue;
            }
            let t = &self.tris[(n & !LEAF) as usize];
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
            let pv = cross(&d, &e2);
            let det = dot(&e1, &pv);
            let inv = _mm256_div_ps(_mm256_set1_ps(1.0), det);
            let tv = [_mm256_sub_ps(p.o[0], l(&t.v0[0])), _mm256_sub_ps(p.o[1], l(&t.v0[1])), _mm256_sub_ps(p.o[2], l(&t.v0[2]))];
            let u = _mm256_mul_ps(dot(&tv, &pv), inv);
            let qv = cross(&tv, &e1);
            let v = _mm256_mul_ps(dot(&d, &qv), inv);
            let tt = _mm256_mul_ps(dot(&e2, &qv), inv);
            let z = _mm256_set1_ps(-1e-6);
            let mut ok = _mm256_and_ps(_mm256_cmp_ps::<_CMP_GE_OQ>(u, z), _mm256_cmp_ps::<_CMP_GE_OQ>(v, z));
            ok = _mm256_and_ps(ok, _mm256_cmp_ps::<_CMP_LE_OQ>(_mm256_add_ps(u, v), _mm256_set1_ps(1.000001)));
            ok = _mm256_and_ps(ok, _mm256_cmp_ps::<_CMP_GT_OQ>(tt, _mm256_set1_ps(r.tmin)));
            ok = _mm256_and_ps(ok, _mm256_cmp_ps::<_CMP_LT_OQ>(tt, _mm256_set1_ps(tmax)));
            let mut m = _mm256_movemask_ps(ok) as u32;
            if m == 0 {
                continue;
            }
            if ANY {
                return true;
            }
            let (mut tu, mut tw, mut tl) = ([0f32; 8], [0f32; 8], [0f32; 8]);
            unsafe {
                _mm256_storeu_ps(tl.as_mut_ptr(), tt);
                _mm256_storeu_ps(tu.as_mut_ptr(), u);
                _mm256_storeu_ps(tw.as_mut_ptr(), v);
            }
            while m != 0 {
                let i = m.trailing_zeros() as usize;
                m &= m - 1;
                if tl[i] < tmax {
                    tmax = tl[i];
                    found = true;
                    (hit.t, hit.u, hit.v, hit.prim) = (tl[i], tu[i], tw[i], t.id[i]);
                }
            }
        }
        found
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

/// Top level over instances. Rebuilt every frame.
pub struct Tlas {
    nodes: Vec<Node>,
    leaves: Vec<[u32; 8]>,
}
impl Tlas {
    pub fn new(inst: &[Inst], blas: &[Blas]) -> Tlas {
        let bx: Vec<Aabb> = inst
            .iter()
            .map(|i| {
                let b = blas[i.blas].bounds;
                let mut a = Aabb::NONE;
                for k in 0..8 {
                    let c = Vec3::new(if k & 1 == 0 { b.0.x } else { b.1.x }, if k & 2 == 0 { b.0.y } else { b.1.y }, if k & 4 == 0 { b.0.z } else { b.1.z });
                    let p = i.to_world.transform_point3(c);
                    a.grow(Aabb(p, p));
                }
                a
            })
            .collect();
        let mut ids: Vec<u32> = (0..inst.len() as u32).filter(|&i| inst[i as usize].vis != 0 && bx[i as usize].0.x.is_finite()).collect();
        if ids.is_empty() {
            return Tlas { nodes: vec![], leaves: vec![] };
        }
        let t = build(&mut ids, &bx);
        Tlas { nodes: t.nodes, leaves: t.leaves }
    }
    #[target_feature(enable = "avx2,fma")]
    fn walk<const ANY: bool>(&self, inst: &[Inst], blas: &[Blas], r: &Ray, mask: u8) -> Option<Hit> {
        if self.nodes.is_empty() {
            return None;
        }
        let p = pre(r);
        let mut hit = Hit { t: r.tmax, u: 0.0, v: 0.0, prim: 0, inst: EMPTY };
        let mut stack = [(0u32, 0f32); 64];
        let mut sp = 1;
        stack[0] = (0, r.tmin);
        let mut ts = [0f32; 8];
        while sp > 0 {
            sp -= 1;
            let (n, tn) = stack[sp];
            if tn > hit.t {
                continue;
            }
            if n & LEAF == 0 {
                let node = &self.nodes[n as usize];
                let mut m = boxes(node, &p, r.tmin, hit.t, &mut ts);
                let s0 = sp;
                while m != 0 {
                    let i = m.trailing_zeros() as usize;
                    m &= m - 1;
                    let e = (node.child[i], ts[i]);
                    let mut j = sp;
                    while j > s0 && stack[j - 1].1 < e.1 {
                        stack[j] = stack[j - 1];
                        j -= 1;
                    }
                    stack[j] = e;
                    sp += 1;
                }
                continue;
            }
            for &i in self.leaves[(n & !LEAF) as usize].iter().take_while(|i| **i != EMPTY) {
                let q = &inst[i as usize];
                if q.vis & mask == 0 {
                    continue;
                }
                let lr = Ray { o: q.to_local.transform_point3(r.o), d: q.to_local.transform_vector3(r.d), ..*r };
                if blas[q.blas].walk::<ANY>(&lr, hit.t, &mut hit) {
                    hit.inst = i;
                    if ANY {
                        return Some(hit);
                    }
                }
            }
        }
        (hit.inst != EMPTY).then_some(hit)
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
        unsafe { self.walk::<true>(inst, blas, r, mask).is_some() }
    }
}
