//! The film: which set, which pose, which light, at every instant. Also the sound cue sheet.
//! The renderer calls `at` for each frame; the game's cinema mode plays the same function in real time.
//! Everything is a pure function of time, so any frame can be rendered on its own.
use crate::noise::{hash, smoothstep, unit, wobble};
use crate::*;
use std::f32::consts::{PI, TAU};

pub const FPS: f32 = 24.0;
pub const LENGTH: f32 = 180.0;

/// Camera-side finishing for a frame.
#[derive(Clone, Debug)]
pub struct Look {
    /// Exposure multiplier on top of the set's base exposure.
    pub exposure: f32,
    /// 1 = picture, 0 = black.
    pub fade: f32,
    /// 0..1 burn to white.
    pub white: f32,
    /// 0..1 signal trouble: line tearing, chroma smear, dropouts.
    pub glitch: f32,
    /// Lines of text with opacity: (text, size as a fraction of height, y as a fraction of height, opacity).
    pub text: Vec<(&'static str, f32, f32, f32)>,
}
impl Default for Look {
    fn default() -> Self {
        Look { exposure: 1.0, fade: 1.0, white: 0.0, glitch: 0.0, text: vec![] }
    }
}

pub struct Shot {
    /// "" means a black frame (text only).
    pub set: &'static str,
    pub frame: Frame,
    /// What the closed-circuit camera sees this frame, shown on the CRT.
    pub monitor: Option<Box<Frame>>,
    /// CRT snow, 0..1.
    pub snow: f32,
    pub look: Look,
    /// Changes at every cut: temporal filters reset when it does.
    pub cut: u32,
}

/// Every sound the film and game can make.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Sfx {
    // loops (use `dur`)
    RainOutside, RainInside, Wind, RoomTone, CorridorTone, WaterDrips, TvStatic, LampBuzz, Drone, DroneHigh, Whispers, HeartBeat, Breath, BreathRun, CleanHum, GurneyRoll, ReverseSwell,
    // one-shots
    Thunder, TorchClick, TorchFlicker, StepGrass, StepWet, StepTile, StepRun, DoorCreak, DoorSlam, WheelSqueak, LampOn, LampOff, LampBurst, Stinger, SubDrop, SheetRustle, BedCreak, WaterRipple, WaterDrop, MetalGroan, TvOff, TvOn, StringScrape, Gasp, PaperFlutter, SheetPull, Silence,
}
#[derive(Clone, Copy, Debug)]
pub struct Cue {
    pub t: f32,
    pub sfx: Sfx,
    /// Seconds for loops (faded in and out); 0 for one-shots.
    pub dur: f32,
    /// Linear gain, 1 = nominal.
    pub gain: f32,
    /// -1 left .. 1 right.
    pub pan: f32,
}

type K3 = [(f32, f32, f32, f32)];
type K1 = [(f32, f32)];

/// Cubic through timed keys, flat at the ends.
fn track(k: &K3, t: f32) -> Vec3 {
    let p = |i: usize| vec3(k[i].1, k[i].2, k[i].3);
    let n = k.len();
    if n == 1 || t <= k[0].0 {
        return p(0);
    }
    if t >= k[n - 1].0 {
        return p(n - 1);
    }
    let i = (0..n - 1).find(|&i| t < k[i + 1].0).unwrap_or(n - 2);
    let slope = |i: usize| if i == 0 || i == n - 1 { Vec3::ZERO } else { (p(i + 1) - p(i - 1)) / (k[i + 1].0 - k[i - 1].0) };
    let h = k[i + 1].0 - k[i].0;
    let s = (t - k[i].0) / h;
    let (s2, s3) = (s * s, s * s * s);
    p(i) * (2.0 * s3 - 3.0 * s2 + 1.0) + slope(i) * h * (s3 - 2.0 * s2 + s) + p(i + 1) * (3.0 * s2 - 2.0 * s3) + slope(i + 1) * h * (s3 - s2)
}
fn curve1(k: &K1, t: f32) -> f32 {
    let v: Vec<_> = k.iter().map(|k| (k.0, k.1, 0.0, 0.0)).collect();
    track(&v, t).x
}
/// Straight segments: for switches and flickers.
fn steps(k: &K1, t: f32) -> f32 {
    k.iter().rev().find(|k| t >= k.0).map_or(0.0, |k| k.1)
}
/// Nervous electrical flicker, mostly on.
fn stutter(t: f32, seed: u32) -> f32 {
    let r = unit(hash((t * 17.0) as u32 ^ seed.wrapping_mul(7919)));
    if r < 0.38 { 0.04 + 0.2 * r } else { 0.75 + 0.35 * r }
}

/// One hand-held take.
struct Take {
    t0: f32,
    t1: f32,
    set: &'static str,
    eye: &'static K3,
    look: &'static K3,
    /// Where the torch points when it differs from the eyes.
    torch: Option<&'static K3>,
    fov: &'static K1,
    /// Metres per step.
    stride: f32,
    shake: f32,
    exposure: f32,
    step: Sfx,
}

