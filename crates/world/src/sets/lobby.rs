//! Entrance hall.
use super::arch::*;
use crate::geom::*;
use crate::noise::*;
use crate::props::*;
use crate::signs::Sign;
use crate::*;

pub fn build() -> Set {
    let mut s = Set::new(Env { fog: 0.024, dust: 0.9, ..Env::default() });
    let r = Room::new(6.0, 14.0, 4.2);
    let mut m = Mesh::new();
    use Side::*;
    let bands = [(1.5, M::PaintGreen), (r.h, M::PaintCream)];
    let front = doorway(0.0, 2.0 + 2.0 * fittings::LINING, 2.4 + fittings::LINING);
    let wins = [hole(-3.7, 0.95, 1.5, 2.6), hole(3.7, 0.95, 1.5, 2.6)];
    let arch = doorway(-11.0, 2.0, 2.9);
    let office = ward_door_hole(-2.6);
    let store = ward_door_hole(-4.6);
    r.wall(&mut s, &mut m, Near, &bands, &[front, wins[0], wins[1]], 0.34);
    r.wall(&mut s, &mut m, Right, &bands, &[arch, office], 0.4);
    r.wall(&mut s, &mut m, Left, &bands, &[office], 0.24);
    r.wall(&mut s, &mut m, Far, &bands, &[store], 0.24);
    floor(&mut m, (-6.0, 6.0), (0.0, -14.0), 0.0, M::Checker);
    ceiling(&mut m, (-6.0, 6.0), (0.0, -14.0), r.h, M::Ceiling);
    // dark stub of the way to Ward 9
    m.quad(vec3(6.4, 0.0, -9.6), vec3(6.0, 0.0, 0.0), vec3(0.0, 0.0, -2.8), 0.3, M::Lino);
    m.quad(vec3(6.4, 3.2, -12.4), vec3(6.0, 0.0, 0.0), vec3(0.0, 0.0, 2.8), 0.3, M::Ceiling);
    m.quad(vec3(12.4, 0.0, -12.4), vec3(-6.0, 0.0, 0.0), vec3(0.0, 0.0, 0.0) + Vec3::Y * 3.2, 0.3, M::PaintGreen);
    m.quad(vec3(12.4, 0.0, -9.6), vec3(-6.0, 0.0, 0.0), Vec3::Y * 3.2, 0.3, M::PaintGreen);
    m.quad(vec3(12.4, 0.0, -9.6), vec3(0.0, 0.0, -2.8), Vec3::Y * 3.2, 0.3, M::Void);
    uneven(&mut m, 0.008, 11);
    r.slabs(&mut m);
    // cornice
    let mut c = Mesh::new();
    c.bevel_box(vec3(-6.0, r.h - 0.16, -14.0), vec3(6.0, r.h, -13.86), 0.05, M::Ceiling);
    c.bevel_box(vec3(-6.0, r.h - 0.16, -0.14), vec3(6.0, r.h, 0.0), 0.05, M::Ceiling);
    c.bevel_box(vec3(-6.0, r.h - 0.16, -14.0), vec3(-5.86, r.h, 0.0), 0.05, M::Ceiling);
    c.bevel_box(vec3(5.86, r.h - 0.16, -14.0), vec3(6.0, r.h, 0.0), 0.05, M::Ceiling);
    // columns and the beam they carry
    for x in [-2.6f32, 2.6] {
        let p = |a: f32, y0: f32, y1: f32, m: M, c: &mut Mesh| {
            c.bevel_box(vec3(x - a, y0, -7.0 - a), vec3(x + a, y1, -7.0 + a), 0.025, m);
        };
        p(0.27, 0.0, 1.5, M::PaintGreen, &mut c);
        p(0.26, 1.5, 3.7, M::PaintCream, &mut c);
        p(0.33, 0.0, 0.22, M::WoodPainted, &mut c);
        p(0.30, 1.46, 1.54, M::WoodPainted, &mut c);
        p(0.36, 3.58, 3.76, M::Ceiling, &mut c);
        s.solid(vec3(x - 0.33, 0.0, -7.33), vec3(x + 0.33, 4.0, -6.67));
    }
    c.bevel_box(vec3(-6.0, 3.74, -7.28), vec3(6.0, 4.2, -6.72), 0.03, M::Ceiling);
    m.add(&c, Affine3A::IDENTITY);
    // arch surround
    m.add(&fittings::door_frame(1.94, 2.86, 0.4), r.on(Right, -11.0, 0.0, -0.2));
    for (side, holes, k) in [(Left, vec![office], 1), (Right, vec![arch, office], 2), (Far, vec![store], 3), (Near, vec![front], 4)] {
        r.trim(&mut m, side, &holes, Some(1.5), 30 * k);
        for (i, (c, l)) in r.runs(side, &holes).into_iter().enumerate() {
            let hi = if side == Near { 0.9 } else { 1.48 };
            r.curls(&mut m, side, c, l, 0.12, hi, 0.8, M::PaintGreen, 40 * k + i as u32);
            if side != Near {
                r.curls(&mut m, side, c, l, 1.54, 4.0, 0.7, M::PaintCream, 40 * k + 20 + i as u32);
            }
        }
    }
    hang_door(&mut s, &mut m, &r, Left, -2.6, 0.24, 1, None, 0.0);
    hang_door(&mut s, &mut m, &r, Right, -2.6, 0.24, 1, None, 0.10);
    hang_door(&mut s, &mut m, &r, Far, -4.6, 0.24, 0, None, 0.0);
    m.add(&fittings::sign_plate(Sign::StaffOnly), r.on(Far, -4.6, 2.35, 0.002));
    for (i, w) in wins.iter().enumerate() {
        hang_window(&mut s, &mut m, &r, Near, *w, 1, false);
        boards(&mut m, r.on(Near, w.x, w.y, 0.0), w.w, w.h, 71 + i as u32);
    }
    for z in [-3.5f32, -10.5] {
        for x in [-3.0f32, 3.0] {
            let y = at(x, r.h, z);
            m.add(&debris::ceiling_flakes_on(6.0, 7.0, 0.55, M::Ceiling, (z * 3.0 + x + 60.0) as u32, y), y);
            m.add(&debris::floor_flakes(6.0, 7.0, 0.5, M::FlakeCream, (z * 5.0 + x + 90.0) as u32), at(x, 0.0, z));
        }
    }
    // reception
    m.add(&cache::mesh("counter", furniture::reception_counter), at_yaw(-3.9, 0.0, -6.8, 1.5708));
    s.solid(vec3(-4.4, 0.0, -8.6), vec3(-3.4, 1.8, -5.0));
    m.add(&cache::mesh("pigeonholes", furniture::pigeonholes), r.on(Left, -6.8, 0.0, 0.18));
    m.add(&fittings::sign_plate(Sign::Reception), r.on(Left, -6.8, 2.75, 0.002));
    m.add(&fittings::wall_clock(), r.on(Left, -6.8, 3.4, 0.0));
    glass(&mut s, fittings::wall_clock_glass(), r.on(Left, -6.8, 3.4, 0.0));
    m.add(&fittings::call_board(), r.on(Left, -9.6, 2.2, 0.0));
    m.add(&fittings::wall_phone(), r.on(Left, -9.0, 1.5, 0.0));
    m.add(&furniture::filing_cabinet(2), at_yaw(-5.6, 0.0, -10.7, 1.5708));
    m.add(&furniture::filing_cabinet(1), at_yaw(-5.6, 0.0, -11.25, 1.5708));
    block(&mut s, -5.6, -11.0, 0.4, 0.6, 1.4);
    // way in
    m.add(&fittings::sign_plate(Sign::Ward9), r.on(Right, -8.3, 2.55, 0.002));
    m.add(&fittings::sign_plate(Sign::ArrowLeft), r.on(Right, -8.3, 2.18, 0.002));
    m.add(&fittings::notice(Sign::Visiting), r.on(Right, -5.2, 1.85, 0.004));
    m.add(&fittings::notice(Sign::Orders), r.on(Far, 2.9, 1.8, 0.004));
    m.add(&fittings::radiator(16), r.on(Right, -5.9, 0.0, 0.16));
    m.add(&fittings::radiator(16), r.on(Far, 3.4, 0.0, 0.16));
    m.add(&fittings::vent(0.5, 0.3), r.on(Far, -1.2, 3.5, 0.0));
    m.add(&fittings::fire_bucket(), at_yaw(5.7, 0.0, -9.3, -1.5));
    m.add(&fittings::light_switch(), r.on(Near, 1.45, 1.45, 0.0));
    // waiting room
    for (i, (x, z, a)) in [(5.45f32, -3.7f32, -1.5f32), (5.5, -4.3, -1.7), (4.6, -5.0, 0.6), (-5.4, -13.2, 0.7), (-1.6, -12.9, 0.25)].into_iter().enumerate() {
        m.add(&furniture::dayroom_chair(i as u32), at_yaw(x, 0.0, z, a));
        block(&mut s, x, z, 0.25, 0.25, 0.9);
    }
    for (v, x, z, a) in [(0, 2.1f32, -5.3f32, 0.4f32), (1, 3.3, -6.0, -0.6), (2, 2.3, -5.9, 1.9), (3, -1.9, -3.9, 0.9), (0, 2.0, -5.35, 1.2)] {
        let y = if v == 0 && a > 1.0 { 0.19 } else { 0.0 };
        m.add(&debris::suitcase(v), at_yaw(x, y, z, a));
    }
    m.add(&debris::child_shoe(), at_yaw(1.35, 0.0, -5.0, 2.4));
    // ceiling down by the left column
    m.add(&debris::ceiling_hole(1.1, 3), at(-1.2, r.h, -9.6));
    m.add(&debris::plaster_rubble(1.0, 3), at(-1.4, 0.0, -9.9));
    block(&mut s, -1.4, -9.9, 0.6, 0.6, 0.4);
    m.add(&debris::ceiling_hole(0.7, 7), at(4.4, r.h, -9.4));
    m.add(&debris::plaster_rubble(0.6, 7), at(4.6, 0.0, -9.3));
    m.add(&plants::weeds_indoor(3), at(5.2, 0.0, -13.3));
    m.add(&debris::papers(4.0, 5.0, 60, 5), at(-2.0, 0.0, -6.6));
    m.add(&debris::papers(6.0, 6.0, 40, 6), at(1.0, 0.0, -10.0));
    m.add(&debris::papers(3.0, 3.0, 14, 7), at(0.0, 0.0, -2.5));
    m.add(&plants::fallen_leaves(3.4, 4.5, 160, 4), at(0.2, 0.0, -2.2));
    m.add(&debris::books(3), at_yaw(-2.6, 0.0, -5.3, 0.4));
    m.add(&fittings::loose_sheet(Sign::Admission, 8), at_yaw(-0.2, 0.004, -5.6, 0.4));
    glass(&mut s, debris::broken_glass(1.4, 1.2, 60, 6), at_yaw(3.6, 0.004, -0.8, 0.0));
    glass(&mut s, debris::broken_glass(1.4, 1.2, 50, 9), at_yaw(-3.5, 0.004, -0.8, 0.0));
    for (i, z) in [-3.4f32, -10.4].into_iter().enumerate() {
        lamp(&mut s, &mut m, &format!("lamp_{i}"), at(0.0, r.h, z), WARM, 0.0);
    }
    m.add(&fittings::door_frame(2.0, 2.4, 0.34), r.on(Near, 0.0, 0.0, -0.17));
    s.place(m, Affine3A::IDENTITY);
    for (n, left, x) in [("door_front_l", true, -1.0f32), ("door_front_r", false, 1.0)] {
        let id = s.mesh(cache::mesh(if left { "front leaf l" } else { "front leaf r" }, || fittings::double_door_leaf(left)));
        s.actor(n, id, at(x, 0.0, 0.0));
    }
    let id = s.mesh(cache::mesh("wheelchair", furniture::wheelchair));
    s.actor("wheelchair", id, at_yaw(0.9, 0.0, -11.6, std::f32::consts::PI));
    // ground outside the door
    let mut g = Mesh::new();
    g.quad(vec3(-6.0, -0.02, 9.0), vec3(12.0, 0.0, 0.0), vec3(0.0, 0.0, -8.65), 1.0, M::Ground);
    s.place(g, Affine3A::IDENTITY);
    s.light("moon", LightKind::Sun { spread: 0.006 }, Vec3::ZERO, vec3(0.30, -0.62, -0.74), vec3(0.42, 0.56, 0.78), 1.0);
    s.mark("spawn", vec3(0.0, 0.0, -0.9), 0.0);
    s.mark("exit", vec3(7.2, 0.0, -11.0), -1.5708);
    s
}
