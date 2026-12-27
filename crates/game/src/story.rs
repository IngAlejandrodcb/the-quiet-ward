//! The directors: for every location a small state machine that watches the player and answers with
//! light, movement and sound. Works with whatever named things a set provides.
use crate::load::Scene;
use crate::player::*;
use crate::sound::Sound;
use std::collections::HashMap;
use std::f32::consts::{PI, TAU};
use world::film::Sfx;
use world::noise::{Rng, smoothstep, wobble};
use world::*;

/// Location and the set it plays in.
pub const CHAIN: [(&str, &str); 9] =
    [("exterior", "exterior"), ("lobby", "lobby"), ("corridor", "corridor"), ("ward", "ward"), ("hydro", "hydro"), ("twist", "twist"), ("dayroom", "dayroom"), ("chase", "corridor"), ("clean", "clean")];
/// The phases of each location, in order (the bot checks that all of them happen).
pub const PHASES: [&[&str]; 9] = [
    &["walk", "window", "after", "doors", "open"],
    &["enter", "turning", "facing", "open"],
    &["walk", "flicker", "first", "dark", "empty", "near", "black", "clear", "open"],
    &["walk", "breath", "ceiling", "away", "flat", "open"],
    &["walk", "ripple", "reflect", "dead", "open"],
    &["walk", "recede", "reach"],
    &["enter", "watch", "behind", "turned", "dead", "closer", "dark"],
    &["wait", "run"],
    &["roll", "sheet"],
];
/// Sounds a location may need, made before it starts.
pub fn sounds(at: usize) -> Vec<Sfx> {
    use Sfx::*;
    let own: &[Sfx] = match CHAIN[at].0 {
        "exterior" => &[RainOutside, Wind, Thunder, Drone, LampOn, DoorCreak, StepGrass],
        "lobby" => &[RainInside, RoomTone, WheelSqueak, Stinger, DoorSlam],
        "corridor" => &[CorridorTone, WaterDrips, TorchFlicker, LampOn, LampOff, DroneHigh, Stinger, SubDrop, Breath, DoorCreak],
        "ward" => &[RainInside, RoomTone, Breath, BedCreak, SheetRustle, Whispers, ReverseSwell, SubDrop],
        "hydro" => &[WaterDrips, RoomTone, WaterDrop, WaterRipple, Whispers, DroneHigh, TorchFlicker, DoorCreak],
        "twist" => &[CorridorTone, Drone, MetalGroan, ReverseSwell],
        "dayroom" => &[RoomTone, TvStatic, DroneHigh, Gasp, SheetRustle, TvOff, Stinger, HeartBeat],
        "chase" => &[CorridorTone, HeartBeat, Drone, LampBurst, ReverseSwell, Stinger, SubDrop],
        _ => &[CleanHum, GurneyRoll, SheetPull],
    };
    [own, &[TorchClick, PaperFlutter, StepTile, StepWet, StepRun, BreathRun]].concat()
}

/// Patient index cards: location, name, admission, remarks.
pub const CARDS: [(&str, &str, &str, &[&str]); 6] = [
    ("lobby", "MARSH, Edith", "Admitted 3 Nov 1951", &["Sleeps well.", "Asks who is in the next bed.", "There is no next bed."]),
    ("corridor", "PENN, Joseph", "Admitted 12 Mar 1953", &["Walks the corridor at night.", "Insists it is longer than it was."]),
    ("ward", "HARROW, Thomas", "Admitted 19 Feb 1955", &["Will not lie on his back.", "Says the ward above is looking down."]),
    ("hydro", "ASH, Ruth", "Admitted 8 Jun 1958", &["Baths daily, two hours.", "Counts the people in the water."]),
    ("twist", "LYLE, Martin", "Admitted 30 Sep 1960", &["Refuses to be carried.", "Holds on to the floor."]),
    ("dayroom", "No name given", "Admitted 11 Oct 1974", &["Arrived the night after we closed."]),
];

/// A standing shape in a long coat, seen only from afar or from behind.
fn body(tall: f32, hood: f32) -> Mesh {
    let mut m = Mesh::new();
    let k = tall / 1.75;
    m.lathe(&[(0.0, 0.30), (0.24, 0.30), (0.27, 0.34), (0.22, 0.72), (0.185, 1.02), (0.205, 1.25), (0.20, 1.38), (0.12, 1.47), (0.075, 1.50), (0.0, 1.50)].map(|(r, y)| (r, y * k)), 28, M::ClothDark);
    m.sphere(vec3(0.0, 1.62 * k, 0.0), 0.115 * hood, 20, M::ClothDark);
    for s in [-1.0, 1.0] {
        m.cylinder(vec3(0.09 * s, 0.0, 0.0), vec3(0.09 * s, 0.4 * k, 0.0), 0.06, 12, M::ClothDark);
        m.tube(&world::geom::curve(&[vec3(0.17 * s, 1.40 * k, 0.0), vec3(0.27 * s, 1.1 * k, 0.02), vec3(0.24 * s, 0.72 * k, 0.05)], 8), 0.045, 12, M::ClothDark);
    }
    m.deform(|p| vec3(p.x * 1.12, p.y, p.z * 0.78) + vec3(world::noise::vnoise3(p * 7.0, 3) - 0.5, 0.0, world::noise::vnoise3(p * 7.0, 4) - 0.5) * 0.03 * smoothstep(1.5, 1.0, p.y));
    m.smooth(50.0);
    m
}
/// Add what the game needs and the film does not: our own body for the CRT, a visitor, an index card.
pub fn dress(set: &mut Set, name: &str) {
    if set.object("explorer").is_none() {
        let id = set.mesh(body(1.75, 1.0));
        set.actor("explorer", id, Affine3A::IDENTITY).vis = vis::HIDDEN;
    }
    let shade = match set.object("figure") {
        Some(o) => o.mesh,
        None => set.mesh(body(2.15, 0.92)),
    };
    set.actor("shade", shade, Affine3A::IDENTITY).vis = vis::HIDDEN;
    if name == "hydro" && !set.objects.iter().any(|o| o.vis == vis::MIRROR_ONLY) {
        for k in 0..6 {
            set.actor(&format!("mirror_{k}"), shade, Affine3A::IDENTITY).vis = vis::HIDDEN;
        }
    }
    let mut c = Mesh::new();
    c.bevel_box(vec3(-0.085, 0.0, -0.055), vec3(0.085, 0.004, 0.055), 0.001, M::Paper);
    let id = set.mesh(c);
    set.actor("card", id, Affine3A::IDENTITY).vis = vis::HIDDEN;
}

