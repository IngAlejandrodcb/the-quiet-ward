//! The locations.
#![allow(unused_imports)]
pub mod arch;
pub mod clean;
pub mod corridor;
pub mod dayroom;
pub mod exterior;
pub mod hydro;
pub mod lobby;
pub mod twist;
pub mod ward;
use crate::geom::*;
use crate::*;

/// A corridor corner used to judge light and materials.
pub fn test() -> Set {
    let mut s = Set::new(Env::default());
    let mut m = Mesh::new();
    let (w, h, l) = (1.4, 3.1, 14.0);
    m.quad(vec3(-w, 0.0, 0.0), vec3(2.0 * w, 0.0, 0.0), vec3(0.0, 0.0, -l), 1.0, M::Lino);
    m.quad(vec3(-w, h, -l), vec3(2.0 * w, 0.0, 0.0), vec3(0.0, 0.0, l), 1.0, M::Ceiling);
    for (y0, y1, a) in [(0.0, 1.3, M::PaintGreen), (1.3, h, M::PaintCream)] {
        m.quad(vec3(-w, y0, 0.0), vec3(0.0, 0.0, -l), vec3(0.0, y1 - y0, 0.0), 1.0, a);
        m.quad(vec3(w, y0, -l), vec3(0.0, 0.0, l), vec3(0.0, y1 - y0, 0.0), 1.0, a);
        m.quad(vec3(-w, y0, -l), vec3(2.0 * w, 0.0, 0.0), vec3(0.0, y1 - y0, 0.0), 1.0, a);
    }
    m.bevel_box(vec3(-0.9, 0.0, -5.0), vec3(-0.3, 0.75, -4.4), 0.03, M::WoodDark);
    m.sphere(vec3(0.5, 0.35, -4.2), 0.35, 32, M::Chrome);
    m.cylinder(vec3(0.9, 0.0, -6.0), vec3(0.9, 1.1, -6.0), 0.2, 32, M::Enamel);
    m.tube(&bend(&[vec3(1.32, 2.7, 0.0), vec3(1.32, 2.7, -7.0), vec3(1.32, 0.2, -7.0)], 0.2, 8), 0.05, 16, M::Rust);
    s.place(m, Affine3A::IDENTITY);
    let mut b = Mesh::new();
    b.sphere(Vec3::ZERO, 0.06, 16, M::BulbWarm);
    let id = s.mesh(b);
    let o = s.actor("bulb", id, at(0.0, 2.6, -9.0));
    o.glow = "bulb".into();
    o.vis = vis::NO_SHADOW;
    s.light("bulb", LightKind::Point { radius: 0.06 }, vec3(0.0, 2.6, -9.0), Vec3::NEG_Y, vec3(0.8, 0.5, 0.25), 1.0);
    s
}

pub const NAMES: &[&str] = &["exterior", "lobby", "corridor", "ward", "hydro", "twist", "dayroom", "clean"];
pub fn by_name(n: &str) -> Set {
    match n {
        "exterior" => exterior::build(),
        "lobby" => lobby::build(),
        "corridor" => corridor::build(),
        "ward" => ward::build(),
        "hydro" => hydro::build(),
        "twist" => twist::build(),
        "dayroom" => dayroom::build(),
        "clean" => clean::build(),
        "test" => test(),
        _ => panic!("no set called {n}"),
    }
}

/// Neutral studio for looking at one mesh.
pub fn studio(m: Mesh, soft: bool) -> Set {
    let mut s = Set::new(Env { fog: 0.0, dust: 0.0, ambient: Vec3::splat(0.01), ..Env::default() });
    let mut r = Mesh::new();
    r.quad(vec3(-8.0, 0.0, 8.0), vec3(16.0, 0.0, 0.0), vec3(0.0, 0.0, -11.0), 1.0, M::Concrete);
    r.quad(vec3(-8.0, 0.0, -3.0), vec3(16.0, 0.0, 0.0), vec3(0.0, 6.0, 0.0), 1.0, M::Plaster);
    s.place(r, Affine3A::IDENTITY);
    s.place(m, Affine3A::IDENTITY);
    let k = if soft { 1.0 } else { 0.25 };
    s.light("key", LightKind::Rect { u: vec3(0.0, 0.0, 1.0), v: vec3(0.0, 0.8, 0.0) }, vec3(-3.5, 3.0, 1.5), vec3(1.0, -0.6, -0.3), vec3(1.0, 0.95, 0.85) * 1.6 * k, 1.0);
    s.light("rim", LightKind::Rect { u: vec3(0.6, 0.0, 0.0), v: vec3(0.0, 0.5, 0.0) }, vec3(3.0, 2.6, -2.0), vec3(-1.0, -0.5, 0.5), vec3(0.6, 0.8, 1.0) * 2.0 * k, 1.0);
    s
}
