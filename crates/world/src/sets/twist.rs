//! The corridor again, wound like a wrung cloth. Gravity follows the floor.
use super::arch::*;
use crate::geom::*;
use crate::noise::*;
use crate::props::*;
use crate::*;

const LEN: f32 = 70.0;

/// Roll of the building about its long axis at depth `z`.
pub fn angle(z: f32) -> f32 {
    let k = ((-z - 6.0) / 56.0).clamp(0.0, 1.0);
    std::f32::consts::TAU * k * k * (3.0 - 2.0 * k)
}
/// Straight corridor space to corkscrew space: turn about the axis x = 0, y = 1.6.
pub fn warp(p: Vec3) -> Vec3 {
    let (s, c) = angle(p.z).sin_cos();
    let y = p.y - 1.6;
    vec3(p.x * c - y * s, 1.6 + p.x * s + y * c, p.z)
}
/// Rigid placement in corkscrew space of something placed at `p` in straight space.
fn seat(p: Vec3, rot: Quat) -> Affine3A {
    Affine3A::from_rotation_translation(Quat::from_rotation_z(angle(p.z)) * rot, warp(p))
}

/// Rest pose of each weightless object, straight space, kept off the walker's line.
pub fn floats() -> Vec<(Vec3, Quat)> {
    let mut r = Rng::new(404);
    (0..12)
        .map(|i| {
            let a = i as f32 * 2.4 + 0.6;
            let d = if i == 5 { 0.98 } else { r.range(0.72, 1.0) };
            let p = vec3(a.cos() * d, 1.6 + a.sin() * d, -13.0 - i as f32 * 3.1);
            (p, Quat::from_euler(EulerRot::YXZ, r.range(0.0, 6.2), r.range(-1.4, 1.4), r.range(-1.4, 1.4)))
        })
        .collect()
}
/// Where float `i` is at time `t`: turning slowly about its rest pose.
pub fn float_at(i: usize, t: f32) -> Affine3A {
    let (p, q) = floats()[i];
    let k = i as f32;
    let drift = vec3(0.05 * (t * 0.31 + k).sin(), 0.06 * (t * 0.27 + k * 2.0).sin(), 0.10 * (t * 0.19 + k * 3.0).sin());
    seat(p + drift, q * Quat::from_euler(EulerRot::YXZ, t * 0.09 * if i % 2 == 0 { 1.0 } else { -1.0 }, 0.25 * (t * 0.21 + k).sin(), t * 0.05))
}

pub fn build() -> Set {
    let mut s = Set::new(Env { fog: 0.016, ..Env::default() });
    let far = ward_door_hole(0.0);
    let mut m = super::corridor::shell(&mut s, LEN, &[], &[far]);
    let r = Room::new(1.4, LEN, super::corridor::H);
    m.add(&fittings::door_frame(DOOR.0, DOOR.1, 0.24), r.on(Side::Far, 0.0, 0.0, -0.12));
    void_behind(&mut m, r.on(Side::Far, 0.0, 0.0, 0.0), DOOR.0, DOOR.1, 0.22, 0.9);
    for (i, z) in [-10.9f32, -22.96, -38.9].into_iter().enumerate() {
        m.add(&fittings::radiator(10), r.on(if i == 1 { Side::Right } else { Side::Left }, z, 0.0, 0.16));
    }
    m.add(&debris::papers(2.0, 10.0, 30, 31), at(0.0, 0.0, -9.0));
    m.add(&debris::papers(2.2, 16.0, 26, 32), at(0.0, 0.0, -28.0));
    for i in 0..9 {
        let x = at(0.0, super::corridor::H, -4.0 - 8.0 * i as f32);
        m.add(&cache::mesh("ceiling lamp", fittings::ceiling_lamp), x);
        let z = -4.0 - 8.0 * i as f32;
        let name = format!("lamp_{i}");
        let b = s.mesh(fittings::ceiling_lamp_bulb());
        let o = s.actor(&name, b, seat(vec3(0.0, super::corridor::H, z), Quat::IDENTITY));
        (o.vis, o.glow) = (vis::NO_SHADOW, name.clone());
        let p = warp(vec3(0.0, super::corridor::H, z) + fittings::LAMP_BULB);
        s.light(&name, LightKind::Point { radius: 0.03 }, p, Vec3::NEG_Y, WARM, 0.10);
    }
    // light grazes the wound floor, and would trace each flat piece of it
    m.finer(M::Lino, 3);
    m.deform(warp);
    s.place(m, Affine3A::IDENTITY);
    // glass was hung straight: wind it too
    for k in 0..s.objects.len() {
        let o = &s.objects[k];
        if o.name.is_empty() && o.vis == vis::NO_SHADOW {
            let (id, x) = (o.mesh, o.xf);
            let mut g = s.meshes[id].transformed(x);
            g.deform(warp);
            s.meshes[id] = g;
            s.objects[k].xf = Affine3A::IDENTITY;
        }
    }
    let things: [fn() -> Mesh; 12] = [
        || furniture::dayroom_chair(0), || debris::paper_sheet(1), || debris::child_shoe(), || furniture::dayroom_chair(2), || debris::paper_sheet(2), || furniture::ward_bed(0),
        || debris::paper_sheet(3), || furniture::stool(), || debris::suitcase(1), furniture::wheelchair, || debris::paper_sheet(4), || furniture::dayroom_chair(1),
    ];
    for (i, f) in things.into_iter().enumerate() {
        let mut o = f();
        // turn about its middle
        let (lo, hi) = o.bounds();
        o = o.transformed(Affine3A::from_translation(-(lo + hi) * 0.5));
        let id = s.mesh(o);
        s.actor(&format!("float_{i}"), id, float_at(i, 0.0));
    }
    let id = s.mesh(cache::mesh("ward door 1", || fittings::ward_door(1)));
    let hang = r.on(Side::Far, 0.0, 0.0, -0.12) * Affine3A::from_translation(fittings::door_hang(DOOR.0, 0.24));
    s.actor("end_door", id, hang);
    s.light("end_light", LightKind::Spot { radius: 0.12, cos_in: 0.75, cos_out: 0.45 }, vec3(0.0, 3.0, -LEN + 1.3), vec3(0.0, -0.85, -0.55), vec3(26.0, 17.0, 9.0), 0.0);
    s.mark("spawn", vec3(0.0, 0.0, -0.8), 0.0);
    s.mark("exit", vec3(0.0, 0.0, -LEN + 1.0), 0.0);
    s
}