const TAKES: &[Take] = &[
    Take {
        t0: 6.0, t1: 22.0, set: "exterior",
        eye: &[(6.0, 0.5, 1.68, 25.5), (9.0, 0.35, 1.68, 20.5), (12.5, 0.15, 1.68, 13.8), (14.4, 0.1, 1.68, 10.9), (15.8, 0.1, 1.68, 10.2), (18.2, 0.0, 1.72, 5.2), (19.6, 0.0, 2.10, 2.2), (20.6, 0.0, 2.13, 1.55), (22.0, 0.0, 2.13, -0.1)],
        look: &[(6.0, 0.6, 2.2, 0.0), (8.4, -3.0, 0.5, 12.5), (9.8, -2.6, 0.7, 11.0), (11.6, 0.0, 4.4, 0.0), (13.9, 0.4, 4.6, 0.0), (14.6, -4.0, 6.0, 0.0), (15.6, -4.2, 6.1, 0.0), (17.2, 0.0, 2.4, 0.0), (19.6, 0.1, 1.55, 0.0), (22.0, 0.0, 1.5, -6.0)],
        torch: None, fov: &[(6.0, 58.0), (14.0, 58.0), (14.9, 26.0), (15.4, 26.0), (17.0, 58.0)], stride: 0.66, shake: 1.0, exposure: 1.0, step: Sfx::StepGrass,
    },
    Take {
        t0: 22.0, t1: 42.0, set: "lobby",
        eye: &[(22.0, 0.0, 1.68, -0.5), (24.5, 0.05, 1.68, -2.6), (27.5, -0.5, 1.68, -4.4), (30.5, -0.7, 1.68, -6.0), (33.0, 0.1, 1.68, -7.0), (36.0, 0.4, 1.66, -7.7), (39.8, 0.35, 1.66, -7.4), (40.7, 0.3, 1.64, -7.1), (42.0, 0.2, 1.60, -6.9)],
        look: &[(22.0, 0.2, 1.3, -8.0), (24.0, 1.8, 2.8, -9.0), (26.2, -4.0, 1.4, -6.4), (29.2, -4.6, 1.2, -7.4), (31.4, 5.8, 2.2, -11.0), (33.2, 4.8, 1.8, -11.2), (34.8, 0.9, 0.75, -11.6), (40.35, 0.9, 0.8, -11.6), (40.95, 0.1, 1.5, 0.0), (42.0, 0.0, 1.35, 0.0)],
        torch: None, fov: &[(22.0, 62.0), (35.0, 60.0), (39.8, 42.0), (40.4, 42.0), (41.0, 60.0)], stride: 0.62, shake: 1.0, exposure: 1.0, step: Sfx::StepTile,
    },
    Take {
        t0: 42.0, t1: 66.0, set: "corridor",
        eye: &[(42.0, 0.1, 1.68, -0.6), (46.0, -0.05, 1.68, -4.6), (50.0, 0.1, 1.68, -8.6), (52.6, 0.05, 1.68, -10.6), (55.0, 0.0, 1.66, -11.0), (59.2, 0.05, 1.64, -10.8), (61.2, 0.1, 1.66, -10.8), (63.2, 0.25, 1.66, -12.6), (66.0, 0.2, 1.66, -14.9)],
        look: &[(42.0, 0.0, 1.5, -12.0), (44.2, -1.4, 1.5, -9.5), (46.0, 0.3, 1.2, -13.0), (48.2, 1.4, 1.6, -13.0), (50.4, 0.0, 1.5, -20.0), (55.0, 0.0, 1.7, -40.0), (59.4, 0.0, 1.6, -30.0), (61.3, 0.0, 1.5, -24.0), (62.4, -1.3, 1.4, -17.0), (66.0, -1.6, 1.3, -17.2)],
        torch: None, fov: &[(42.0, 62.0), (54.6, 60.0), (56.0, 38.0), (58.6, 40.0), (61.0, 60.0)], stride: 0.66, shake: 1.0, exposure: 1.0, step: Sfx::StepWet,
    },
    Take {
        t0: 66.0, t1: 90.0, set: "ward",
        eye: &[(66.0, 0.0, 1.66, -0.6), (69.5, -0.1, 1.66, -4.2), (73.0, 0.1, 1.66, -8.2), (75.6, 0.35, 1.64, -10.8), (78.6, 0.55, 1.58, -11.6), (81.0, 0.2, 1.58, -11.8), (85.0, 0.0, 1.60, -12.4), (87.2, 0.1, 1.62, -12.2), (90.0, 0.4, 1.60, -11.9)],
        look: &[(66.0, -1.0, 1.4, -9.0), (68.6, -4.4, 1.6, -9.0), (71.4, 3.4, 0.8, -11.0), (74.2, 1.2, 0.8, -15.0), (76.2, 3.4, 0.8, -13.2), (78.9, 3.5, 0.75, -13.2), (80.6, 2.6, 3.6, -14.0), (82.4, 0.0, 5.2, -15.0), (85.6, -1.2, 5.2, -16.4), (87.2, 1.6, 2.4, -14.6), (88.0, 3.5, 0.7, -13.2), (90.0, 3.5, 0.65, -13.2)],
        torch: None, fov: &[(66.0, 64.0), (76.0, 60.0), (79.0, 46.0), (81.5, 72.0), (86.5, 72.0), (88.2, 48.0)], stride: 0.62, shake: 1.0, exposure: 1.0, step: Sfx::StepWet,
    },
    Take {
        t0: 90.0, t1: 112.0, set: "hydro",
        eye: &[(90.0, 0.3, 1.66, -0.6), (94.0, 0.35, 1.66, -2.6), (97.2, 0.5, 1.66, -3.6), (99.5, 0.72, 1.62, -4.5), (101.6, 0.78, 1.56, -5.2), (107.9, 0.80, 1.44, -5.4), (108.7, 0.95, 1.62, -5.2), (112.0, 1.0, 1.62, -5.0)],
        look: &[(90.0, -1.5, 1.2, -7.0), (92.4, -3.4, 0.7, -6.0), (94.6, 2.6, 1.6, -9.0), (96.6, 0.2, 0.6, -6.4), (99.5, 0.0, 0.5, -6.2), (101.8, -0.02, 0.47, -5.95), (107.9, -0.12, 0.47, -5.95), (108.6, -1.4, 1.7, -7.2), (109.6, -2.6, 1.5, -8.5), (110.6, 2.2, 1.5, -8.4), (112.0, 0.3, 0.8, -6.4)],
        torch: None, fov: &[(90.0, 62.0), (101.0, 58.0), (104.0, 48.0), (107.8, 34.0), (108.5, 64.0)], stride: 0.6, shake: 1.0, exposure: 1.0, step: Sfx::StepWet,
    },
    // 112-134 twist: see `twist_take`
    Take {
        t0: 134.0, t1: 156.0, set: "dayroom",
        eye: &[(134.0, 0.0, 1.66, -0.7), (137.0, 0.0, 1.66, -2.6), (141.0, 0.05, 1.64, -5.4), (144.4, 0.05, 1.60, -7.6), (146.0, 0.05, 1.60, -7.9), (149.0, 0.0, 1.60, -7.6), (152.0, 0.0, 1.60, -7.0), (154.5, 0.0, 1.62, -6.2), (156.0, 0.0, 1.62, -6.0)],
        look: &[(134.0, 0.0, 1.1, -11.8), (136.6, -2.0, 1.0, -8.0), (138.6, 1.8, 1.0, -8.4), (140.6, 0.0, 1.05, -11.6), (146.0, 0.0, 1.0, -11.6), (146.5, 1.6, 1.5, -2.0), (147.2, 0.4, 1.6, 0.0), (148.6, -1.4, 1.5, -0.6), (149.2, 0.0, 1.05, -11.4), (151.4, -0.6, 1.0, -10.4), (152.4, 1.6, 1.0, -9.6), (153.3, -0.8, 1.05, -9.0), (156.0, 0.0, 1.05, -8.6)],
        torch: None, fov: &[(134.0, 62.0), (141.0, 56.0), (145.8, 34.0), (146.4, 62.0), (156.0, 60.0)], stride: 0.6, shake: 1.0, exposure: 1.0, step: Sfx::StepTile,
    },
    Take {
        t0: 156.0, t1: 167.2, set: "corridor",
        eye: &[(156.0, 0.0, 1.66, -4.0), (157.2, 0.1, 1.64, -7.4), (159.6, -0.15, 1.64, -16.8), (161.4, 0.1, 1.64, -22.8), (163.4, 0.05, 1.64, -30.6), (165.6, 0.0, 1.64, -39.2), (167.2, 0.0, 1.62, -44.4)],
        look: &[(156.0, 0.0, 1.4, -20.0), (159.2, 0.2, 1.4, -28.0), (160.0, 0.9, 1.5, -18.0), (160.5, 0.1, 1.6, -4.0), (161.3, -0.1, 1.6, -4.0), (161.9, -0.9, 1.5, -26.0), (162.4, 0.0, 1.5, -40.0), (167.2, 0.0, 1.45, -60.0)],
        torch: None, fov: &[(156.0, 68.0), (167.0, 74.0)], stride: 1.12, shake: 2.6, exposure: 1.0, step: Sfx::StepRun,
    },
];