#[derive(Default)]
pub struct Out {
    pub levels: HashMap<String, f32>,
    pub moves: HashMap<String, Affine3A>,
    pub shows: HashMap<String, u8>,
    /// Light levels in the water's reflection only.
    pub mirror: HashMap<String, f32>,
    pub ripple: Vec<(Vec3, f32, f32)>,
    /// The closed-circuit camera, and what stands elsewhere, or only, in its picture.
    pub monitor: Option<Camera>,
    pub tape: Vec<(String, Affine3A, u8)>,
    /// CRT gain and snow.
    pub crt: (f32, f32),
    pub fade: f32,
    pub white: f32,
    pub glitch: f32,
    /// Torch multiplier.
    pub torch: f32,
    pub fov: f32,
    pub hint: &'static str,
    /// Where a sensible player would go and look (the bot does).
    pub goal: Vec3,
    pub gaze: Option<Vec3>,
    pub gates: Vec<(Vec3, Vec3)>,
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum End {
    Next,
    Caught,
}

struct Sitter {
    name: String,
    base: Affine3A,
    pos: Vec3,
    yaw: f32,
}

/// One location being played.
pub struct Stage {
    pub at: usize,
    pub t: f32,
    pub pt: f32,
    pub phase: &'static str,
    pub seen: Vec<&'static str>,
    pub out: Out,
    pub spawn: (Vec3, f32),
    pub exit: Vec3,
    /// Unit vector from entrance to exit, and the distance.
    axis: Vec3,
    len: f32,
    pub card: Option<(usize, Vec3)>,
    lamps: Vec<(String, Vec3, Vec3)>,
    sitters: Vec<Sitter>,
    focus: Vec3,
    spin: f32,
    look: f32,
    kill: f32,
    figure: Option<Vec3>,
    dead: usize,
    rng: Rng,
    pub ended: Option<End>,
    /// Hold back on flashes.
    pub calm: bool,
}

/// What a director may look at and touch.
pub struct Cx<'a> {
    pub s: &'a Scene,
    pub p: &'a mut Player,
    pub snd: &'a mut Sound,
    pub dt: f32,
}
impl Cx<'_> {
    fn obj(&self, n: &str) -> Option<&Object> {
        self.s.set.object(n)
    }
    /// Middle of a named object, wherever its mesh was modelled.
    fn mid(&self, n: &str) -> Option<Vec3> {
        let i = self.s.geo.items.iter().find(|i| i.name == n)?;
        Some(i.xf.transform_point3(self.s.geo.meshes[i.mesh].mid))
    }
    fn light(&self, n: &str) -> Option<&Light> {
        self.s.set.lights.iter().find(|l| l.name == n)
    }
    /// Is a point on screen (with a margin in degrees)?
    fn on_screen(&self, q: Vec3, margin: f32) -> bool {
        let d = q - self.p.eye();
        d.length() < 0.2 || self.p.fwd().angle_between(d) < (self.p.fov * 0.5 * 1.9 + margin).to_radians()
    }
    fn sees(&self, q: Vec3) -> bool {
        self.on_screen(q, -6.0) && !self.s.geo.bvh.blocked(self.p.eye(), q)
    }
    fn dist(&self, q: Vec3) -> f32 {
        let d = q - self.p.pos;
        if self.s.name == "twist" { d.length() } else { vec2(d.x, d.z).length() }
    }
}
/// Yaw (about Y) that turns an object's +Z front towards `d`.
fn yaw_to(d: Vec3) -> f32 {
    d.x.atan2(d.z)
}
fn wrap(a: f32) -> f32 {
    (a + PI).rem_euclid(TAU) - PI
}
fn turned(base: Affine3A, pos: Vec3, by: f32) -> Affine3A {
    let mut m = Affine3A::from_rotation_y(by) * Affine3A::from_mat3(base.matrix3.into());
    m.translation = pos.into();
    m
}

/// The corridor's side door, shut or open: the way out ends in front of it.
const CELL: [(Vec3, Vec3); 1] = [(vec3(-1.7, 0.0, -17.5), vec3(-1.4, 2.2, -16.4))];

impl Stage {
    pub fn new(at: usize, s: &Scene, calm: bool) -> Stage {
        let twist = s.name == "twist";
        let mid = (s.geo.lo + s.geo.hi) * 0.5;
        let (a, b) = (s.geo.lo, s.geo.hi);
        let floor_y = s.geo.floor.unwrap_or(0.0);
        let first = |names: &[&str]| names.iter().find_map(|n| s.set.find_mark(n));
        // by default come in at the +Z end, looking along -Z
        let spawn = first(&[CHAIN[at].0, "spawn", "start"]).unwrap_or((vec3(mid.x, floor_y, b.z - 0.7), 0.0));
        // the cell behind the corridor's side door is not to be reached
        let ph = Phys::new(s, if s.name == "corridor" { &CELL } else { &[] });
        let mut start = spawn.0;
        if !twist {
            start = ph.push(start, Vec3::Y);
            if let Some(h) = ph.floor(start, Vec3::Y) {
                start.y = h.p.y;
            }
        }
        let reach = (!twist).then(|| Reach::new(&ph, start));
        let exit = first(&["exit", "end"]).map(|e| e.0).unwrap_or_else(|| match &reach {
            Some(r) => r.farthest(),
            None => vec3(mid.x, start.y, a.z + 0.8),
        });
        let d = exit - start;
        let len = vec3(d.x, if twist { d.y } else { 0.0 }, d.z).length().max(1.0);
        let mut lamps: Vec<_> = s.set.lights.iter().filter_map(|l| {
            let n = l.name.strip_prefix("lamp_")?.parse::<u32>().ok()?;
            Some((n, l.name.clone(), l.pos, l.color))
        }).collect();
        lamps.sort_by_key(|l| l.0);
        let mut sitters: Vec<_> = s.set.objects.iter().filter(|o| o.name.starts_with("sitter")).map(|o| Sitter { name: o.name.clone(), base: o.xf, pos: o.xf.translation.into(), yaw: 0.0 }).collect();
        sitters.sort_by(|a, b| a.name.cmp(&b.name));
        let mut st = Stage {
            at,
            t: 0.0,
            pt: 0.0,
            phase: PHASES[at][0],
            seen: vec![PHASES[at][0]],
            out: Out::default(),
            spawn: (start, spawn.1),
            exit,
            axis: d / d.length().max(1e-3),
            len,
            card: None,
            lamps: lamps.into_iter().map(|l| (l.1, l.2, l.3)).collect(),
            sitters,
            focus: exit,
            spin: 0.0,
            look: 0.0,
            kill: -7.0,
            figure: None,
            dead: 0,
            rng: Rng::new(at as u32 * 77 + 5),
            ended: None,
            calm,
        };
        st.card = CARDS.iter().position(|c| c.0 == CHAIN[at].0).map(|i| (i, st.place_card(s, &ph, reach.as_ref())));
        st
    }
    /// A mark called card…, else a table top or a piece of floor off the direct way.
    fn place_card(&mut self, s: &Scene, ph: &Phys, reach: Option<&Reach>) -> Vec3 {
        if let Some(m) = s.set.marks.iter().find(|m| m.0.starts_with("card")) {
            return m.1;
        }
        let drop = |p: Vec3| s.geo.bvh.hit(p, Vec3::NEG_Y, 3.0).filter(|h| h.n.y > 0.97);
        let along = |k: f32| self.spawn.0.lerp(self.exit, k);
        let Some(r) = reach else {
            // beside the way, on whatever is the floor there
            let p = along(0.55);
            let up = up_at(s, p.z);
            let p = vec3(p.x, 1.6, p.z) + up.cross(self.axis) * 0.7;
            return s.geo.bvh.hit(p, -up, 4.0).map_or(p, |h| h.p + h.n * 0.004);
        };
        let cells: Vec<Vec3> = r.cells().filter(|c| c.distance(self.spawn.0) > 2.5 && c.distance(self.exit) > 1.5).collect();
        let mut best = (f32::MIN, along(0.6));
        for _ in 0..if cells.is_empty() { 0 } else { 160 } {
            let c = cells[self.rng.below(cells.len())];
            let a = self.rng.range(0.0, TAU);
            let q = c + vec3(a.cos(), 0.0, a.sin()) * self.rng.range(0.1, 0.75);
            let Some(h) = drop(q + Vec3::Y * 1.35) else { continue };
            let up = h.p.y - c.y;
            if !(-0.1..1.15).contains(&up) || s.geo.bvh.blocked(c + Vec3::Y * 1.5, h.p + Vec3::Y * 0.05) {
                continue;
            }
            // flat all round, so it does not hang over an edge
            if (0..4).any(|k| { let (x, z) = [(0.09, 0.0), (-0.09, 0.0), (0.0, 0.06), (0.0, -0.06)][k]; drop(h.p + vec3(x, 0.3, z)).is_none_or(|g| (g.p.y - h.p.y).abs() > 0.012) }) {
                continue;
            }
            let k = (c - self.spawn.0).dot(self.axis) / self.len;
            let corner = !ph.free(c + vec3(a.cos(), 0.0, a.sin()) * 0.7) as u32 as f32;
            let score = (up > 0.35) as u32 as f32 * 1.4 + corner - (k - 0.55).abs() + self.rng.f() * 0.3;
            if score > best.0 {
                best = (score, h.p + Vec3::Y * 0.003);
            }
        }
        best.1
    }

