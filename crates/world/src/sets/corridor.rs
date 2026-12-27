//! The ward corridor: 44 m of doors.
use super::arch::*;
use crate::geom::*;
use crate::noise::*;
use crate::props::*;
use crate::signs::Sign;
use crate::*;

pub const H: f32 = 3.2;
const BANDS: &[(f32, M)] = &[(1.35, M::PaintGreen), (H, M::PaintCream)];

/// Doors along one side: centre z and variant. Left side doors sit at -0.96 - 4k, right side 2 m further on.
fn doors(side: Side, len: f32) -> Vec<(f32, u32)> {
    let z0 = if side == Side::Left { -4.96 } else { -2.96 };
    (0..).map(|k| (z0 - 4.0 * k as f32, [0, 0, 1, 0, 2, 0, 1][(k * 3 + side as usize) % 7])).take_while(|d| d.0 > -len + 0.8).collect()
}

/// Everything fixed, for a corridor of length `len`; doors listed in `skip` (centre z on the left wall) are left as bare openings.
/// `level` 0 keeps the middle clear for running.
pub fn shell(s: &mut Set, len: f32, skip: &[f32], far: &[Hole]) -> Mesh {
    let r = Room::new(1.4, len, H);
    let mut m = Mesh::new();
    floor(&mut m, (r.x0, r.x1), (0.0, -len), 0.0, M::Lino);
    ceiling(&mut m, (r.x0, r.x1), (0.0, -len), H, M::Ceiling);
    let mut n = 0u8;
    for side in [Side::Left, Side::Right] {
        let d = doors(side, len);
        let holes: Vec<Hole> = d.iter().map(|d| ward_door_hole(d.0)).collect();
        r.wall(s, &mut m, side, BANDS, &holes, 0.24);
    }
    r.wall(s, &mut m, Side::Far, BANDS, far, 0.24);
    r.wall(s, &mut m, Side::Near, BANDS, &[], 0.24);
    uneven(&mut m, 0.007, 5);
    for side in [Side::Left, Side::Right] {
        let d = doors(side, len);
        let holes: Vec<Hole> = d.iter().map(|d| ward_door_hole(d.0)).collect();
        r.trim(&mut m, side, &holes, Some(1.35), 100 + 50 * side as u32);
        for &(z, v) in &d {
            n += 1;
            if side == Side::Left && skip.iter().any(|q| (q - z).abs() < 0.1) {
                m.add(&fittings::door_frame(DOOR.0, DOOR.1, 0.24), r.on(side, z, 0.0, -0.12));
                continue;
            }
            let ajar = if n % 9 == 5 { 0.12 } else { 0.0 };
            hang_door(s, &mut m, &r, side, z, 0.24, v, Some((n - 1) % 14 + 1), ajar);
        }
        // peeling paint in patches, thickest away from the entrance
        let mut q = Rng::new(9 + side as u32);
        for (i, (c, l)) in r.runs(side, &holes).into_iter().enumerate() {
            let k = 0.5 + 0.9 * q.f();
            r.curls(&mut m, side, c, l, 0.12, 1.33, k, M::PaintGreen, 300 + i as u32 + 40 * side as u32);
            r.curls(&mut m, side, c, l, 1.38, 3.0, k * 0.8, M::PaintCream, 500 + i as u32 + 40 * side as u32);
        }
    }
    let seg = 4.0;
    let mut z = -seg * 0.5;
    let mut i = 0;
    while z > -len {
        let x = Affine3A::from_translation(vec3(0.0, H, z));
        m.add(&debris::ceiling_flakes_on(2.6, seg, 0.7, M::Ceiling, 700 + i, x), x);
        m.add(&debris::floor_flakes(2.7, seg, 0.8, if i % 3 == 0 { M::FlakeCream } else { M::FlakeGreen }, 800 + i), at(0.0, 0.0, z));
        z -= seg;
        i += 1;
    }
    m.add(&fittings::ceiling_pipes(len - 0.3), at(1.08, H, -len * 0.5));
    m.add(&fittings::cable_run(6.0), r.on(Side::Left, -11.0, 2.75, 0.0));
    m
}