/// Steps taken since the start of a take: distance walked over stride.
fn walked(k: &Take, t: f32) -> (f32, f32) {
    let n = ((t - k.t0) * 24.0).ceil().max(1.0) as usize;
    let h = (t - k.t0) / n as f32;
    let (mut d, mut v) = (0.0, 0.0);
    let mut a = track(k.eye, k.t0);
    for i in 1..=n {
        let b = track(k.eye, k.t0 + h * i as f32);
        let s = vec2(b.x - a.x, b.z - a.z).length();
        d += s;
        if i + 6 > n {
            v += s / h / 6.0;
        }
        a = b;
    }
    (d / k.stride, v)
}

/// Eye with gait and hand tremor, given where it should be and what it looks at.
#[allow(clippy::too_many_arguments)]
fn handheld(t: f32, eye: Vec3, at: Vec3, up: Vec3, fov: f32, phase: f32, speed: f32, shake: f32) -> Camera {
    let mut c = Camera::look(eye, at, fov);
    let f = (at - eye).normalize_or(Vec3::NEG_Z);
    let r = f.cross(up).normalize_or(Vec3::X);
    let u = r.cross(f);
    c.rot = Quat::from_mat3(&Mat3::from_cols(r, u, -f));
    let g = (speed / 1.3).min(1.6);
    let bob = (phase * PI).sin().abs();
    c.pos += up * (bob - 0.6) * 0.042 * g * (1.0 + 0.5 * (shake - 1.0)) + r * (phase * PI).cos() * 0.024 * g;
    c.pos += up * (t * 1.55).sin() * 0.004; // breathing
    let n = |f: f32, s: u32| wobble(t * f, s) + 0.45 * wobble(t * f * 2.7, s + 9);
    let k = 0.0062 * shake;
    let (yaw, pitch, roll) = (n(1.1, 1) * k * 1.3, n(1.3, 2) * k + (phase * TAU).sin() * 0.0045 * g * shake, n(0.7, 3) * k * 1.2 + (phase * PI).cos() * 0.006 * g * shake);
    c.rot *= Quat::from_euler(EulerRot::YXZ, yaw, pitch, roll);
    c.aperture = 0.006;
    c
}
/// Torch in the right hand: lags behind the eyes and trembles on its own.
fn torch_for(t: f32, cam: &Camera, lag_dir: Vec3, level: f32, shake: f32) -> Torch {
    let pos = cam.pos + cam.rot * vec3(0.19, -0.27, -0.12);
    let w = vec3(wobble(t * 1.7, 21) + 0.4 * wobble(t * 5.1, 22), wobble(t * 1.9, 23) + 0.4 * wobble(t * 5.7, 24), wobble(t * 1.6, 25)) * 0.016 * shake;
    let d = cam.fwd().lerp(lag_dir, 0.75);
    Torch { pos, dir: (d - cam.rot * vec3(0.02, -0.022, 0.0) + w).normalize(), level }
}