    fn go(&mut self, phase: &'static str) {
        self.phase = phase;
        self.pt = 0.0;
        self.look = 0.0;
        self.seen.push(phase);
    }
    fn level(&mut self, n: &str, v: f32) {
        self.out.levels.insert(n.into(), v);
    }
    fn all_lamps(&mut self, v: f32) {
        for l in &self.lamps {
            self.out.levels.insert(l.0.clone(), v);
        }
    }
    fn show(&mut self, n: &str, v: u8) {
        self.out.shows.insert(n.into(), v);
    }
    /// Swing a door leaf on its hinge by `a` radians towards direction `to`, from where the set hung it.
    fn swing(&mut self, cx: &Cx, n: &str, a: f32, to: Vec3) {
        let Some(i) = cx.s.geo.items.iter().find(|i| i.name == n) else { return };
        let mid = cx.s.geo.meshes[i.mesh].mid * vec3(1.0, 0.0, 1.0);
        let tip = |s: f32| i.xf.transform_vector3(Quat::from_rotation_y(s) * mid).dot(to);
        let s = if tip(0.4) > tip(-0.4) { a } else { -a };
        self.out.moves.insert(n.into(), i.xf * Affine3A::from_rotation_y(s));
    }
    /// A person-shaped thing standing on the floor at `p`, facing `to`.
    fn stand(&mut self, cx: &Cx, n: &str, p: Vec3, to: Vec3, v: u8) {
        let y = cx.s.geo.bvh.hit(p + Vec3::Y * 1.2, Vec3::NEG_Y, 4.0).map_or(p.y, |h| h.p.y);
        self.out.moves.insert(n.into(), world::geom::at_yaw(p.x, y, p.z, yaw_to(to - p)));
        self.show(n, v);
    }
    /// A failing light, 0..1. Fewer and softer changes when flashing is reduced.
    fn flicker(&self, seed: u32) -> f32 {
        if self.calm {
            return 0.55 + 0.25 * wobble(self.t * 1.5, seed);
        }
        let n = wobble(self.t * 17.0, seed) + 0.6 * wobble(self.t * 41.0, seed + 1);
        smoothstep(-0.25, 0.1, n)
    }
    fn gate(&mut self, p: Vec3) {
        let side = vec3(self.axis.z.abs(), 0.0, self.axis.x.abs()) * 1.3 + vec3(0.15, 0.0, 0.15);
        self.out.gates.push((p - side, p + side + Vec3::Y * 2.2));
    }
    fn near_exit(&self, cx: &Cx, r: f32) -> bool {
        cx.dist(self.exit) < r || (cx.p.pos - self.spawn.0).dot(self.axis) > self.len - r * 0.5 && cx.dist(self.exit) < r * 2.0
    }

    pub fn update(&mut self, cx: &mut Cx) {
        let dt = cx.dt;
        self.t += dt;
        self.pt += dt;
        let ripple = std::mem::take(&mut self.out.ripple).into_iter().map(|r| (r.0, r.1 + dt, r.2)).filter(|r| r.1 < 9.0).collect();
        self.out = Out { ripple, fade: smoothstep(0.0, 1.2, self.t), torch: 1.0, fov: 66.0, crt: (14.0, 0.05), goal: self.exit, ..Out::default() };
        cx.p.pace = 1.0;
        cx.p.shake = 0.0;
        match CHAIN[self.at].0 {
            "exterior" => self.exterior(cx),
            "lobby" => self.lobby(cx),
            "corridor" => self.corridor(cx),
            "ward" => self.ward(cx),
            "hydro" => self.hydro(cx),
            "twist" => self.twist(cx),
            "dayroom" => self.dayroom(cx),
            "chase" => self.chase(cx),
            _ => self.clean(cx),
        }
        if let Some((_, p)) = self.card {
            let rot = Quat::from_rotation_arc(Vec3::Y, up_at(cx.s, p.z)) * Quat::from_rotation_y(self.at as f32 * 1.3 + 0.4);
            self.out.moves.insert("card".into(), Affine3A::from_rotation_translation(rot, p));
            self.show("card", vis::ALL);
        }
    }
    /// Nearest point on the line from entrance to exit, at chest height.
    fn axis_point(&self, p: Vec3) -> Vec3 {
        let o = self.spawn.0 + Vec3::Y * 1.3;
        o + self.axis * (p - o).dot(self.axis)
    }

