//! Small scalar ray caster over a static triangle soup: baking, bounce light, collision, line of sight.
use world::*;

#[derive(Clone, Copy, Debug)]
pub struct Hit {
    pub t: f32,
    pub p: Vec3,
    /// Geometric normal, facing the ray.
    pub n: Vec3,
    /// The ray met the back of the triangle.
    pub back: bool,
    pub m: M,
    pub glow: u16,
}
#[derive(Default)]
pub struct Soup {
    /// v0, e1, e2
    tri: Vec<[Vec3; 3]>,
    tag: Vec<(M, u16)>,
}
impl Soup {
    pub fn push(&mut self, a: Vec3, b: Vec3, c: Vec3, m: M, glow: u16) {
        self.tri.push([a, b - a, c - a]);
        self.tag.push((m, glow));
    }
    pub fn bounds(&self) -> (Vec3, Vec3) {
        self.tri.iter().fold((Vec3::INFINITY, Vec3::NEG_INFINITY), |(l, h), t| (l.min(t[0]).min(t[0] + t[1]).min(t[0] + t[2]), h.max(t[0]).max(t[0] + t[1]).max(t[0] + t[2])))
    }
}
#[derive(Clone, Copy)]
struct Node {
    lo: Vec3,
    /// First child, or first triangle of a leaf.
    at: u32,
    hi: Vec3,
    /// Triangles in a leaf, 0 for an inner node.
    n: u32,
}
pub struct Bvh {
    nodes: Vec<Node>,
    tri: Vec<[Vec3; 3]>,
    tag: Vec<(M, u16)>,
}

fn area(lo: Vec3, hi: Vec3) -> f32 {
    let d = (hi - lo).max(Vec3::ZERO);
    d.x * d.y + d.y * d.z + d.z * d.x
}

