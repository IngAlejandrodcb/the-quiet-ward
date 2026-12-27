//! Every sound in The Quiet Ward, synthesised from nothing: no samples, no recordings.
//! `synth` makes one sound (film and game), `mix` turns the film's cue sheet into the finished soundtrack.
pub mod dsp;
pub mod foley;
pub mod loud;
pub mod mix;
pub mod music;
pub mod sheet;
pub mod space;
pub mod voice;
pub mod weather;

pub use dsp::{SR, Stereo};
pub use mix::{mix, mix_edit};
pub use space::{Space, impulse};
use world::film::Sfx;
use world::noise::Rng;

/// Everything the crate can make, in the order of the enum.
pub const ALL: [Sfx; 44] = {
    use Sfx::*;
    [
        RainOutside, RainInside, Wind, RoomTone, CorridorTone, WaterDrips, TvStatic, LampBuzz, Drone, DroneHigh, Whispers, HeartBeat, Breath, BreathRun, CleanHum, GurneyRoll, ReverseSwell, //
        Thunder, TorchClick, TorchFlicker, StepGrass, StepWet, StepTile, StepRun, DoorCreak, DoorSlam, WheelSqueak, LampOn, LampOff, LampBurst, Stinger, SubDrop, SheetRustle, BedCreak, WaterRipple,
        WaterDrop, MetalGroan, TvOff, TvOn, StringScrape, Gasp, PaperFlutter, SheetPull, Silence,
    ]
};

/// Which fader a sound sits on: they duck differently.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Bus {
    Ambience,
    Score,
    Body,
    Fx,
}
/// How a sound is meant to be used.
#[derive(Clone, Copy, Debug)]
pub struct Spec {
    /// Repeats without a seam. `ReverseSwell` takes a length but is not a loop.
    pub looped: bool,
    /// Natural length in seconds, used when `dur` is 0.
    pub len: f32,
    /// Level at gain 1: loops LUFS over the loop, one-shots the loudest 100 ms.
    pub level: f32,
    pub bus: Bus,
    /// Sends to the long corridor and the small room.
    pub hall: f32,
    pub room: f32,
    /// Fade in and out in the mix, seconds.
    pub fade: (f32, f32),
}

pub fn spec(s: Sfx) -> Spec {
    use Bus::*;
    use Sfx::*;
    let lp = |len, level, bus, hall, room, a, b| Spec { looped: true, len, level, bus, hall, room, fade: (a, b) };
    let one = |len, level, hall, room| Spec { looped: false, len, level, bus: Fx, hall, room, fade: (0.0, 0.0) };
    match s {
        RainOutside => lp(16.0, -25.0, Ambience, 0.0, 0.0, 0.5, 0.5),
        RainInside => lp(16.0, -36.0, Ambience, 0.10, 0.10, 0.5, 0.5),
        Wind => lp(20.0, -33.0, Ambience, 0.05, 0.0, 1.0, 1.0),
        RoomTone => lp(12.0, -49.0, Ambience, 0.0, 0.15, 0.4, 0.4),
        CorridorTone => lp(20.0, -40.0, Ambience, 0.25, 0.0, 0.5, 0.5),
        WaterDrips => lp(20.0, -39.0, Ambience, 0.55, 0.05, 0.3, 0.6),
        TvStatic => lp(12.0, -24.0, Ambience, 0.0, 0.22, 0.02, 0.012),
        LampBuzz => lp(6.0, -36.0, Ambience, 0.14, 0.10, 0.02, 0.02),
        CleanHum => lp(17.9, -26.0, Ambience, 0.10, 0.30, 0.05, 0.25),
        GurneyRoll => lp(8.0, -25.0, Fx, 0.12, 0.22, 0.25, 0.3),
        Drone => lp(24.0, -31.0, Score, 0.06, 0.0, 1.6, 1.4),
        DroneHigh => lp(20.0, -33.0, Score, 0.45, 0.0, 1.4, 0.9),
        Whispers => lp(16.0, -33.0, Score, 0.18, 0.12, 0.6, 0.5),
        HeartBeat => lp(8.4, -28.0, Body, 0.0, 0.03, 0.8, 0.8),
        Breath => lp(13.2, -36.0, Body, 0.02, 0.07, 0.3, 0.3),
        BreathRun => lp(8.9, -21.0, Body, 0.05, 0.10, 0.15, 0.2),
        ReverseSwell => Spec { looped: false, len: 4.0, level: -10.0, bus: Fx, hall: 0.0, room: 0.0, fade: (0.0, 0.0) },
        Thunder => one(9.0, -23.0, 0.04, 0.0),
        TorchClick => one(0.22, -37.0, 0.05, 0.12),
        TorchFlicker => one(1.5, -33.0, 0.07, 0.12),
        StepGrass => one(0.8, -24.0, 0.0, 0.0),
        StepWet => one(0.85, -26.0, 0.24, 0.05),
        StepTile => one(0.62, -28.0, 0.24, 0.05),
        StepRun => one(0.6, -18.0, 0.26, 0.05),
        DoorCreak => one(3.4, -25.0, 0.30, 0.05),
        DoorSlam => one(2.6, -8.7, 0.42, 0.05),
        WheelSqueak => one(3.6, -29.0, 0.34, 0.05),
        LampOn => one(1.9, -27.0, 0.26, 0.05),
        LampOff => one(1.7, -15.0, 0.36, 0.05),
        LampBurst => one(2.4, -10.0, 0.30, 0.05),
        Stinger => one(5.6, -8.2, 0.16, 0.0),
        SubDrop => one(3.6, -19.0, 0.04, 0.0),
        SheetRustle => one(1.5, -36.0, 0.10, 0.15),
        BedCreak => one(2.4, -31.0, 0.20, 0.15),
        WaterRipple => one(2.8, -34.0, 0.30, 0.10),
        WaterDrop => one(1.1, -29.0, 0.55, 0.05),
        MetalGroan => one(5.0, -25.0, 0.40, 0.0),
        TvOff => one(2.0, -22.0, 0.04, 0.22),
        TvOn => one(2.4, -25.0, 0.04, 0.20),
        StringScrape => one(2.6, -14.0, 0.25, 0.0),
        Gasp => Spec { bus: Body, ..one(0.9, -23.0, 0.08, 0.10) },
        PaperFlutter => one(1.9, -33.0, 0.18, 0.10),
        SheetPull => one(1.7, -21.0, 0.0, 0.08),
        Silence => Spec { bus: Fx, ..one(1.0, -120.0, 0.0, 0.0) },
    }
}