    fn exterior(&mut self, cx: &mut Cx) {
        cx.snd.keep(Sfx::RainOutside, 0.8, None, 1.5);
        cx.snd.keep(Sfx::Wind, 0.5, None, 2.0);
        if (self.t % 27.0) < cx.dt {
            cx.snd.play(Sfx::Thunder, 0.5);
        }
        let win = cx.light("window_lit").map(|l| l.pos);
        self.level("window_lit", 0.0);
        self.show("figure", vis::HIDDEN);
        let door = cx.mid("door_front_l").zip(cx.mid("door_front_r")).map_or(self.exit, |(a, b)| (a + b) * 0.5);
        let door = vec3(door.x, self.exit.y, door.z);
        let d = cx.dist(door);
        match self.phase {
            "walk" => {
                self.out.gaze = win.filter(|_| self.t > 3.0);
                let lit = win.is_none_or(|w| cx.on_screen(w, -12.0));
                if self.t > 5.0 && (lit && d < self.len * 0.75 || d < 7.0) || self.t > 40.0 {
                    cx.snd.keep(Sfx::Drone, 0.7, None, 0.3);
                    if let Some(w) = win {
                        cx.snd.play_at(Sfx::LampOn, 2.0, w);
                    }
                    self.go("window");
                }
            }
            "window" => {
                self.level("window_lit", if self.pt < 1.35 { 0.9 + 0.1 * self.flicker(4) } else { 0.0 });
                self.show("figure", vis::ALL);
                self.out.gaze = win;
                self.out.goal = cx.p.pos;
                if self.pt > 1.5 {
                    self.go("after");
                }
            }
            "after" => {
                cx.snd.keep(Sfx::Drone, 0.0, None, 3.0);
                if self.pt > 2.5 && d < 6.5 {
                    cx.snd.play_at(Sfx::DoorCreak, 1.6, door + Vec3::Y * 1.5);
                    self.go("doors");
                }
            }
            _ => {
                let a = smoothstep(0.0, 3.6, if self.phase == "doors" { self.pt } else { 9.0 }) * 1.25;
                self.swing(cx, "door_front_l", a, self.axis);
                self.swing(cx, "door_front_r", a * 0.7, self.axis);
                if self.phase == "doors" && self.pt > 2.2 {
                    self.go("open");
                }
            }
        }
        // the grounds end somewhere
        for x in [-1.0, 1.0] {
            let (a, b) = (vec3(21.5 * x, 0.0, -0.4), vec3(24.0 * x, 4.0, 27.0));
            self.out.gates.push((a.min(b), a.max(b)));
        }
        if self.phase != "open" {
            self.gate(door);
        } else if d < 1.4 || self.near_exit(cx, 1.3) {
            self.ended = Some(End::Next);
        }
    }

    fn lobby(&mut self, cx: &mut Cx) {
        cx.snd.keep(Sfx::RainInside, 0.5, None, 1.0);
        cx.snd.keep(Sfx::RoomTone, 0.7, None, 2.0);
        let chair = cx.obj("wheelchair").map(|o| (o.xf, Vec3::from(o.xf.translation)));
        let c = chair.map_or(self.exit, |c| c.1);
        // no way back out into the rain
        self.out.gates.push((vec3(-1.1, 0.0, -0.1), vec3(1.1, 2.4, 0.35)));
        // the way in stands open until it does not
        let a = 1.3 * if self.phase == "open" { smoothstep(0.14, 0.0, self.pt) } else { 1.0 };
        self.swing(cx, "door_front_l", a, self.axis);
        self.swing(cx, "door_front_r", a * 0.7, self.axis);
        if let Some((x, p)) = chair {
            // it only moves while nobody is watching
            let front = x.transform_vector3(Vec3::Z);
            let want = wrap(yaw_to(cx.p.pos - p) - yaw_to(front) - self.spin);
            let hidden = !cx.on_screen(p + Vec3::Y * 0.5, 4.0);
            let blind = self.out.torch < 0.2;
            if self.phase != "enter" && (hidden || blind) && want.abs() > 0.02 {
                let step = (cx.dt * if blind { 5.0 } else { 1.1 }).min(want.abs());
                if self.look <= 0.0 && want.abs() > 0.5 {
                    cx.snd.play_at(Sfx::WheelSqueak, 1.5, p);
                    self.look = 2.4;
                }
                self.spin += want.signum() * step;
            }
            self.look = (self.look - cx.dt).max(0.0);
            self.out.moves.insert("wheelchair".into(), turned(x, p, self.spin));
            self.out.gates.push((p - vec3(0.35, 0.0, 0.35), p + vec3(0.35, 1.1, 0.35)));
            match self.phase {
                "enter" if (cx.sees(p + Vec3::Y * 0.6) && cx.dist(p) < 9.0 && self.t > 2.0) || self.t > 25.0 => self.go("turning"),
                "turning" => {
                    // look elsewhere, please; if they will not, the torch looks away for them
                    self.out.gaze = Some(cx.p.pos * 2.0 - p + Vec3::Y * 1.4);
                    if self.pt > 11.0 && self.pt < 12.2 {
                        self.out.torch = if self.pt < 11.3 { self.flicker(9) } else { 0.0 };
                        self.spin += want * (cx.dt * 6.0).min(1.0);
                    }
                    if want.abs() < 0.12 {
                        self.go("facing");
                    }
                }
                "facing" => {
                    self.out.gaze = Some(p + Vec3::Y * 0.6);
                    if self.pt > 0.6 && cx.sees(p + Vec3::Y * 0.6) {
                        self.look += cx.dt * 2.0;
                    }
                    if self.look > 0.5 && cx.on_screen(p, -20.0) || self.pt > 14.0 {
                        cx.snd.play(Sfx::Stinger, 0.5);
                        cx.snd.play_at(Sfx::DoorSlam, 3.0, cx.mid("door_front_l").unwrap_or(self.spawn.0 + Vec3::Y));
                        self.go("open");
                    }
                }
                _ => (),
            }
        } else if self.phase != "open" && self.pt > 2.5 {
            let i = PHASES[self.at].iter().position(|p| *p == self.phase).unwrap();
            self.go(PHASES[self.at][i + 1]);
        }
        if self.phase == "enter" {
            self.out.gaze = Some(c + Vec3::Y * 0.6);
            self.out.goal = c.lerp(self.spawn.0, 0.4);
        } else if self.phase == "open" {
            cx.p.shake = smoothstep(0.8, 0.0, self.pt);
            if self.near_exit(cx, 1.2) {
                self.ended = Some(End::Next);
            }
        } else {
            self.out.goal = cx.p.pos;
            if self.near_exit(cx, 1.6) {
                self.out.hint = "Something is rolling behind you.";
            }
        }
    }

