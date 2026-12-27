//! The explorer: walking, weight, collisions, the hand that holds the torch.
use crate::bvh::Bvh;
use crate::load::Scene;
use std::collections::{HashMap, VecDeque};
use world::noise::wobble;
use world::*;

/// What the player wants this frame, whatever the device.
#[derive(Clone, Copy, Debug, Default)]
pub struct Input {
    /// x right, y forward, length up to 1.
    pub walk: Vec2,
    /// Radians: x to the right, y up.
    pub look: Vec2,
    pub run: bool,
    /// Pressed this frame.
    pub torch: bool,
    pub act: bool,
    pub back: bool,
    pub ok: bool,
    /// Menu movement.
    pub down: i32,
    pub side: i32,
    /// Pointer or finger in pixels, and whether it was pressed just now.
    pub pointer: Option<(Vec2, bool)>,
}

pub const RADIUS: f32 = 0.28;
pub const EYE: f32 = 1.62;

/// Which way is up at depth `z`: the corkscrew corridor turns about its long axis.
pub fn up_at(s: &Scene, z: f32) -> Vec3 {
    if wound(s) { Quat::from_rotation_z(sets::twist::angle(z)) * Vec3::Y } else { Vec3::Y }
}
/// Is this the finished corkscrew (and not a stand-in for it)?
fn wound(s: &Scene) -> bool {
    s.name == "twist" && s.geo.lo.z < -40.0
}

/// Collision with a location: solid boxes, walls found by short rays, room bounds.
pub struct Phys<'a> {
    pub solids: &'a [(Vec3, Vec3)],
    pub bvh: &'a Bvh,
    pub lo: Vec3,
    pub hi: Vec3,
    /// Extra boxes set by the director (closed doors).
    pub gates: &'a [(Vec3, Vec3)],
    /// Gravity follows the floor (the corkscrew corridor).
    pub follow: bool,
    /// ... and by the exact amount the set was wound.
    pub wound: bool,
}
impl<'a> Phys<'a> {
    pub fn new(s: &'a Scene, gates: &'a [(Vec3, Vec3)]) -> Phys<'a> {
        Phys { solids: &s.set.solids, bvh: &s.geo.bvh, lo: s.geo.lo, hi: s.geo.hi, gates, follow: s.name == "twist", wound: wound(s) }
    }
    /// Move a standing person out of whatever they are in.
    pub fn push(&self, mut p: Vec3, up: Vec3) -> Vec3 {
        if !self.follow {
            for _ in 0..3 {
                for (lo, hi) in self.solids.iter().chain(self.gates) {
                    if hi.y < p.y + 0.25 || lo.y > p.y + 1.7 {
                        continue;
                    }
                    let c = p.clamp(*lo, *hi);
                    let d = vec2(p.x - c.x, p.z - c.z);
                    let l = d.length();
                    if l > RADIUS {
                        continue;
                    }
                    if l > 1e-4 {
                        let k = d / l * (RADIUS - l);
                        p += vec3(k.x, 0.0, k.y);
                    } else {
                        // centre inside: leave by the nearest side
                        let o = [(lo.x - RADIUS - p.x, 0.0), (hi.x + RADIUS - p.x, 0.0), (0.0, lo.z - RADIUS - p.z), (0.0, hi.z + RADIUS - p.z)];
                        let b = o.iter().min_by(|a, b| (a.0.abs() + a.1.abs()).total_cmp(&(b.0.abs() + b.1.abs()))).unwrap();
                        p += vec3(b.0, 0.0, b.1);
                    }
                }
            }
            p.x = p.x.clamp(self.lo.x + RADIUS, (self.hi.x - RADIUS).max(self.lo.x + RADIUS));
            p.z = p.z.clamp(self.lo.z + RADIUS, (self.hi.z - RADIUS).max(self.lo.z + RADIUS));
        }
        let (a, b) = up.any_orthonormal_pair();
        for h in [0.75, 1.3] {
            for k in 0..8 {
                let (s, c) = (k as f32 * std::f32::consts::FRAC_PI_4).sin_cos();
                let d = a * c + b * s;
                if let Some(q) = self.bvh.hit(p + up * h, d, RADIUS) {
                    p -= d * (RADIUS - q.t);
                }
            }
        }
        p
    }
    /// Floor under a point: height along `up`, normal and material.
    pub fn floor(&self, p: Vec3, up: Vec3) -> Option<crate::bvh::Hit> {
        self.bvh.hit(p + up * 0.9, -up, 3.0).filter(|h| h.n.dot(up) > 0.5)
    }
    pub fn free(&self, p: Vec3) -> bool {
        self.push(p, Vec3::Y).distance(p) < 0.02 && self.floor(p, Vec3::Y).is_some_and(|h| (h.p.y - p.y).abs() < 0.3)
    }
}