fn empty(t: f32) -> Frame {
    let cam = Camera::look(Vec3::Y, vec3(0.0, 1.0, -1.0), 60.0);
    Frame { cam, torch: Torch { pos: cam.pos, dir: Vec3::NEG_Z, level: 0.0 }, moves: vec![], shows: vec![], levels: vec![], ripple: vec![], time: t, fog_mul: 1.0 }
}
fn hinge(x: f32, y: f32, z: f32, yaw: f32) -> Affine3A {
    Affine3A::from_rotation_translation(Quat::from_rotation_y(yaw), vec3(x, y, z))
}

/// The state of the picture at `t` seconds.
pub fn at(t: f32) -> Shot {
    let mut s = Shot { set: "", frame: empty(t), monitor: None, snow: 0.0, look: Look::default(), cut: 0 };
    let fade = |a: f32, b: f32, c: f32, d: f32| smoothstep(a, b, t) * (1.0 - smoothstep(c, d, t));
    if t < 6.0 {
        s.look.fade = 0.0;
        let k = fade(1.0, 2.2, 4.6, 5.4);
        s.look.text = vec![("Greyhollow Psychiatric Hospital", 0.052, 0.47, k), ("closed 1974", 0.034, 0.55, k * smoothstep(1.8, 3.0, t))];
        return s;
    }
    if t >= 175.0 {
        s.cut = 99;
        s.look.fade = 0.0;
        let k = fade(175.7, 176.6, 179.0, 179.8);
        s.look.text = vec![("The Quiet Ward", 0.12, 0.49, k), ("made in Rust", 0.028, 0.61, k * smoothstep(176.8, 177.6, t))];
        return s;
    }
    if (112.0..134.0).contains(&t) {
        twist_take(t, &mut s);
        return s;
    }
    if t >= 167.2 {
        clean_take(t, &mut s);
        return s;
    }
    let (i, k) = TAKES.iter().enumerate().find(|(_, k)| t >= k.t0 && t < k.t1).expect("takes cover the film");
    s.set = k.set;
    s.cut = i as u32 + 1;
    let (phase, speed) = walked(k, t);
    let (eye, at) = (track(k.eye, t), track(k.look, t));
    s.frame.cam = handheld(t, eye, at, Vec3::Y, curve1(k.fov, t), phase, speed, k.shake);
    let tt = (t - 0.13).max(k.t0);
    let lag = (track(k.torch.unwrap_or(k.look), tt) - track(k.eye, tt)).normalize();
    s.frame.torch = torch_for(t, &s.frame.cam, lag, 1.0, k.shake.sqrt());
    s.look.exposure = k.exposure;
    let f = &mut s.frame;
    let mut level = |n: &str, v: f32| f.levels.push((n.into(), v));
    match i {
        0 => {
            level("window_lit", steps(&[(13.9, 0.5), (13.98, 0.0), (14.05, 1.0), (15.2, 0.15), (15.25, 0.6), (15.3, 0.0)], t));
            let a = smoothstep(20.1, 22.0, t) * 1.35;
            f.moves.push(("door_front_l".into(), hinge(-1.0, 0.45, 0.0, a)));
            f.moves.push(("door_front_r".into(), hinge(1.0, 0.45, 0.0, -a * 0.55)));
            s.look.fade = smoothstep(6.0, 6.25, t);
        }
        1 => {
            // the doors stand open behind us until they are not
            let a = 1.35 * (1.0 - smoothstep(40.42, 40.56, t));
            f.moves.push(("door_front_l".into(), hinge(-1.0, 0.0, 0.0, a)));
            f.moves.push(("door_front_r".into(), hinge(1.0, 0.0, 0.0, -a * 0.7)));
            let y = smoothstep(36.2, 39.9, t);
            let jerk = 0.05 * wobble(t * 2.2, 40) * (y * (1.0 - y) * 4.0);
            f.moves.push(("wheelchair".into(), Affine3A::from_rotation_translation(Quat::from_rotation_y(PI * (1.0 - y) + 0.03 + jerk), vec3(0.9, 0.0, -11.6 + 0.25 * y))));
        }
        2 => {
            let torch = if t < 51.9 { 1.0 } else if t < 53.2 { stutter(t, 3) } else if t < 54.7 { 0.85 } else if t < 57.0 { stutter(t, 5) * 0.35 } else if t < 58.6 { 0.12 } else if t < 61.0 { 0.0 } else if t < 61.5 { stutter(t, 8) } else { 1.0 };
            f.torch.level = torch;
            level("lamp_9", steps(&[(54.95, 0.7), (55.03, 0.1), (55.12, 1.0), (56.5, 0.2), (56.56, 0.8), (56.62, 0.0)], t));
            level("lamp_4", steps(&[(58.0, 1.0), (58.42, 0.0), (58.5, 0.7), (58.58, 0.0)], t));
            if (54.9..56.62).contains(&t) {
                f.shows.push(("figure".into(), vis::ALL));
                f.moves.push(("figure".into(), hinge(0.0, 0.0, -40.3, 0.0)));
            } else if (57.9..58.6).contains(&t) {
                f.shows.push(("figure".into(), vis::ALL));
                f.moves.push(("figure".into(), hinge(0.1, 0.0, -20.4, 0.05)));
            }
            let a = 1.15 * smoothstep(62.2, 65.6, t).powf(0.8) + 0.04;
            f.moves.push(("door_ajar".into(), hinge(-1.4, 0.0, -16.5, PI * 0.5 - a)));
            s.look.glitch = fade(54.7, 55.1, 58.4, 59.4) * 0.35 + fade(57.9, 58.0, 58.5, 58.6) * 0.5;
            s.look.fade = 1.0 - smoothstep(65.6, 66.0, t);
        }
        3 => {
            let breath = (t * 1.45).sin() * 0.5 + 0.5;
            let k = if t < 79.8 { 1.0 + 0.012 * breath } else { 1.0 };
            f.moves.push(("cover_body".into(), Affine3A::from_scale(vec3(1.0, k, 1.0))));
            f.shows.push(("ceiling_ward".into(), if t < 77.5 { vis::HIDDEN } else { vis::ALL }));
            level("moon_above", 1.5 * smoothstep(80.4, 82.6, t) * (1.0 - smoothstep(86.6, 87.4, t)));
            let gone = t > 84.0;
            f.shows.push(("cover_body".into(), if gone { vis::HIDDEN } else { vis::ALL }));
            f.shows.push(("cover_flat".into(), if gone { vis::ALL } else { vis::HIDDEN }));
            s.look.fade = smoothstep(66.0, 66.4, t);
        }
        4 => {
            f.torch.level = if t < 101.7 { 1.0 } else if t < 107.95 { 1.0 - 0.94 * smoothstep(101.7, 102.8, t) } else if t < 111.2 { 1.0 } else if t < 111.6 { stutter(t, 11) } else { 0.0 };
            level("mirror_lamp", 1.7 * smoothstep(101.9, 103.4, t) * (1.0 - smoothstep(107.8, 107.95, t)));
            f.ripple = vec![(vec3(0.0, 0.47, -6.3), t - 97.0, 1.0), (vec3(0.1, 0.47, -5.6), t - 99.6, 0.5), (vec3(-0.05, 0.47, -6.0), t - 107.5, 1.6), (vec3(0.05, 0.47, -5.9), t - 110.9, 1.2)];
            f.ripple.retain(|r| r.1 > 0.0 && r.1 < 9.0);
            s.look.glitch = fade(111.1, 111.3, 111.7, 112.0) * 0.6;
        }
        5 => {
            dayroom(t, &mut s);
        }
        _ => {
            // lamps die one after another behind the runner, then ahead
            for i in 0..10 {
                let off = 156.6 + i as f32 * 0.98;
                let v = if t < off - 0.12 { 0.9 + 0.1 * wobble(t * 9.0, i) } else if t < off { 1.7 } else { 0.0 };
                level(&format!("lamp_{i}"), v);
            }
            level("exit_glow", 0.35 + 0.65 * smoothstep(158.0, 165.5, t));
            f.torch.level = 0.8;
            f.shows.push(("figure".into(), if (160.2..161.6).contains(&t) { vis::ALL } else { vis::HIDDEN }));
            f.moves.push(("figure".into(), hinge(0.0, 0.0, -12.5 - (t - 160.2) * 3.2, PI)));
            let a = smoothstep(166.5, 167.1, t) * 1.4;
            f.moves.push(("door_exit_l".into(), hinge(-1.0, 0.0, -44.0, a)));
            f.moves.push(("door_exit_r".into(), hinge(1.0, 0.0, -44.0, -a)));
            s.look.white = smoothstep(166.3, 167.15, t);
        }
    }
    s
}

