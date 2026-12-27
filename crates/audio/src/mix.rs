//! From cue sheet to finished soundtrack: placement, rooms, ducking, bus compression, loudness, limiting.
use crate::dsp::*;
use crate::loud::{compress, envelope, integrated, limit, limit_known, windows};
use crate::space::{Space, reverb};
use crate::{Bus, spec, synth};
use std::f32::consts::{FRAC_PI_2, FRAC_PI_4};
use world::film::{Cue, Sfx};
use world::noise::hash;

/// Loudness and ceiling of the finished mix.
pub const TARGET: f32 = -16.0;
pub const CEILING: f32 = -1.0;
/// Length of the crossfade when an edit jumps.
const JUMP: f32 = 0.45;
/// How long a one-shot may ring across a cut.
const RING: f32 = 1.3;
/// Samples per step of the ducking curves.
const STEP: usize = 64;

/// A stretch of one synthesised sound on the output timeline.
struct Clip {
    cue: usize,
    /// Output time, offset into the sound, longest length, fades.
    at: f32,
    skip: f32,
    len: f32,
    fade: (f32, f32),
}

/// The whole film: `length` seconds.
pub fn mix(cues: &[Cue], length: f32) -> Stereo {
    mix_edit(cues, &[(0.0, length)])
}

/// A shorter version made of the given time ranges, in order. Beds and score crossfade over each jump, single sounds
/// ring on for a moment, and the rooms, the compressor and the loudness are worked out afresh.
pub fn mix_edit(cues: &[Cue], ranges: &[(f32, f32)]) -> Stereo {
    let mut clips = vec![];
    // cue as heard in the edit: (output time, cue), for the ducking
    let mut marks: Vec<(f32, Cue)> = vec![];
    let mut o = 0.0;
    for (k, &(a, b)) in ranges.iter().enumerate() {
        let joined = |i: usize| i > 0 && i < ranges.len() && (ranges[i].0 - ranges[i - 1].1).abs() < 1e-3;
        let (pre, post) = (if k > 0 && !joined(k) { JUMP * 0.5 } else { 0.0 }, if k + 1 < ranges.len() && !joined(k + 1) { JUMP * 0.5 } else { 0.0 });
        for (i, c) in cues.iter().enumerate() {
            let sp = spec(c.sfx);
            let long = sp.looped || c.sfx == Sfx::ReverseSwell;
            let end = c.t + if c.dur > 0.0 { c.dur } else { sp.len };
            let here = c.t >= a && c.t < b;
            if here {
                marks.push((o + c.t - a, *c));
            }
            if c.sfx == Sfx::Silence {
                continue;
            }
            if long {
                let (s, e) = (c.t.max(a - pre), end.min(b + post));
                if e - s > 0.02 {
                    // joined ranges and the very ends need no fade of their own
                    let fi = if s <= c.t { sp.fade.0 } else if joined(k) || k == 0 { 0.0 } else { JUMP };
                    let fo = if e >= end { sp.fade.1 } else if joined(k + 1) || k + 1 == ranges.len() { 0.0 } else { JUMP };
                    clips.push(Clip { cue: i, at: o + s - a, skip: s - c.t, len: e - s, fade: (fi, fo) });
                }
            } else if here {
                let stop = if joined(k + 1) || k + 1 == ranges.len() || end <= b + RING { (f32::MAX, 0.0) } else { (b + RING - c.t, RING) };
                clips.push(Clip { cue: i, at: o + c.t - a, skip: 0.0, len: stop.0, fade: (0.0, stop.1) });
            } else if c.t < a && end > a + 0.2 && !ranges[..k].iter().any(|q| c.t >= q.0 && c.t < q.1) {
                clips.push(Clip { cue: i, at: o, skip: a - c.t, len: f32::MAX, fade: (JUMP, 0.0) });
            }
        }
        o += b - a;
    }
    render(cues, &clips, &marks, sm(o))
}

/// Gain curves of the four buses: a scare pushes the beds away, `Silence` takes the air out of the room.
fn ducks(marks: &[(f32, Cue)], n: usize) -> [Vec<f32>; 4] {
    let mut cut = std::array::from_fn(|_| vec![0.0f32; n / STEP + 2]);
    for (t, c) in marks {
        let g = c.gain.clamp(0.0, 1.0);
        // depth in dB per bus, lead, hold, release
        let (d, lead, hold, rel) = match c.sfx {
            Sfx::Stinger => ([-15.0, -8.0, -8.0, 0.0], 0.012, 0.6, 2.6),
            Sfx::DoorSlam | Sfx::LampBurst => ([-6.0, -3.0, -4.0, 0.0], 0.008, 0.15, 1.1),
            Sfx::Silence => ([-42.0, -36.0, -6.0, 0.0], 0.16, if c.dur > 0.0 { c.dur } else { 0.9 }, 1.4),
            _ => continue,
        };
        let i0 = ((t - lead).max(0.0) * SR) as usize / STEP;
        for i in i0..(((t + hold + rel) * SR) as usize / STEP + 1).min(n / STEP + 2) {
            let u = (i * STEP) as f32 / SR - t;
            let e = if u < 0.0 { 1.0 + u / lead } else if u < hold { 1.0 } else { 1.0 - world::noise::smoothstep(0.0, 1.0, (u - hold) / rel) };
            for (b, d) in cut.iter_mut().zip(d) {
                b[i] = b[i].min(d * g * e.clamp(0.0, 1.0));
            }
        }
    }
    cut.map(|b| b.into_iter().map(db).collect())
}

