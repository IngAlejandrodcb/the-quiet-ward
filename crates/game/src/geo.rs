//! Turns a `Set` into what the GPU and the ray caster want: packed vertices, levels of detail,
//! merged dressing, an object table and a world-space triangle soup.
use crate::bvh::Bvh;
use bytemuck::{Pod, Zeroable};
use std::hash::{BuildHasherDefault, Hasher};

/// Multiply and rotate: the keys here are small integers and nobody attacks us.
#[derive(Default)]
pub struct Quick(u64);
impl Hasher for Quick {
    fn finish(&self) -> u64 {
        // the table looks at the top bits
        self.0 ^ self.0 >> 29
    }
    fn write(&mut self, b: &[u8]) {
        b.iter().for_each(|x| self.write_u64(*x as u64));
    }
    fn write_u8(&mut self, x: u8) {
        self.write_u64(x as u64);
    }
    fn write_u16(&mut self, x: u16) {
        self.write_u64(x as u64);
    }
    fn write_u32(&mut self, x: u32) {
        self.write_u64(x as u64);
    }
    fn write_i32(&mut self, x: i32) {
        self.write_u64(x as u32 as u64);
    }
    fn write_usize(&mut self, x: usize) {
        self.write_u64(x as u64);
    }
    fn write_u64(&mut self, x: u64) {
        self.0 = (self.0.rotate_left(23) ^ x).wrapping_mul(0x9e37_79b9_7f4a_7c15);
    }
}
type HashMap<K, V> = std::collections::HashMap<K, V, BuildHasherDefault<Quick>>;
type HashSet<K> = std::collections::HashSet<K, BuildHasherDefault<Quick>>;
use world::*;

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
pub struct GVert {
    pub p: [f32; 3],
    /// Octahedral normal, two snorm16.
    pub n: [i16; 2],
    pub uv: [f32; 2],
    pub m: u32,
}

/// A drawable index range. `cell` is the size of the largest detail it lost, in metres.
#[derive(Clone, Copy, Debug)]
pub struct Lod {
    pub first: u32,
    pub count: u32,
    pub cell: f32,
}
#[derive(Clone, Debug, Default)]
pub struct GMesh {
    pub solid: Vec<Lod>,
    pub glass: Option<Lod>,
    pub mid: Vec3,
    pub radius: f32,
    /// Lowest corner in the mesh's own space.
    pub lo: Vec3,
}
/// One thing to draw: a set object, or a merged clump of dressing.
#[derive(Clone, Debug)]
pub struct Item {
    pub name: String,
    pub mesh: usize,
    pub xf: Affine3A,
    pub vis: u8,
    pub glow: usize,
    pub dynamic: bool,
}
/// Horizontal mirror-like surface: height and footprint.
#[derive(Clone, Copy, Debug)]
pub struct Pool {
    pub y: f32,
    pub lo: Vec3,
    pub hi: Vec3,
}

pub struct Geo {
    pub verts: Vec<GVert>,
    pub index: Vec<u32>,
    pub meshes: Vec<GMesh>,
    /// Dynamic items first.
    pub items: Vec<Item>,
    pub dynamics: usize,
    /// Names of the lights that scale emission; entry 0 is "" (always on).
    pub glows: Vec<String>,
    pub bvh: Bvh,
    pub lo: Vec3,
    pub hi: Vec3,
    pub water: Vec<Pool>,
    /// Height of the main wet or polished floor, if there is one.
    pub floor: Option<f32>,
    pub triangles: usize,
}

fn oct(n: Vec3) -> [i16; 2] {
    let n = n / (n.x.abs() + n.y.abs() + n.z.abs()).max(1e-9);
    let s = |x: f32| if x < 0.0 { -1.0 } else { 1.0 };
    let (x, y) = if n.z >= 0.0 { (n.x, n.y) } else { ((1.0 - n.y.abs()) * s(n.x), (1.0 - n.x.abs()) * s(n.y)) };
    [(x * 32767.0) as i16, (y * 32767.0) as i16]
}