pub fn sitter_home(i: usize) -> Vec3 {
    let (row, col) = (i / 6, i % 6);
    let x = 1.35 + (col % 3) as f32 * 1.15;
    let j = |s: u32| unit(hash(i as u32 * 31 + s)) - 0.5;
    vec3(if col < 3 { -x } else { x } + j(1) * 0.16, 0.0, -9.6 + row as f32 * 1.6 + j(2) * 0.16)
}
fn dayroom(t: f32, s: &mut Shot) {
    let f = &mut s.frame;
    let on = steps(&[(134.0, 1.0), (151.5, 0.3), (151.56, 1.3), (151.62, 0.0)], t);
    let lum = on * (0.8 + 0.35 * unit(hash((t * 24.0) as u32)));
    f.levels.push(("tv".into(), lum));
    s.snow = 1.0 - 0.92 * smoothstep(141.6, 143.4, t) * (1.0 - smoothstep(149.4, 150.4, t));
    f.torch.level = if t < 151.6 { 0.75 } else if t < 152.0 { stutter(t, 31) * 0.7 } else if t < 152.9 { 0.95 } else if t < 153.15 { 0.0 } else if t < 154.3 { 1.0 } else if t < 154.6 { stutter(t, 33) } else { 0.0 };
    // facing the set (-Z), then all facing us, then closer
    let turned = t > 147.5;
    let near = t > 153.0;
    for i in 0..24 {
        let h = sitter_home(i);
        let j = (unit(hash(i as u32 * 17)) - 0.5) * 0.2;
        let (mut p, mut yaw) = (h, PI + j);
        if turned {
            // sitting beyond us they turn round; those beside and behind us follow with their heads
            let eye = f.cam.pos;
            yaw = (eye.x - p.x).atan2(eye.z - p.z);
        }
        if near {
            let to = vec3(0.0, 0.0, -6.2) - p;
            p += to * (1.0 - 1.25 / to.length().max(1.6)) * 0.55;
        }
        f.moves.push((format!("sitter_{i}"), hinge(p.x, 0.0, p.z, yaw)));
    }
    s.look.fade = 1.0 - smoothstep(154.6, 154.7, t);
    if (141.0..151.7).contains(&t) {
        // what the camera in the corner sees: us, and what is behind us
        let mut m = f.clone();
        m.cam = Camera::look(vec3(0.9, 2.5, -0.3), vec3(-0.1, 1.15, -8.5), 40.0);
        let e = f.cam.pos;
        m.moves.push(("explorer".into(), hinge(e.x, 0.0, e.z, 0.0)));
        m.shows.push(("explorer".into(), vis::ALL));
        // up the aisle, then out from behind us to stand at our shoulder
        let z = -1.6 - 5.3 * smoothstep(143.2, 145.7, t);
        let x = 0.15 - 0.57 * smoothstep(144.2, 145.5, t);
        m.moves.push(("figure".into(), hinge(x, 0.0, z, PI)));
        m.shows.push(("figure".into(), if t > 142.8 && t < 146.6 { vis::ALL } else { vis::HIDDEN }));
        m.torch.pos = vec3(e.x + 0.25, 1.2, e.z - 0.45);
        m.torch.level = 0.8;
        s.monitor = Some(Box::new(m));
        // we lean in to make it out, and the torch sinks: no glare on the glass
        let k = smoothstep(142.3, 145.2, t) * (1.0 - smoothstep(145.95, 146.35, t));
        let steady = Camera::look(f.cam.pos, vec3(-0.05, 1.03, -11.6), 13.0);
        f.cam.rot = f.cam.rot.slerp(steady.rot, 0.72 * k);
        f.cam.fov += (steady.fov - f.cam.fov) * k;
        let k = smoothstep(142.2, 143.6, t) * (1.0 - smoothstep(145.95, 146.3, t));
        let low = (vec3(0.25, 0.0, -9.9) - f.torch.pos).normalize();
        f.torch.dir = f.torch.dir.lerp(low, k).normalize();
    }
}

