//! Bodies: whispers, talk without words, breath, heart.
use crate::dsp::*;
use std::f32::consts::{PI, TAU};
use world::noise::{Rng, smoothstep};

/// Samples per control step.
const CR: usize = 96;

/// Where the mouth is heading.
#[derive(Clone, Copy, Default)]
struct Mouth {
    f: [f32; 4],
    /// Level of the vowel and of the fricative.
    vow: f32,
    fric: f32,
    fc: f32,
    pitch: f32,
}
const VOWELS: [[f32; 4]; 7] = [
    [860.0, 1380.0, 2750.0, 3750.0],
    [640.0, 1950.0, 2750.0, 3850.0],
    [400.0, 2400.0, 3150.0, 3950.0],
    [600.0, 1020.0, 2650.0, 3600.0],
    [430.0, 880.0, 2450.0, 3500.0],
    [600.0, 1500.0, 2600.0, 3700.0],
    [760.0, 1720.0, 2600.0, 3800.0],
];

/// One speaker of a language that does not exist. `voiced` 0 whispers, 1 talks. `pace` 1 = conversation.
pub fn speaker(n: usize, r: &mut Rng, voiced: f32, pace: f32) -> Vec<f32> {
    let frames = n / CR + 2;
    let size = r.range(0.92, 1.12);
    let pitch0 = r.range(95.0, 190.0);
    let mut tr: Vec<Mouth> = Vec::with_capacity(frames + 200);
    let hold = |tr: &mut Vec<Mouth>, m: Mouth, t: f32| tr.extend(std::iter::repeat_n(m, (t / pace * SR / CR as f32).max(1.0) as usize));
    hold(&mut tr, Mouth { f: VOWELS[5], fc: 3000.0, pitch: pitch0, ..Default::default() }, r.range(0.05, 0.9));
    while tr.len() < frames {
        let syl = 2 + r.below(8);
        let mut last = VOWELS[5];
        for s in 0..syl {
            let u = s as f32 / syl as f32;
            let stress = if r.chance(0.35) { 1.0 } else { r.range(0.35, 0.7) };
            let v = VOWELS[r.below(7)].map(|f| f * size * r.range(0.95, 1.05));
            let pitch = pitch0 * (1.12 - 0.25 * u + 0.12 * stress) * r.range(0.96, 1.04);
            let m = |vow: f32, fric: f32, fc: f32| Mouth { f: v, vow, fric, fc, pitch };
            let quiet = Mouth { f: last, ..m(0.0, 0.0, 3000.0) };
            // consonant
            match r.below(11) {
                0 | 1 => hold(&mut tr, Mouth { f: last, ..m(0.0, 0.75, r.range(5600.0, 7400.0)) }, r.range(0.07, 0.15)),
                2 => hold(&mut tr, m(0.04, 0.70, r.range(2700.0, 3600.0)), r.range(0.07, 0.13)),
                3 => hold(&mut tr, m(0.05, 0.22, 7800.0), r.range(0.05, 0.10)),
                4 | 5 => {
                    hold(&mut tr, quiet, 0.045);
                    hold(&mut tr, m(0.0, 1.5, 4300.0), 0.010);
                    hold(&mut tr, m(0.25, 0.10, 4300.0), 0.025);
                }
                6 => {
                    hold(&mut tr, quiet, 0.05);
                    hold(&mut tr, m(0.0, 1.4, v[1] * 1.15), 0.014);
                    hold(&mut tr, m(0.30, 0.1, 2200.0), 0.03);
                }
                7 => {
                    hold(&mut tr, quiet, 0.05);
                    hold(&mut tr, m(0.2, 0.7, 900.0), 0.010);
                }
                8 => hold(&mut tr, m(0.35, 0.0, 3000.0), 0.05),
                _ => hold(&mut tr, Mouth { f: [380.0, 1250.0, 2300.0, 3400.0], ..m(0.22, 0.0, 3000.0) }, 0.055),
            }
            // vowel, sometimes sliding into another
            let slow = if s + 1 == syl { 1.7 } else { 1.0 };
            let len = r.range(0.05, 0.12) * (0.7 + 0.6 * stress) * slow;
            hold(&mut tr, m(stress * (1.0 - 0.35 * u), 0.0, 3000.0), len);
            if r.chance(0.4) {
                last = VOWELS[r.below(7)].map(|f| f * size);
                hold(&mut tr, Mouth { f: last, ..m(stress * 0.7 * (1.0 - 0.35 * u), 0.0, 3000.0) }, len * 0.7);
            } else {
                last = v;
            }
        }
        // breath between phrases, now and then audible
        let gap = r.range(0.22, 0.9);
        let m = Mouth { f: [700.0, 1700.0, 2900.0, 3900.0], fc: 3000.0, pitch: pitch0, ..Default::default() };
        hold(&mut tr, m, gap * 0.4);
        hold(&mut tr, Mouth { vow: if voiced < 0.5 && r.chance(0.5) { 0.22 } else { 0.0 }, ..m }, gap * 0.6);
    }
    let mut cur = tr[0];
    let mut form = [Svf::new(1000.0, 8.0); 4];
    let (mut fr, mut ftop, mut tilt) = (Svf::new(3000.0, 1.5), Svf::new(1500.0, 0.7), Svf::new(700.0, 0.6));
    let (mut ph, seed) = (0.0f32, r.u());
    let ease = |t: f32| 1.0 - (-(CR as f32) / (t * SR)).exp();
    let (kv, kf, kq) = (ease(0.012), ease(0.022), ease(0.0035));
    let (mut vow, mut fric) = (0.0, 0.0);
    (0..n).map(|i| {
        let t = i as f32 / SR;
        if i % CR == 0 {
            let m = &tr[i / CR];
            for k in 0..4 {
                cur.f[k] += (m.f[k] - cur.f[k]) * kf;
                form[k].set(cur.f[k], cur.f[k] / [110.0, 130.0, 190.0, 260.0][k]);
            }
            cur.vow += (m.vow - cur.vow) * kv;
            cur.fric += (m.fric - cur.fric) * kq;
            cur.fc += (m.fc - cur.fc) * 0.5;
            cur.pitch += (m.pitch - cur.pitch) * kf * 0.5;
            fr.set(cur.fc, if cur.fc > 4000.0 { 1.6 } else { 2.6 });
        }
        // glide between control steps
        vow += (cur.vow - vow) * 0.02;
        fric += (cur.fric - fric) * 0.05;
        let w = white(r);
        let src = if voiced > 0.0 {
            let dp = cur.pitch * (1.0 + 0.015 * wob(t, 6.0, seed)) / SR;
            ph = (ph + dp).fract();
            tilt.lp(saw(ph, dp)) * 1.4 * voiced + w * (1.0 - 0.8 * voiced) * 0.5
        } else {
            w
        };
        let v: f32 = form.iter_mut().zip([0.55, 1.0, 0.75, 0.5]).map(|(f, a)| f.bp(src) * a).sum();
        v * vow + ftop.hp(fr.bp(w)) * fric * 0.55
    }).collect()
}

