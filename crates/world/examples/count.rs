use std::collections::BTreeMap;
fn main() {
    for (n, f) in world::props::fittings::LIST {
        let t = std::time::Instant::now();
        let m = f();
        let mut c: BTreeMap<String, usize> = BTreeMap::new();
        for x in &m.m { *c.entry(format!("{x:?}")).or_default() += 1; }
        let bad = m.v.iter().filter(|v| !v.p.is_finite() || !v.n.is_finite() || !v.uv.is_finite() || (v.n.length() - 1.0).abs() > 0.01).count();
        let (lo, hi) = m.bounds();
        println!("{n:20} {:7} tris {:6.0?} bad {bad} [{:.2} {:.2} {:.2}]..[{:.2} {:.2} {:.2}] {c:?}", m.t.len(), t.elapsed(), lo.x, lo.y, lo.z, hi.x, hi.y, hi.z);
    }
}
