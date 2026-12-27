//! Rooms, textures and sounds as small files, so that a browser does not have to build them. `game pack` writes
//! them; the loader uses them when it finds them (a `data` folder beside the program, or beside the web page).
use world::*;

// ---- bytes ---------------------------------------------------------------------------------------------------

#[derive(Default)]
struct W(Vec<u8>);
impl W {
    fn var(&mut self, mut x: u32) {
        while x > 127 {
            self.0.push(x as u8 | 128);
            x >>= 7;
        }
        self.0.push(x as u8);
    }
    /// Signed, small magnitudes first.
    fn zig(&mut self, x: i32) {
        self.var(((x << 1) ^ (x >> 31)) as u32);
    }
    fn f(&mut self, x: f32) {
        self.0.extend(x.to_le_bytes());
    }
    fn v3(&mut self, v: Vec3) {
        v.to_array().iter().for_each(|x| self.f(*x));
    }
    fn s(&mut self, s: &str) {
        self.var(s.len() as u32);
        self.0.extend(s.as_bytes());
    }
}
/// Reader; past the end it reads zeros and remembers.
struct R<'a> {
    b: &'a [u8],
    at: usize,
}
impl R<'_> {
    fn u8(&mut self) -> u8 {
        self.at += 1;
        self.b.get(self.at - 1).copied().unwrap_or(0)
    }
    fn var(&mut self) -> u32 {
        let (mut x, mut s) = (0u32, 0);
        loop {
            let b = self.u8();
            x |= ((b & 127) as u32) << s;
            s += 7;
            if b < 128 || s > 28 {
                return x;
            }
        }
    }
    fn zig(&mut self) -> i32 {
        let x = self.var();
        (x >> 1) as i32 ^ -((x & 1) as i32)
    }
    fn f(&mut self) -> f32 {
        f32::from_le_bytes(std::array::from_fn(|_| self.u8()))
    }
    fn v3(&mut self) -> Vec3 {
        vec3(self.f(), self.f(), self.f())
    }
    fn s(&mut self) -> String {
        let n = self.var() as usize;
        String::from_utf8((0..n).map(|_| self.u8()).collect()).unwrap_or_default()
    }
}

// ---- rooms ---------------------------------------------------------------------------------------------------

const MAGIC: u32 = 0x5157_0003;
/// Steps per metre, per unit of texture space, and across an octahedral normal.
const POS: f32 = 2500.0;
const UV: f32 = 1024.0;
const NRM: f32 = 127.0;

fn oct(n: Vec3) -> (i32, i32) {
    let n = n / (n.x.abs() + n.y.abs() + n.z.abs()).max(1e-9);
    let s = |x: f32| if x < 0.0 { -1.0 } else { 1.0 };
    let (x, y) = if n.z >= 0.0 { (n.x, n.y) } else { ((1.0 - n.y.abs()) * s(n.x), (1.0 - n.x.abs()) * s(n.y)) };
    ((x * NRM).round() as i32, (y * NRM).round() as i32)
}
fn unoct(x: i32, y: i32) -> Vec3 {
    let (x, y) = (x as f32 / NRM, y as f32 / NRM);
    let z = 1.0 - x.abs() - y.abs();
    let t = (-z).max(0.0);
    vec3(x - t * if x < 0.0 { -1.0 } else { 1.0 }, y - t * if y < 0.0 { -1.0 } else { 1.0 }, z).normalize_or(Vec3::Y)
}