/// Voices at the edge of hearing that pass from ear to ear.
pub fn whispers(n: usize, r: &mut Rng) -> Stereo {
    let m = n + spare(n);
    let dur = n as f32 / SR;
    let mut out = Stereo::new(n);
    for k in 0..3 {
        let mut x = speaker(m, r, 0.0, [0.95, 1.2, 0.8][k]);
        highpass(&mut x, 260.0);
        let x = seam(x, n);
        let (s, far) = (r.u(), [0.0, 0.45, 0.75][k]);
        let g = [1.0, 0.45, 0.28][k];
        // distance dulls the voice, the head shadows the far ear and delays it
        let (mut air, mut sl, mut sr) = (Svf::new(9500.0 - 7000.0 * far, 0.6), Svf::new(9000.0, 0.5), Svf::new(9000.0, 0.5));
        let mut line = vec![0.0f32; 64];
        let mut near = Svf::new(230.0, 0.8);
        for lap in 0..2 {
            for i in 0..n {
                let t = i as f32 / SR;
                if i % 32 == 0 {
                    let p = pan_path(t, dur, s, k);
                    sl.set(11000.0 * (1.0 - 0.75 * p.max(0.0)), 0.5);
                    sr.set(11000.0 * (1.0 + 0.75 * p.min(0.0)), 0.5);
                }
                let p = pan_path(t, dur, s, k);
                let close = 0.55 + 0.45 * wob_loop(t, dur, 0.35, s + 3);
                let v = air.lp(x[i]);
                line[i & 63] = v + near.lp(v) * 0.7 * close;
                let tap = |d: f32| { let j = i + 64 - d as usize; let f = d.fract(); line[j & 63] * (1.0 - f) + line[(j + 63) & 63] * f };
                let (a, b) = (sl.lp(tap(14.0 + 14.0 * p)), sr.lp(tap(14.0 - 14.0 * p)));
                if lap == 1 {
                    let q = (p + 1.0) * PI * 0.25;
                    out.l[i] += a * q.cos() * g * close;
                    out.r[i] += b * q.sin() * g * close;
                }
            }
        }
    }
    out
}
fn pan_path(t: f32, dur: f32, s: u32, k: usize) -> f32 {
    (1.25 * wob_loop(t, dur, 0.33 + 0.08 * k as f32, s)).clamp(-0.98, 0.98)
}