    /// Progress along the way from entrance to exit, 0..1.
    fn progress(&self, cx: &Cx) -> f32 {
        (cx.p.pos - self.spawn.0).dot(self.axis) / self.len
    }
    /// The lamp nearest to a distance ahead of the player.
    fn lamp_ahead(&self, cx: &Cx, dist: f32) -> Option<(String, Vec3)> {
        self.lamps.iter().map(|l| ((l.1 - cx.p.pos).dot(self.axis), l)).filter(|l| l.0 > 1.8).min_by(|a, b| (a.0 - dist).abs().total_cmp(&(b.0 - dist).abs())).map(|l| (l.1.0.clone(), l.1.1))
    }
    fn corridor(&mut self, cx: &mut Cx) {
        cx.snd.keep(Sfx::CorridorTone, 0.8, None, 2.0);
        cx.snd.keep(Sfx::WaterDrips, 0.4, None, 2.0);
        self.show("figure", vis::HIDDEN);
        self.out.gates.extend(CELL);
        self.out.gates.push((vec3(-1.1, 0.0, -44.2), vec3(1.1, 2.4, -43.95)));
        let k = self.progress(cx);
        let ajar = cx.mid("door_ajar").map(|m| vec3(m.x, self.spawn.0.y, m.z));
        // once the figure is out, the lamps belong to it
        if !matches!(self.phase, "walk" | "open") {
            self.all_lamps(0.0);
        }
        let run_far = (self.len * (0.8 - k)).clamp(5.0, 16.0);
        match self.phase {
            "walk" if k > 0.2 || self.t > 30.0 => {
                cx.snd.play(Sfx::TorchFlicker, 1.0);
                self.go("flicker");
            }
            "flicker" => {
                self.out.torch = self.flicker(21);
                self.out.goal = cx.p.pos;
                self.out.gaze = Some(self.exit + Vec3::Y * 1.5);
                if self.pt > 1.6 {
                    let l = self.lamp_ahead(cx, run_far);
                    let at = l.as_ref().map_or(cx.p.pos + self.axis * run_far.min(9.0), |l| l.1);
                    self.figure = Some(vec3(at.x, cx.p.pos.y, at.z) + self.axis * 0.35);
                    self.focus = at;
                    cx.snd.play_at(Sfx::LampOn, 2.0, at);
                    cx.snd.keep(Sfx::DroneHigh, 0.8, None, 0.5);
                    self.go("first");
                }
            }
            "first" | "near" => {
                let near = self.phase == "near";
                let f = self.figure.unwrap();
                self.out.torch = 0.0;
                self.stand(cx, "shade", f, cx.p.pos, vis::ALL);
                self.lit(cx, if near { 1.0 } else { 0.85 + 0.15 * self.flicker(3) });
                self.out.goal = cx.p.pos;
                self.out.gaze = Some(f + Vec3::Y * 1.6);
                if cx.on_screen(f + Vec3::Y * 1.5, -14.0) {
                    self.look += cx.dt;
                }
                let hold = if near { 0.5 } else { 1.5 };
                cx.p.pace = if near { 0.0 } else { 0.5 };
                if self.look > hold || self.pt > 5.0 {
                    cx.snd.play_at(Sfx::LampOff, 2.0, self.focus);
                    if near {
                        cx.snd.play(Sfx::Stinger, 0.9);
                        cx.snd.play(Sfx::SubDrop, 0.8);
                    }
                    cx.snd.keep(Sfx::DroneHigh, 0.0, None, 0.2);
                    self.go(if near { "black" } else { "dark" });
                }
            }
            "dark" | "black" => {
                self.out.torch = 0.0;
                cx.snd.keep(Sfx::Breath, 0.8, None, 0.3);
                self.out.goal = cx.p.pos;
                cx.p.pace = 0.4;
                if self.pt > 1.7 {
                    cx.snd.play(Sfx::TorchClick, 0.8);
                    self.go(if self.phase == "dark" { "empty" } else { "clear" });
                }
            }
            "empty" => {
                self.out.torch = if self.pt < 0.4 { self.flicker(5) } else { 1.0 };
                if (k > 0.5 && self.pt > 3.5) || self.pt > 24.0 {
                    let l = self.lamp_ahead(cx, 4.0).filter(|l| cx.dist(l.1) < 7.5);
                    let at = l.map_or(cx.p.pos + self.axis * 4.0 + Vec3::Y * 2.5, |l| l.1);
                    self.figure = Some(vec3(at.x, cx.p.pos.y, at.z) + self.axis * 0.2);
                    self.focus = at;
                    cx.snd.play_at(Sfx::LampOn, 2.0, at);
                    self.go("near");
                }
            }
            "clear" => {
                cx.snd.keep(Sfx::Breath, 0.0, None, 4.0);
                if self.pt > 2.5 && ajar.is_none_or(|a| cx.dist(a) < 6.0 || self.pt > 15.0) {
                    if let Some(a) = ajar {
                        cx.snd.play_at(Sfx::DoorCreak, 1.6, a + Vec3::Y);
                    }
                    self.go("open");
                }
            }
            _ => (),
        }
        if let Some(a) = ajar {
            if matches!(self.phase, "clear" | "open") {
                self.out.goal = a;
            }
            let o = if self.phase == "open" { smoothstep(0.0, 3.5, self.pt) * 1.1 } else { 0.0 };
            // out into the corridor, whichever wall it is in
            let across = self.axis_point(a) - a;
            self.swing(cx, "door_ajar", o, vec3(across.x, 0.0, across.z));
            if self.phase == "open" && self.pt > 1.5 && cx.dist(a) < 1.15 {
                self.ended = Some(End::Next);
            }
        }
        if self.near_exit(cx, 1.2) {
            if self.phase == "open" && ajar.is_none() || self.phase == "open" && self.pt > 20.0 {
                self.ended = Some(End::Next);
            } else {
                self.out.hint = "Chained shut.";
            }
        }
    }
    /// Light the lamp the figure stands under; without one, borrow the torch.
    fn lit(&mut self, cx: &Cx, v: f32) {
        match self.lamps.iter().find(|l| l.1 == self.focus).map(|l| l.0.clone()) {
            Some(n) => self.level(&n, v * 1.3),
            None => self.out.torch = v * 0.7 * (cx.dt > 0.0) as u32 as f32,
        }
    }

    fn ward(&mut self, cx: &mut Cx) {
        cx.snd.keep(Sfx::RainInside, 0.6, None, 2.0);
        cx.snd.keep(Sfx::RoomTone, 0.6, None, 2.0);
        let bed = cx.s.geo.items.iter().find(|i| i.name == "cover_body").map(|i| (i.xf, cx.s.geo.meshes[i.mesh].mid, cx.s.geo.meshes[i.mesh].lo.y));
        let b = bed.map_or(self.spawn.0.lerp(self.exit, 0.5), |b| b.0.transform_point3(b.1));
        let b = vec3(b.x, self.spawn.0.y, b.z);
        // the other ward is not there until something creaks
        self.show("ceiling_ward", if matches!(self.phase, "walk" | "breath") { vis::HIDDEN } else { vis::ALL });
        let gone = matches!(self.phase, "flat" | "open");
        self.show("cover_body", if gone { vis::HIDDEN } else { vis::ALL });
        self.show("cover_flat", if gone { vis::ALL } else { vis::HIDDEN });
        let near = cx.dist(b);
        if let Some((x, mid, low)) = bed {
            // it breathes, until you are close enough to hear that it has stopped
            let k = if self.phase == "walk" { 1.0 } else { smoothstep(1.2, 0.0, self.pt + (self.phase != "breath") as u32 as f32 * 9.0) };
            let s = 1.0 + 0.045 * k * (0.5 - 0.5 * (self.t * 1.55).cos());
            let foot = vec3(mid.x, low, mid.z);
            self.out.moves.insert("cover_body".into(), x * Affine3A::from_translation(foot) * Affine3A::from_scale(vec3(1.0, s, 1.0 + (s - 1.0) * 0.2)) * Affine3A::from_translation(-foot));
        }
        let up = cx.p.pos + self.axis * 0.8 + Vec3::Y * 4.0;
        match self.phase {
            "walk" => {
                cx.snd.keep(Sfx::Breath, 0.9, Some(b + Vec3::Y * 0.7), 1.0);
                self.out.goal = b;
                self.out.gaze = (near < 5.0).then_some(b + Vec3::Y * 0.7);
                if near < 2.6 || self.t > 45.0 {
                    self.go("breath");
                }
            }
            "breath" => {
                cx.snd.keep(Sfx::Breath, 0.0, None, 0.15);
                self.out.goal = cx.p.pos;
                self.out.gaze = Some(b + Vec3::Y * 0.7);
                if self.pt > 2.6 {
                    cx.snd.play_at(Sfx::BedCreak, 1.6, cx.p.pos + Vec3::Y * 3.5 - self.axis);
                    cx.snd.play_at(Sfx::SheetRustle, 1.2, cx.p.pos + Vec3::Y * 3.5);
                    self.go("ceiling");
                }
            }
            "ceiling" => {
                self.out.goal = cx.p.pos;
                self.out.gaze = Some(up);
                if (self.pt % 3.2) < cx.dt && self.pt > 1.0 {
                    cx.snd.play_at(Sfx::BedCreak, 1.6, cx.p.pos + Vec3::Y * 3.5 + self.axis * wobble(self.t, 3) * 3.0);
                }
                if cx.p.fwd().y > 0.55 {
                    if self.look == 0.0 {
                        cx.snd.keep(Sfx::Whispers, 0.8, None, 1.5);
                        cx.snd.play(Sfx::ReverseSwell, 0.6);
                    }
                    self.look += cx.dt;
                }
                if self.look > 2.4 || self.pt > 14.0 {
                    self.go("away");
                }
            }
            "away" => {
                self.out.gaze = Some(up);
                self.out.goal = cx.p.pos;
                if !cx.on_screen(b + Vec3::Y * 0.6, 6.0) || self.pt > 12.0 {
                    if self.pt > 12.0 {
                        self.out.torch = 0.0;
                    }
                    cx.snd.keep(Sfx::Whispers, 0.0, None, 0.6);
                    self.go("flat");
                }
            }
            "flat" => {
                self.out.goal = cx.p.pos;
                self.out.gaze = Some(b + Vec3::Y * 0.6);
                if self.pt > 0.8 && (cx.sees(b + Vec3::Y * 0.9) && cx.on_screen(b, -18.0) || self.pt > 15.0) {
                    cx.snd.play(Sfx::SubDrop, 0.9);
                    cx.snd.play_at(Sfx::SheetRustle, 1.4, b);
                    self.go("open");
                }
            }
            _ => (),
        }
        if self.near_exit(cx, 1.2) {
            if self.phase == "open" || self.t > 90.0 {
                self.ended = Some(End::Next);
            } else {
                self.out.hint = "Something behind you is still breathing.";
            }
        }
    }

