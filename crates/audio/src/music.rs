//! The score, and the two machines that play something: the television and a radio in 1962.
use crate::dsp::*;
use crate::space::tail;
use crate::voice::speaker;
use crate::weather::bed;
use std::f32::consts::{PI, TAU};
use world::noise::{Rng, lerp, smoothstep};

/// Beating cluster between 30 and 80 Hz, with breath and slow partials above it so that small speakers carry it too.
pub fn drone(n: usize, r: &mut Rng) -> Stereo {
    let dur = n as f32 / SR;
    let s = r.u();
    let k = r.range(0.96, 1.05);
    let mut out = Stereo::new(n);
    // (Hz, level, width): the lowest stay in the middle
    let low = [(30.9, 0.55, 0.0), (32.7, 0.8, 0.0), (36.7, 1.0, 0.0), (37.4, 0.8, 0.0), (41.8, 0.5, 0.1), (49.0, 0.7, 0.2), (49.9, 0.6, 0.2), (55.6, 0.4, 0.3), (65.4, 0.42, 0.4), (69.9, 0.30, 0.5), (73.7, 0.34, 0.5), (78.6, 0.18, 0.6)];
    let high = [(98.6, 0.13, 0.7), (110.7, 0.11, 0.8), (147.9, 0.10, 0.9), (155.2, 0.08, 0.9), (208.6, 0.06, 1.0), (221.4, 0.05, 1.0), (293.0, 0.035, 1.0), (311.8, 0.030, 1.0)];
    for (i, (f, a, w)) in low.into_iter().chain(high).enumerate() {
        let i = i as u32;
        let (moving, side) = (f > 90.0, if i % 2 == 0 { w } else { -w });
        let (fl, fr) = (snap(f * k, dur), snap(f * k * (1.0 + 0.0035 * w), dur));
        let (p0, p1) = (r.f(), r.f() * 0.3 * w);
        let rate = r.range(0.05, 0.13);
        let mut e = 0.0;
        let (mut a0, mut a1) = (Spin::new(fl, p0), Spin::new(fr, p0 + p1));
        for j in 0..n {
            if j % 64 == 0 {
                let v = wob_loop(j as f32 / SR, dur, rate, s + i);
                e = a * if moving { smoothstep(-0.3, 0.7, v) * 6.5 } else { 0.62 + 0.38 * v };
            }
            out.l[j] += e * (1.0 - 0.6 * side.max(0.0)) * a0.next();
            out.r[j] += e * (1.0 + 0.6 * side.min(0.0)) * a1.next();
        }
    }
    let air = bed(n, r, |c| {
        let (mut p, mut a, mut b, mut k, mut g) = (Pink::default(), Svf::new(120.0, 2.0), Svf::new(260.0, 3.0), 0u32, 0.0);
        move |t, q| {
            if k % 64 == 0 {
                a.set(105.0 + 45.0 * wob(t, 0.11, s + 90 + c as u32), 2.2);
                b.set(270.0 + 110.0 * wob(t, 0.07, s + 95), 3.5);
                g = 0.6 + 0.4 * wob(t, 0.13, s + 98);
            }
            k += 1;
            let x = p.run(q);
            (a.bp(x) + 0.55 * b.bp(x)) * g
        }
    });
    // iron under strain: saturation adds the growl
    let shape = |x: f32| (x * 0.75 + 0.2).tanh() - 0.197;
    let rate = 0.13f32.max(3.0 / dur);
    let mut g = 1.0;
    for i in 0..n {
        if i % 64 == 0 {
            // it leans in and draws back, growling as it comes
            let t = i as f32 / SR;
            g = 2f32.powf(1.15 * wob_loop(t, dur, rate, s + 50) + 0.25 * wob_loop(t, dur, 3.1 * rate, s + 51));
        }
        out.l[i] = 0.8 * shape(out.l[i] * g) + 0.55 * air.l[i] * g;
        out.r[i] = 0.8 * shape(out.r[i] * g) + 0.55 * air.r[i] * g;
    }
    out
}