/// How a breath is drawn.
#[derive(Clone, Copy)]
pub struct Air {
    pub dur: f32,
    pub inhale: bool,
    pub gain: f32,
    /// 0 calm .. 1 torn open mouth.
    pub force: f32,
    /// Shiver of the chest, 0..1.
    pub shake: f32,
    /// Vocal cords catching, 0..1.
    pub voice: f32,
}
/// One breath: turbulent noise through throat and mouth.
pub fn breath_stroke(a: Air, r: &mut Rng) -> Stereo {
    let n = sm(a.dur + 0.05);
    let form: [(f32, f32, f32); 5] = if a.inhale {
        [(560.0, 4.0, 0.30), (1520.0, 4.5, 0.85), (2450.0, 5.0, 0.80), (3700.0, 4.0, 0.42), (6200.0, 2.0, 0.14)]
    } else {
        [(620.0, 3.0, 1.0), (1180.0, 4.0, 0.95), (2150.0, 5.0, 0.45), (3300.0, 4.0, 0.25), (5600.0, 2.0, 0.12)]
    };
    let k = r.range(0.95, 1.06);
    let mut out = Stereo::new(n);
    let (s, shaker) = (r.u(), r.range(7.0, 10.5));
    let common = r.u();
    for (c, ch) in [&mut out.l, &mut out.r].into_iter().enumerate() {
        let (mut q, mut own) = (Rng::new(common), Rng::new(common + 1 + c as u32));
        let mut f = form.map(|(f, q, g)| (Svf::new(f * k, q), f * k, q, g * (0.8 + 0.2 * a.force)));
        let (mut wide, mut low, mut top, mut ph) = (Svf::new(1900.0, 0.35), Svf::new(900.0, 0.6), Svf::new(if a.inhale { 6500.0 } else { 5000.0 }, 0.6), 0.0f32);
        let mut e = 0.0;
        for (i, v) in ch.iter_mut().enumerate() {
            let t = i as f32 / SR;
            let u = (t / a.dur).min(1.0);
            if i % 64 == 0 {
                // inhales swell and stop short; exhales start at once and sink
                let shape = if a.inhale { smoothstep(0.0, 0.55, u).powf(1.2) * (1.0 - smoothstep(0.86, 1.0, u)) } else { smoothstep(0.0, 0.12, u) * (1.0 - u).powf(1.3 - 0.4 * a.force) * (1.0 - smoothstep(0.9, 1.0, u)) };
                let tremble = 1.0 - a.shake * (0.30 + 0.30 * (TAU * shaker * t + 2.0 * wob(t, 3.0, s)).sin());
                e = a.gain * shape * tremble * (1.0 + 0.16 * wob(t, 17.0, s + 1) + 0.10 * wob(t, 41.0, s + 2));
                let slide = if a.inhale { 0.92 + 0.16 * u } else { 1.05 - 0.13 * u };
                for (j, x) in f.iter_mut().enumerate() {
                    x.0.set(x.1 * slide * (1.0 + 0.03 * wob(t, 5.0, s + 5 + j as u32)), x.2);
                }
            }
            let w = 0.88 * white(&mut q) + 0.42 * white(&mut own);
            let mut y: f32 = f.iter_mut().map(|x| x.0.bp(w) * x.3).sum::<f32>() + (0.08 + 0.10 * a.force) * wide.bp(w);
            if a.voice > 0.0 {
                let hz = if a.inhale { 210.0 + 190.0 * u } else { 165.0 - 45.0 * u } * (1.0 + 0.05 * wob(t, 24.0, s + 9));
                ph = (ph + hz / SR).fract();
                let g = low.lp(saw(ph, hz / SR)) * (0.6 + 0.4 * wob(t, 33.0, s + 10)).max(0.0);
                y += a.voice * (g * 0.5 + 0.5 * f[1].0.bp(g)) * smoothstep(0.15, 0.4, u) * (1.0 - smoothstep(0.5, 0.85, u));
            }
            *v = top.lp(y) * e;
        }
    }
    out
}
/// Put a breath into a loop.
fn blow(out: &mut Stereo, at: f32, x: &Stereo) {
    let n = out.len();
    let i0 = sm(at.rem_euclid(n as f32 / SR));
    for i in 0..x.len() {
        let j = (i0 + i) % n;
        out.l[j] += x.l[i];
        out.r[j] += x.r[i];
    }
}