/// Walkable cells around a start, with the way back to it.
pub struct Reach {
    cell: f32,
    y: f32,
    from: HashMap<(i32, i32), (i32, i32)>,
    /// Cells in the order they were reached.
    order: Vec<(i32, i32)>,
}
impl Reach {
    pub fn new(ph: &Phys, start: Vec3) -> Reach {
        let cell = 0.35;
        let mut r = Reach { cell, y: start.y, from: HashMap::new(), order: vec![] };
        let s = r.key(start);
        let mut q = VecDeque::from([s]);
        r.from.insert(s, s);
        while let Some(c) = q.pop_front() {
            r.order.push(c);
            if r.order.len() > 30_000 {
                break;
            }
            for (dx, dz) in [(1, 0), (-1, 0), (0, 1), (0, -1), (1, 1), (1, -1), (-1, 1), (-1, -1)] {
                let n = (c.0 + dx, c.1 + dz);
                if !r.from.contains_key(&n) && ph.free(r.pos(n)) {
                    r.from.insert(n, c);
                    q.push_back(n);
                }
            }
        }
        r
    }
    fn key(&self, p: Vec3) -> (i32, i32) {
        ((p.x / self.cell).round() as i32, (p.z / self.cell).round() as i32)
    }
    fn pos(&self, c: (i32, i32)) -> Vec3 {
        vec3(c.0 as f32 * self.cell, self.y, c.1 as f32 * self.cell)
    }
    pub fn farthest(&self) -> Vec3 {
        self.pos(*self.order.last().unwrap())
    }
    pub fn cells(&self) -> impl Iterator<Item = Vec3> + '_ {
        self.order.iter().map(|c| self.pos(*c))
    }
    /// Way from the start to the reachable cell nearest `to`.
    pub fn path(&self, to: Vec3) -> Vec<Vec3> {
        let Some(mut c) = self.order.iter().copied().min_by(|a, b| self.pos(*a).distance_squared(to).total_cmp(&self.pos(*b).distance_squared(to))) else { return vec![] };
        let mut v = vec![self.pos(c)];
        while self.from[&c] != c {
            c = self.from[&c];
            v.push(self.pos(c));
        }
        v.reverse();
        v
    }
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Ground {
    Grass,
    Tile,
    Wet,
}