    fn hydro(&mut self, cx: &mut Cx) {
        cx.snd.keep(Sfx::WaterDrips, 0.9, None, 2.0);
        cx.snd.keep(Sfx::RoomTone, 0.7, None, 2.0);
        let pool = cx.mid("tub_water").or_else(|| {
            let c = self.spawn.0.lerp(self.exit, 0.5);
            cx.s.geo.water.iter().map(|w| (w.lo + w.hi) * 0.5).min_by(|a, b| a.distance(c).total_cmp(&b.distance(c)))
        });
        let w = pool.unwrap_or(self.spawn.0.lerp(self.exit, 0.5));
        let near = cx.dist(w);
        let deep = matches!(self.phase, "reflect");
        let ghosts: Vec<(String, bool)> = cx.s.set.objects.iter().filter(|o| o.dynamic && (o.vis == vis::MIRROR_ONLY || o.name.starts_with("mirror_"))).map(|o| (o.name.clone(), o.name.starts_with("mirror_") && o.vis == vis::HIDDEN)).collect();
        for (i, (n, ours)) in ghosts.iter().enumerate() {
            if *ours && deep {
                // our own visitors stand round the edge
                let a = (i as f32 + 0.5) / ghosts.len() as f32 * TAU;
                self.stand(cx, n, w + vec3(a.cos() * 1.5, 0.0, a.sin() * 1.9), w, vis::MIRROR_ONLY);
            } else {
                self.show(n, if deep { vis::MIRROR_ONLY } else { vis::HIDDEN });
            }
        }
        for l in cx.s.set.lights.iter().filter(|l| l.name.starts_with("mirror_")) {
            self.out.mirror.insert(l.name.clone(), 0.0);
        }
        self.out.gaze = Some(w);
        match self.phase {
            "walk" => {
                self.out.goal = w;
                self.out.gaze = (near < 3.0).then_some(w);
                if near < 2.6 && cx.on_screen(w, -5.0) || self.t > 60.0 {
                    cx.snd.play_at(Sfx::WaterDrop, 1.5, w);
                    self.go("ripple");
                }
            }
            "ripple" => {
                self.out.goal = w;
                if self.out.ripple.is_empty() {
                    cx.snd.play_at(Sfx::WaterRipple, 1.4, w);
                    self.out.ripple.push((w + vec3(0.1, 0.0, 0.25), 0.0, 1.0));
                }
                if self.pt > 3.0 && near < 1.9 || self.pt > 14.0 {
                    cx.snd.keep(Sfx::Whispers, 0.35, Some(w), 3.0);
                    cx.snd.keep(Sfx::DroneHigh, 0.5, None, 3.0);
                    self.go("reflect");
                }
            }
            "reflect" => {
                if near > 1.9 {
                    self.out.goal = w;
                } else {
                    self.out.goal = cx.p.pos;
                }
                if cx.on_screen(w, -8.0) {
                    self.look += cx.dt;
                }
                // in the water the lamps are on
                let v = smoothstep(0.3, 3.0, self.look);
                let own = cx.s.set.lights.iter().any(|l| l.name.starts_with("mirror_"));
                for l in &cx.s.set.lights {
                    if !matches!(l.kind, LightKind::Sun { .. }) && (!own || l.name.starts_with("mirror_")) {
                        self.out.mirror.insert(l.name.clone(), v * l.level.max(1.0));
                    }
                }
                self.out.torch = 1.0 - 0.9 * v;
                if self.look > 6.5 || self.pt > 25.0 {
                    cx.snd.play(Sfx::TorchFlicker, 1.0);
                    cx.snd.play_at(Sfx::WaterRipple, 2.0, w);
                    cx.snd.keep(Sfx::DroneHigh, 0.0, None, 0.1);
                    self.out.ripple.push((w, 0.0, 1.6));
                    self.go("dead");
                }
            }
            "dead" => {
                self.out.torch = if self.pt < 0.5 { self.flicker(31) * 0.5 } else { 0.0 };
                let names: Vec<String> = cx.s.set.lights.iter().map(|l| l.name.clone()).collect();
                names.iter().for_each(|n| self.level(n, 0.0));
                cx.snd.keep(Sfx::Whispers, 1.0, None, 0.5);
                self.out.goal = cx.p.pos;
                if self.pt > 3.0 {
                    cx.snd.keep(Sfx::Whispers, 0.0, None, 0.1);
                    cx.snd.play(Sfx::TorchClick, 0.8);
                    if let Some(d) = cx.mid("door_out") {
                        cx.snd.play_at(Sfx::DoorCreak, 2.0, d);
                    }
                    self.go("open");
                }
            }
            _ => {
                self.out.torch = if self.pt < 0.5 { self.flicker(33) } else { 0.85 };
                self.out.gaze = cx.mid("door_out");
                let a = smoothstep(0.2, 3.6, self.pt) * 1.1;
                self.swing(cx, "door_out", a, -self.axis);
                if let Some(x) = self.out.moves.get("door_out").copied() {
                    self.out.moves.insert("door_out_glass".into(), x);
                }
            }
        }
        if self.near_exit(cx, 1.2) {
            if self.phase == "open" || self.t > 90.0 {
                self.ended = Some(End::Next);
            } else {
                self.out.hint = "Locked. The water moves behind you.";
            }
        }
    }