/// The explorer trying to breathe quietly.
pub fn breath(n: usize, r: &mut Rng) -> Stereo {
    let dur = n as f32 / SR;
    let k = (dur / 3.3).round().max(1.0);
    let cyc = dur / k;
    let mut out = Stereo::new(n);
    for i in 0..k as usize {
        let t = (i as f32 + 0.03 * r.gauss()) * cyc;
        let g = r.range(0.75, 1.1);
        let inh = Air { dur: cyc * r.range(0.31, 0.37), inhale: true, gain: 0.5 * g, force: 0.15, shake: 0.18, voice: 0.0 };
        let exh = Air { dur: cyc * r.range(0.42, 0.5), inhale: false, gain: 0.62 * g, force: 0.1, shake: r.range(0.35, 0.8), voice: 0.0 };
        blow(&mut out, t, &breath_stroke(inh, r));
        blow(&mut out, t + cyc * r.range(0.40, 0.44), &breath_stroke(exh, r));
        if r.chance(0.5) {
            // lips part, or a dry swallow
            let mut x = vec![0.0; sm(0.05)];
            puff(&mut x, 0.0, 0.0004, 0.006, r.range(1800.0, 3200.0), 2.0, 0.12, r);
            puff(&mut x, r.range(0.012, 0.03), 0.0004, 0.004, 4200.0, 2.0, 0.08, r);
            out.put(sm((t + cyc * 0.985).rem_euclid(dur)) % n, &x, 0.8, 0.05);
        }
    }
    out
}

/// Running for one's life: torn, open-mouthed, never even.
pub fn breath_run(n: usize, r: &mut Rng) -> Stereo {
    let dur = n as f32 / SR;
    let k = (dur / 0.74).round().max(1.0);
    let cyc = dur / k;
    let mut out = Stereo::new(n);
    for i in 0..k as usize {
        let t = (i as f32 + 0.05 * r.gauss()) * cyc;
        let g = r.range(0.7, 1.12);
        let inh = Air { dur: cyc * r.range(0.40, 0.47), inhale: true, gain: 0.62 * g, force: 0.9, shake: 0.12, voice: if r.chance(0.3) { r.range(0.1, 0.35) } else { 0.0 } };
        let exh = Air { dur: cyc * r.range(0.50, 0.60), inhale: false, gain: 0.95 * g, force: 1.0, shake: 0.25, voice: if r.chance(0.45) { r.range(0.2, 0.7) } else { 0.05 } };
        blow(&mut out, t, &breath_stroke(inh, r));
        blow(&mut out, t + cyc * 0.46, &breath_stroke(exh, r));
    }
    out
}

