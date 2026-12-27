//! Disk cache for things that take seconds to synthesise. Keys include a hash of the source that
//! makes them, so editing a builder invalidates its results. In the browser this is a pass-through.
use crate::geom::{Mesh, Vertex};
use crate::material::ALL;
use crate::tex::TexSet;
use glam::{Vec2, Vec3};
use std::path::PathBuf;

const PROPS: &[&str] = &[
    include_str!("geom.rs"), include_str!("noise.rs"), include_str!("material.rs"), include_str!("props/furniture.rs"), include_str!("props/fittings.rs"),
    include_str!("props/debris.rs"), include_str!("props/plants.rs"), include_str!("props/figures.rs"),
];
const TEXTURES: &[&str] = &[include_str!("tex.rs"), include_str!("signs.rs"), include_str!("noise.rs")];

fn fnv(parts: &[&str], key: &str) -> u64 {
    parts.iter().flat_map(|s| s.bytes()).chain(key.bytes()).fold(0xcbf29ce484222325, |h, b| (h ^ b as u64).wrapping_mul(0x100000001b3))
}
fn file(key: &str, h: u64) -> PathBuf {
    let dir = std::env::var_os("WARD_CACHE").map(PathBuf::from).unwrap_or_else(|| crate::tex::asset_dir().join("../cache"));
    dir.join(format!("{}-{h:016x}.bin", key.replace(|c: char| !c.is_alphanumeric(), "_")))
}
fn read(p: &PathBuf) -> Option<Vec<u8>> {
    if cfg!(target_arch = "wasm32") { None } else { std::fs::read(p).ok() }
}
/// Best effort: a cache that cannot be written is only slower.
fn write(p: &PathBuf, data: &[u8]) {
    if cfg!(target_arch = "wasm32") {
        return;
    }
    let tmp = p.with_extension(format!("tmp{}", std::process::id()));
    let _ = p.parent().map(std::fs::create_dir_all);
    if std::fs::write(&tmp, data).is_ok() {
        let _ = std::fs::rename(&tmp, p);
    }
}

/// `make()`, remembered on disk under `key`. Use for cloth, trees and other slow props:
/// `cache::mesh("sitter 3", || sheeted_sitting(3))`.
pub fn mesh(key: &str, make: impl FnOnce() -> Mesh) -> Mesh {
    let p = file(key, fnv(PROPS, key));
    if let Some(m) = read(&p).and_then(|d| decode(&d)) {
        return m;
    }
    let m = make();
    let mut d = Vec::with_capacity(16 + m.v.len() * 32 + m.t.len() * 14);
    d.extend((m.v.len() as u64).to_le_bytes());
    d.extend((m.t.len() as u64).to_le_bytes());
    for v in &m.v {
        for f in [v.p.x, v.p.y, v.p.z, v.n.x, v.n.y, v.n.z, v.uv.x, v.uv.y] {
            d.extend(f.to_le_bytes());
        }
    }
    for t in &m.t {
        t.iter().for_each(|i| d.extend(i.to_le_bytes()));
    }
    m.m.iter().for_each(|k| d.extend((*k as u16).to_le_bytes()));
    write(&p, &d);
    m
}
fn decode(d: &[u8]) -> Option<Mesh> {
    let n = |i: usize| Some(u64::from_le_bytes(d.get(i..i + 8)?.try_into().ok()?) as usize);
    let (nv, nt) = (n(0)?, n(8)?);
    if d.len() != 16 + nv * 32 + nt * 14 {
        return None;
    }
    let (vs, rest) = d[16..].split_at(nv * 32);
    let (ts, ms) = rest.split_at(nt * 12);
    let v = vs.chunks_exact(32).map(|c| {
        let f = |i: usize| f32::from_le_bytes([c[i * 4], c[i * 4 + 1], c[i * 4 + 2], c[i * 4 + 3]]);
        Vertex { p: Vec3::new(f(0), f(1), f(2)), n: Vec3::new(f(3), f(4), f(5)), uv: Vec2::new(f(6), f(7)) }
    });
    let t = ts.chunks_exact(12).map(|c| std::array::from_fn(|i| u32::from_le_bytes([c[i * 4], c[i * 4 + 1], c[i * 4 + 2], c[i * 4 + 3]])));
    let m = ms.chunks_exact(2).map(|c| ALL.get(u16::from_le_bytes([c[0], c[1]]) as usize).copied()).collect::<Option<Vec<_>>>()?;
    Some(Mesh { v: v.collect(), t: t.collect(), m })
}

/// Same for a texture set (mips are rebuilt).
pub fn texture(key: &str, make: impl FnOnce() -> TexSet) -> TexSet {
    let p = file(key, fnv(TEXTURES, key));
    if let Some(d) = read(&p) {
        let n = ((d.len() / 8) as f64).sqrt() as usize;
        if n.is_power_of_two() && d.len() == n * n * 8 {
            let px = |s: &[u8]| s.chunks_exact(4).map(|c| [c[0], c[1], c[2], c[3]]).collect::<Vec<_>>();
            let (a, b) = d.split_at(n * n * 4);
            return TexSet::with_mips(n, px(a), px(b));
        }
    }
    let t = make();
    let m = &t.mips[0];
    write(&p, &[m.a.concat(), m.b.concat()].concat());
    t
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn round_trip() {
        let mut m = Mesh::new();
        m.sphere(Vec3::ONE, 0.5, 12, crate::M::Sheet);
        let p = file("test ball", fnv(PROPS, "test ball"));
        let _ = std::fs::remove_file(&p);
        let a = mesh("test ball", || m.clone());
        let b = mesh("test ball", || panic!("should come from disk"));
        assert!(a.v == b.v && a.t == b.t && a.m == b.m && a.v == m.v);
        let _ = std::fs::remove_file(&p);
    }
}