/// Bowed plates and glasses: narrow bands that never hold still, tuned between the keys.
pub fn drone_high(n: usize, r: &mut Rng) -> Stereo {
    let (dur, m) = (n as f32 / SR, n + spare(n));
    let root = r.range(505.0, 560.0);
    let s = r.u();
    let mut out = Stereo::new(n);
    for (g, (ratio, a)) in [(1.0, 0.65), (1.483, 0.95), (2.107, 0.85), (2.943, 0.6), (3.871, 0.42), (5.135, 0.26), (6.72, 0.14)].into_iter().enumerate() {
        let gs = s + 100 * g as u32;
        for v in 0..3u32 {
            let f0 = root * ratio * 2f32.powf(([-0.23, 0.0, 0.31][v as usize] + 0.05 * white(r)) / 12.0);
            let (mut ph, rr, pan) = (r.f(), r.range(0.8, 1.2), white(r) * 0.9);
            let mut q = Rng::new(r.u());
            let (mut b1, mut b2, mut scr) = (Svf::new(7.0, 0.5), Svf::new(3.0, 0.5), Svf::new(f0, 26.0));
            let (mut e, mut drift) = (0.0, 1.0);
            let x: Vec<f32> = (0..m).map(|i| {
                let t = i as f32 / SR;
                if i % 32 == 0 {
                    // each plate swells on its own, all lean downwards together
                    let sw = smoothstep(-0.25, 0.85, wob_loop(t, dur, 0.19 * rr, gs + v));
                    e = a * (0.03 + sw * sw) * (1.0 + 0.25 * wob(t, 6.3 * rr, gs + 10 + v));
                    drift = 1.0 + 0.009 * wob(t, 0.4, gs + 20) + 0.004 * wob(t, 0.7, gs + 21 + v) + 0.016 * wob_loop(t, dur, 0.12, s);
                }
                let w = white(&mut q);
                ph = (ph + f0 * (drift + 0.03 * b1.lp(w)) / SR).fract();
                let am = (0.8 + 9.0 * b2.lp(w)).max(0.1);
                ((ph * TAU).sin() * am + 0.10 * (ph * 2.0 * TAU).sin() + 1.5 * scr.bp(w)) * e * 0.12
            }).collect();
            out.put(0, &seam(x, n), 1.0, pan);
        }
    }
    out
}

/// Resonances of a fiddle's box, for a whole section at once.
struct Box4([(Svf, f32); 6]);
impl Box4 {
    fn new() -> Self {
        Box4([(278.0, 5.0, 0.8), (462.0, 6.0, 0.9), (560.0, 6.0, 0.6), (1020.0, 2.5, 0.8), (2550.0, 1.3, 1.1), (3900.0, 1.6, 0.5)].map(|(f, q, a)| (Svf::new(f, q), a)))
    }
    fn run(&mut self, x: f32) -> f32 {
        0.30 * x + self.0.iter_mut().map(|(f, a)| f.bp(x) * *a).sum::<f32>()
    }
}
/// One player: sawtooth from a stick-slip bow, uneven in pitch and pressure, with rosin noise.
fn bow(x: &mut [f32], at: f32, r: &mut Rng, vib: f32, noise: f32, hz: impl Fn(f32) -> f32, amp: impl Fn(f32) -> f32) {
    let (s, rate, mut ph) = (r.u(), r.range(5.0, 7.4), r.f());
    let (mut f, mut a, mut h) = (440.0, 0.0f32, Svf::new(2000.0, 0.8));
    let mut g = 0.0;
    for (i, v) in x.iter_mut().skip(sm(at)).enumerate() {
        let t = i as f32 / SR;
        if i % 16 == 0 {
            let cents = vib * (TAU * rate * t + s as f32).sin() + 9.0 * wob(t, 11.0, s) + 14.0 * wob(t, 1.7, s + 1);
            f = hz(t) * 2f32.powf(cents / 1200.0);
            a = amp(t) * (1.0 + 0.18 * wob(t, 13.0, s + 2));
            h.set((f * 3.0).min(9000.0), 0.8);
        }
        g += (a - g) * 0.02;
        let dp = f / SR;
        ph = (ph + dp).fract();
        let w = white(r);
        *v += g * (saw(ph, dp) + noise * h.bp(w) * (0.5 + 1.2 * (1.0 - ph)));
    }
}