fn render(cues: &[Cue], clips: &[Clip], marks: &[(f32, Cue)], n: usize) -> Stereo {
    if n == 0 {
        return Stereo::default();
    }
    let duck = ducks(marks, n);
    let mut used: Vec<usize> = clips.iter().map(|c| c.cue).collect();
    used.sort_unstable();
    used.dedup();
    let (mut dry, mut hall, mut room) = (Stereo::new(n), Stereo::new(n), Stereo::new(n));
    // a few sounds at a time keeps memory flat
    for some in used.chunks(24) {
        let sounds = par(some.len(), |i| { let c = &cues[some[i]]; synth(c.sfx, c.dur, hash(some[i] as u32 * 2 + 1)) });
        for (id, x) in some.iter().zip(&sounds) {
            let (c, sp) = (&cues[*id], spec(cues[*id].sfx));
            let bus = &duck[match sp.bus { Bus::Ambience => 0, Bus::Score => 1, Bus::Body => 2, Bus::Fx => 3 }];
            // constant-power pan that folds wide sounds inwards as they move
            let p = c.pan.clamp(-1.0, 1.0);
            let ang = (p + 1.0) * FRAC_PI_4;
            let (gl, gr, w) = (c.gain * ang.cos() * std::f32::consts::SQRT_2, c.gain * ang.sin() * std::f32::consts::SQRT_2, 0.5 * p.abs());
            for clip in clips.iter().filter(|k| k.cue == *id) {
                let (at, skip) = (sm(clip.at), sm(clip.skip));
                let len = x.len().saturating_sub(skip).min((clip.len.min(1e5) * SR) as usize);
                let (fi, fo) = (sm(clip.fade.0.min(clip.len * 0.5)), sm(clip.fade.1.min(clip.len * 0.5)).min(len));
                for i in 0..len.min(n.saturating_sub(at)) {
                    let j = at + i;
                    let mut g = 1.0;
                    if i < fi {
                        g = (i as f32 / fi as f32 * FRAC_PI_2).sin();
                    }
                    if i + fo > len {
                        g *= ((len - i) as f32 / fo as f32 * FRAC_PI_2).sin();
                    }
                    let (q, f) = (j / STEP, (j % STEP) as f32 / STEP as f32);
                    g *= bus[q] + (bus[q + 1] - bus[q]) * f;
                    let (a, b) = (x.l[skip + i], x.r[skip + i]);
                    let l = (a + (b - a) * w) * gl * g;
                    let r = (b + (a - b) * w) * gr * g;
                    dry.l[j] += l;
                    dry.r[j] += r;
                    hall.l[j] += l * sp.hall;
                    hall.r[j] += r * sp.hall;
                    room.l[j] += l * sp.room;
                    room.r[j] += r * sp.room;
                }
            }
        }
    }
    let mut out = dry;
    for (x, s) in [(hall, Space::Hall), (room, Space::Room)] {
        let mut y = reverb(&x, s);
        y.l.truncate(n);
        y.r.truncate(n);
        out.add(&y, 1.0);
    }
    master(out)
}

/// 0 where the mix is nearly silent, 1 where it is in full cry, moving over a second or so. One value per `STEP`.
fn loud_parts(x: &Stereo) -> Vec<f32> {
    let w = windows(x, 0.8);
    let at = |t: f32| w[((t / 0.025).max(0.0) as usize).min(w.len() - 1)];
    let raw: Vec<f32> = (0..x.len() / STEP + 2).map(|i| world::noise::smoothstep(-32.0, -17.0, at((i * STEP) as f32 / SR - 0.4))).collect();
    // rise ahead of a hit, sink slowly after it
    let mut y = raw.clone();
    let k = |t: f32| 1.0 - (-(STEP as f32) / (t * SR)).exp();
    let (up, down) = (k(0.12), k(0.9));
    let mut v = raw[0];
    for (o, r) in y.iter_mut().zip(&raw) {
        v += (r - v) * if *r > v { up } else { down };
        *o = v;
    }
    y
}

/// Subsonic filter, glue, loudness and peak control.
fn master(mut x: Stereo) -> Stereo {
    let mut hp = [Svf::new(21.0, 0.707); 2];
    let n = x.len();
    let end = sm(0.05).min(n);
    let mut i = 0;
    x.map(|_, l, r| {
        let g = if i + end > n { (n - i) as f32 / end as f32 } else { 1.0 };
        i += 1;
        (hp[0].hp(l) * g, hp[1].hp(r) * g)
    });
    compress(&mut x, -19.0, 2.0, 0.03, 0.30);
    let now = integrated(&x);
    if now < -65.0 {
        return x;
    }
    // make-up gain goes to the loud passages; the quiet ones stay as quiet as they were written
    let need = loud_parts(&x);
    let env = envelope(&x);
    // the limiter takes a little loudness away: ask again
    let mut g = TARGET - now;
    let (mut out, mut peaks) = (x.clone(), env.clone());
    for _ in 0..8 {
        for i in 0..n {
            let (q, f) = (i / STEP, (i % STEP) as f32 / STEP as f32);
            let k = db(if g > 0.0 { g * (need[q] + (need[q + 1] - need[q]) * f) } else { g });
            (out.l[i], out.r[i], peaks[i]) = (x.l[i] * k, x.r[i] * k, env[i] * k);
        }
        limit_known(&mut out, &peaks, CEILING);
        let miss = TARGET - integrated(&out);
        if miss.abs() < 0.1 {
            break;
        }
        g += miss;
    }
    limit(&mut out, CEILING);
    out
}