/// Vertices in order of first use, differences between neighbours, indices against the newest vertex.
fn put_mesh(w: &mut W, m: &Mesh) {
    // one run per material
    let mut order: Vec<u32> = (0..m.t.len() as u32).collect();
    order.sort_by_key(|&t| m.m[t as usize]);
    let mut id = vec![u32::MAX; m.v.len()];
    let mut verts = vec![];
    let mut idx = W::default();
    for &t in &order {
        for i in m.t[t as usize] {
            let k = &mut id[i as usize];
            if *k == u32::MAX {
                *k = verts.len() as u32;
                verts.push(i);
            }
            idx.var(verts.len() as u32 - 1 - *k);
        }
    }
    // the decoder must know when a vertex is new: it is new when the code is 0 and points past what it has seen
    let mut runs: Vec<(M, u32)> = vec![];
    for &t in &order {
        let k = m.m[t as usize];
        match runs.last_mut() {
            Some(r) if r.0 == k => r.1 += 1,
            _ => runs.push((k, 1)),
        }
    }
    w.var(verts.len() as u32);
    w.var(runs.len() as u32);
    for (k, n) in runs {
        w.var(k as u32);
        w.var(n);
    }
    // planes compress better than records
    let q: Vec<[i32; 7]> = verts
        .iter()
        .map(|&i| {
            let v = m.v[i as usize];
            let (a, b) = oct(v.n);
            let p = (v.p * POS).round();
            [p.x as i32, p.y as i32, p.z as i32, a, b, (v.uv.x * UV).round() as i32, (v.uv.y * UV).round() as i32]
        })
        .collect();
    for c in 0..7 {
        let mut last = 0;
        for v in &q {
            w.zig(v[c] - last);
            last = v[c];
        }
    }
    // highest vertex seen so far, sent with every index
    let mut top = 0u32;
    for &t in &order {
        for i in m.t[t as usize] {
            let k = id[i as usize];
            w.var(top - k);
            if k == top {
                top += 1;
            }
        }
    }
}
fn get_mesh(r: &mut R) -> Mesh {
    let mut m = Mesh::new();
    let nv = r.var() as usize;
    let runs: Vec<(M, u32)> = (0..r.var()).map(|_| (material::ALL.get(r.var() as usize).copied().unwrap_or_default(), r.var())).collect();
    let mut q = vec![[0i32; 7]; nv];
    for c in 0..7 {
        let mut last = 0;
        for v in &mut q {
            last += r.zig();
            v[c] = last;
        }
    }
    for v in q {
        m.vert(vec3(v[0] as f32, v[1] as f32, v[2] as f32) / POS, unoct(v[3], v[4]), vec2(v[5] as f32, v[6] as f32) / UV);
    }
    let mut top = 0u32;
    let last = (nv as u32).saturating_sub(1);
    for (k, n) in runs {
        for _ in 0..n {
            let t: [u32; 3] = std::array::from_fn(|_| {
                let i = top.wrapping_sub(r.var());
                if i == top {
                    top += 1;
                }
                i.min(last)
            });
            m.tri(t[0], t[1], t[2], k);
        }
    }
    m
}

/// A set as a file.
pub fn write(s: &Set) -> Vec<u8> {
    let mut w = W::default();
    w.var(MAGIC);
    let e = &s.env;
    for v in [e.horizon, e.zenith, e.fog_tint, e.ambient] {
        w.v3(v);
    }
    [e.fog, e.rain, e.dust].iter().for_each(|x| w.f(*x));
    w.var(s.lights.len() as u32);
    for l in &s.lights {
        w.s(&l.name);
        let (k, a, b) = match l.kind {
            LightKind::Point { radius } => (0, vec3(radius, 0.0, 0.0), Vec3::ZERO),
            LightKind::Rect { u, v } => (1, u, v),
            LightKind::Spot { radius, cos_in, cos_out } => (2, vec3(radius, cos_in, cos_out), Vec3::ZERO),
            LightKind::Sun { spread } => (3, vec3(spread, 0.0, 0.0), Vec3::ZERO),
        };
        w.var(k);
        for v in [a, b, l.pos, l.dir, l.color] {
            w.v3(v);
        }
        w.f(l.level);
    }
    w.var(s.solids.len() as u32);
    for (a, b) in &s.solids {
        w.v3(*a);
        w.v3(*b);
    }
    w.var(s.marks.len() as u32);
    for (n, p, y) in &s.marks {
        w.s(n);
        w.v3(*p);
        w.f(*y);
    }
    w.var(s.objects.len() as u32);
    for o in &s.objects {
        w.s(&o.name);
        w.s(&o.glow);
        w.var(o.mesh as u32);
        w.var(o.vis as u32 | (o.dynamic as u32) << 8);
        o.xf.to_cols_array().iter().for_each(|x| w.f(*x));
    }
    w.var(s.meshes.len() as u32);
    for m in &s.meshes {
        put_mesh(&mut w, m);
    }
    miniz_oxide::deflate::compress_to_vec(&w.0, 9)
}
pub fn read(b: &[u8]) -> Result<Set, String> {
    let b = miniz_oxide::inflate::decompress_to_vec(b).map_err(|e| format!("damaged file: {e:?}"))?;
    let r = &mut R { b: &b, at: 0 };
    if r.var() != MAGIC {
        return Err("a file from another version".into());
    }
    let mut s = Set::default();
    let e = &mut s.env;
    (e.horizon, e.zenith, e.fog_tint, e.ambient) = (r.v3(), r.v3(), r.v3(), r.v3());
    (e.fog, e.rain, e.dust) = (r.f(), r.f(), r.f());
    for _ in 0..r.var() {
        let name = r.s();
        let k = r.var();
        let (a, b, pos, dir, color) = (r.v3(), r.v3(), r.v3(), r.v3(), r.v3());
        let kind = match k {
            0 => LightKind::Point { radius: a.x },
            1 => LightKind::Rect { u: a, v: b },
            2 => LightKind::Spot { radius: a.x, cos_in: a.y, cos_out: a.z },
            _ => LightKind::Sun { spread: a.x },
        };
        s.lights.push(Light { name, kind, pos, dir, color, level: r.f() });
    }
    s.solids = (0..r.var()).map(|_| (r.v3(), r.v3())).collect();
    s.marks = (0..r.var()).map(|_| (r.s(), r.v3(), r.f())).collect();
    for _ in 0..r.var() {
        let (name, glow, mesh, v) = (r.s(), r.s(), r.var() as usize, r.var());
        let xf = Affine3A::from_cols_array(&std::array::from_fn(|_| r.f()));
        s.objects.push(Object { name, mesh, xf, vis: v as u8, dynamic: v >> 8 & 1 == 1, glow });
    }
    s.meshes = (0..r.var()).map(|_| get_mesh(r)).collect();
    if r.at > b.len() || s.objects.iter().any(|o| o.mesh >= s.meshes.len()) {
        return Err("a file that ends too early".into());
    }
    Ok(s)
}