/// The scare: 30 strings in quarter-tones, low brass, iron and a drum over a falling sub.
pub fn stinger(r: &mut Rng) -> Stereo {
    let n = sm(5.6);
    let len = n as f32 / SR;
    let end = |t: f32| 1.0 - smoothstep(len - 1.6, len - 0.1, t);
    let mut strings = Stereo::new(n);
    let slide = if r.chance(0.7) { -1.0 } else { 1.0 };
    for sect in 0..5 {
        let pan = [-0.75, -0.35, 0.05, 0.45, 0.8][sect];
        let mut x = vec![0.0; n];
        for _ in 0..6 {
            // high cluster on top, a middle one, and a floor
            let base = [1568.0, 1108.0, 523.0, 740.0, 233.0][sect];
            let f = base * 2f32.powf(r.below(13) as f32 / 24.0 + 0.004 * white(r));
            let (at, att, fall, trem, wild) = (0.004 + r.range(0.0, 0.012), r.range(0.004, 0.010), r.range(1.0, 3.2), r.range(9.0, 14.0), r.range(0.3, 1.0));
            let vib = r.range(18.0, 48.0);
            bow(&mut x, at, r, vib, 0.35,
                |t| f * 2f32.powf((0.7 * (-t / 0.035).exp() + slide * fall * smoothstep(0.9, len, t)) / 12.0),
                |t| 0.24 * smoothstep(0.0, att, t) * (0.58 + 0.42 * (-t / 0.30).exp()) * (1.0 - 0.45 * wild * smoothstep(0.2, 0.6, t) * (0.5 + 0.5 * (TAU * trem * t).sin())) * (-t / 3.0).exp() * end(t));
        }
        let mut b = Box4::new();
        x.iter_mut().for_each(|v| *v = b.run(*v));
        // bow scratch of the whole desk
        puff(&mut x, 0.004, 0.001, 0.09, 3300.0, 0.6, 0.9, r);
        strings.put(0, &x, 1.0, pan);
    }
    let mut brass = Stereo::new(n);
    for (k, f) in [58.3, 61.7, 87.3, 92.5, 116.5, 123.5, 174.6, 185.0, 246.9, 261.6].into_iter().enumerate() {
        let (at, s, mut ph) = (0.004 + r.range(0.0, 0.014), r.u(), r.f());
        let (mut a, mut b, mut bell) = (Svf::new(400.0, 0.8), Svf::new(400.0, 0.6), Svf::new(620.0, 1.5));
        let mut x = vec![0.0; n];
        let mut e = 0.0;
        for (i, v) in x.iter_mut().skip(sm(at)).enumerate() {
            let t = i as f32 / SR;
            if i % 16 == 0 {
                // the blast closes down, growls, and hangs on
                e = smoothstep(0.0, 0.016, t) * (0.50 + 0.50 * (-t / 0.45).exp()) * (-t / 1.9).exp() * end(t) * (1.0 + 0.25 * wob(t, 24.0, s));
                let c = 160.0 + 5200.0 * e;
                a.set(c, 0.9);
                b.set(c * 1.3, 0.6);
            }
            let dp = f * 2f32.powf((-1.1 * (-t / 0.02).exp() + 0.12 * wob(t, 5.0, s + 1) - 0.9 * smoothstep(1.0, 5.0, t)) / 12.0) / SR;
            ph = (ph + dp).fract();
            let y = b.lp(a.lp(saw(ph, dp)));
            *v = (y + 0.8 * bell.bp(y)) * e * 0.30;
        }
        brass.put(0, &x, 1.0, [-0.5, 0.5, -0.25, 0.3, 0.0][k % 5]);
    }
    // drum, anvil, sub
    let mut hit = vec![0.0; n];
    knock(&mut hit, 0.006, 0.0045, 330.0);
    knock(&mut hit, 0.0065, 0.0004, 18.0);
    puff(&mut hit, 0.006, 0.0003, 0.05, 1300.0, 0.4, 3.0, r);
    let drum = Body::new(&[(44.0, 0.9, 0.035), (69.0, 0.7, 0.034), (103.0, 0.5, 0.026), (164.0, 0.35, 0.018), (290.0, 0.2, 0.010)], 0.03, r).ring(&hit);
    let iron = |r: &mut Rng, x: &[f32]| Body::new(&[(311.0, 1.9, 0.0020), (497.0, 1.7, 0.0024), (786.0, 1.6, 0.0026), (1187.0, 1.4, 0.0026), (1733.0, 1.2, 0.0024), (2411.0, 1.0, 0.0022), (3370.0, 0.8, 0.0018), (4790.0, 0.6, 0.0014), (6630.0, 0.4, 0.0010)], 0.04, r).ring(x);
    let (il, ir) = (iron(r, &hit), iron(r, &hit));
    highpass(&mut hit, 500.0);
    let mut sub = vec![0.0; n];
    drop_tone(&mut sub, 0.008, 84.0, 27.0, 2.9);
    let mut out = Stereo::new(n);
    for i in 0..n {
        let c = 0.20 * drum[i] + 0.13 * sub[i] + 0.8 * hit[i];
        out.l[i] = 1.7 * strings.l[i] + 1.9 * brass.l[i] + c + 2.0 * il[i];
        out.r[i] = 1.7 * strings.r[i] + 1.9 * brass.r[i] + c + 2.0 * ir[i];
    }
    out.drive(2.3);
    out
}
/// Sine sinking from `a` to `b` Hz, thickened so that it is felt on small speakers as well.
fn drop_tone(x: &mut [f32], at: f32, a: f32, b: f32, len: f32) {
    let mut ph = 0.0f64;
    for (i, v) in x.iter_mut().skip(sm(at)).take(sm(len)).enumerate() {
        let u = i as f32 / SR / len;
        ph += (b + (a - b) * (-u * 3.6).exp()) as f64 / SR as f64;
        let y = (ph.fract() as f32 * TAU).sin();
        *v += (1.9 * y + 0.25).tanh() * smoothstep(0.0, 0.004, u) * (1.0 - smoothstep(0.25, 1.0, u)).powf(1.4);
    }
}
/// The floor goes.
pub fn sub_drop(r: &mut Rng) -> Stereo {
    let n = sm(3.6);
    let mut x = vec![0.0; n];
    drop_tone(&mut x, 0.004, r.range(98.0, 116.0), 24.0, 3.3);
    puff(&mut x, 0.0, 0.002, 0.22, 95.0, 0.7, 1.2, r);
    let mut f = Svf::new(300.0, 0.6);
    x.iter_mut().for_each(|v| *v = f.lp(*v));
    let mut out = Stereo::mono(x);
    // displaced air, wide
    let s = r.u();
    let a = bed(n, r, |_| { let (mut p, mut f) = (Pink::default(), Svf::new(170.0, 0.8)); move |t, q| f.bp(p.run(q)) * smoothstep(0.0, 0.2, t) * (-t / 0.8).exp() * (1.0 + 0.3 * wob(t, 14.0, s)) });
    out.add(&a, 0.8);
    out
}
/// Twelve strings, wood and hair, sliding off the fingerboard.
pub fn string_scrape(dur: f32, r: &mut Rng) -> Stereo {
    let n = sm(dur);
    let mut out = Stereo::new(n);
    let s = r.u();
    for k in 0..12 {
        let mut x = vec![0.0; n];
        let (f0, f1) = (r.range(1250.0, 2500.0), r.range(190.0, 420.0));
        let (bend, at) = (r.range(0.8, 1.7), r.range(0.0, 0.05));
        let vib = r.range(10.0, 35.0);
        let grain = r.range(24.0, 41.0);
        bow(&mut x, at, r, vib, 0.45,
            |t| f0 * (f1 / f0).powf((t / dur).min(1.0).powf(bend)) * (1.0 + 0.012 * wob(t, 19.0, s + k)),
            |t| { let u = t / dur; 0.16 * smoothstep(0.0, 0.10, u) * (1.0 - smoothstep(0.72, 0.97, u)) * (0.55 + 0.45 * (TAU * grain * t * (1.0 - 0.3 * u)).sin().max(-0.6)) * (1.0 + 0.4 * wob(t, 8.0, s + 20 + k)) });
        let mut b = Box4::new();
        x.iter_mut().for_each(|v| *v = b.run(*v));
        // sticks bouncing on the strings
        let (mut t, mut gap) = (r.range(0.0, 0.08), r.range(0.09, 0.16));
        while t < dur * 0.6 {
            puff(&mut x, t, 0.0003, 0.02, r.range(1100.0, 2600.0), 2.5, 0.35 * (1.0 - t / dur), r);
            t += gap;
            gap *= 0.93;
            if gap < 0.03 {
                gap = r.range(0.09, 0.16);
            }
        }
        out.put(0, &x, 0.5, 0.9 * (k as f32 / 5.5 - 1.0));
    }
    out.map(|_, l, r| (l.tanh(), r.tanh()));
    out
}
/// A blow played backwards out of its own echo; at the end, nothing at all.
pub fn reverse_swell(n: usize, r: &mut Rng) -> Stereo {
    let dur = n as f32 / SR;
    let mut x = vec![0.0; sm(0.5).min(n)];
    for k in 0..14 {
        let f = 196.0 * 2f32.powf([0.0, 1.0, 6.0, 7.5, 11.0, 13.0, 18.0, 19.0, 23.5, 25.0, 30.0, 31.5, 36.0, 37.0][k] / 12.0);
        bow(&mut x, 0.0, r, 12.0, 0.5, |_| f, |t| 0.10 * (-t / 0.12).exp() * (1.0 - smoothstep(0.3, 0.48, t)));
    }
    puff(&mut x, 0.0, 0.001, 0.16, 5200.0, 0.4, 0.8, r);
    puff(&mut x, 0.0, 0.002, 0.25, 160.0, 0.6, 1.8, r);
    let d = dur;
    let bands = [(120.0, 0.95 * d), (240.0, 1.0 * d), (480.0, 1.0 * d), (960.0, 0.9 * d), (1920.0, 0.72 * d), (3840.0, 0.52 * d), (7680.0, 0.34 * d)];
    let ir: [Vec<f32>; 4] = std::array::from_fn(|k| {
        let mut t = tail(n, &bands, r);
        t.iter_mut().for_each(|v| *v *= if k % 3 == 0 { 0.02 } else { 0.008 });
        if k % 3 == 0 { t[0] += 0.5; }
        t
    });
    let y = convolve(&Stereo::mono(x), &ir);
    let mut out = Stereo::new(n);
    let k = sm(0.0025);
    for i in 0..n {
        let j = n - 1 - i;
        let g = smoothstep(0.0, 0.25, i as f32 / n as f32) * smoothstep(0.0, k as f32, j as f32);
        out.l[i] = y.l[j] * g;
        out.r[i] = y.r[j] * g;
    }
    out
}

