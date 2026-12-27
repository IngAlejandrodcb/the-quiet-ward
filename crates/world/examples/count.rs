use world::{*, props::{debris::*, plants::*}, geom::at};
use std::time::Instant;
fn main() {
    let p = |n: &str, area: f32, f: &dyn Fn() -> Mesh| {
        let t = Instant::now();
        let m = f();
        let (lo, hi) = m.bounds();
        let bad = m.v.iter().filter(|v| !v.p.is_finite() || !v.n.is_finite() || !v.uv.is_finite() || (v.n.length() - 1.0).abs() > 0.02).count();
        println!("{n:28} {:7} tris {:7.0}/u  {:6.0} ms  bad {bad}  [{:.2} {:.2} {:.2}]..[{:.2} {:.2} {:.2}]", m.t.len(), m.t.len() as f32 / area, t.elapsed().as_secs_f32() * 1e3, lo.x, lo.y, lo.z, hi.x, hi.y, hi.z);
    };
    for d in [0.3, 0.5, 1.0, 1.5] {
        p(&format!("wall green low {d}"), 26.0, &|| wall_flakes_on(20.0, 1.3, d, M::PaintGreen, 1, at(3.0, 0.0, 5.0)));
        p(&format!("wall cream {d}"), 34.0, &|| wall_flakes_on(20.0, 1.7, d, M::PaintCream, 1, at(3.0, 1.3, 5.0)));
        p(&format!("wall blue 3m {d}"), 60.0, &|| wall_flakes(20.0, 3.0, d, M::PaintBlue, 1));
        p(&format!("ceiling {d}"), 56.0, &|| ceiling_flakes_on(2.8, 20.0, d, M::Ceiling, 1, at(0.0, 3.1, 0.0)));
        p(&format!("floor {d}"), 56.0, &|| floor_flakes(2.8, 20.0, d, M::PaintGreen, 1));
        p(&format!("grass {d}"), 16.0, &|| grass_patch(4.0, 4.0, d, 1));
    }
    p("drift/m", 10.0, &|| dust_drift(10.0, 1));
    for r in [0.4, 0.7, 1.0] { p(&format!("rubble {r}"), 1.0, &|| plaster_rubble(r, 1)); p(&format!("hole {r}"), 1.0, &|| ceiling_hole(r, 1)); p(&format!("breach {r}"), 1.0, &|| ceiling_breach(r, 1)); }
    p("papers 40", 40.0, &|| papers(4.0, 4.0, 40, 1));
    p("glass 100", 100.0, &|| broken_glass(1.0, 1.0, 100, 1));
    p("tiles 20", 20.0, &|| broken_tiles(1.0, 1.0, 20, 1));
    for s in 0..4 { p(&format!("rags {s}"), 1.0, &|| rags(s)); p(&format!("bottles {s}"), 1.0, &|| pill_bottles(s)); p(&format!("books {s}"), 1.0, &|| books(s)); p(&format!("case {s}"), 1.0, &|| suitcase(s)); p(&format!("weeds {s}"), 1.0, &|| weeds_indoor(s)); p(&format!("bush {s}"), 1.0, &|| bush(s)); p(&format!("tree {s}"), 1.0, &|| bare_tree(s, 9.0)); p(&format!("hole.6 {s}"), 1.0, &|| ceiling_hole(0.6, s)); p(&format!("sheet {s}"), 1.0, &|| paper_sheet(s)); }
    p("shoe", 1.0, &child_shoe);
    p("ivy 4x5", 20.0, &|| ivy(4.0, 5.0, 2));
    p("leaves 200", 200.0, &|| fallen_leaves(4.0, 4.0, 200, 1));
}