/// Loose things along the walls. The middle metre stays clear.
fn dressing(s: &mut Set, m: &mut Mesh) {
    let r = Room::new(1.4, 44.0, H);
    use Side::*;
    m.add(&fittings::radiator(12), r.on(Left, -6.96, 0.0, 0.16));
    m.add(&fittings::radiator(12), r.on(Right, -16.96, 0.0, 0.16));
    m.add(&fittings::radiator(10), r.on(Left, -30.9, 0.0, 0.16));
    m.add(&fittings::sign_plate(Sign::Silence), r.on(Right, -4.96, 2.05, 0.002));
    m.add(&fittings::sign_plate(Sign::Ward9), r.on(Left, -2.4, 2.3, 0.002));
    m.add(&fittings::notice(Sign::Orders), r.on(Right, -8.7, 1.72, 0.004));
    m.add(&fittings::notice(Sign::Rounds), r.on(Left, -14.9, 1.70, 0.004));
    m.add(&fittings::notice(Sign::Visiting), r.on(Right, -13.1, 1.75, 0.004));
    m.add(&fittings::wall_phone_off_hook(), r.on(Right, -9.4, 1.5, 0.0));
    m.add(&fittings::notice(Sign::PhoneCard), r.on(Right, -9.12, 1.62, 0.004));
    m.add(&fittings::call_board(), r.on(Left, -10.9, 2.35, 0.0));
    m.add(&fittings::wall_clock(), r.on(Right, -20.9, 2.45, 0.0));
    glass(s, fittings::wall_clock_glass(), r.on(Right, -20.9, 2.45, 0.0));
    m.add(&fittings::fire_bucket(), at_yaw(-1.2, 0.0, -9.2, 1.4));
    m.add(&fittings::fire_bucket(), at_yaw(-1.18, 0.0, -9.55, 0.4));
    m.add(&fittings::vent(0.4, 0.25), r.on(Left, -22.9, 2.8, 0.0));
    for (i, z) in [-2.3f32, -12.9, -24.8].into_iter().enumerate() {
        m.add(&fittings::light_switch(), r.on(if i % 2 == 0 { Left } else { Right }, z, 1.45, 0.0));
    }
    // a wheelchair, a trolley and a stripped bed pushed against the walls
    let chair = cache::mesh("wheelchair", furniture::wheelchair);
    m.add(&chair, at_yaw(0.93, 0.0, -14.5, -1.1));
    block(s, 0.95, -14.5, 0.4, 0.4, 1.1);
    m.add(&cache::mesh("gurney", furniture::gurney), at_yaw(0.98, 0.0, -25.0, 0.04));
    block(s, 0.98, -25.0, 0.38, 1.05, 1.1);
    m.add(&furniture::instrument_trolley(), at_yaw(-1.05, 0.0, -20.6, 1.5));
    block(s, -1.05, -20.6, 0.3, 0.35, 0.9);
    m.add(&furniture::dayroom_chair(2), at_yaw(-1.02, 0.0, -13.2, 1.9));
    m.add(&furniture::drip_stand(), at(1.12, 0.0, -26.4));
    m.add(&furniture::ward_bed(3), at_yaw(-0.92, 0.0, -35.0, 0.03));
    block(s, -0.92, -35.0, 0.45, 1.0, 1.0);
    m.add(&debris::suitcase(2), at_yaw(-1.12, 0.0, -7.9, 1.3));
    m.add(&debris::plaster_rubble(0.55, 4), at(-0.85, 0.0, -10.6));
    m.add(&debris::ceiling_hole(0.75, 4), at(-0.5, H, -10.8));
    m.add(&debris::plaster_rubble(0.6, 9), at(0.9, 0.0, -29.4));
    m.add(&debris::ceiling_hole(0.6, 11), at(0.3, H, -29.2));
    m.add(&debris::papers(1.8, 5.0, 26, 3), at(0.1, 0.0, -9.0));
    m.add(&debris::papers(2.2, 6.0, 18, 8), at(0.0, 0.0, -21.0));
    m.add(&debris::papers(2.2, 8.0, 14, 12), at(0.0, 0.0, -34.0));
    m.add(&fittings::loose_sheet(Sign::Admission, 3), at_yaw(0.25, 0.004, -6.3, 0.5));
    m.add(&debris::pill_bottles(2), at(1.05, 0.0, -5.6));
    m.add(&debris::child_shoe(), at_yaw(-0.45, 0.0, -15.6, 0.7));
    m.add(&cache::mesh("rags 1", || debris::rags(1)), at_yaw(1.0, 0.0, -18.6, 0.6));
    glass(s, debris::broken_glass(1.0, 0.8, 30, 5), at(-0.9, 0.003, -3.9));
}