impl Bvh {
    pub fn new(s: Soup) -> Bvh {
        let n = s.tri.len();
        let bx: Vec<(Vec3, Vec3)> = s.tri.iter().map(|t| (t[0].min(t[0] + t[1]).min(t[0] + t[2]), t[0].max(t[0] + t[1]).max(t[0] + t[2]))).collect();
        let mut ids: Vec<u32> = (0..n as u32).collect();
        let mut nodes = vec![Node { lo: Vec3::ZERO, hi: Vec3::ZERO, at: 0, n: n as u32 }];
        let mut stack = vec![(0usize, 0usize, n)];
        while let Some((me, a, b)) = stack.pop() {
            let (mut lo, mut hi, mut cl, mut ch) = (Vec3::INFINITY, Vec3::NEG_INFINITY, Vec3::INFINITY, Vec3::NEG_INFINITY);
            for &i in &ids[a..b] {
                let q = bx[i as usize];
                (lo, hi) = (lo.min(q.0), hi.max(q.1));
                let c = q.0 + q.1;
                (cl, ch) = (cl.min(c), ch.max(c));
            }
            nodes[me] = Node { lo, hi, at: a as u32, n: (b - a) as u32 };
            if b - a <= 4 {
                continue;
            }
            const B: usize = 12;
            let ext = ch - cl;
            let mut best = (f32::MAX, 0, 0.0);
            for ax in 0..3 {
                if ext[ax] < 1e-6 {
                    continue;
                }
                let k = B as f32 * 0.9999 / ext[ax];
                let mut bins = [(Vec3::INFINITY, Vec3::NEG_INFINITY, 0usize); B];
                for &i in &ids[a..b] {
                    let q = bx[i as usize];
                    let g = &mut bins[(((q.0 + q.1)[ax] - cl[ax]) * k) as usize];
                    *g = (g.0.min(q.0), g.1.max(q.1), g.2 + 1);
                }
                let mut right = [(0.0, 0usize); B];
                let mut acc = (Vec3::INFINITY, Vec3::NEG_INFINITY, 0usize);
                for i in (1..B).rev() {
                    acc = (acc.0.min(bins[i].0), acc.1.max(bins[i].1), acc.2 + bins[i].2);
                    right[i] = (area(acc.0, acc.1), acc.2);
                }
                acc = (Vec3::INFINITY, Vec3::NEG_INFINITY, 0);
                for i in 0..B - 1 {
                    acc = (acc.0.min(bins[i].0), acc.1.max(bins[i].1), acc.2 + bins[i].2);
                    if acc.2 > 0 && right[i + 1].1 > 0 {
                        let c = area(acc.0, acc.1) * acc.2 as f32 + right[i + 1].0 * right[i + 1].1 as f32;
                        if c < best.0 {
                            best = (c, ax, cl[ax] + (i + 1) as f32 / k);
                        }
                    }
                }
            }
            let mut mid = (a + b) / 2;
            if best.0 < f32::MAX {
                let (ax, at) = (best.1, best.2);
                let mut j = a;
                for i in a..b {
                    let q = bx[ids[i] as usize];
                    if (q.0 + q.1)[ax] < at {
                        ids.swap(i, j);
                        j += 1;
                    }
                }
                if j > a && j < b {
                    mid = j;
                }
            }
            let k = nodes.len();
            nodes[me].at = k as u32;
            nodes[me].n = 0;
            nodes.push(nodes[me]);
            nodes.push(nodes[me]);
            stack.push((k, a, mid));
            stack.push((k + 1, mid, b));
        }
        Bvh { nodes, tri: ids.iter().map(|i| s.tri[*i as usize]).collect(), tag: ids.iter().map(|i| s.tag[*i as usize]).collect() }
    }
    fn walk(&self, o: Vec3, d: Vec3, tmax: f32, any: bool) -> Option<(f32, u32)> {
        if self.tri.is_empty() {
            return None;
        }
        let inv = d.recip();
        let gap = |n: &Node, best: f32| {
            let (a, b) = ((n.lo - o) * inv, (n.hi - o) * inv);
            let (n, f) = (a.min(b).max_element().max(0.0), a.max(b).min_element().min(best));
            if n <= f * 1.00001 { n } else { f32::MAX }
        };
        let mut best = (tmax, u32::MAX);
        let mut stack = [(0u32, 0.0f32); 64];
        let mut sp = 1;
        while sp > 0 {
            sp -= 1;
            let (i, t) = stack[sp];
            if t > best.0 {
                continue;
            }
            let n = &self.nodes[i as usize];
            if n.n > 0 {
                for k in n.at..n.at + n.n {
                    let [v, e1, e2] = self.tri[k as usize];
                    let q = d.cross(e2);
                    let det = e1.dot(q);
                    if det.abs() < 1e-12 {
                        continue;
                    }
                    let f = 1.0 / det;
                    let s = o - v;
                    let u = s.dot(q) * f;
                    let r = s.cross(e1);
                    let w = d.dot(r) * f;
                    if u < 0.0 || w < 0.0 || u + w > 1.0 {
                        continue;
                    }
                    let t = e2.dot(r) * f;
                    if t > 1e-4 && t < best.0 {
                        best = (t, k);
                        if any {
                            return Some(best);
                        }
                    }
                }
            } else {
                let (a, b) = (gap(&self.nodes[n.at as usize], best.0), gap(&self.nodes[n.at as usize + 1], best.0));
                let (x, y) = if a <= b { ((n.at + 1, b), (n.at, a)) } else { ((n.at, a), (n.at + 1, b)) };
                for c in [x, y] {
                    if c.1 < f32::MAX && sp < 64 {
                        stack[sp] = c;
                        sp += 1;
                    }
                }
            }
        }
        (best.1 != u32::MAX).then_some(best)
    }
    pub fn hit(&self, o: Vec3, d: Vec3, tmax: f32) -> Option<Hit> {
        self.walk(o, d, tmax, false).map(|(t, k)| {
            let [_, e1, e2] = self.tri[k as usize];
            let n = e1.cross(e2).normalize_or(Vec3::Y);
            let back = n.dot(d) > 0.0;
            let (m, glow) = self.tag[k as usize];
            Hit { t, p: o + d * t, n: if back { -n } else { n }, back, m, glow }
        })
    }
    /// Is anything between two points?
    pub fn blocked(&self, a: Vec3, b: Vec3) -> bool {
        let d = b - a;
        let l = d.length();
        l > 1e-3 && self.walk(a, d / l, l - 2e-3, true).is_some()
    }
}