/// Collapse all vertices of one grid cell, side and material into one. Crude, but only used
/// where a cell is about a pixel wide.
fn cluster(m: &Mesh, cell: f32) -> Mesh {
    let mut o = Mesh::new();
    let mut map: HashMap<(i32, i32, i32, u16), u32> = HashMap::default();
    let mut seen = HashSet::default();
    for (t, mt) in m.t.iter().zip(&m.m) {
        let r = t.map(|i| {
            let v = m.v[i as usize];
            let q = (v.p / cell).floor();
            let a = v.n.abs();
            let side = if a.x > a.y && a.x > a.z { (v.n.x > 0.0) as u16 } else if a.y > a.z { 2 + (v.n.y > 0.0) as u16 } else { 4 + (v.n.z > 0.0) as u16 };
            *map.entry((q.x as i32, q.y as i32, q.z as i32, side | (*mt as u16) << 3)).or_insert_with(|| o.vert(v.p, v.n, v.uv))
        });
        if r[0] != r[1] && r[1] != r[2] && r[0] != r[2] {
            let mut k = r;
            k.sort_unstable();
            if seen.insert(k) {
                o.tri(r[0], r[1], r[2], *mt);
            }
        }
    }
    o
}

struct Packer {
    verts: Vec<GVert>,
    index: Vec<u32>,
}
impl Packer {
    fn push(&mut self, m: &Mesh, pick: impl Fn(M) -> bool, cell: f32) -> Lod {
        let first = self.index.len() as u32;
        let mut map: HashMap<(u32, M), u32> = HashMap::with_capacity_and_hasher(m.v.len(), Default::default());
        for (t, mt) in m.t.iter().zip(&m.m) {
            if pick(*mt) {
                for i in t {
                    let id = *map.entry((*i, *mt)).or_insert_with(|| {
                        let v = m.v[*i as usize];
                        self.verts.push(GVert { p: v.p.into(), n: oct(v.n), uv: v.uv.into(), m: *mt as u32 });
                        self.verts.len() as u32 - 1
                    });
                    self.index.push(id);
                }
            }
        }
        Lod { first, count: self.index.len() as u32 - first, cell }
    }
}

/// Objects larger than this stay on their own; smaller one-offs are merged into clumps.
const CLUMP: f32 = 5.0;
/// Rooms, each one mesh, are cut into pieces of this size so that what is out of sight costs nothing.
const PIECE: f32 = 4.0;

/// Cut a mesh along a grid, whole triangles only.
fn pieces(m: &Mesh, x: &Affine3A) -> Vec<Mesh> {
    let mut at: HashMap<(i32, i32, i32), usize> = HashMap::default();
    let mut out: Vec<(Mesh, HashMap<u32, u32>)> = vec![];
    for (t, mt) in m.t.iter().zip(&m.m) {
        let c = (x.transform_point3(t.iter().map(|i| m.v[*i as usize].p).sum::<Vec3>() / 3.0) / PIECE).floor();
        let k = *at.entry((c.x as i32, c.y as i32, c.z as i32)).or_insert_with(|| {
            out.push(Default::default());
            out.len() - 1
        });
        let (o, ids) = &mut out[k];
        let r = t.map(|i| {
            *ids.entry(i).or_insert_with(|| {
                let v = m.v[i as usize];
                o.vert(v.p, v.n, v.uv)
            })
        });
        o.tri(r[0], r[1], r[2], *mt);
    }
    out.into_iter().map(|o| o.0).collect()
}