/// The corkscrew: the walker keeps to the floor, so the horizon turns with the building.
fn twist_take(t: f32, s: &mut Shot) {
    use crate::sets::twist::{angle, warp};
    s.set = "twist";
    s.cut = 20;
    let k = Take {
        t0: 112.0, t1: 134.0, set: "twist",
        eye: &[(112.0, 0.0, 1.66, -1.0), (115.0, 0.0, 1.66, -3.2), (119.0, 0.05, 1.66, -9.8), (123.0, -0.05, 1.66, -18.5), (127.0, 0.05, 1.66, -27.5), (131.0, 0.0, 1.66, -35.0), (134.0, 0.0, 1.66, -39.0)],
        look: &[(112.0, 0.0, 0.6, -4.0), (113.6, 0.0, 1.5, -12.0), (118.0, 0.3, 1.6, -20.0), (120.5, -0.5, 1.9, -20.0), (123.5, 0.4, 1.5, -30.0), (126.0, 0.0, 1.6, -40.0), (134.0, 0.0, 1.6, -52.0)],
        torch: None, fov: &[(112.0, 62.0), (125.6, 64.0), (133.0, 98.0)], stride: 0.66, shake: 1.0, exposure: 1.0, step: Sfx::StepWet,
    };
    let (phase, speed) = walked(&k, t);
    let (e, a) = (track(k.eye, t), track(k.look, t));
    let turn = Quat::from_rotation_z(angle(e.z));
    let up = turn * Vec3::Y;
    s.frame.cam = handheld(t, warp(e), warp(a), up, curve1(k.fov, t), phase, speed, 1.0);
    let tt = (t - 0.13).max(k.t0);
    let lag = (warp(track(k.look, tt)) - warp(track(k.eye, tt))).normalize();
    let level = if t < 112.5 { 0.0 } else if t < 113.1 { stutter(t, 14) } else if t < 133.3 { 1.0 } else { stutter(t, 15) * (1.0 - smoothstep(133.3, 133.9, t)) };
    s.frame.torch = torch_for(t, &s.frame.cam, lag, level, 1.0);
    s.frame.levels.push(("end_light".into(), smoothstep(119.0, 125.0, t) * (1.0 - smoothstep(133.2, 133.6, t))));
    for i in 0..12 {
        s.frame.moves.push((format!("float_{i}"), crate::sets::twist::float_at(i, t)));
    }
    s.look.fade = smoothstep(112.3, 112.6, t) * (1.0 - smoothstep(133.6, 134.0, t));
    s.look.glitch = smoothstep(130.0, 133.5, t) * 0.5;
}