// ---- textures ------------------------------------------------------------------------------------------------

/// Colour as one JPEG; roughness, normal x, normal y and height one below the other in a grey one.
pub fn read_tex(color: &[u8], rest: &[u8]) -> Result<TexSet, String> {
    let open = |b: &[u8]| image::load_from_memory_with_format(b, image::ImageFormat::Jpeg).map_err(|e| format!("damaged picture: {e}"));
    let (c, g) = (open(color)?.to_rgb8(), open(rest)?.to_luma8());
    let n = c.width() as usize;
    if c.height() as usize != n || !n.is_power_of_two() || g.width() as usize != n || g.height() as usize != n * 4 {
        return Err("a picture of the wrong size".into());
    }
    let (c, g) = (c.into_raw(), g.into_raw());
    let k = n * n;
    let a = (0..k).map(|i| [c[i * 3], c[i * 3 + 1], c[i * 3 + 2], g[i]]).collect();
    let b = (0..k).map(|i| [g[k + i], g[2 * k + i], g[3 * k + i], 255]).collect();
    Ok(TexSet::with_mips(n, a, b))
}

/// Everything needed to write the files; not part of the web build.
#[cfg(all(feature = "pack", not(target_arch = "wasm32")))]
pub mod make {
    use super::*;
    use crate::sound;
    use std::path::Path;

    /// Drop triangles that no one would miss: the surface moves by less than `err` metres.
    fn thin(m: &Mesh, err: f32) -> Mesh {
        if m.t.len() < 200 {
            return m.clone();
        }
        let pos: Vec<[f32; 3]> = m.v.iter().map(|v| v.p.to_array()).collect();
        let nrm: Vec<f32> = m.v.iter().flat_map(|v| v.n.to_array()).collect();
        let view = meshopt::VertexDataAdapter::new(bytemuck::cast_slice(&pos), 12, 0).expect("vertex layout");
        let mut kinds = m.m.clone();
        kinds.sort_unstable();
        kinds.dedup();
        let mut o = Mesh { v: m.v.clone(), ..Mesh::new() };
        for k in kinds {
            let idx: Vec<u32> = m.t.iter().zip(&m.m).filter(|t| *t.1 == k).flat_map(|t| *t.0).collect();
            let lock = vec![false; m.v.len()];
            // bent walls may be shaded from their normals, so those count for something too
            let s = meshopt::simplify_with_attributes_and_locks(&idx, &view, &nrm, &[err * 2.5; 3], 12, &lock, 0, err, meshopt::SimplifyOptions::ErrorAbsolute | meshopt::SimplifyOptions::Sparse, None);
            let s = meshopt::optimize_vertex_cache(&s, m.v.len());
            for t in s.chunks_exact(3) {
                o.tri(t[0], t[1], t[2], k);
            }
        }
        o
    }