    fn twist(&mut self, cx: &mut Cx) {
        cx.snd.keep(Sfx::CorridorTone, 0.6, None, 1.0);
        cx.snd.keep(Sfx::Drone, 0.8, None, 3.0);
        let k = self.progress(cx);
        // loose things turn slowly in the air
        for (i, o) in cx.s.set.objects.iter().enumerate().filter(|o| o.1.dynamic && o.1.name.starts_with("float")) {
            let s = i as f32 * 1.7;
            let q = Quat::from_euler(EulerRot::XYZ, (self.t * 0.21 + s).sin() * 0.25, self.t * 0.09 * (s.sin()), (self.t * 0.17 + s).cos() * 0.2);
            let c = Vec3::from(o.xf.translation) + vec3(0.0, (self.t * 0.4 + s).sin() * 0.05, 0.0);
            self.out.moves.insert(o.name.clone(), Affine3A::from_rotation_translation(q, c) * Affine3A::from_mat3(o.xf.matrix3.into()));
        }
        if (self.t % 11.0) < cx.dt {
            cx.snd.play_at(Sfx::MetalGroan, 1.5, cx.p.pos + self.axis * 5.0);
        }
        let mut pull = 0.0;
        match self.phase {
            "walk" if k > 0.5 || self.t > 40.0 => {
                cx.snd.play(Sfx::ReverseSwell, 0.8);
                self.go("recede");
            }
            "recede" => {
                // the way ahead stretches as you walk into it
                self.look += cx.dt * (cx.p.speed() * 0.5).min(1.0);
                pull = smoothstep(0.0, 1.0, self.pt / 2.0) * smoothstep(7.0, 5.0, self.look);
                self.kill = k;
                cx.p.pace = 1.0 - 0.72 * pull;
                if self.look > 7.0 || self.pt > 16.0 {
                    self.go("reach");
                }
            }
            _ => (),
        }
        self.out.fov = 66.0 + 26.0 * pull;
        self.out.glitch = 0.06 * pull;
        self.level("end_light", smoothstep(0.12, 0.4, k));
        for n in ["end_door", "door_exit_l", "door_exit_r"] {
            if let Some(o) = cx.obj(n) {
                self.out.moves.insert(n.into(), Affine3A::from_translation(self.axis * 7.0 * pull) * o.xf);
            }
        }
        if self.near_exit(cx, 1.7) {
            if self.phase == "walk" {
                self.go("recede");
            }
            if self.phase == "recede" && self.pt > 6.0 {
                self.go("reach");
            }
            if self.phase == "reach" {
                self.ended = Some(End::Next);
            }
        }
    }

    fn dayroom(&mut self, cx: &mut Cx) {
        cx.snd.keep(Sfx::RoomTone, 0.6, None, 1.0);
        let tv = cx.obj("tv_screen").map(|o| o.xf.transform_point3(Vec3::ZERO)).or(cx.light("tv").map(|l| l.pos)).unwrap_or(self.exit + Vec3::Y);
        let on = !matches!(self.phase, "dead" | "closer" | "dark");
        cx.snd.keep(Sfx::TvStatic, if on { 0.9 } else { 0.0 }, Some(tv), 0.05);
        let tl = if on { 0.85 + 0.25 * wobble(self.t * 9.0, 60) * if self.calm { 0.3 } else { 1.0 } } else { 0.0 };
        self.level("tv", tl);
        // the set films us from behind: from the corner of the room if there is a place for a camera
        let head = cx.p.pos + Vec3::Y * 1.75;
        let (cam, back) = match cx.s.set.find_mark("monitor") {
            Some((c, _)) => (Camera::look(c, head.lerp(tv, 0.25) - Vec3::Y * 0.6, 58.0), vec3(c.x - head.x, 0.0, c.z - head.z).normalize_or(self.axis * -1.0)),
            None => {
                let back = -cx.p.ahead();
                let room = cx.s.geo.bvh.hit(head, back, 3.4).map_or(3.2, |h| h.t - 0.2).max(0.4);
                (Camera::look(head + back * room + Vec3::Y * 0.45, head - back * 1.5 - Vec3::Y * 0.35, 56.0), back)
            }
        };
        let room = (vec2(cam.pos.x - head.x, cam.pos.z - head.z).length() * 0.8).min(5.0);
        // the explorer's mesh looks along -Z, as a camera does
        let me = world::geom::at_yaw(cx.p.pos.x, cx.p.pos.y, cx.p.pos.z, yaw_to(-cx.p.ahead()));
        self.out.tape.push(("explorer".into(), me, vis::ALL));
        self.out.monitor = on.then_some(cam);
        self.out.crt = (22.0, 0.06);
        let near = cx.dist(tv);
        let on_tv = cx.on_screen(tv, -14.0);
        self.out.gaze = Some(tv);
        self.out.goal = cx.p.pos;
        let shade = |s: &mut Self, cx: &Cx, d: f32| {
            let p = cx.p.pos + back * d;
            s.out.tape.push(("shade".into(), world::geom::at_yaw(p.x, cx.p.pos.y, p.z, yaw_to(-back)), vis::ALL));
        };
        match self.phase {
            "enter" => {
                self.out.crt.1 = 0.35 + 0.3 * self.flicker(8);
                self.out.goal = tv;
                if near < 4.2 && on_tv || self.t > 40.0 {
                    self.go("watch");
                }
            }
            "watch" => {
                self.out.crt.1 = 0.25 * smoothstep(1.5, 0.0, self.pt) + 0.05;
                if on_tv {
                    self.look += cx.dt;
                }
                if self.look > 2.2 {
                    // first only a darker patch at the edge of the picture
                    shade(self, cx, room - smoothstep(2.2, 5.0, self.look) * (room - 0.95));
                    cx.snd.keep(Sfx::DroneHigh, 0.6, None, 2.0);
                }
                if self.look > 5.0 || self.pt > 16.0 {
                    cx.snd.play_at(Sfx::Gasp, 1.2, head + back * 0.6);
                    self.go("behind");
                }
            }
            "behind" => {
                shade(self, cx, 0.85);
                cx.p.pace = 0.5;
                self.out.gaze = Some(cx.p.pos * 2.0 - vec3(tv.x, cx.p.pos.y, tv.z) + Vec3::Y * 1.5);
                if !cx.on_screen(tv, 12.0) || self.pt > 9.0 {
                    cx.snd.keep(Sfx::DroneHigh, 0.0, None, 0.1);
                    cx.snd.play_at(Sfx::SheetRustle, 1.6, tv);
                    self.go("turned");
                }
            }
            "turned" => {
                if self.pt > 1.4 && on_tv {
                    self.look += cx.dt;
                }
                if self.pt < 1.4 {
                    self.out.gaze = Some(cx.p.pos * 2.0 - tv + Vec3::Y);
                }
                if self.look > 1.8 || self.pt > 14.0 {
                    cx.snd.play_at(Sfx::TvOff, 2.0, tv);
                    self.go("dead");
                } else if self.look > 0.0 && self.look <= cx.dt * 1.5 {
                    cx.snd.play(Sfx::Stinger, 0.8);
                }
            }
            "dead" => {
                self.out.torch = smoothstep(0.6, 0.0, self.pt);
                if self.pt > 1.5 {
                    cx.snd.play(Sfx::TorchClick, 0.8);
                    self.go("closer");
                }
            }
            "closer" => {
                // each time the torch fails they are nearer
                cx.snd.keep(Sfx::HeartBeat, 1.0, None, 1.0);
                let beat = self.pt % 1.9;
                self.out.torch = if beat < 1.25 { smoothstep(0.0, 0.15, beat) * (0.5 + 0.5 * self.flicker(12)) } else { 0.0 };
                if self.pt > 7.0 {
                    cx.snd.play(Sfx::TorchClick, 1.0);
                    cx.snd.keep(Sfx::HeartBeat, 0.0, None, 1.5);
                    self.go("dark");
                }
            }
            _ => {
                self.out.torch = 0.0;
                self.out.fade = smoothstep(1.0, 0.2, self.pt);
                if self.pt > 1.8 {
                    self.ended = Some(End::Next);
                }
            }
        }
        // sitters turn and creep only while unseen
        let stirred = matches!(self.phase, "turned" | "dead" | "closer" | "dark");
        let dark = self.out.torch < 0.15 && !on;
        let me = cx.p.pos;
        for i in 0..self.sitters.len() {
            let s = &self.sitters[i];
            if stirred && (dark || !cx.on_screen(s.pos + Vec3::Y * 0.8, 3.0)) {
                let front = s.base.transform_vector3(Vec3::Z);
                let want = wrap(yaw_to(me - s.pos) - yaw_to(front) - s.yaw);
                let d = vec3(me.x - s.pos.x, 0.0, me.z - s.pos.z);
                let step = if dark && self.phase == "closer" && d.length() > 1.0 { d.normalize() * (d.length() - 0.9).min(1.7 * cx.dt) } else { Vec3::ZERO };
                let s = &mut self.sitters[i];
                s.yaw += want.clamp(-3.5 * cx.dt, 3.5 * cx.dt);
                s.pos += step;
            }
            let s = &self.sitters[i];
            self.out.moves.insert(s.name.clone(), turned(s.base, s.pos, s.yaw));
            self.out.gates.push((s.pos - vec3(0.3, 0.0, 0.3), s.pos + vec3(0.3, 1.2, 0.3)));
        }
    }