/// A television with no station: hiss through a four-inch speaker, line whistle, and a programme that is nearly there.
pub fn tv_static(n: usize, r: &mut Rng) -> Stereo {
    let dur = n as f32 / SR;
    let (whine, field, s) = (snap(15625.0, dur), snap(50.0, dur), r.u());
    let m = n + spare(n);
    let mut talk = speaker(m, r, 1.0, 0.85);
    let other = speaker(m, r, 0.9, 1.0);
    talk.iter_mut().zip(other).for_each(|(a, b)| *a += 0.5 * b);
    let talk = seam(talk, n);
    let mut out = bed(n, r, |c| {
        let c = c as u32;
        let mut drop = 0.0f32;
        move |t, q| {
            // the shared hiss is most of it; a touch of difference is the room's
            let w = white(q);
            if q.f() < 2.2 / SR {
                drop = 1.0;
            }
            drop *= 0.9992;
            w * (1.0 + 0.10 * wob(t, 0.8, s) + 0.07 * wob(t, 12.0, s + 1) - 0.5 * drop) * (1.0 + 0.02 * c as f32)
        }
    });
    let chain = |x: &mut Vec<f32>, r: &mut Rng| {
        // hum bars and crackle join the hiss before the little speaker shapes them all
        crackle(x, r, (900.0, 5000.0), (0.0006, 0.003), 0.5, |_| 6.0);
        for (i, v) in x.iter_mut().enumerate() {
            let t = i as f32 / SR;
            let p = (t as f64 * field as f64).fract() as f32;
            let sync = (-(p / 0.012)).exp() - 0.35 * (-((p - 0.5) / 0.05).powi(2)).exp();
            let near = smoothstep(-0.25, 0.75, wob_loop(t, dur, 0.31, s + 5));
            *v = *v * 0.62 * (1.0 - 0.3 * near) + 0.55 * sync + 1.7 * near * talk[i];
        }
        let (mut hp, mut lp, mut lp2) = (Svf::new(230.0, 0.9), Svf::new(6200.0, 0.8), Svf::new(7600.0, 0.6));
        let mut cone = [(Svf::new(410.0, 3.0), 0.5), (Svf::new(1150.0, 2.2), 0.35), (Svf::new(3100.0, 1.8), 0.7)];
        filter_loop(x, |v| {
            let v = hp.hp(v);
            let v = 0.6 * v + cone.iter_mut().map(|(f, a)| f.bp(v) * *a).sum::<f32>();
            lp2.lp(lp.lp(v))
        });
    };
    // mostly mono: one loudspeaker
    let (mut mid, mut side) = (vec![0.0; n], vec![0.0; n]);
    for i in 0..n {
        (mid[i], side[i]) = (0.7 * (out.l[i] + out.r[i]), 0.7 * (out.l[i] - out.r[i]));
    }
    chain(&mut mid, r);
    let mut f = Svf::new(2300.0, 0.4);
    filter_loop(&mut side, |v| f.bp(v));
    for i in 0..n {
        let w = ((i as f64 / SR as f64 * whine as f64).fract() as f32 * TAU).sin() * 0.012;
        out.l[i] = mid[i] + 0.16 * side[i] + w;
        out.r[i] = mid[i] - 0.16 * side[i] + w;
    }
    out
}

