//! The film: which set, which pose, which light, at every instant. Also the sound cue sheet.
//! The renderer calls `at` for each frame; the game's cinema mode plays the same function in real time.
use crate::*;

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
    /// Second camera whose picture is on the CRT this frame.
    pub monitor: Option<Camera>,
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

/// Placeholder until the sets exist.
pub fn at(t: f32) -> Shot {
    let cam = Camera::look(vec3(0.0, 1.62, -0.6 - t * 0.5), vec3(0.0, 1.3, -20.0), 62.0);
    let torch = Torch { pos: cam.pos + vec3(0.16, -0.22, -0.1), dir: cam.fwd(), level: 1.0 };
    Shot { set: "test", frame: Frame { cam, torch, moves: vec![], shows: vec![], levels: vec![], ripple: vec![], time: t, fog_mul: 1.0 }, monitor: None, look: Look::default(), cut: 0 }
}
pub fn cues() -> Vec<Cue> {
    vec![]
}