    fn chase(&mut self, cx: &mut Cx) {
        self.show("figure", vis::HIDDEN);
        self.show("door_ajar", vis::ALL);
        self.out.gates.extend(CELL);
        cx.snd.keep(Sfx::CorridorTone, 0.8, None, 0.5);
        cx.snd.keep(Sfx::BreathRun, 0.8, None, 1.0);
        self.level("exit_glow", 1.0 + 0.6 * smoothstep(0.4, 1.0, self.progress(cx)));
        self.out.torch = 0.6 + 0.4 * self.flicker(40);
        let at = (cx.p.pos - self.spawn.0).dot(self.axis);
        if self.phase == "wait" {
            if self.pt > 1.4 {
                cx.snd.keep(Sfx::HeartBeat, 1.0, None, 0.5);
                cx.snd.keep(Sfx::Drone, 1.0, None, 1.0);
                self.go("run");
            }
        } else {
            // the dark walks at first, then does not
            self.kill += cx.dt * (2.2 + 1.35 * smoothstep(0.0, 4.0, self.pt));
        }
        if self.pt < 5.0 {
            self.out.hint = "Run.";
        }
        let mut dead = 0;
        for (n, p, _) in self.lamps.clone() {
            let s = (p - self.spawn.0).dot(self.axis);
            let off = s < self.kill;
            dead += off as usize;
            self.level(&n, if off { 0.0 } else if s < self.kill + 3.0 { 0.75 * self.flicker(s as u32) } else { 0.75 });
            if off && dead > self.dead {
                cx.snd.play_at(Sfx::LampBurst, 1.8, p);
            }
        }
        self.dead = self.dead.max(dead);
        let gap = at - self.kill;
        // it stands exactly where the light ends
        let f = self.spawn.0 + self.axis * (self.kill - 0.4);
        if self.phase == "run" && self.kill > -2.0 {
            self.stand(cx, "shade", vec3(f.x, self.spawn.0.y, f.z), cx.p.pos, vis::ALL);
        }
        cx.p.shake = smoothstep(6.0, 0.5, gap) * 0.7;
        self.out.glitch = smoothstep(2.5, 0.3, gap) * 0.25;
        let open = smoothstep(7.0, 2.0, cx.dist(self.exit)) * 1.3;
        self.swing(cx, "door_exit_l", open, self.axis);
        self.swing(cx, "door_exit_r", open, self.axis);
        self.out.white = smoothstep(4.0, 1.0, cx.dist(self.exit)) * 0.6;
        if self.near_exit(cx, 1.3) {
            cx.snd.play(Sfx::ReverseSwell, 0.8);
            self.ended = Some(End::Next);
        } else if gap < 0.35 {
            cx.snd.play(Sfx::Stinger, 1.0);
            cx.snd.play(Sfx::SubDrop, 1.0);
            self.ended = Some(End::Caught);
        }
    }

    fn clean(&mut self, cx: &mut Cx) {
        const ROLL: f32 = 9.0;
        cx.snd.keep(Sfx::CleanHum, 0.7, None, 1.5);
        cx.snd.keep(Sfx::GurneyRoll, if self.phase == "roll" { 0.8 } else { 0.0 }, None, 0.6);
        cx.p.pace = 0.0;
        self.out.torch = 0.0;
        // the player is cargo now
        let s = (self.t * 1.6).min(self.len * 0.9);
        cx.p.pos = self.spawn.0 + self.axis * s + Vec3::Y * (1.02 - EYE + 0.004 * (self.t * 21.0).sin());
        self.out.fov = 74.0;
        self.out.white = smoothstep(1.8, 0.0, self.t);
        self.out.fade = 1.0;
        self.out.hint = "";
        if self.phase == "roll" {
            if self.t > ROLL {
                cx.snd.play(Sfx::SheetPull, 1.0);
                self.go("sheet");
            }
        } else {
            let k = smoothstep(0.0, 1.7, self.pt);
            if let Some(o) = cx.obj("lens_sheet") {
                // over the lens from the feet up
                let mut x = o.xf;
                x.translation = (cx.p.eye() + self.axis * (2.75 * (1.0 - k))).into();
                self.out.moves.insert("lens_sheet".into(), x);
                self.show("lens_sheet", vis::ALL);
            }
            self.out.white = k * 0.86;
            self.out.fade = smoothstep(3.6, 2.2, self.pt);
            if self.pt > 3.8 {
                self.ended = Some(End::Next);
            }
        }
    }
    /// The gurney decides where we look: up, feet first.
    pub fn gurney_view(&self) -> Option<Vec3> {
        (CHAIN[self.at].0 == "clean").then(|| (Vec3::Y * 0.92 + self.axis * 0.42 + Vec3::X * 0.03 * (self.t * 0.8).sin()).normalize())
    }
}
