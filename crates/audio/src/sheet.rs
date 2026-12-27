//! A stand-in cue sheet that follows the timeline in DESIGN.md. Used for tuning the balance and by the tests;
//! the film's own sheet is `world::film::cues()`.
use world::film::{Cue, Sfx, Sfx::*};

pub const LENGTH: f32 = 180.0;

#[rustfmt::skip]
pub fn cues() -> Vec<Cue> {
    let mut v = vec![];
    let mut c = |t: f32, sfx: Sfx, dur: f32, gain: f32, pan: f32| v.push(Cue { t, sfx, dur, gain, pan });
    // regular walking, left foot, right foot
    fn walk(c: &mut impl FnMut(f32, Sfx, f32, f32, f32), s: Sfx, a: f32, b: f32, gap: f32) {
        let mut t = a;
        let mut k = 0;
        while t < b {
            c(t + 0.03 * ((k * 7919) % 11) as f32 / 11.0, s, 0.0, 0.85 + 0.03 * ((k * 31) % 9) as f32, if k % 2 == 0 { -0.12 } else { 0.12 });
            t += gap;
            k += 1;
        }
    }
    // black, exterior
    c(0.0, RainOutside, 22.3, 1.0, 0.0);
    c(0.0, Wind, 23.0, 0.9, 0.0);
    c(1.6, Thunder, 0.0, 1.0, -0.3);
    c(5.5, TorchClick, 0.0, 1.0, 0.1);
    walk(&mut c, StepGrass, 6.5, 19.4, 0.66);
    c(7.0, Breath, 14.5, 0.8, 0.0);
    c(9.0, Drone, 14.5, 0.8, 0.0);
    c(13.4, DroneHigh, 2.6, 1.0, 0.2);
    c(14.0, LampOn, 0.0, 0.3, 0.25);
    c(14.3, HeartBeat, 6.0, 0.8, 0.0);
    c(15.2, LampOff, 0.0, 0.25, 0.25);
    c(20.0, DoorCreak, 0.0, 1.0, 0.0);
    c(17.0, Thunder, 0.0, 0.6, 0.5);
    // lobby
    c(22.0, RainInside, 44.0, 1.0, 0.0);
    c(22.0, RoomTone, 20.0, 1.0, 0.0);
    c(22.0, Wind, 20.0, 0.35, 0.0);
    c(22.0, WaterDrips, 20.0, 0.7, 0.0);
    walk(&mut c, StepTile, 22.6, 33.5, 0.70);
    c(24.0, Breath, 14.0, 0.7, 0.0);
    c(28.5, PaperFlutter, 0.0, 0.9, -0.5);
    c(31.0, Drone, 11.0, 0.9, 0.0);
    c(34.5, DroneHigh, 5.6, 0.9, 0.0);
    c(36.0, WheelSqueak, 3.8, 1.0, 0.1);
    c(39.7, Silence, 0.7, 1.0, 0.0);
    c(40.5, DoorSlam, 0.0, 1.0, 0.0);
    c(40.95, Gasp, 0.0, 0.9, 0.0);
    // corridor
    c(42.0, CorridorTone, 24.0, 1.0, 0.0);
    c(42.0, WaterDrips, 24.0, 1.0, 0.0);
    walk(&mut c, StepWet, 42.8, 46.5, 0.74);
    walk(&mut c, StepTile, 46.7, 53.8, 0.74);
    c(43.0, Breath, 14.8, 0.9, 0.0);
    c(48.0, Drone, 18.0, 1.0, 0.0);
    c(52.0, TorchFlicker, 0.0, 1.0, 0.15);
    c(55.0, LampOn, 0.0, 1.0, 0.0);
    c(55.0, LampBuzz, 1.5, 1.0, 0.0);
    c(56.5, LampOff, 0.0, 0.8, 0.0);
    c(57.2, Silence, 0.7, 1.0, 0.0);
    c(58.0, Stinger, 0.0, 1.0, 0.0);
    c(58.0, LampOn, 0.0, 1.0, 0.0);
    c(58.42, LampOff, 0.0, 1.0, 0.0);
    c(58.6, HeartBeat, 9.0, 1.0, 0.0);
    c(58.9, BreathRun, 3.4, 0.7, 0.0);
    c(60.4, MetalGroan, 0.0, 0.8, -0.4);
    c(62.0, DoorCreak, 3.8, 1.0, 0.5);
    c(62.0, Whispers, 4.6, 0.8, 0.0);
    // ward
    c(66.0, RainInside, 24.0, 1.1, 0.0);
    c(66.0, Wind, 24.0, 0.5, 0.0);
    c(66.0, RoomTone, 24.0, 1.0, 0.0);
    walk(&mut c, StepTile, 66.8, 71.0, 0.80);
    c(66.0, Drone, 23.0, 0.9, 0.0);
    c(70.6, BedCreak, 0.0, 1.0, -0.3);
    c(71.0, Breath, 9.0, 1.0, -0.3);
    c(73.5, SheetRustle, 0.0, 1.0, -0.3);
    c(77.0, ReverseSwell, 3.6, 0.7, 0.0);
    c(80.6, SubDrop, 0.0, 1.0, 0.0);
    c(80.6, DroneHigh, 7.4, 1.4, 0.0);
    c(82.0, MetalGroan, 5.0, 0.9, 0.2);
    c(87.3, Silence, 0.7, 1.0, 0.0);
    c(88.0, SheetRustle, 0.0, 1.0, -0.2);
    c(88.1, SubDrop, 0.0, 0.8, 0.0);
    // hydro
    c(90.0, WaterDrips, 22.0, 1.4, 0.0);
    c(90.0, CorridorTone, 22.0, 0.9, 0.0);
    walk(&mut c, StepWet, 90.6, 95.0, 0.80);
    c(92.0, Drone, 20.0, 0.8, 0.0);
    c(97.0, WaterDrop, 0.0, 1.0, 0.0);
    c(97.2, WaterRipple, 0.0, 1.0, 0.0);
    c(99.0, MetalGroan, 0.0, 0.7, 0.5);
    c(102.0, LampBuzz, 6.0, 0.6, 0.0);
    c(102.0, Whispers, 6.4, 1.2, 0.0);
    c(101.6, DroneHigh, 7.0, 1.4, 0.0);
    c(103.0, HeartBeat, 9.0, 1.0, 0.0);
    c(108.1, WaterRipple, 0.0, 1.1, -0.2);
    c(110.2, TorchFlicker, 0.0, 1.0, 0.15);
    c(111.5, TorchClick, 0.0, 1.0, 0.1);
    // twist
    c(112.0, CorridorTone, 22.0, 1.3, 0.0);
    c(112.0, Drone, 22.0, 1.3, 0.0);
    c(112.0, Breath, 14.0, 1.0, 0.0);
    walk(&mut c, StepTile, 113.0, 125.0, 0.85);
    c(113.0, MetalGroan, 6.0, 1.1, -0.5);
    c(115.5, PaperFlutter, 0.0, 1.0, 0.6);
    c(119.0, MetalGroan, 5.0, 1.0, 0.5);
    c(119.5, PaperFlutter, 0.0, 1.0, -0.6);
    c(118.0, DroneHigh, 16.0, 1.2, 0.0);
    c(126.0, StringScrape, 0.0, 0.8, 0.0);
    c(126.3, SubDrop, 0.0, 0.9, 0.0);
    c(127.0, DoorCreak, 4.0, 0.8, 0.0);
    c(129.8, ReverseSwell, 4.2, 0.8, 0.0);
    // dayroom
    c(134.0, TvStatic, 17.5, 1.0, 0.0);
    c(134.0, RoomTone, 22.0, 1.2, 0.0);
    walk(&mut c, StepTile, 134.8, 139.5, 0.85);
    c(137.0, Drone, 17.0, 0.9, 0.0);
    c(139.0, HeartBeat, 16.0, 1.0, 0.0);
    c(141.5, Whispers, 4.4, 0.7, 0.0);
    c(146.0, StringScrape, 1.6, 0.8, 0.0);
    c(147.0, Breath, 9.0, 1.1, 0.0);
    c(148.5, Silence, 0.5, 0.7, 0.0);
    c(149.0, Stinger, 0.0, 1.0, 0.0);
    c(151.5, TvOff, 0.0, 1.0, 0.0);
    c(151.9, Silence, 1.0, 1.0, 0.0);
    c(153.0, SubDrop, 0.0, 0.9, 0.0);
    c(153.0, SheetRustle, 0.0, 1.2, 0.0);
    c(154.5, TorchClick, 0.0, 1.0, 0.1);
    // the run
    c(156.0, Stinger, 0.0, 0.7, 0.0);
    c(156.0, CorridorTone, 11.0, 1.4, 0.0);
    c(156.0, Drone, 11.0, 1.6, 0.0);
    walk(&mut c, StepRun, 156.2, 166.8, 0.34);
    c(156.0, BreathRun, 11.0, 1.0, 0.0);
    c(156.0, HeartBeat, 11.0, 1.2, 0.0);
    for (i, t) in [157.0, 158.1, 159.1, 160.0, 160.8, 161.5, 162.1].into_iter().enumerate() {
        c(t, LampOff, 0.0, 0.7 + 0.06 * i as f32, 0.0);
    }
    c(162.8, LampBurst, 0.0, 1.0, 0.1);
    c(162.4, ReverseSwell, 4.6, 1.1, 0.0);
    c(167.0, Silence, 0.4, 1.0, 0.0);
    // clean, title
    c(167.0, CleanHum, 8.0, 1.0, 0.0);
    c(167.0, GurneyRoll, 8.0, 0.9, 0.0);
    c(167.6, Breath, 6.0, 0.8, 0.0);
    c(173.4, SheetPull, 1.7, 1.0, 0.0);
    c(175.1, SubDrop, 0.0, 0.8, 0.0);
    c(175.0, RoomTone, 5.0, 1.0, 0.0);
    c(177.4, WaterDrop, 0.0, 0.8, 0.0);
    v
}
