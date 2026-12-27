//! 1962. Nothing is broken yet.
use super::arch::*;
use crate::geom::*;
use crate::props::*;
use crate::signs::Sign;
use crate::*;

pub fn build() -> Set {
    let mut s = Set::new(Env { horizon: vec3(0.02, 0.02, 0.02), fog: 0.004, fog_tint: Vec3::ONE, ambient: vec3(0.10, 0.11, 0.10), dust: 0.0, ..Env::default() });
    let (len, h) = (44.0, 2.8);
    let r = Room::new(1.5, len, h);
    use Side::*;
    let mut m = Mesh::new();
    let bands = [(1.3, M::CleanGreen), (h, M::CleanWall)];
    for side in [Left, Right] {
        let holes: Vec<Hole> = (0..10).map(|k| ward_door_hole(-3.4 - 4.2 * k as f32 - if side == Left { 0.0 } else { 2.1 })).filter(|h| h.x > -43.0).collect();
        r.wall(&mut s, &mut m, side, &bands, &holes, 0.2);
        for h in &holes {
            let f = r.on(side, h.x, 0.0, -0.10);
            m.add(&fittings::door_frame(DOOR.0, DOOR.1, 0.2).painted(M::CleanWood), f);
            let mut leaf = Mesh::new();
            leaf.bevel_box(vec3(0.0, 0.01, -0.045), vec3(DOOR.0, DOOR.1, 0.0), 0.004, M::CleanWood);
            leaf.bevel_box(vec3(0.26, 1.25, -0.06), vec3(0.66, 1.80, 0.004), 0.004, M::SkyGlow);
            m.add(&leaf, r.on(side, h.x, 0.0, -0.02) * at(-DOOR.0 * 0.5, 0.0, 0.0));
        }
        for (c, l) in r.runs(side, &holes) {
            let mut b = Mesh::new();
            b.bevel_box(vec3(-l * 0.5, 0.0, 0.0), vec3(l * 0.5, 0.14, 0.02), 0.006, M::CleanWood);
            b.bevel_box(vec3(-l * 0.5, 1.28, 0.0), vec3(l * 0.5, 1.33, 0.025), 0.01, M::CleanWood);
            m.add(&b, r.on(side, c, 0.0, 0.0));
        }
    }
    r.wall(&mut s, &mut m, Far, &bands, &[], 0.2);
    r.wall(&mut s, &mut m, Near, &bands, &[], 0.2);
    floor(&mut m, (r.x0, r.x1), (0.0, -len), 0.0, M::CleanFloor);
    // ceiling of pressed panels, 0.75 m square, with a cove along both walls
    ceiling(&mut m, (r.x0, r.x1), (0.0, -len), h, M::CleanWall);
    let mut z = 0.0f32;
    while z > -len {
        for i in 0..4 {
            let x = -1.5 + 0.75 * i as f32;
            m.bevel_box(vec3(x + 0.035, h - 0.012, z - 0.715), vec3(x + 0.715, h + 0.02, z - 0.035), 0.008, M::CleanWall);
        }
        z -= 0.75;
    }
    for x in [-1.5f32, 1.42] {
        m.bevel_box(vec3(x, h - 0.09, -len), vec3(x + 0.08, h, 0.0), 0.03, M::CleanWood);
    }
    // beams with ward signs, seen from below
    for (k, z) in [-6.2f32, -12.7, -19.2, -25.7].into_iter().enumerate() {
        m.bevel_box(vec3(-1.5, h - 0.28, z - 0.14), vec3(1.5, h + 0.01, z + 0.14), 0.02, M::CleanWall);
        let g = [Sign::Ward9, Sign::Silence, Sign::Hydrotherapy, Sign::DayRoom][k];
        let sg = fittings::sign_plate(g);
        for (yaw, d) in [(0.0f32, 0.035f32), (std::f32::consts::PI, -0.035)] {
            m.add(&sg, at_yaw(0.0, h - 0.50, z + d, yaw));
        }
        for x in [-0.25f32, 0.25] {
            m.tube(&[vec3(x, h - 0.28, z), vec3(x, h - 0.4, z)], 0.005, 6, M::Chrome);
        }
    }
    for (k, z) in [-4.0f32, -9.5, -15.0].into_iter().enumerate() {
        m.add(&fittings::wall_clock(), r.on(if k % 2 == 0 { Left } else { Right }, z - 1.4, 2.35, 0.0));
        m.add(&fittings::vent(0.4, 0.22).painted(M::CleanWood), at(if k % 2 == 0 { 0.9 } else { -0.9 }, h - 0.012, z - 0.9) * Affine3A::from_rotation_x(std::f32::consts::FRAC_PI_2));
        m.lathe_at(&[(0.0, 0.0), (0.05, 0.0), (0.045, 0.03), (0.02, 0.05), (0.0, 0.05)], 20, M::Brass, vec3(-0.55, h - 0.06, z));
    }
    let tubes = fittings::fluorescent_tubes();
    let case = fittings::fluorescent(false).painted(M::CleanWood);
    let mut lit = Mesh::new();
    for k in 0..17 {
        let x = at(0.0, h - 0.012, -1.3 - 2.6 * k as f32);
        m.add(&case, x);
        lit.add(&tubes, x);
    }
    s.place(m, Affine3A::IDENTITY);
    let id = s.mesh(lit);
    let o = s.actor("tubes", id, Affine3A::IDENTITY);
    (o.vis, o.glow) = (vis::NO_SHADOW, "tubes".into());
    s.light("tubes", LightKind::Rect { u: vec3(0.10, 0.0, 0.0), v: vec3(0.0, 0.0, 21.5) }, vec3(0.0, h - 0.15, -22.0), Vec3::NEG_Y, vec3(5.2, 5.8, 5.4), 1.0);
    // light the ceiling as the real tubes would
    s.light("tubes", LightKind::Rect { u: vec3(1.2, 0.0, 0.0), v: vec3(0.0, 0.0, 21.5) }, vec3(0.0, 0.25, -22.0), Vec3::Y, vec3(0.26, 0.29, 0.26), 1.0);
    let id = s.mesh(cache::mesh("lens sheet", || figures::sheet_over_lens(0.6)));
    s.actor("lens_sheet", id, Affine3A::IDENTITY).vis = vis::HIDDEN;
    s.mark("spawn", vec3(0.0, 0.0, -1.0), 0.0);
    s.mark("exit", vec3(0.0, 0.0, -43.0), 0.0);
    s
}
