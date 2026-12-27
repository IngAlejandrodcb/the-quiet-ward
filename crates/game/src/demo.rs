//! A room with one of everything the directors look for. Stands in for unfinished sets and
//! exercises every renderer feature: water, mirror-only figures, glass, CRT, moon, lamps.
use world::geom::*;
use world::*;

fn figure(tall: f32) -> Mesh {
    let mut m = Mesh::new();
    m.lathe(&[(0.0, 0.0), (0.26, 0.0), (0.24, 0.6), (0.18, 1.1), (0.22, 1.42), (0.07, 1.55), (0.10, 1.68), (0.0, 1.82)].map(|(r, y)| (r, y * tall / 1.82)), 24, M::ClothDark);
    m.smooth(60.0);
    m
}
fn sitter() -> Mesh {
    let mut m = Mesh::new();
    m.lathe(&[(0.0, 0.0), (0.42, 0.0), (0.38, 0.45), (0.30, 0.75), (0.24, 1.0), (0.12, 1.12), (0.13, 1.25), (0.0, 1.38)], 32, M::Sheet);
    m.deform(|p| p + vec3(0.0, 0.0, 0.10 * (p.y * 3.0).sin()));
    m.smooth(60.0);
    m
}

pub fn build() -> Set {
    let mut s = Set::new(Env::default());
    let (w, h, l) = (3.0, 3.1, 24.0);
    let mut m = Mesh::new();
    m.quad(vec3(-w, 0.0, 0.0), vec3(2.0 * w, 0.0, 0.0), vec3(0.0, 0.0, -l), 1.0, M::FloorTile);
    m.quad(vec3(-w, h, -l), vec3(2.0 * w, 0.0, 0.0), vec3(0.0, 0.0, l), 1.0, M::Ceiling);
    for (y0, y1, a) in [(0.0, 1.5, M::TileWhite), (1.5, h, M::PaintBlue)] {
        m.quad(vec3(w, y0, -l), vec3(0.0, 0.0, l), vec3(0.0, y1 - y0, 0.0), 1.0, a);
        m.quad(vec3(-w, y0, -l), vec3(2.0 * w, 0.0, 0.0), vec3(0.0, y1 - y0, 0.0), 1.0, a);
        m.quad(vec3(w, y0, 0.0), vec3(-2.0 * w, 0.0, 0.0), vec3(0.0, y1 - y0, 0.0), 1.0, a);
        // windows in the left wall
        for k in 0..6 {
            let z = -4.0 * k as f32;
            if y0 == 0.0 {
                m.quad(vec3(-w, 0.0, z), vec3(0.0, 0.0, -4.0), vec3(0.0, 0.9, 0.0), 1.0, a);
            } else {
                m.quad(vec3(-w, 2.5, z), vec3(0.0, 0.0, -4.0), vec3(0.0, h - 2.5, 0.0), 1.0, a);
            }
            m.quad(vec3(-w, 0.9, z), vec3(0.0, 0.0, -1.4), vec3(0.0, 1.6, 0.0), 1.0, a);
            m.quad(vec3(-w, 0.9, z - 2.6), vec3(0.0, 0.0, -1.4), vec3(0.0, 1.6, 0.0), 1.0, a);
        }
    }
    s.place(m, Affine3A::IDENTITY);
    let mut win = Mesh::new();
    win.quad(vec3(0.0, 0.9, 0.0), vec3(0.0, 0.0, -1.2), vec3(0.0, 1.6, 0.0), 1.0, M::Glass);
    let win = s.mesh(win);
    let mut bar = Mesh::new();
    bar.cuboid(vec3(-0.02, 0.9, -0.62), vec3(0.02, 2.5, -0.58), M::WoodPainted).cuboid(vec3(-0.02, 1.68, -1.2), vec3(0.02, 1.72, 0.0), M::WoodPainted);
    let bar = s.mesh(bar);
    for k in 0..6 {
        let x = at(-w, 0.0, -4.0 * k as f32 - 1.4);
        s.objects.push(Object { name: String::new(), mesh: win, xf: x, vis: vis::NO_SHADOW, dynamic: false, glow: String::new() });
        s.put(bar, x);
    }
    s.light("moon", LightKind::Sun { spread: 0.01 }, Vec3::ZERO, vec3(0.8, -0.55, -0.25), vec3(0.10, 0.14, 0.20), 1.0);
    // lamps
    let mut bulb = Mesh::new();
    bulb.sphere(Vec3::ZERO, 0.06, 16, M::BulbWarm);
    let bulb = s.mesh(bulb);
    for k in 0..5 {
        let p = vec3(0.0, 2.7, -3.0 - 4.5 * k as f32);
        let n = format!("lamp_{k}");
        s.objects.push(Object { name: format!("bulb_{k}"), mesh: bulb, xf: Affine3A::from_translation(p), vis: vis::NO_SHADOW, dynamic: true, glow: n.clone() });
        s.light(&n, LightKind::Point { radius: 0.06 }, p, Vec3::NEG_Y, vec3(1.6, 1.1, 0.6), 0.0);
    }
    // the tub
    let mut t = Mesh::new();
    t.bevel_box(vec3(-0.5, 0.0, -1.0), vec3(-0.42, 0.62, 1.0), 0.02, M::Enamel);
    t.bevel_box(vec3(0.42, 0.0, -1.0), vec3(0.5, 0.62, 1.0), 0.02, M::Enamel);
    t.bevel_box(vec3(-0.5, 0.0, -1.0), vec3(0.5, 0.62, -0.92), 0.02, M::Enamel);
    t.bevel_box(vec3(-0.5, 0.0, 0.92), vec3(0.5, 0.62, 1.0), 0.02, M::Enamel);
    let tub = vec3(1.1, 0.0, -10.0);
    s.place(t, Affine3A::from_translation(tub));
    s.solid(tub + vec3(-0.5, 0.0, -1.0), tub + vec3(0.5, 0.62, 1.0));
    let mut q = Mesh::new();
    q.quad(vec3(-0.42, 0.0, 0.92), vec3(0.84, 0.0, 0.0), vec3(0.0, 0.0, -1.84), 0.2, M::Water);
    let id = s.mesh(q);
    s.actor("tub_water", id, Affine3A::from_translation(tub + vec3(0.0, 0.54, 0.0)));
    let f = s.mesh(figure(1.8));
    for k in 0..5 {
        let a = k as f32 * 1.25 + 0.4;
        s.actor(&format!("ghost_{k}"), f, at_yaw(tub.x + a.cos() * 1.2, 0.0, tub.z + a.sin() * 1.7, 0.0)).vis = vis::MIRROR_ONLY;
    }
    s.light("tub_light", LightKind::Rect { u: vec3(0.5, 0.0, 0.0), v: vec3(0.0, 0.0, 0.5) }, tub + vec3(0.0, 2.9, 0.0), Vec3::NEG_Y, vec3(1.5, 1.7, 1.6), 0.0);
    // the television and its audience
    let tv = vec3(-1.6, 0.0, -20.0);
    let mut b = Mesh::new();
    b.bevel_box(vec3(-0.4, 0.0, -0.3), vec3(0.4, 0.6, 0.3), 0.02, M::WoodDark);
    b.bevel_box(vec3(-0.36, 0.62, -0.28), vec3(0.36, 1.16, 0.24), 0.04, M::Bakelite);
    s.place(b, Affine3A::from_translation(tv));
    let mut sc = Mesh::new();
    let v = [(-0.29, 0.68, 0.0, 1.0), (0.29, 0.68, 1.0, 1.0), (0.29, 1.10, 1.0, 0.0), (-0.29, 1.10, 0.0, 0.0)].map(|(x, y, a, b)| sc.vert(vec3(x, y - 0.89, 0.0), Vec3::Z, vec2(a, b)));
    sc.tri(v[0], v[1], v[2], M::Screen);
    sc.tri(v[0], v[2], v[3], M::Screen);
    let id = s.mesh(sc);
    let o = s.actor("tv_screen", id, Affine3A::from_translation(tv + vec3(0.0, 0.89, 0.25)));
    o.glow = "tv".into();
    s.light("tv", LightKind::Rect { u: vec3(0.29, 0.0, 0.0), v: vec3(0.0, 0.21, 0.0) }, tv + vec3(0.0, 0.89, 0.26), Vec3::Z, vec3(0.8, 1.1, 1.3), 0.0);
    let sm = s.mesh(sitter());
    for k in 0..4 {
        s.actor(&format!("sitter_{k}"), sm, at_yaw(-2.2 + 1.2 * (k % 2) as f32, 0.0, -17.6 + 1.3 * (k / 2) as f32, 3.1416));
    }
    // the rest of the cast
    let fig = s.mesh(figure(2.1));
    s.actor("figure", fig, at(0.0, 0.0, -21.0)).vis = vis::HIDDEN;
    let mut c = Mesh::new();
    c.bevel_box(vec3(-0.25, 0.42, -0.22), vec3(0.25, 0.5, 0.22), 0.02, M::Leather);
    c.bevel_box(vec3(-0.25, 0.5, -0.26), vec3(0.25, 0.95, -0.2), 0.02, M::Leather);
    for x in [-0.3, 0.3] {
        c.tube(&(0..=32).map(|i| { let a = i as f32 / 32.0 * std::f32::consts::TAU; vec3(x, 0.32 + 0.3 * a.sin(), 0.3 * a.cos()) }).collect::<Vec<_>>(), 0.012, 8, M::Chrome);
    }
    let id = s.mesh(c);
    s.actor("wheelchair", id, at_yaw(-1.2, 0.0, -6.0, 3.1416));
    let mut d = Mesh::new();
    d.bevel_box(vec3(0.0, 0.0, -0.025), vec3(0.9, 2.1, 0.025), 0.006, M::WoodDark);
    let id = s.mesh(d);
    s.actor("door_ajar", id, at_yaw(w - 0.05, 0.0, -14.0, 1.5708));
    for (n, x, yaw) in [("door_front_l", -0.9, 0.0), ("door_front_r", 0.9, 3.1416), ("door_exit_l", -0.9, 0.0), ("door_exit_r", 0.9, 3.1416)] {
        s.actor(n, id, at_yaw(x, 0.0, -l + 0.1 + if n.contains("front") { 0.1 } else { 0.0 }, yaw));
    }
    let mut bed = Mesh::new();
    bed.bevel_box(vec3(-0.45, 0.45, -0.95), vec3(0.45, 0.6, 0.95), 0.05, M::Mattress);
    let id = s.mesh(bed);
    s.put(id, at(2.2, 0.0, -5.0));
    let mut cb = Mesh::new();
    cb.sphere(Vec3::ZERO, 1.0, 24, M::Sheet);
    cb.deform(|p| vec3(p.x * 0.4, p.y.max(0.0) * 0.32, p.z * 0.9));
    let id = s.mesh(cb);
    s.actor("cover_body", id, at(2.2, 0.6, -5.0));
    let mut cf = Mesh::new();
    cf.bevel_box(vec3(-0.46, 0.0, -0.96), vec3(0.46, 0.03, 0.96), 0.01, M::Sheet);
    let id = s.mesh(cf);
    s.actor("cover_flat", id, at(2.2, 0.6, -5.0)).vis = vis::HIDDEN;
    s.light("window_lit", LightKind::Point { radius: 0.2 }, vec3(0.0, 2.4, -22.5), Vec3::NEG_Y, vec3(4.0, 3.0, 1.6), 0.0);
    s.light("exit_glow", LightKind::Rect { u: vec3(0.9, 0.0, 0.0), v: vec3(0.0, 1.0, 0.0) }, vec3(0.0, 1.1, -l + 0.02), Vec3::Z, vec3(3.0, 3.2, 3.4), 0.0);
    s.mark("spawn", vec3(0.0, 0.0, -1.0), 0.0);
    s.mark("exit", vec3(0.0, 0.0, -l + 0.8), 0.0);
    s
}