/// An original waltz in F, sixteen bars: (midi note, beats), then the harmony of each bar.
const TUNE: [(u8, f32); 34] = [
    (69, 2.0), (72, 1.0), (77, 2.0), (76, 1.0), (74, 3.0), (70, 1.0), (72, 1.0), (74, 1.0), //
    (76, 2.0), (74, 1.0), (70, 2.0), (67, 1.0), (69, 3.0), (72, 1.0), (71, 1.0), (72, 1.0), //
    (74, 2.0), (79, 1.0), (77, 2.0), (73, 1.0), (72, 2.0), (69, 1.0), (66, 1.0), (69, 1.0), (72, 1.0), //
    (71, 2.0), (74, 1.0), (72, 1.0), (70, 1.0), (67, 1.0), (65, 3.0), (0, 1.0), (67, 1.0), (68, 1.0),
];
const HARMONY: [[u8; 4]; 16] = [
    [41, 57, 60, 65], [36, 57, 60, 65], [43, 58, 62, 67], [38, 58, 62, 67], [36, 58, 60, 64], [43, 58, 60, 64], [41, 57, 60, 65], [44, 56, 59, 65], //
    [43, 58, 62, 65], [43, 58, 61, 65], [36, 57, 60, 65], [38, 57, 60, 66], [43, 59, 62, 65], [36, 58, 60, 64], [41, 57, 60, 65], [36, 58, 60, 64],
];
/// The waltz as a dance band would play it, fitted to a whole number of bars in `n` samples.
fn waltz(n: usize, r: &mut Rng) -> Vec<f32> {
    let dur = n as f32 / SR;
    let bars = (dur / 1.12).round().max(1.0) as usize;
    let beat = dur / (bars * 3) as f32;
    let hz = |m: u8| 440.0 * 2f32.powf((m as f32 - 69.0) / 12.0);
    let mut out = Stereo::new(n);
    let at = |b: f32| sm((b * beat).rem_euclid(dur)) % n;
    let total = (bars * 3) as f32;
    let mut b = 0.0;
    'tune: loop {
        for (note, len) in TUNE {
            if b >= total - 0.01 {
                break 'tune;
            }
            let l = len.min(total - b) * beat;
            if note > 0 {
                // two desks of violins, and a celesta an octave up
                let mut x = vec![0.0; sm(l + 0.12)];
                for d in [-0.05, 0.0, 0.06] {
                    let f = hz(note) * 2f32.powf(d / 12.0);
                    bow(&mut x, 0.0, r, 22.0, 0.05, |t| f * (1.0 - 0.012 * (-t / 0.03).exp()), |t| 0.16 * smoothstep(0.0, 0.07, t) * (0.75 + 0.25 * (PI * (t / l).min(1.0)).sin()) * (1.0 - smoothstep(l - 0.02, l + 0.09, t)));
                }
                lowpass(&mut x, 3600.0);
                tone(&mut x, 0.0, hz(note) * 2.0, l.min(0.6), 1.0, 0.10);
                tone(&mut x, 0.0, hz(note) * 5.4, 0.12, 1.0, 0.03);
                out.put(at(b - 0.02 + 0.03 * r.f()), &x, 1.0, 0.0);
            }
            b += len;
        }
    }
    for bar in 0..bars {
        let h = HARMONY[bar % 16];
        let mut x = vec![0.0; sm(0.7)];
        for (k, a) in [(1.0, 0.5), (2.0, 0.42), (3.0, 0.2), (4.0, 0.1)] {
            tone(&mut x, 0.0, hz(h[0]) * k, 0.7 / k.sqrt() * 0.8, 1.0, a);
        }
        out.put(at(bar as f32 * 3.0), &x, 0.55, 0.0);
        for q in 1..3 {
            let mut x = vec![0.0; sm(0.3)];
            for m in &h[1..] {
                let f = hz(*m) * (1.0 + 0.002 * white(r));
                bow(&mut x, 0.0, r, 6.0, 0.1, |_| f, |t| 0.09 * smoothstep(0.0, 0.012, t) * (-t / 0.09).exp());
            }
            lowpass(&mut x, 2200.0);
            out.put(at((bar * 3 + q) as f32 + 0.02 * r.gauss()), &x, 0.8, 0.0);
        }
    }
    out.l
}
/// 1962: spotless tubes humming, a waltz on a bedside radio down the ward, people being kind in the next room.
pub fn clean_hum(n: usize, r: &mut Rng) -> Stereo {
    let dur = n as f32 / SR;
    let s = r.u();
    // record warped on its turntable, then a transistor radio
    let tune = waltz(n, r);
    let mut radio: Vec<f32> = (0..n).map(|i| {
        let t = i as f32 / SR;
        let x = i as f32 + n as f32 - 1.0 + 34.0 * (TAU * snap(0.55, dur) * t).sin() + 5.0 * wob_loop(t, dur, 6.0, s);
        let (j, f) = (x as usize, x.fract());
        lerp(tune[j % n], tune[(j + 1) % n], f)
    }).collect();
    let hiss = bed(n, r, |_| |_, q| white(q));
    crackle(&mut radio, r, (1200.0, 4000.0), (0.0004, 0.002), 0.10, |_| 5.0);
    let (mut hp, mut hp2, mut lp, mut lp2, mut cone, mut horn) = (Svf::new(430.0, 0.8), Svf::new(330.0, 0.7), Svf::new(2700.0, 0.9), Svf::new(3000.0, 0.6), Svf::new(980.0, 2.4), Svf::new(2050.0, 3.0));
    radio.iter_mut().zip(&hiss.l).for_each(|(a, b)| *a = *a * 1.6 + 0.025 * b);
    filter_loop(&mut radio, |v| {
        let v = (hp2.hp(hp.hp(v)) * 1.6).tanh();
        lp2.lp(lp.lp(v + 0.7 * cone.bp(v) + 0.5 * horn.bp(v)))
    });
    // tubes: mostly 100 Hz and its first few harmonics, soft on top
    let f = snap(100.0, dur);
    let mut out = bed(n, r, |c| {
        let (mut p, mut a, mut b) = (Pink::default(), Svf::new([310.0, 330.0][c], 0.5), Svf::new(4200.0, 0.5));
        move |_, q| { let x = p.run(q); 0.13 * a.bp(x) + 0.016 * b.bp(x) }
    });
    let amp = [1.0, 0.55, 0.32, 0.36, 0.14, 0.17, 0.07, 0.09, 0.04, 0.06, 0.02, 0.035];
    let ph: Vec<f32> = amp.iter().map(|_| r.f()).collect();
    out.map(|t, l, rr| {
        let p = (t as f64 * f as f64).fract() as f32;
        let (mut a, mut b) = (0.0, 0.0);
        for (k, g) in amp.iter().enumerate() {
            let q = (p * (k + 1) as f32 + ph[k]) * TAU;
            a += g * q.sin();
            b += g * (q + 0.5 * (k % 3) as f32).sin();
        }
        let g = 0.055 * (1.0 + 0.06 * wob_loop(t, dur, 0.4, s + 2));
        (l + a * g, rr + b * g)
    });
    out.put(0, &radio, 0.155, 0.45);
    // ward murmur behind a door
    let m = n + spare(n);
    for (k, pan) in [(0, -0.7), (1, -0.35), (2, 0.6)] {
        let mut x = speaker(m, r, 1.0, 0.8 + 0.1 * k as f32);
        lowpass(&mut x, 620.0);
        highpass(&mut x, 160.0);
        out.put(0, &seam(x, n), 0.085, pan);
    }
    // a tray, a cup, far away
    for _ in 0..(dur / 3.5).round() as usize {
        let mut x = vec![0.0; sm(0.7)];
        let f = r.range(2100.0, 3300.0);
        for k in 0..2 + r.below(3) {
            let at = k as f32 * r.range(0.05, 0.14);
            tone(&mut x, at, f, 0.22, 1.0, 0.5);
            tone(&mut x, at, f * 2.32, 0.12, 1.0, 0.25);
            tone(&mut x, at, f * 0.43, 0.06, 1.0, 0.2);
        }
        out.put(r.below(n), &x, 0.022, 0.8 * white(r));
    }
    out
}