/// A sudden breath in, caught in the throat.
pub fn gasp(r: &mut Rng) -> Stereo {
    let d = r.range(0.42, 0.55);
    let mut out = Stereo::new(sm(d + 0.4));
    let x = breath_stroke(Air { dur: d, inhale: true, gain: 0.9, force: 1.0, shake: 0.06, voice: r.range(0.35, 0.6) }, r);
    blow(&mut out, 0.0, &x);
    // glottis shuts
    let mut c = vec![0.0; sm(0.12)];
    knock(&mut c, 0.0, 0.004, 12.0);
    let mut c = Body::new(&[(190.0, 0.05, 0.03), (430.0, 0.03, 0.02), (1100.0, 0.02, 0.012)], 0.05, r).ring(&c);
    puff(&mut c, 0.0, 0.0008, 0.018, 1500.0, 1.5, 0.12, r);
    out.put(sm(d * 0.97), &c, 0.8, 0.0);
    out
}

/// Heart heard from inside the chest: closing of the big valves, then of the small ones.
pub fn heart(n: usize, r: &mut Rng) -> Stereo {
    let dur = n as f32 / SR;
    let k = (dur / 0.70).round().max(1.0);
    let cyc = dur / k;
    let mut x = vec![0.0f32; n];
    let mut out = Stereo::new(n);
    for i in 0..k as usize {
        let t = (i as f32 + 0.02 * r.gauss()) * cyc;
        let g = r.range(0.88, 1.08);
        for (dt, a, f, d, w) in [(0.0, 1.0, 47.0, 0.17, 0.013), (0.29, 0.62, 66.0, 0.11, 0.009)] {
            let mut e = vec![0.0; sm(0.6)];
            let l = if dt == 0.0 { [0.0, 0.028] } else { [0.0, 0.017] };
            knock(&mut e, 0.0, w, 900.0 * a * g);
            knock(&mut e, l[1] * r.range(0.9, 1.1), w * 0.8, 520.0 * a * g);
            let mut chest = Body::new(&[(f, d, 0.0040), (f * 1.62, d * 0.9, 0.0045), (f * 2.7, d * 0.6, 0.0065), (f * 4.3, d * 0.4, 0.0075), (f * 7.0, d * 0.25, 0.0050)], 0.02, r);
            let mut y = chest.ring(&e);
            // ribs and tissue rub a little
            puff(&mut y, 0.004, 0.008, 0.07, 230.0, 0.8, 0.30 * a * g, r);
            y.iter_mut().for_each(|v| *v = (*v * 1.3).tanh() * 0.85);
            let at = sm((t + dt * cyc / 0.70).rem_euclid(dur));
            for (j, v) in y.iter().enumerate() {
                x[(at + j) % n] += v;
            }
        }
        // blood rushing past the ears after each beat
        let mut b = vec![0.0; sm(0.34)];
        let mut f = [Svf::new(320.0, 0.8), Svf::new(150.0, 0.7)];
        for (j, v) in b.iter_mut().enumerate() {
            let u = j as f32 / SR / 0.34;
            let w = white(r);
            *v = (f[0].bp(w) + f[1].bp(w)) * (PI * u).sin().powi(2) * 0.05 * g;
        }
        out.put(sm((t + 0.07).rem_euclid(dur)) % n, &b, 1.0, 0.25 * if i % 2 == 0 { 1.0 } else { -1.0 });
    }
    let mut lp = Svf::new(420.0, 0.6);
    filter_loop(&mut x, |v| lp.lp(v));
    out.add(&Stereo::mono(x), 0.8);
    out
}