pub fn build() -> Set {
    let mut s = Set::new(Env { fog: 0.020, ..Env::default() });
    let len = 44.0;
    let r = Room::new(1.4, len, H);
    let far = doorway(0.0, 2.0 + 2.0 * fittings::LINING, 2.4 + fittings::LINING);
    let mut m = shell(&mut s, len, &[-16.96], &[far]);
    dressing(&mut s, &mut m);
    for i in 0..10 {
        let mut q = Rng::new(60 + i);
        let x = at_yaw(0.0, H, -4.0 - 4.0 * i as f32, q.range(0.0, 6.0));
        let x = x * Affine3A::from_rotation_z(q.range(-0.04, 0.04));
        lamp(&mut s, &mut m, &format!("lamp_{i}"), x, WARM, 0.0);
    }
    // the cell behind the door that opens
    let mut cell = Mesh::new();
    let (z0, z1) = (-15.3, -18.9);
    cell.quad(vec3(-4.4, 0.0, z0), vec3(2.76, 0.0, 0.0), vec3(0.0, 0.0, z1 - z0), 0.4, M::Floorboards);
    cell.quad(vec3(-4.4, 2.9, z1), vec3(2.76, 0.0, 0.0), vec3(0.0, 0.0, z0 - z1), 0.4, M::Ceiling);
    cell.quad(vec3(-4.4, 0.0, z0), vec3(0.0, 0.0, z1 - z0), vec3(0.0, 2.9, 0.0), 0.4, M::PaintCream);
    cell.quad(vec3(-4.4, 0.0, z1), vec3(2.76, 0.0, 0.0), vec3(0.0, 2.9, 0.0), 0.4, M::PaintCream);
    cell.quad(vec3(-1.64, 0.0, z0), vec3(-2.76, 0.0, 0.0), vec3(0.0, 2.9, 0.0), 0.4, M::PaintCream);
    // back of the corridor wall, seen only at a glance
    for (a, b) in [(z0, -16.46), (-17.46, z1)] {
        cell.quad(vec3(-1.64, 0.0, a), vec3(0.0, 0.0, b - a), vec3(0.0, 2.9, 0.0), 0.4, M::PaintCream);
    }
    uneven(&mut cell, 0.007, 8);
    m.add(&cell, Affine3A::IDENTITY);
    m.add(&furniture::ward_bed(1), at_yaw(-3.7, 0.0, -16.6, 0.0));
    m.add(&cache::mesh("standing 0", || figures::sheeted_standing(0)), at_yaw(-2.75, 0.0, -18.1, 0.85));
    m.add(&debris::papers(1.6, 2.0, 12, 21), at(-2.7, 0.0, -17.0));
    s.solid(vec3(-1.64, 0.0, -15.3), vec3(-4.4, 3.0, -15.2));
    // exit doors, light beyond
    m.add(&fittings::door_frame(2.0, 2.4, 0.24), r.on(Side::Far, 0.0, 0.0, -0.12));
    m.add(&fittings::sign_plate(Sign::NoExit), r.on(Side::Far, 0.0, 2.72, 0.002));
    s.place(m, Affine3A::IDENTITY);
    for (n, left, x) in [("door_exit_l", true, -1.0), ("door_exit_r", false, 1.0)] {
        let id = s.mesh(cache::mesh(if left { "front leaf l" } else { "front leaf r" }, || fittings::double_door_leaf(left)));
        s.actor(n, id, at(x, 0.0, -44.0));
    }
    let mut glow = Mesh::new();
    glow.quad(vec3(-3.0, -0.5, -47.0), vec3(6.0, 0.0, 0.0), vec3(0.0, 4.5, 0.0), 9.0, M::BulbCold);
    let id = s.mesh(glow);
    let o = s.actor("exit_panel", id, Affine3A::IDENTITY);
    (o.vis, o.glow) = (vis::NO_SHADOW, "exit_glow".into());
    s.light("exit_glow", LightKind::Rect { u: vec3(1.6, 0.0, 0.0), v: vec3(0.0, 1.4, 0.0) }, vec3(0.0, 1.4, -46.8), Vec3::Z, vec3(9.0, 10.0, 9.6), 0.0);
    let id = s.mesh(cache::mesh("ward door 0", || fittings::ward_door(0)));
    s.actor("door_ajar", id, at_yaw(-1.4, 0.0, -17.42, -std::f32::consts::FRAC_PI_2 + 0.04));
    let id = s.mesh(cache::mesh("tall 0", || figures::tall_figure(0)));
    s.actor("figure", id, at(0.0, 0.0, -40.0)).vis = vis::HIDDEN;
    s.mark("spawn", vec3(0.0, 0.0, -0.8), 0.0);
    s.mark("exit", vec3(0.0, 0.0, -43.0), 0.0);
    s
}