pub struct Player {
    /// Feet.
    pub pos: Vec3,
    pub up: Vec3,
    /// Tangent frame that turns with `up`; yaw is measured in it.
    base: Quat,
    pub yaw: f32,
    pub pitch: f32,
    vel: Vec3,
    stride: f32,
    bob: f32,
    /// 0..1 exertion: breath and sway.
    pub effort: f32,
    /// Extra roll and shake from the director.
    pub shake: f32,
    pub fov: f32,
    /// Speed multiplier from the director; 0 roots the player to the spot.
    pub pace: f32,
    pub torch_on: bool,
    torch_rot: Quat,
    time: f32,
    /// Set for one frame when a foot lands: ground and whether running.
    pub step: Option<(Ground, bool)>,
}
impl Player {
    pub fn new(pos: Vec3, yaw: f32) -> Player {
        let base = Quat::IDENTITY;
        Player { pos, up: Vec3::Y, base, yaw, pitch: -0.03, vel: Vec3::ZERO, stride: 0.0, bob: 0.0, effort: 0.0, shake: 0.0, fov: 66.0, pace: 1.0, torch_on: true, torch_rot: Quat::from_rotation_y(yaw), time: 0.0, step: None }
    }
    fn head(&self) -> Quat {
        self.base * Quat::from_rotation_y(self.yaw) * Quat::from_rotation_x(self.pitch)
    }
    pub fn fwd(&self) -> Vec3 {
        self.head() * Vec3::NEG_Z
    }
    /// Direction of travel when walking forward.
    pub fn ahead(&self) -> Vec3 {
        self.base * Quat::from_rotation_y(self.yaw) * Vec3::NEG_Z
    }
    pub fn eye(&self) -> Vec3 {
        self.pos + self.up * EYE
    }
    pub fn speed(&self) -> f32 {
        self.vel.length()
    }
    /// Turn to face a direction at once.
    pub fn face(&mut self, d: Vec3) {
        let l = self.base.inverse() * d;
        self.yaw = (-l.x).atan2(-l.z);
        self.pitch = l.y.atan2(vec2(l.x, l.z).length());
    }
    pub fn update(&mut self, i: &Input, dt: f32, ph: &Phys) {
        self.time += dt;
        self.step = None;
        self.yaw -= i.look.x;
        self.pitch = (self.pitch + i.look.y).clamp(-1.45, 1.45);
        // weight: slower to start than to turn
        let run = i.run && i.walk.y > 0.1;
        let top = if run { 4.3 } else { 1.75 } * self.pace;
        let turn = self.base * Quat::from_rotation_y(self.yaw);
        let want = turn * vec3(i.walk.x * 0.85, 0.0, -i.walk.y * if i.walk.y < 0.0 { 0.7 } else { 1.0 }) * top;
        let k = 1.0 - (-dt * if want.length_squared() > self.vel.length_squared() { 5.0 } else { 8.0 }).exp();
        self.vel += (want - self.vel) * k;
        let from = self.pos;
        let mut p = self.pos + self.vel * dt;
        p = ph.push(p, self.up);
        if let Some(h) = ph.floor(p, self.up) {
            let dy = (h.p - p).dot(self.up);
            if dy.abs() < 0.6 {
                p += self.up * dy * (1.0 - (-dt * 14.0).exp());
            }
            if ph.follow {
                // roll with the building, carrying the view along
                let n = if ph.wound { Quat::from_rotation_z(sets::twist::angle(p.z)) * Vec3::Y } else { self.up.lerp(h.n, 1.0 - (-dt * 5.0).exp()).normalize() };
                self.base = (Quat::from_rotation_arc(self.up, n) * self.base).normalize();
                self.up = n;
            }
            // being lifted is not walking
            let d = p - from;
            let walked = (d - self.up * d.dot(self.up)).length();
            self.stride += walked / if run { 1.15 } else { 0.72 };
            if self.stride >= 1.0 {
                self.stride -= 1.0;
                let ground = match h.m {
                    M::Ground | M::Grass | M::Leaf | M::Bark => Ground::Grass,
                    _ if material::library()[h.m as usize].wet > 0.38 => Ground::Wet,
                    _ => Ground::Tile,
                };
                self.step = Some((ground, run));
            }
        }
        self.vel -= self.up * self.vel.dot(self.up);
        self.pos = p;
        let v = self.vel.length();
        self.effort += ((if run { 1.0 } else { 0.0 }) - self.effort) * (1.0 - (-dt * if run { 0.35 } else { 0.12 }).exp());
        self.bob += ((v / 1.75).min(1.8) - self.bob) * (1.0 - (-dt * 6.0).exp());
        // the torch hand trails the eyes
        let k = 1.0 - (-dt * 8.5).exp();
        self.torch_rot = self.torch_rot.slerp(self.head(), k);
    }
    /// Camera and torch for this instant.
    pub fn view(&self) -> (Camera, Torch) {
        let t = self.time;
        let ph = self.stride * std::f32::consts::TAU * 0.5;
        let b = self.bob;
        let breath = 0.35 + self.effort;
        let sway = vec3((ph).sin() * 0.012 * b, (ph * 2.0).cos() * -0.013 * b + (t * 1.4 * (1.0 + self.effort)).sin() * 0.004 * breath, 0.0);
        let noise = vec3(wobble(t * 0.9, 1), wobble(t * 0.8, 2), wobble(t * 0.6, 3)) * (0.0035 + 0.004 * b + 0.004 * self.effort + self.shake * 0.05);
        let q = self.base * Quat::from_rotation_y(self.yaw + noise.x + (ph).sin() * 0.0022 * b) * Quat::from_rotation_x(self.pitch + noise.y + (ph * 2.0).sin() * 0.0025 * b) * Quat::from_rotation_z(noise.z + (ph).sin() * 0.004 * b);
        let pos = self.eye() + q * sway;
        let cam = Camera { pos, rot: q, fov: self.fov.to_radians(), focus: 3.0, aperture: 0.0 };
        let hand = vec3(wobble(t * 1.7, 7), wobble(t * 1.5, 8), 0.0) * (0.008 + 0.02 * b);
        let tr = self.torch_rot * Quat::from_euler(EulerRot::YXZ, hand.x + (ph).sin() * 0.012 * b, hand.y + (ph * 2.0).cos() * 0.012 * b, 0.0);
        let mut at = pos + q * vec3(0.16, -0.22 + (ph * 2.0 + 0.6).sin() * 0.008 * b, -0.1);
        // never through a wall
        if at.distance(pos) > 0.3 {
            at = pos;
        }
        (cam, Torch { pos: at, dir: (tr * vec3(-0.02, 0.0, -1.0)).normalize(), level: if self.torch_on { 1.0 } else { 0.0 } })
    }
}