/// One sound at 48 kHz. `dur` > 0 sets the length of a loop (which then repeats without a seam) or stretches the
/// sounds that can be stretched (creak, groan, squeak, scrape, sheet, thunder, swell); 0 asks for the natural length.
/// The same arguments always give the same samples; every seed gives a different take.
pub fn synth(sfx: Sfx, dur: f32, seed: u32) -> Stereo {
    use Sfx::*;
    let sp = spec(sfx);
    let d = if dur > 0.0 { dur.max(0.25) } else { sp.len };
    let n = dsp::sm(d);
    let r = &mut Rng::new(seed.wrapping_mul(0x9e37_79b1) ^ (sfx as u32 + 1).wrapping_mul(0x85eb_ca6b));
    let mut x = match sfx {
        RainOutside => weather::rain_outside(n, r),
        RainInside => weather::rain_inside(n, r),
        Wind => weather::wind(n, r),
        RoomTone => weather::room_tone(n, r),
        CorridorTone => weather::corridor_tone(n, r),
        WaterDrips => weather::drips(n, r),
        TvStatic => music::tv_static(n, r),
        LampBuzz => foley::lamp_buzz(n, r),
        Drone => music::drone(n, r),
        DroneHigh => music::drone_high(n, r),
        Whispers => voice::whispers(n, r),
        HeartBeat => voice::heart(n, r),
        Breath => voice::breath(n, r),
        BreathRun => voice::breath_run(n, r),
        CleanHum => music::clean_hum(n, r),
        GurneyRoll => foley::gurney(n, r),
        ReverseSwell => music::reverse_swell(n, r),
        Thunder => weather::thunder(d.max(3.0), r),
        TorchClick => foley::torch_click(r),
        TorchFlicker => foley::torch_flicker(r),
        StepGrass => foley::step_grass(r),
        StepWet => foley::step_wet(r),
        StepTile => foley::step_tile(r),
        StepRun => foley::step_run(r),
        DoorCreak => foley::door_creak(d.max(0.8), r),
        DoorSlam => foley::door_slam(r),
        WheelSqueak => foley::wheel_squeak(d.max(1.0), r),
        LampOn => foley::lamp_on(r),
        LampOff => foley::lamp_off(r),
        LampBurst => foley::lamp_burst(r),
        Stinger => music::stinger(r),
        SubDrop => music::sub_drop(r),
        SheetRustle => foley::sheet_rustle(r),
        BedCreak => foley::bed_creak(r),
        WaterRipple => weather::ripple(r),
        WaterDrop => weather::water_drop(r),
        MetalGroan => foley::metal_groan(d.max(1.5), r),
        TvOff => foley::tv_off(r),
        TvOn => foley::tv_on(r),
        StringScrape => music::string_scrape(d.max(0.8), r),
        Gasp => voice::gasp(r),
        PaperFlutter => foley::paper(r),
        SheetPull => foley::sheet_pull(d.max(0.8), r),
        Silence => return Stereo::new(n),
    };
    // no offset, nothing below hearing, no step at either end
    for c in [&mut x.l, &mut x.r] {
        if sp.looped {
            let m = c.iter().map(|v| *v as f64).sum::<f64>() / n as f64;
            c.iter_mut().for_each(|v| *v -= m as f32);
        } else {
            dsp::highpass(c, 22.0);
            let k = dsp::sm(0.0025);
            c.iter_mut().rev().take(k).enumerate().for_each(|(i, v)| *v *= i as f32 / k as f32);
            c.iter_mut().take(24).enumerate().for_each(|(i, v)| *v *= i as f32 / 24.0);
        }
    }
    let now = if sp.looped { loud::windows(&x, x.secs()).into_iter().fold(-120.0, f32::max) } else { loud::max_loudness(&x, 0.1) };
    x.scale(dsp::db(sp.level - now).min(0.89 / x.peak().max(1e-9)));
    x
}

/// 24-bit PCM WAV file image.
pub fn wav(x: &Stereo) -> Vec<u8> {
    let bytes = x.len() as u32 * 6;
    let mut o = Vec::with_capacity(44 + bytes as usize);
    o.extend(b"RIFF");
    o.extend((36 + bytes).to_le_bytes());
    o.extend(b"WAVEfmt ");
    o.extend(16u32.to_le_bytes());
    o.extend([1, 0, 2, 0]);
    o.extend((SR as u32).to_le_bytes());
    o.extend((SR as u32 * 6).to_le_bytes());
    o.extend([6, 0, 24, 0]);
    o.extend(b"data");
    o.extend(bytes.to_le_bytes());
    for v in x.interleaved() {
        o.extend(&((v.clamp(-1.0, 1.0) * 8388607.0).round() as i32).to_le_bytes()[..3]);
    }
    o
}