fn clean_take(t: f32, s: &mut Shot) {
    s.set = "clean";
    s.cut = 30;
    let z = -2.0 - (t - 167.2) * 1.75;
    let roll = 0.018 * wobble(t * 1.3, 50);
    let pos = vec3(0.05 * wobble(t * 0.8, 51), 1.02 + 0.006 * wobble(t * 11.0, 52), z);
    // flat on the back, feet first: up the picture is the way we came from
    let gaze = curve1(&[(167.2, 0.25), (169.6, 0.58), (171.0, 0.34), (172.0, -0.30), (173.4, -0.37), (175.0, -0.28)], t);
    let f = vec3(0.10 * wobble(t * 0.5, 53), 1.0, -gaze).normalize();
    let up = vec3(roll, gaze, 1.0);
    let up = (up - f * f.dot(up)).normalize();
    let r = f.cross(-up).normalize();
    let u = r.cross(f);
    s.frame.cam = Camera { pos, rot: Quat::from_mat3(&Mat3::from_cols(r, u, -f)), fov: 66f32.to_radians(), focus: 1.8 - 0.75 * smoothstep(171.2, 172.0, t), aperture: 0.010 };
    let blink = |c: f32| (-((t - c) / 0.075).powi(2)).exp();
    s.look.fade = (1.0 - 0.96 * blink(169.0)) * (1.0 - 0.9 * blink(171.3)) * (1.0 - smoothstep(174.2, 174.95, t));
    s.look.white = 1.0 - smoothstep(167.2, 168.6, t);
    // whoever is pushing bends over us
    let stoop = smoothstep(171.6, 173.6, t);
    let sway = 0.02 * wobble(t * 1.1, 54);
    s.frame.moves.push(("porter".into(), Affine3A::from_scale_rotation_translation(Vec3::splat(0.93), Quat::from_rotation_y(PI + sway) * Quat::from_rotation_x(0.06 + 0.25 * stoop), vec3(0.02 + sway, 0.0, z + 0.95))));
    let k = smoothstep(173.3, 174.5, t);
    s.frame.shows.push(("lens_sheet".into(), if t > 173.2 { vis::ALL } else { vis::HIDDEN }));
    s.frame.moves.push(("lens_sheet".into(), at_z(pos, 2.75 * (1.0 - k))));
}
fn at_z(p: Vec3, dz: f32) -> Affine3A {
    Affine3A::from_translation(p + vec3(0.0, 0.0, -dz))
}