pub fn build(set: &Set, lib: &[Material]) -> Geo {
    let mut uses = vec![0usize; set.meshes.len()];
    set.objects.iter().for_each(|o| uses[o.mesh] += 1);
    let mut glows = vec![String::new()];
    let mut glow_id = |n: &str| match glows.iter().position(|g| g == n) {
        Some(i) => i,
        None => {
            glows.push(n.into());
            glows.len() - 1
        }
    };
    // merge small static one-offs by place
    let mut sources: Vec<std::borrow::Cow<Mesh>> = vec![];
    let mut mesh_id: HashMap<usize, usize> = HashMap::default();
    let mut clumps: HashMap<(i32, i32, i32, u8, usize), Mesh> = HashMap::default();
    let (mut fixed, mut moving) = (vec![], vec![]);
    // rooms that were cut up, and the pieces
    let mut rooms: Vec<(&Mesh, &Object, usize)> = vec![];
    let mut whole: Vec<usize> = vec![];
    for o in &set.objects {
        let m = &set.meshes[o.mesh];
        if m.is_empty() {
            continue;
        }
        let glow = glow_id(&o.glow);
        if !o.dynamic && uses[o.mesh] == 1 && m.t.len() < 6000 {
            let (lo, hi) = m.bounds();
            if (hi - lo).max_element() < CLUMP {
                let c = o.xf.transform_point3((lo + hi) * 0.5) / 4.0;
                clumps.entry((c.x.floor() as i32, c.y.floor() as i32, c.z.floor() as i32, o.vis, glow)).or_default().add(m, o.xf);
                continue;
            }
        }
        if !o.dynamic && uses[o.mesh] == 1 && o.name.is_empty() && m.t.len() >= 6000 {
            let (lo, hi) = m.bounds();
            if (hi - lo).max_element() > PIECE * 2.0 {
                rooms.push((m, o, glow));
                for p in pieces(m, &o.xf) {
                    sources.push(std::borrow::Cow::Owned(p));
                    whole.push(sources.len() - 1);
                    fixed.push(Item { name: String::new(), mesh: sources.len() - 1, xf: o.xf, vis: o.vis, glow, dynamic: false });
                }
                continue;
            }
        }
        let mesh = *mesh_id.entry(o.mesh).or_insert_with(|| {
            sources.push(std::borrow::Cow::Borrowed(m));
            sources.len() - 1
        });
        let it = Item { name: o.name.clone(), mesh, xf: o.xf, vis: o.vis, glow, dynamic: o.dynamic };
        if o.dynamic { moving.push(it) } else { fixed.push(it) }
    }
    let mut keys: Vec<_> = clumps.keys().copied().collect();
    keys.sort_unstable();
    for k in keys {
        sources.push(std::borrow::Cow::Owned(clumps.remove(&k).unwrap()));
        fixed.push(Item { name: String::new(), mesh: sources.len() - 1, xf: Affine3A::IDENTITY, vis: k.3, glow: k.4, dynamic: false });
    }
    let dynamics = moving.len();
    moving.extend(fixed);
    let items = moving;

    // pack with levels of detail
    let mut p = Packer { verts: vec![], index: vec![] };
    let kind = |m: M| lib[m as usize].kind;
    let mut meshes = vec![];
    let mut coarse: Vec<Option<Mesh>> = vec![];
    for (id, m) in sources.iter().enumerate() {
        let (lo, hi) = m.bounds();
        let mut g = GMesh { mid: (lo + hi) * 0.5, radius: (hi - lo).length() * 0.5, lo, ..Default::default() };
        let l = p.push(m, |x| kind(x) != Kind::Glass, 0.0);
        g.solid.push(l);
        let gl = p.push(m, |x| kind(x) == Kind::Glass, 0.0);
        g.glass = (gl.count > 0).then_some(gl);
        let mut ray = None;
        // simplified neighbours would no longer meet, so pieces of a room stay as they are
        if l.count > 1500 && whole.binary_search(&id).is_err() {
            let mut last = l.count;
            for cell in [0.006, 0.015, 0.035, 0.08] {
                if cell > g.radius * 0.25 {
                    break;
                }
                let c = cluster(m, cell);
                if (c.t.len() * 3) as f32 > last as f32 * 0.6 {
                    continue;
                }
                let l = p.push(&c, |x| kind(x) != Kind::Glass, cell);
                last = l.count.max(1);
                g.solid.push(l);
                if cell < 0.04 {
                    ray = Some(c);
                }
            }
        }
        coarse.push(ray);
        meshes.push(g);
    }

    // world-space triangles for baking, bounce rays and collision
    let mut soup = crate::bvh::Soup::default();
    let mut water: Vec<Pool> = vec![];
    let mut floors: HashMap<i32, f32> = HashMap::default();
    let rooms = rooms.into_iter().map(|(m, o, glow)| {
        let few = [0.035, 0.015].into_iter().map(|c| cluster(m, c)).find(|c| c.t.len() * 10 < m.t.len() * 6);
        (few.map_or(std::borrow::Cow::Borrowed(m), std::borrow::Cow::Owned), o.xf, o.vis, glow, false)
    });
    let rest = items.iter().filter(|i| whole.binary_search(&i.mesh).is_err()).map(|i| {
        (coarse[i.mesh].as_ref().map_or_else(|| std::borrow::Cow::Borrowed(&*sources[i.mesh]), std::borrow::Cow::Borrowed), i.xf, i.vis, i.glow, i.dynamic)
    });
    for (src, xf, seen, glow, dynamic) in rooms.chain(rest) {
        for (t, m) in src.t.iter().zip(&src.m) {
            let [a, b, c] = t.map(|i| xf.transform_point3(src.v[i as usize].p));
            let k = kind(*m);
            if k == Kind::Water {
                let (lo, hi) = (a.min(b).min(c), a.max(b).max(c));
                match water.iter_mut().find(|w| (w.y - lo.y).abs() < 0.02) {
                    Some(w) => (w.lo, w.hi) = (w.lo.min(lo), w.hi.max(hi)),
                    None => water.push(Pool { y: lo.y, lo, hi }),
                }
            }
            if dynamic || k == Kind::Glass || seen & (vis::SHADOW | vis::GI) == 0 {
                continue;
            }
            let n = (b - a).cross(c - a);
            let mt = &lib[*m as usize];
            if n.y > 0.99 * n.length() && (mt.wet > 0.0 || mt.rough_mul < 0.6) {
                *floors.entry((a.y * 50.0).round() as i32).or_default() += n.y;
            }
            soup.push(a, b, c, *m, glow as u16);
        }
    }
    let (mut lo, mut hi) = soup.bounds();
    if lo.x > hi.x {
        (lo, hi) = (Vec3::splat(-5.0), Vec3::splat(5.0));
    }
    let floor = floors.into_iter().filter(|f| f.1 > 2.0).max_by(|a, b| a.1.total_cmp(&b.1)).map(|f| f.0 as f32 / 50.0);
    let triangles = meshes.iter().map(|m| m.solid[0].count as usize / 3).sum();
    Geo { verts: p.verts, index: p.index, meshes, items, dynamics, glows, bvh: Bvh::new(soup), lo, hi, water, floor, triangles }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn pieces_are_the_whole() {
        let mut m = Mesh::new();
        for k in 0..40 {
            m.bevel_box(vec3(k as f32 * 0.7, 0.0, -(k as f32)), vec3(k as f32 * 0.7 + 0.5, 1.0, 0.5 - k as f32), 0.05, world::material::ALL[k % 5]);
        }
        let p = pieces(&m, &Affine3A::IDENTITY);
        assert!(p.len() > 5);
        assert_eq!(p.iter().map(|q| q.t.len()).sum::<usize>(), m.t.len());
        assert!(p.iter().all(|q| q.t.len() == q.m.len() && { let (a, b) = q.bounds(); (b - a).max_element() < PIECE + 2.0 }));
    }
}