    pub fn all(dir: &Path, err: f32, jpeg: u8, only: Option<&str>) {
        let save = |name: &str, b: &[u8]| {
            let p = dir.join(name);
            std::fs::create_dir_all(p.parent().unwrap()).expect("cannot make the folder");
            std::fs::write(&p, b).unwrap_or_else(|e| panic!("cannot write {}: {e}", p.display()));
        };
        let on = |k: &str| only.is_none_or(|o| o.split(',').any(|x| x == k));
        let mut need = vec![];
        for name in sets::NAMES.iter().filter(|n| **n != "test") {
            if !on(name) && !on("tex") {
                continue;
            }
            let mut s = sets::by_name(name);
            crate::story::dress(&mut s, name);
            need.extend(crate::load::needs(&s));
            if !on(name) {
                continue;
            }
            let before: usize = s.meshes.iter().map(|m| m.t.len()).sum();
            s.meshes = std::thread::scope(|sc| {
                let jobs: Vec<_> = s.meshes.iter().map(|m| sc.spawn(move || thin(m, err))).collect();
                jobs.into_iter().map(|j| j.join().expect("simplifier")).collect()
            });
            let after: usize = s.meshes.iter().map(|m| m.t.len()).sum();
            let b = write(&s);
            save(&format!("{name}.ward"), &b);
            eprintln!("{name}: {before} -> {after} triangles, {:.1} MB", b.len() as f32 / 1e6);
        }
        if on("tex") {
            need.sort_unstable_by_key(|t| *t as u16);
            need.dedup();
            let mut total = 0;
            for t in need {
                let x = TexSet::load(t);
                // the sign atlas is read, the rest is seen from a step away
                let m = x.mips.iter().find(|m| m.n <= if t == T::Signs { 2048 } else { 1024 }).expect("a level that small");
                let n = m.n as u32;
                let c: Vec<u8> = m.a.iter().flat_map(|p| [p[0], p[1], p[2]]).collect();
                let g: Vec<u8> = m.a.iter().map(|p| p[3]).chain(m.b.iter().map(|p| p[0])).chain(m.b.iter().map(|p| p[1])).chain(m.b.iter().map(|p| p[2])).collect();
                let jpg = |px: &[u8], w: u32, h: u32, k, q| {
                    let mut o = vec![];
                    image::codecs::jpeg::JpegEncoder::new_with_quality(&mut o, q).encode(px, w, h, k).expect("jpeg");
                    o
                };
                let (a, b) = (jpg(&c, n, n, image::ExtendedColorType::Rgb8, jpeg), jpg(&g, n, n * 4, image::ExtendedColorType::L8, jpeg));
                total += a.len() + b.len();
                save(&format!("tex/{}_c.jpg", t.name()), &a);
                save(&format!("tex/{}_n.jpg", t.name()), &b);
            }
            eprintln!("textures: {:.1} MB", total as f32 / 1e6);
        }
        if on("sound") {
            // raw 48 kHz stereo; scripts/pack.sh turns them into mp3
            for (sfx, take) in sound::everything() {
                let c = sound::raw((sfx, take));
                let n = c.len();
                let lap = if sound::is_loop(sfx) { (sound::LAP * sound::RATE) as usize } else { 0 };
                let mut w = vec![];
                for (l, r) in (0..n + 2 * lap).map(|i| (i + n - lap) % n).map(|i| (c.l[i], c.r[i])) {
                    w.extend(((l * 32767.0 * sound::HEAD).clamp(-32768.0, 32767.0) as i16).to_le_bytes());
                    w.extend(((r * 32767.0 * sound::HEAD).clamp(-32768.0, 32767.0) as i16).to_le_bytes());
                }
                save(&format!("raw/{}.s16", sound::file_name(sfx, take)), &w);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn a_set_survives_the_trip() {
        let mut s = Set::new(Env { fog: 0.031, ..Env::default() });
        let mut m = Mesh::new();
        m.sphere(vec3(1.0, 2.0, -3.0), 0.4, 24, M::Brass);
        m.quad(Vec3::ZERO, Vec3::X, Vec3::Y, 0.3, M::Glass);
        let id = s.mesh(m.clone());
        s.actor("thing", id, geom::at_yaw(1.0, 0.0, -2.0, 0.7)).glow = "lamp_1".into();
        s.light("lamp_1", LightKind::Spot { radius: 0.1, cos_in: 0.9, cos_out: 0.7 }, Vec3::Y, Vec3::NEG_Y, Vec3::ONE, 0.5);
        s.mark("spawn", vec3(0.0, 0.0, -1.0), 0.3);
        s.solid(Vec3::ZERO, Vec3::ONE);
        let b = write(&s);
        let t = read(&b).unwrap();
        assert_eq!((t.meshes[0].t.len(), t.objects[0].glow.as_str(), t.marks.len(), t.solids.len()), (m.t.len(), "lamp_1", 1, 1));
        assert_eq!(t.lights[0].kind, s.lights[0].kind);
        // same surface: every corner of every triangle, in the order the materials were sorted
        let corners = |m: &Mesh| -> Vec<(M, [Vertex; 3])> {
            let mut o: Vec<_> = m.t.iter().zip(&m.m).map(|(t, k)| (*k, t.map(|i| m.v[i as usize]))).collect();
            o.sort_by_key(|x| x.0);
            o
        };
        for (a, b) in corners(&m).iter().zip(corners(&t.meshes[0])) {
            assert_eq!(a.0, b.0);
            for (x, y) in a.1.iter().zip(b.1) {
                assert!(x.p.distance(y.p) < 0.0005 && x.n.dot(y.n) > 0.999 && x.uv.distance(y.uv) < 0.001, "{x:?} {y:?}");
            }
        }
        assert!(read(&b[..b.len() / 2]).is_err());
    }
}