/// The cue sheet. Footsteps come from the same gait that moves the camera.
pub fn cues() -> Vec<Cue> {
    use Sfx::*;
    let mut c: Vec<Cue> = vec![];
    let mut l = |t: f32, sfx: Sfx, dur: f32, gain: f32, pan: f32| c.push(Cue { t, sfx, dur, gain, pan });
    // beds
    l(0.0, RainOutside, 22.8, 1.0, 0.0);
    l(0.0, Wind, 23.0, 0.7, 0.0);
    l(22.0, RainInside, 46.0, 0.6, 0.0);
    l(22.0, RoomTone, 20.5, 0.8, 0.0);
    l(41.8, CorridorTone, 25.0, 0.9, 0.0);
    l(44.0, WaterDrips, 22.0, 0.6, 0.2);
    l(65.8, RainInside, 25.0, 0.5, -0.4);
    l(65.8, RoomTone, 25.0, 0.8, 0.0);
    l(90.0, WaterDrips, 22.0, 1.0, 0.0);
    l(90.0, RoomTone, 22.0, 0.7, 0.0);
    l(112.0, CorridorTone, 22.2, 1.0, 0.0);
    l(134.0, RoomTone, 22.0, 0.6, 0.0);
    l(134.0, TvStatic, 17.6, 0.8, 0.0);
    l(156.0, CorridorTone, 11.2, 0.8, 0.0);
    l(167.2, CleanHum, 7.9, 0.9, 0.0);
    l(167.4, GurneyRoll, 7.4, 0.8, 0.0);
    // score
    l(10.0, Drone, 12.0, 0.5, 0.0);
    l(33.5, Drone, 8.0, 0.8, 0.0);
    l(35.5, DroneHigh, 4.9, 0.5, 0.3);
    l(50.0, Drone, 12.0, 0.9, 0.0);
    l(54.0, DroneHigh, 5.6, 0.7, 0.0);
    l(74.0, Drone, 16.0, 0.8, 0.0);
    l(79.5, DroneHigh, 9.0, 0.6, 0.0);
    l(76.4, Whispers, 9.0, 0.45, 0.4);
    l(100.0, Drone, 12.0, 0.9, 0.0);
    l(101.8, Whispers, 6.2, 0.8, 0.0);
    l(102.0, ReverseSwell, 6.0, 0.8, 0.0);
    l(113.0, Drone, 21.0, 0.9, 0.0);
    l(118.0, DroneHigh, 15.8, 0.8, 0.0);
    l(128.5, ReverseSwell, 5.3, 1.0, 0.0);
    l(139.0, Drone, 16.0, 1.0, 0.0);
    l(142.5, DroneHigh, 4.0, 0.9, 0.0);
    l(149.2, Whispers, 5.4, 0.9, 0.0);
    l(156.0, Drone, 11.2, 1.2, 0.0);
    l(161.0, ReverseSwell, 6.1, 1.2, 0.0);
    // body
    l(23.0, Breath, 17.5, 0.35, 0.0);
    l(42.0, Breath, 17.0, 0.45, 0.0);
    l(61.2, Breath, 28.0, 0.5, 0.0);
    l(91.0, Breath, 10.5, 0.5, 0.0);
    l(108.4, Breath, 24.5, 0.7, 0.0);
    l(135.0, Breath, 11.0, 0.6, 0.0);
    l(147.0, Breath, 7.6, 0.9, 0.0);
    l(155.6, BreathRun, 11.2, 1.0, 0.0);
    l(168.0, Breath, 6.3, 0.7, 0.0);
    l(171.4, Whispers, 3.4, 0.6, 0.0);
    l(171.9, HeartBeat, 2.8, 0.8, 0.0);
    l(55.4, HeartBeat, 6.2, 0.8, 0.0);
    l(103.0, HeartBeat, 5.2, 0.7, 0.0);
    l(143.5, HeartBeat, 11.0, 0.9, 0.0);
    l(156.0, HeartBeat, 11.0, 0.8, 0.0);
    // events
    for (t, x, g, p) in [
        (2.2, Thunder, 0.8, -0.3), (5.5, TorchClick, 1.0, 0.2), (12.4, Thunder, 0.6, 0.5), (14.0, LampOn, 0.5, -0.5), (14.05, SubDrop, 0.6, 0.0), (15.28, LampOff, 0.5, -0.5), (20.1, DoorCreak, 1.0, 0.0),
        (30.0, PaperFlutter, 0.5, -0.5), (36.2, WheelSqueak, 0.9, 0.1), (38.0, WheelSqueak, 1.0, 0.1), (40.5, DoorSlam, 1.3, 0.0), (40.52, Stinger, 0.8, 0.0), (40.9, Gasp, 0.7, 0.0),
        (47.0, MetalGroan, 0.6, 0.4), (51.9, TorchFlicker, 0.8, 0.2), (54.95, LampOn, 0.9, 0.0), (55.1, StringScrape, 0.7, 0.0), (55.12, SubDrop, 0.9, 0.0), (56.6, LampOff, 0.8, 0.0), (57.98, LampOn, 1.0, 0.0), (58.0, Stinger, 1.0, 0.0),
        (58.55, LampOff, 1.0, 0.0), (58.9, Silence, 1.0, 0.0), (61.0, TorchFlicker, 1.0, 0.2), (62.2, DoorCreak, 1.0, -0.5), (68.4, BedCreak, 0.5, 0.5), (72.5, SheetRustle, 0.5, -0.3), (76.8, SheetRustle, 0.8, 0.5), (80.2, MetalGroan, 0.9, 0.0),
        (82.0, BedCreak, 0.9, -0.2), (84.0, BedCreak, 0.8, 0.4), (88.0, SubDrop, 1.0, 0.0), (88.05, StringScrape, 0.8, 0.0), (93.4, MetalGroan, 0.6, -0.4), (97.0, WaterRipple, 1.0, 0.0), (99.6, WaterDrop, 0.9, 0.0), (107.5, WaterRipple, 1.2, 0.0),
        (107.95, Stinger, 0.7, 0.0), (108.2, Gasp, 0.8, 0.0), (110.9, WaterRipple, 1.2, 0.0), (111.2, TorchFlicker, 1.0, 0.2), (111.65, Silence, 1.0, 0.0), (112.5, TorchClick, 1.0, 0.2), (112.6, TorchFlicker, 0.8, 0.2), (117.0, MetalGroan, 1.0, 0.0),
        (121.0, MetalGroan, 1.0, 0.5), (122.6, PaperFlutter, 0.7, -0.4), (126.0, SubDrop, 1.0, 0.0), (126.2, StringScrape, 0.8, 0.0), (133.9, Silence, 1.0, 0.0), (134.0, TvOn, 0.8, 0.0), (142.8, SubDrop, 0.9, 0.0), (146.1, Stinger, 0.7, 0.0), (146.2, Gasp, 0.8, 0.0),
        (149.3, Stinger, 1.0, 0.0), (151.6, TvOff, 1.0, 0.0), (152.9, SheetRustle, 1.2, 0.0), (153.15, Stinger, 1.2, 0.0), (154.6, Silence, 1.0, 0.0), (160.3, StringScrape, 1.0, 0.0), (166.5, DoorSlam, 0.9, 0.0), (171.9, StringScrape, 0.6, 0.0), (172.1, SubDrop, 0.7, 0.0), (173.2, SheetPull, 1.0, 0.0), (175.9, SubDrop, 0.8, 0.0), (178.9, WheelSqueak, 0.35, 0.4),
    ] {
        l(t, x, 0.0, g, p);
    }
    for i in 0..10 {
        l(156.6 + i as f32 * 0.98, LampBurst, 0.0, 0.9, if i % 2 == 0 { -0.3 } else { 0.3 });
    }
    for k in TAKES {
        steps_of(k, &mut c);
    }
    let tw = Take { t0: 112.0, t1: 133.6, set: "", eye: &[(112.0, 0.0, 1.66, -1.0), (115.0, 0.0, 1.66, -3.2), (119.0, 0.05, 1.66, -9.8), (123.0, -0.05, 1.66, -18.5), (127.0, 0.05, 1.66, -27.5), (131.0, 0.0, 1.66, -35.0), (134.0, 0.0, 1.66, -39.0)], look: &[], torch: None, fov: &[], stride: 0.66, shake: 1.0, exposure: 1.0, step: StepWet };
    steps_of(&tw, &mut c);
    c.sort_by(|a, b| a.t.total_cmp(&b.t));
    c
}
fn steps_of(k: &Take, c: &mut Vec<Cue>) {
    let (mut d, mut last, mut left) = (0.0, 0.0, false);
    let mut a = track(k.eye, k.t0);
    let n = ((k.t1 - k.t0) * 96.0) as usize;
    for i in 1..n {
        let t = k.t0 + i as f32 / 96.0;
        let b = track(k.eye, t);
        let s = vec2(b.x - a.x, b.z - a.z).length();
        a = b;
        d += s / k.stride;
        if d.floor() > last {
            last = d.floor();
            left = !left;
            let v = s * 96.0;
            // stone steps and porch at the end of the walk outside
            let sfx = if k.set == "exterior" && b.z < 2.2 { Sfx::StepTile } else { k.step };
            c.push(Cue { t, sfx, dur: 0.0, gain: (0.35 + 0.35 * v).min(1.1), pan: if left { -0.15 } else { 0.15 } });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn covers_every_frame() {
        for i in 0..(LENGTH * FPS) as usize {
            let s = at(i as f32 / FPS);
            assert!(s.set.is_empty() || crate::sets::NAMES.contains(&s.set));
            assert!(s.frame.cam.pos.is_finite() && s.frame.cam.rot.is_normalized(), "frame {i}");
        }
        assert!(cues().iter().all(|c| c.t >= 0.0 && c.t < LENGTH && c.gain > 0.0));
    }
}
