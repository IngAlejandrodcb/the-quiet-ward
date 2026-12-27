//! Things that are touched, trodden on, dragged and slammed.
use crate::dsp::*;
use crate::weather::bed;
use std::f32::consts::{PI, TAU};
use world::noise::{Rng, lerp, smoothstep};

/// Finish a mono sound: place it a little off centre with a faint decorrelated second copy for body.
fn point(x: &[f32], pan: f32) -> Stereo {
    let mut out = Stereo::new(x.len() + 64);
    out.put(0, x, 1.0, pan);
    out
}
fn ease_out(x: &mut [f32], t: f32) {
    let (n, k) = (x.len(), sm(t).min(x.len()));
    for i in 0..k {
        x[n - 1 - i] *= smoothstep(0.0, 1.0, i as f32 / k as f32);
    }
}
/// Filtered noise with an envelope and a moving centre: cloth, scuffs, rolling, hiss.
fn rub(x: &mut [f32], at: f32, len: f32, q: f32, r: &mut Rng, f: impl Fn(f32) -> f32, e: impl Fn(f32) -> f32) {
    let (mut a, s) = (Svf::new(1000.0, q), r.u());
    let mut g = 0.0;
    for (i, v) in x.iter_mut().skip(sm(at)).take(sm(len)).enumerate() {
        if i % 32 == 0 {
            let t = i as f32 / SR;
            a.set(f(t / len), q);
            g = e(t / len) * (1.0 + 0.35 * wob(t, 43.0, s) + 0.25 * wob(t, 140.0, s + 1));
        }
        *v += a.bp(white(r)) * g;
    }
}

/// Weight coming down on a floor through a rubber sole.
fn tread(at: f32, a: f32, hard: f32, x: &mut [f32], r: &mut Rng) {
    let mut e = vec![0.0; sm(0.28)];
    knock(&mut e, 0.0, lerp(0.0055, 0.0024, hard), 30.0 * a);
    knock(&mut e, 0.0007, lerp(0.0014, 0.0005, hard), 26.0 * a * hard);
    knock(&mut e, r.range(0.005, 0.011), 0.0010, 9.0 * a * r.range(0.6, 1.2));
    puff(&mut e, 0.0, 0.0002, 0.006, 2600.0, 0.5, 1.5 * a * hard, r);
    let mut b = Body::new(&[(88.0, 0.07, 0.006), (163.0, 0.06, 0.011), (287.0, 0.05, 0.018), (452.0, 0.042, 0.025), (731.0, 0.034, 0.031), (1190.0, 0.027, 0.035), (1870.0, 0.020, 0.034), (2950.0, 0.014, 0.027), (4600.0, 0.009, 0.018)], 0.10, r);
    // a floor radiates its acceleration: little below 100 Hz
    let mut y = b.ring(&e);
    highpass(&mut y, 120.0);
    highpass(&mut e, 900.0);
    for (v, (w, d)) in x.iter_mut().skip(sm(at)).zip(y.iter().zip(&e)) {
        *v += w + 0.9 * d;
    }
}
/// The jacket and the strap move with every step.
fn clothes(x: &mut [f32], at: f32, a: f32, r: &mut Rng) {
    let f0 = r.range(1500.0, 2600.0);
    rub(x, at, 0.26, 0.7, r, |u| f0 * (1.0 + 0.5 * u), |u| a * 0.05 * (PI * u).sin().powi(2));
}

pub fn step_tile(r: &mut Rng) -> Stereo {
    let mut x = vec![0.0; sm(0.62)];
    let (toe, hard) = (r.range(0.095, 0.14), r.range(0.65, 1.0));
    tread(0.004, r.range(0.85, 1.1), hard, &mut x, r);
    tread(0.004 + toe, r.range(0.35, 0.6), hard * 0.6, &mut x, r);
    // grit crushed while the weight rolls forward, then the push-off scuff
    let (g, off) = (r.range(0.5, 1.2), r.range(0.24, 0.31));
    crackle(&mut x, r, (2200.0, 9000.0), (0.0010, 0.004), 0.13 * g, |t| 950.0 * ((-(t - 0.01).powi(2) / 0.0002).exp() + 0.75 * (-(t - toe).powi(2) / 0.0012).exp() + 0.35 * (-(t - off).powi(2) / 0.0018).exp()));
    let (f, a) = (r.range(1700.0, 3000.0), r.range(0.02, 0.06));
    rub(&mut x, off - 0.04, 0.11, 0.9, r, |u| f * (1.0 + 0.6 * u), |u| a * (PI * u).sin().powi(2));
    // thin film of water lets go of the sole
    if r.chance(0.6) {
        for _ in 0..3 + r.below(5) {
            let (at, mm, a) = (r.range(0.02, 0.33), r.range(0.7, 1.6), r.range(0.02, 0.06));
            bubble(&mut x, at, mm, 0.1, a);
        }
    }
    clothes(&mut x, 0.05, r.range(0.6, 1.4), r);
    ease_out(&mut x, 0.08);
    point(&x, 0.10 * white(r))
}
pub fn step_wet(r: &mut Rng) -> Stereo {
    let mut x = vec![0.0; sm(0.85)];
    tread(0.0, r.range(0.6, 0.8), 0.45, &mut x, r);
    tread(r.range(0.09, 0.13), 0.35, 0.3, &mut x, r);
    // the sheet of water is thrown out, then falls back as drops
    let f = r.range(1500.0, 2300.0);
    rub(&mut x, 0.0, 0.20, 0.45, r, |u| f * (1.0 + 1.3 * u), |u| 1.1 * smoothstep(0.0, 0.05, u) * (1.0 - u).powi(3));
    let f2 = r.range(420.0, 650.0);
    rub(&mut x, 0.01, 0.16, 1.3, r, |u| f2 * (1.5 - 0.7 * u), |u| 0.6 * smoothstep(0.0, 0.1, u) * (1.0 - u).powi(2));
    crackle(&mut x, r, (1800.0, 9500.0), (0.0015, 0.006), 0.13, |t| 1300.0 * (-t / 0.11).exp());
    for _ in 0..34 {
        let (u, mm) = (r.f(), r.range(0.6, 3.4));
        let a = r.range(0.02, 0.15) * (1.0 - 0.6 * u);
        bubble(&mut x, 0.02 + 0.55 * u * u, mm, r.range(0.02, 0.12), a);
    }
    // suck as the sole leaves
    let at = r.range(0.27, 0.34);
    rub(&mut x, at, 0.13, 2.2, r, |u| 380.0 + 1100.0 * u * u, |u| 0.13 * (PI * u).sin());
    clothes(&mut x, 0.05, 0.8, r);
    ease_out(&mut x, 0.1);
    point(&x, 0.10 * white(r))
}
pub fn step_grass(r: &mut Rng) -> Stereo {
    let mut x = vec![0.0; sm(0.80)];
    // soft ground takes the heel
    let mut e = vec![0.0; sm(0.3)];
    knock(&mut e, 0.02, 0.009, 13.0);
    knock(&mut e, r.range(0.12, 0.16), 0.011, 8.0);
    let y = Body::new(&[(71.0, 0.06, 0.03), (124.0, 0.05, 0.04), (205.0, 0.04, 0.04), (340.0, 0.03, 0.035)], 0.1, r).ring(&e);
    x.iter_mut().zip(y).for_each(|(a, b)| *a += b);
    // blades bend, squeak and snap in two waves; then spring back
    let (t1, t2, t3) = (r.range(0.04, 0.07), r.range(0.15, 0.20), r.range(0.36, 0.44));
    let g = |t: f32, m: f32, w: f32| (-(t - m).powi(2) / (2.0 * w * w)).exp();
    crackle(&mut x, r, (1600.0, 7500.0), (0.0008, 0.004), 0.085, |t| 2600.0 * (g(t, t1, 0.026) + 0.9 * g(t, t2, 0.045) + 0.25 * g(t, t3, 0.06)));
    let f = r.range(2600.0, 3800.0);
    rub(&mut x, 0.0, 0.62, 0.5, r, |u| f * (1.0 + 0.3 * u), |u| 0.30 * (g(u * 0.62, t1, 0.030) + 0.8 * g(u * 0.62, t2, 0.05) + 0.35 * g(u * 0.62, t3, 0.06)));
    // mud and water squeezed out
    let k = r.range(0.5, 1.3);
    rub(&mut x, 0.05, 0.20, 1.8, r, |u| 420.0 + 380.0 * (u * 9.0).sin().abs(), |u| 0.20 * k * (PI * u).sin().powi(2));
    for _ in 0..14 {
        let (at, mm, a) = (r.range(0.05, 0.40), r.range(1.2, 3.6), r.range(0.01, 0.045) * k);
        bubble(&mut x, at, mm, r.range(0.02, 0.12), a);
    }
    clothes(&mut x, 0.05, 1.0, r);
    ease_out(&mut x, 0.1);
    point(&x, 0.12 * white(r))
}
pub fn step_run(r: &mut Rng) -> Stereo {
    let mut x = vec![0.0; sm(0.60)];
    tread(0.0, r.range(1.0, 1.35), 1.0, &mut x, r);
    tread(r.range(0.028, 0.045), r.range(0.7, 0.95), 1.0, &mut x, r);
    puff(&mut x, 0.0, 0.0005, 0.045, 900.0, 0.6, 0.5, r);
    crackle(&mut x, r, (2000.0, 9000.0), (0.0010, 0.004), 0.20, |t| 1500.0 * (-t / 0.035).exp());
    let f = r.range(1400.0, 2400.0);
    rub(&mut x, 0.075, 0.09, 0.8, r, |u| f * (1.0 + u), |u| 0.16 * (PI * u).sin().powi(2));
    clothes(&mut x, 0.02, 3.0, r);
    // buckle and keys
    let mut e = vec![0.0; x.len()];
    for _ in 0..4 {
        let (at, a) = (r.range(0.03, 0.24), r.range(2.0, 7.0));
        knock(&mut e, at, 0.0002, a);
    }
    let y = Body::new(&[(3150.0, 0.09, 0.004), (4720.0, 0.07, 0.004), (6900.0, 0.05, 0.003), (8800.0, 0.04, 0.002)], 0.08, r).ring(&e);
    x.iter_mut().zip(y).for_each(|(a, b)| *a += b);
    ease_out(&mut x, 0.1);
    point(&x, 0.14 * white(r))
}

/// Body modes of a ward door: thick painted timber, and its iron hinges and lock.
const WOOD: [(f32, f32, f32); 11] = [(74.0, 0.20, 0.018), (118.0, 0.19, 0.022), (187.0, 0.17, 0.026), (268.0, 0.15, 0.030), (396.0, 0.13, 0.030), (565.0, 0.11, 0.028), (790.0, 0.085, 0.024), (1080.0, 0.065, 0.020), (1490.0, 0.05, 0.015), (2100.0, 0.035, 0.010), (3000.0, 0.025, 0.006)];
const IRON: [(f32, f32, f32); 7] = [(912.0, 0.16, 0.005), (1430.0, 0.22, 0.007), (2210.0, 0.24, 0.007), (3120.0, 0.20, 0.006), (4390.0, 0.15, 0.004), (5900.0, 0.10, 0.003), (7700.0, 0.07, 0.002)];

/// Dry hinge, slow hand: separate cracks run together into a groan and break up again.
pub fn door_creak(dur: f32, r: &mut Rng) -> Stereo {
    let n = sm(dur);
    let (s, top) = (r.u(), r.range(150.0, 260.0));
    let hold = r.range(0.52, 0.66);
    let turn = move |t: f32| {
        let u = t / dur;
        let push = smoothstep(0.0, 0.30, u) * (1.0 - smoothstep(0.80, 1.0, u)) * (1.0 - 0.85 * smoothstep(hold - 0.05, hold, u) * (1.0 - smoothstep(hold + 0.03, hold + 0.10, u)));
        (push * (1.0 + 0.35 * wob(t, 1.7, s) + 0.10 * wob(t, 9.0, s + 1))).max(0.0)
    };
    let speed = |t: f32| 9.0 + top * turn(t).powf(1.7);
    let x = slips(n, r, 0.045, speed, |t| 1.6 * (0.25 + 0.75 * turn(t).min(1.0)) * (1.0 - smoothstep(0.93, 1.0, t / dur)));
    // second hinge, higher and only now and then
    let x2 = slips(n, r, 0.02, |t| 60.0 + 2.9 * top * turn(t), |t| 0.8 * smoothstep(0.55, 0.95, turn(t) * (0.8 + 0.5 * wob(t, 2.6, s + 7))));
    let w = Body::new(&WOOD, 0.05, r).ring(&x);
    let i1 = Body::new(&IRON, 0.05, r).ring(&x);
    let i2 = Body::new(&IRON, 0.05, r).ring(&x2);
    let mut air = vec![0.0; n];
    rub(&mut air, 0.0, dur, 0.6, r, |_| 520.0, |u| 0.010 * turn(u * dur));
    let mut out = Stereo::new(n);
    for (i, a) in air.iter().enumerate() {
        let m = w[i] + 0.10 * x[i] + 0.5 * a;
        out.l[i] = m + 0.9 * i1[i] + 0.55 * i2[i];
        out.r[i] = m + 0.6 * i1[i] + 0.95 * i2[i];
    }
    ease_out(&mut out.l, 0.12);
    ease_out(&mut out.r, 0.12);
    out
}

/// Both leaves of a heavy door come home, the frame jumps, the lock and the panes answer.
pub fn door_slam(r: &mut Rng) -> Stereo {
    let mut e = vec![0.0; sm(2.6)];
    let second = r.range(0.034, 0.055);
    let mut out = Stereo::new(e.len());
    for (at, a) in [(0.0, 1.0), (second, 0.8), (second + r.range(0.085, 0.12), 0.22), (second + r.range(0.18, 0.24), 0.08)] {
        knock(&mut e, at, 0.0055, 260.0 * a);
        knock(&mut e, at + 0.001, 0.0011, 42.0 * a);
        puff(&mut e, at, 0.0004, 0.050, 620.0, 0.40, 2.6 * a, r);
        puff(&mut e, at, 0.0002, 0.018, 2400.0, 0.45, 2.2 * a, r);
    }
    let low = [(43.0, 0.45, 0.022), (58.0, 0.42, 0.034), (77.0, 0.36, 0.040), (103.0, 0.32, 0.040), (139.0, 0.28, 0.036)];
    let boom = Body::new(&low, 0.04, r).ring(&e);
    let mut wood = Body::new(&WOOD, 0.05, r).ring(&e);
    highpass(&mut wood, 170.0);
    highpass(&mut e, 380.0);
    // latch bounces, loose panes chatter
    let mut c = vec![0.0; e.len()];
    let (mut t, mut gap, mut a) = (0.004, r.range(0.040, 0.055), 14.0);
    for _ in 0..13 {
        knock(&mut c, t, 0.0002, a * r.range(0.6, 1.2));
        t += gap * r.range(0.8, 1.15);
        gap *= 0.86;
        a *= 0.80;
    }
    let lock = Body::new(&IRON, 0.05, r).ring(&c);
    let glass = Body::new(&[(1870.0, 0.13, 0.006), (2750.0, 0.12, 0.007), (3920.0, 0.10, 0.007), (5230.0, 0.08, 0.005), (7100.0, 0.06, 0.003)], 0.06, r);
    let (mut glass, mut chat) = (glass, vec![0.0; e.len()]);
    crackle(&mut chat, r, (1500.0, 6000.0), (0.001, 0.003), 0.6, |t| 240.0 * (-t / 0.14).exp());
    let glass = glass.ring(&chat);
    let mut dust = vec![0.0; e.len()];
    crackle(&mut dust[sm(0.12)..], r, (2500.0, 9000.0), (0.002, 0.008), 0.012, |t| 90.0 * smoothstep(0.0, 0.15, t) * (-t / 0.5).exp());
    for i in 0..e.len() {
        let m = 0.24 * boom[i] + 3.0 * wood[i] + 3.0 * e[i];
        out.l[i] = m + 0.9 * lock[i] + 1.4 * glass[i] + dust[i];
        out.r[i] = m + 1.3 * lock[i] + 1.0 * glass[i] + 0.7 * dust[i];
    }
    out.drive(1.7);
    ease_out(&mut out.l, 0.4);
    ease_out(&mut out.r, 0.4);
    out
}

/// A wheelchair turns by itself: a rusty bearing sings a different note at each part of the turn.
pub fn wheel_squeak(dur: f32, r: &mut Rng) -> Stereo {
    let n = sm(dur);
    let s = r.u();
    let mut x = vec![0.0f32; n];
    let mut t = 0.08;
    while t < dur - 0.5 {
        let len = r.range(0.22, 0.75).min(dur - t - 0.1);
        let (f0, f1, f2) = (r.range(620.0, 980.0), r.range(780.0, 1350.0), r.range(560.0, 900.0));
        let a = r.range(0.5, 1.0);
        let y = slips(sm(len), r, 0.012, |t| { let u = t / len; (lerp(lerp(f0, f1, smoothstep(0.0, 0.45, u)), f2, smoothstep(0.55, 1.0, u))) * (1.0 + 0.012 * wob(t, 31.0, s)) },
            |t| a * (PI * (t / len)).sin().max(0.0).powf(0.7) * (0.8 + 0.3 * wob(t, 23.0, s + 1)) * 2.0);
        x.iter_mut().skip(sm(t)).zip(y).for_each(|(a, b)| *a += b);
        t += len + r.range(0.05, 0.42);
    }
    let frame = [(388.0, 0.10, 0.004), (871.0, 0.12, 0.010), (1010.0, 0.10, 0.012), (1690.0, 0.09, 0.010), (2230.0, 0.10, 0.012), (3080.0, 0.08, 0.009), (4350.0, 0.06, 0.005), (6200.0, 0.04, 0.003)];
    let mut y = Body::new(&frame, 0.04, r).ring(&x);
    y.iter_mut().zip(&x).for_each(|(a, b)| *a += 0.05 * b);
    // tyre creeping on tile, spokes taking the load
    rub(&mut y, 0.0, dur, 0.8, r, |_| 340.0, |u| 0.028 * smoothstep(0.0, 0.1, u) * (1.0 - smoothstep(0.85, 1.0, u)));
    crackle(&mut y, r, (2600.0, 6000.0), (0.004, 0.02), 0.012, |_| 14.0);
    ease_out(&mut y, 0.25);
    let mut out = Stereo::new(n);
    // the chair turns, and the sound with it
    for (i, v) in y.iter().enumerate() {
        let a = (1.0 + 0.45 * (i as f32 / n as f32 * PI).cos()) * PI * 0.25;
        out.l[i] = v * a.cos();
        out.r[i] = v * a.sin();
    }
    out
}

/// Long mournful bend of pipework or a tank under load.
pub fn metal_groan(dur: f32, r: &mut Rng) -> Stereo {
    let n = sm(dur);
    let s = r.u();
    let load = move |t: f32| { let u = t / dur; (smoothstep(0.0, 0.35, u) * (1.0 - smoothstep(0.55, 0.92, u)) * (0.85 + 0.3 * wob(t, 1.1, s))).max(0.0) };
    let x = slips(n, r, 0.10, |t| 14.0 + 74.0 * load(t) + 12.0 * wob(t, 2.0, s + 1), |t| 1.3 * load(t).powf(0.6));
    let base = r.range(0.85, 1.2);
    let modes = [(61.0, 1.6, 0.010), (97.0, 1.9, 0.014), (143.0, 2.0, 0.016), (211.0, 1.8, 0.016), (296.0, 1.5, 0.014), (433.0, 1.2, 0.011), (587.0, 1.0, 0.008), (812.0, 0.8, 0.006), (1190.0, 0.6, 0.004), (1720.0, 0.4, 0.003), (2650.0, 0.25, 0.002)];
    let mut out = Stereo::new(n);
    for (k, (f, t60, a)) in modes.into_iter().enumerate() {
        let k = k as u32;
        let (a, p) = (a * r.range(0.6, 1.4), 0.7 * white(r));
        let mut m = Mode::new(f, t60, a);
        let q = (p + 1.0) * PI * 0.25;
        for i in 0..n {
            if i % 64 == 0 {
                // stress raises and drops the pitch of the whole structure
                let t = i as f32 / SR;
                m.set(f * base * (0.84 + 0.30 * load(t) + 0.035 * wob(t, 1.6, s + 2) + 0.012 * wob(t, 0.9, s + 3 + k)), t60, a);
            }
            let v = m.run(x[i] as f64) as f32;
            out.l[i] += v * q.cos();
            out.r[i] += v * q.sin();
        }
    }
    // rust letting go
    let mut c = vec![0.0; n];
    crackle(&mut c, r, (900.0, 5000.0), (0.004, 0.02), 0.02, |t| 30.0 * load(t).powi(2));
    out.map(|t, l, rr| { let i = (t * SR + 0.5) as usize; let g = 1.0 - smoothstep(0.88, 1.0, t / dur); ((1.4 * l + c[i]).tanh() * g, (1.4 * rr + 0.8 * c[i]).tanh() * g) });
    out
}

/// Slide switch of an aluminium torch: over the detent, then home.
pub fn torch_click(r: &mut Rng) -> Stereo {
    let mut e = vec![0.0; sm(0.22)];
    let gap = r.range(0.016, 0.026);
    knock(&mut e, 0.001, 0.0003, 3.5);
    knock(&mut e, 0.001 + gap, 0.00018, 9.0);
    knock(&mut e, 0.0035 + gap, 0.0002, 3.0);
    puff(&mut e, 0.001 + gap, 0.0001, 0.003, 4500.0, 0.7, 0.35, r);
    let mut y = Body::new(&[(640.0, 0.022, 0.030), (1240.0, 0.026, 0.036), (2130.0, 0.020, 0.040), (3420.0, 0.016, 0.040), (5150.0, 0.012, 0.030), (7900.0, 0.008, 0.018)], 0.04, r).ring(&e);
    // sleeve against the barrel
    rub(&mut y, 0.0, 0.08, 0.8, r, |_| 2600.0, |u| 0.02 * (PI * u).sin());
    ease_out(&mut y, 0.05);
    point(&y, 0.2)
}
/// Bad contact: arcing ticks, a filament that sings, then two knocks with the palm.
pub fn torch_flicker(r: &mut Rng) -> Stereo {
    let mut x = vec![0.0; sm(1.5)];
    let mut t = 0.02;
    while t < 0.78 {
        let (f, a) = (r.range(2500.0, 6500.0), r.range(0.15, 0.8));
        puff(&mut x, t, 0.0001, r.range(0.002, 0.007), f, 0.9, a, r);
        if r.chance(0.45) {
            let (len, a) = (r.range(0.03, 0.10), r.range(0.05, 0.14));
            rub(&mut x, t, len, 1.0, r, |_| 5200.0, |u| a * (1.0 - u));
            let hz = r.range(900.0, 2100.0);
            for (k, v) in x.iter_mut().skip(sm(t)).take(sm(len)).enumerate() {
                *v += a * 0.16 * (TAU * hz * k as f32 / SR).sin() * (PI * k as f32 / SR / len).sin();
            }
        }
        t += r.range(0.012, 0.15);
    }
    let mut e = vec![0.0; x.len()];
    for at in [0.90, 0.90 + r.range(0.16, 0.22)] {
        knock(&mut e, at, 0.003, 55.0 * r.range(0.8, 1.1));
        puff(&mut e, at, 0.0004, 0.008, 1200.0, 0.6, 0.6, r);
    }
    let y = Body::new(&[(230.0, 0.05, 0.020), (520.0, 0.05, 0.022), (980.0, 0.06, 0.020), (1610.0, 0.05, 0.014), (2900.0, 0.035, 0.010), (4600.0, 0.025, 0.006)], 0.05, r).ring(&e);
    x.iter_mut().zip(y).for_each(|(a, b)| *a += b);
    ease_out(&mut x, 0.1);
    point(&x, 0.2)
}

/// One cycle of ballast buzz: harmonics of 50 Hz with the even ones (100, 200, ...) on top.
fn mains(r: &mut Rng, tilt: f32, edge: f32) -> Vec<f32> {
    let mut w = vec![0.0f32; 2048];
    for k in 1..=130 {
        let hz = k as f32 * 50.0;
        let even = if k % 2 == 0 { 1.0 } else { 0.20 };
        // laminations resonate here and there
        let bump = 1.0 + 1.6 * (-((hz - 620.0) / 160.0).powi(2)).exp() + 1.2 * (-((hz - 1900.0) / 420.0).powi(2)).exp();
        let a = even * bump * r.range(0.35, 1.3) * (100.0 / hz.max(100.0)).powf(tilt) * (1.0 / (1.0 + (hz / edge).powi(4))) * if k == 1 { 0.6 } else { 1.0 };
        let p = r.f() * 0.35 * TAU;
        for (i, v) in w.iter_mut().enumerate() {
            *v += a * ((i * k % 2048) as f32 / 2048.0 * TAU + p).sin();
        }
    }
    w
}
#[inline]
fn wave(w: &[f32], p: f32) -> f32 {
    let x = p * w.len() as f32;
    let (i, f) = (x as usize, x.fract());
    lerp(w[i % w.len()], w[(i + 1) % w.len()], f)
}
/// A failing fluorescent fitting right overhead.
pub fn lamp_buzz(n: usize, r: &mut Rng) -> Stereo {
    let dur = n as f32 / SR;
    let (w, f, s) = (mains(r, 0.85, 5200.0), snap(50.0, dur), r.u());
    // gas arcing at each half cycle
    let mut out = bed(n, r, |c| {
        let (mut a, mut b) = (Svf::new(5200.0, 0.7), Svf::new([2900.0, 3100.0][c], 0.5));
        move |t, q| b.hp(a.bp(white(q))) * (TAU * f * t).sin().abs().powi(7) * 1.3 * (0.6 + 0.4 * wob(t, 5.0, s + 3)).max(0.0)
    });
    out.map(|t, l, rr| {
        let sag = 1.0 - 0.55 * smoothstep(0.62, 0.8, wob_loop(t, dur, 5.5, s)) + 0.12 * wob_loop(t, dur, 1.3, s + 1) + 0.10 * wob_loop(t, dur, 21.0, s + 2);
        let v = (wave(&w, (t as f64 * f as f64).fract() as f32) * 0.5 * sag).tanh();
        (0.5 * v + 0.35 * l * sag, 0.5 * v + 0.35 * rr * sag)
    });
    out
}
/// Tube strikes: starter tinks, choke thumps, glass pings, hum settles.
pub fn lamp_on(r: &mut Rng) -> Stereo {
    let n = sm(1.9);
    let (w, w2, s) = (mains(r, 0.7, 7000.0), r.range(0.10, 0.17), r.u());
    let mut e = vec![0.0; n];
    let mut tries = vec![0.004];
    for k in 0..r.below(3) + 1 {
        tries.push(0.004 + w2 * (k + 1) as f32 * r.range(0.85, 1.2));
    }
    let last = *tries.last().unwrap();
    for t in &tries {
        knock(&mut e, *t, 0.0009, 9.0);
        knock(&mut e, *t + 0.002, 0.0002, 4.0);
    }
    let mut y = Body::new(&[(118.0, 0.12, 0.030), (236.0, 0.09, 0.024), (610.0, 0.06, 0.016), (1330.0, 0.05, 0.012), (2380.0, 0.04, 0.010), (4100.0, 0.03, 0.007)], 0.05, r).ring(&e);
    let mut g = vec![0.0; n];
    for t in &tries {
        knock(&mut g, *t + 0.001, 0.00015, if *t == last { 9.0 } else { 3.0 });
    }
    // thin glass and hot tungsten
    let ping = Body::new(&[(2794.0, 0.55, 0.012), (4412.0, 0.50, 0.011), (5230.0, 0.35, 0.006), (7350.0, 0.28, 0.006), (9800.0, 0.18, 0.003)], 0.03, r).ring(&g);
    let mut hiss = Svf::new(4800.0, 0.6);
    for i in 0..n {
        let t = i as f32 / SR;
        // each attempt buzzes for an instant; the last one holds
        let mut b = tries.iter().map(|k| { let u = t - k; if u > 0.0 { (-u / 0.022).exp() } else { 0.0 } }).fold(0.0, f32::max) * 1.3;
        let u = t - last;
        if u > 0.0 {
            b = b.max((1.0 - (-u / 0.01).exp()) * (0.35 + 0.65 * (-u / 0.35).exp()) * (1.0 - smoothstep(1.0, 1.65, u)));
        }
        b *= 1.0 + 0.2 * wob(t, 26.0, s);
        let arc = hiss.bp(white(r)) * (TAU * 50.0 * t).sin().abs().powi(6);
        y[i] += ping[i] + b * ((wave(&w, (50.0 * t).fract()) * 0.45).tanh() * 0.32 + 0.22 * arc);
    }
    ease_out(&mut y, 0.2);
    point(&y, 0.0)
}
/// Contactor drops out: a deep clack in a steel box, the hum dies, the tube ticks as it cools.
pub fn lamp_off(r: &mut Rng) -> Stereo {
    let n = sm(1.7);
    let mut e = vec![0.0; n];
    let late = r.range(0.011, 0.019);
    knock(&mut e, 0.0, 0.0022, 40.0);
    knock(&mut e, 0.0004, 0.0004, 16.0);
    knock(&mut e, late, 0.0005, 15.0);
    puff(&mut e, 0.0, 0.0002, 0.016, 1300.0, 0.5, 1.3, r);
    let mut y = Body::new(&[(63.0, 0.30, 0.012), (94.0, 0.26, 0.018), (152.0, 0.19, 0.022), (287.0, 0.17, 0.024), (471.0, 0.15, 0.024), (823.0, 0.14, 0.021), (1376.0, 0.12, 0.017), (2240.0, 0.09, 0.013), (3610.0, 0.06, 0.008)], 0.05, r).ring(&e);
    highpass(&mut y, 75.0);
    highpass(&mut e, 700.0);
    y.iter_mut().zip(&e).for_each(|(a, b)| *a += 0.6 * b);
    let w = mains(r, 0.9, 4000.0);
    for (i, v) in y.iter_mut().enumerate() {
        let t = i as f32 / SR;
        *v += (wave(&w, (50.0 * t).fract()) * 0.4).tanh() * 0.16 * (-t / 0.045).exp() * (t / 0.003).min(1.0);
    }
    let mut g = vec![0.0; n];
    let mut t = r.range(0.10, 0.2);
    while t < 1.3 {
        knock(&mut g, t, 0.00012, r.range(0.5, 1.6));
        t += r.range(0.07, 0.35) * (1.0 + t);
    }
    let tink = Body::new(&[(3350.0, 0.10, 0.012), (5120.0, 0.09, 0.012), (7900.0, 0.06, 0.007)], 0.05, r).ring(&g);
    y.iter_mut().zip(tink).for_each(|(a, b)| *a += b);
    ease_out(&mut y, 0.3);
    point(&y, 0.0)
}
/// Shards of thin glass landing: each rings high, bounces and slides.
fn shards(out: &mut Stereo, t0: f32, count: usize, a: f32, r: &mut Rng) {
    for _ in 0..count {
        let mut t = t0 + 0.55 * r.f().powf(0.7);
        let (f, mut g, pan) = (3000.0 * 4.0f32.powf(r.f()), a * r.f().max(0.02).powf(-0.4) * 0.5, white(r) * 0.8);
        let mut gap = r.range(0.05, 0.16);
        for _ in 0..1 + r.below(5) {
            let d = r.range(0.02, 0.09);
            let mut x = vec![0.0; sm(d * 1.3 + 0.01)];
            tone(&mut x, 0.0, f * r.range(0.97, 1.03), d, 1.0, 0.6);
            tone(&mut x, 0.0, f * 1.52, d * 0.6, 1.0, 0.35);
            tone(&mut x, 0.0, f * 0.61, d * 0.4, 1.0, 0.25);
            puff(&mut x, 0.0, 0.0001, 0.002, 7000.0, 0.7, 0.5, r);
            out.put(sm(t), &x, g, pan);
            t += gap;
            gap *= 0.55;
            g *= 0.5;
        }
    }
}
/// A lamp explodes over your head.
pub fn lamp_burst(r: &mut Rng) -> Stereo {
    let mut x = vec![0.0; sm(0.9)];
    // implosion, then the arc eats the wire
    knock(&mut x, 0.001, 0.0009, 26.0);
    knock(&mut x, 0.0022, 0.004, -60.0);
    puff(&mut x, 0.0008, 0.0002, 0.035, 2600.0, 0.35, 2.4, r);
    puff(&mut x, 0.0008, 0.0002, 0.09, 420.0, 0.5, 1.3, r);
    tone(&mut x, 0.001, 145.0, 0.22, 0.55, 0.9);
    let (mut a, mut b, s) = (Svf::new(3300.0, 0.6), Svf::new(900.0, 0.8), r.u());
    for (i, v) in x.iter_mut().enumerate().skip(sm(0.004)) {
        let t = i as f32 / SR;
        let e = (-t / 0.10).exp() * if wob(t, 38.0, s) > -0.3 { 1.0 } else { 0.15 };
        let w = white(r);
        *v += (a.bp(w) + 0.7 * b.bp(w)) * (TAU * 50.0 * t).sin().abs().powi(3) * e * 0.9;
    }
    x.iter_mut().for_each(|v| *v = (*v * 0.9).tanh());
    ease_out(&mut x, 0.3);
    let mut out = Stereo::new(sm(2.4));
    out.put(0, &x, 1.0, 0.0);
    shards(&mut out, 0.02, 26, 0.10, r);
    shards(&mut out, 0.42, 60, 0.07, r);
    let mut d = vec![0.0; sm(1.4)];
    crackle(&mut d, r, (4500.0, 13000.0), (0.004, 0.02), 0.02, |t| 420.0 * smoothstep(0.0, 0.5, t) * (-t / 0.35).exp());
    out.put(sm(0.05), &d, 1.0, -0.2);
    out
}

/// Cotton is a crowd of fibres: noise whose loudness itself is noise.
fn cotton(x: &mut [f32], at: f32, len: f32, f: (f32, f32), a: f32, r: &mut Rng, e: impl Fn(f32) -> f32) {
    let s = r.u();
    rub(x, at, len, 0.55, r, |u| lerp(f.0, f.1, u) * (1.0 + 0.25 * wob(u * len, 19.0, s)), |u| a * e(u));
    let i0 = sm(at).min(x.len());
    let i1 = (i0 + sm(len)).min(x.len());
    crackle(&mut x[i0..i1], r, (f.0 * 0.8, f.1.max(f.0) * 2.6), (0.0008, 0.004), a * 0.30, |t| 900.0 * e(t / len));
}
pub fn sheet_rustle(r: &mut Rng) -> Stereo {
    let mut out = Stereo::new(sm(1.5));
    let mut t = 0.0;
    for _ in 0..3 + r.below(2) {
        let (len, a) = (r.range(0.18, 0.42), r.range(0.35, 1.0));
        let mut x = vec![0.0; sm(len + 0.02)];
        let sk = r.range(0.25, 0.6);
        cotton(&mut x, 0.0, len, (r.range(900.0, 1600.0), r.range(1400.0, 2800.0)), 0.3 * a, r, |u| smoothstep(0.0, sk, u) * (1.0 - smoothstep(sk, 1.0, u)));
        out.put(sm(t), &x, 1.0, 0.5 * white(r));
        t += len * r.range(0.55, 1.0);
    }
    out
}
/// A cotton sheet is drawn up the body and over the lens: long drag, closer and closer, then it settles on the ears.
pub fn sheet_pull(dur: f32, r: &mut Rng) -> Stereo {
    let n = sm(dur);
    let (mut a, mut b) = (vec![0.0; n], vec![0.0; n]);
    let s = r.u();
    let drag = |u: f32| (smoothstep(0.0, 0.22, u) * (1.0 - smoothstep(0.66, 0.78, u)) * (0.30 + 0.9 * u) * (0.85 + 0.3 * wob(u * dur, 5.0, s))).max(0.0);
    cotton(&mut a, 0.0, dur, (850.0, 2300.0), 0.30, r, drag);
    cotton(&mut b, 0.0, dur, (850.0, 2300.0), 0.30, r, drag);
    // hem over the rail, fold after fold
    let mut hem = vec![0.0; n];
    for k in 0..5 {
        let at = dur * (0.12 + 0.12 * k as f32) + r.range(-0.02, 0.02);
        puff(&mut hem, at, 0.004, 0.05, 420.0, 0.8, 0.12 + 0.05 * k as f32, r);
    }
    // it lands: a soft low flop, then close, dull cloth
    let at = dur * 0.76;
    puff(&mut hem, at, 0.012, 0.16, 210.0, 0.6, 0.55, r);
    tone(&mut hem, at, 78.0, 0.14, 0.7, 0.10);
    rub(&mut hem, at, dur * 0.24, 0.7, r, |u| 620.0 - 250.0 * u, |u| 0.16 * (1.0 - u).powi(2));
    let mut out = Stereo::new(n);
    for i in 0..n {
        (out.l[i], out.r[i]) = (0.85 * a[i] + 0.25 * b[i] + hem[i], 0.85 * b[i] + 0.25 * a[i] + hem[i]);
    }
    ease_out(&mut out.l, 0.1);
    ease_out(&mut out.r, 0.1);
    out
}
/// Iron bedstead: springs complain one after another, the frame knocks.
pub fn bed_creak(r: &mut Rng) -> Stereo {
    let mut out = Stereo::new(sm(2.4));
    let s = r.u();
    let mut t = 0.03;
    for _ in 0..3 + r.below(3) {
        let len = r.range(0.14, 0.45);
        let (f0, f1) = (r.range(130.0, 420.0), r.range(150.0, 620.0));
        let x = slips(sm(len + 0.4), r, 0.03, |t| lerp(f0, f1, (t / len).min(1.0)) * (1.0 + 0.04 * wob(t, 27.0, s)), |t| if t < len { (PI * t / len).sin() * 1.4 } else { 0.0 });
        let k = r.range(0.9, 1.12);
        let spring = [(233.0, 0.18, 0.006), (512.0, 0.20, 0.010), (847.0, 0.22, 0.012), (1264.0, 0.20, 0.012), (1795.0, 0.16, 0.010), (2490.0, 0.13, 0.008), (3610.0, 0.10, 0.006), (5200.0, 0.07, 0.003)].map(|m| (m.0 * k, m.1, m.2));
        let mut y = Body::new(&spring, 0.03, r).ring(&x);
        ease_out(&mut y, 0.1);
        out.put(sm(t), &y, r.range(0.45, 1.0), 0.4 * white(r));
        t += len * r.range(0.6, 1.3);
    }
    let mut e = vec![0.0; sm(0.7)];
    let gap = r.range(0.07, 0.13);
    knock(&mut e, 0.0, 0.003, 30.0);
    knock(&mut e, gap, 0.0016, 14.0);
    let mut y = Body::new(&[(128.0, 0.16, 0.024), (241.0, 0.2, 0.020), (402.0, 0.22, 0.015), (733.0, 0.2, 0.010), (1310.0, 0.16, 0.007)], 0.06, r).ring(&e);
    ease_out(&mut y, 0.1);
    out.put(sm(t.min(1.6)), &y, 0.22, 0.2 * white(r));
    out
}
/// Loose sheets of paper turning over in a draught.
pub fn paper(r: &mut Rng) -> Stereo {
    let mut out = Stereo::new(sm(1.9));
    let (mut t, mut gap) = (0.01, r.range(0.05, 0.07));
    let dir = if r.chance(0.5) { 1.0 } else { -1.0 };
    while t < 1.35 {
        let len = r.range(0.035, 0.085);
        let mut x = vec![0.0; sm(len + 0.05)];
        let (f, a) = (r.range(1300.0, 3200.0), (PI * (t / 1.45)).sin().powf(0.6) * r.range(0.4, 1.0));
        // each flap: air, then the sheet buckles and snaps
        rub(&mut x, 0.0, len, 0.7, r, |u| f * (0.7 + 0.8 * u), |u| 0.25 * a * (PI * u).sin());
        let at = len * r.range(0.5, 0.8);
        puff(&mut x, at, 0.0002, r.range(0.004, 0.012), f * 1.6, 0.9, 0.8 * a, r);
        tone(&mut x, at, r.range(260.0, 520.0), 0.014, 0.7, 0.07 * a);
        crackle(&mut x, r, (2500.0, 9000.0), (0.0006, 0.003), 0.10 * a, |_| 700.0);
        out.put(sm(t), &x, 1.0, dir * (t - 0.7) * 0.9);
        t += gap * r.range(0.75, 1.3);
        gap *= 1.055;
    }
    out
}

/// Relay, magnet and tube of an old television.
fn relay(x: &mut [f32], at: f32, a: f32, r: &mut Rng) {
    let mut e = vec![0.0; sm(0.35)];
    knock(&mut e, 0.0, r.range(0.0015, 0.0028), 34.0 * a);
    knock(&mut e, r.range(0.004, 0.012), 0.0004, 9.0 * a);
    let y = Body::new(&[(104.0, 0.12, 0.030), (218.0, 0.12, 0.026), (386.0, 0.10, 0.020), (790.0, 0.06, 0.014), (1720.0, 0.04, 0.012), (3300.0, 0.03, 0.008)], 0.05, r).ring(&e);
    x.iter_mut().skip(sm(at)).zip(y).for_each(|(a, b)| *a += b);
}
/// Picture collapses to a dot: clack, falling whine, static crawling off the glass.
pub fn tv_off(r: &mut Rng) -> Stereo {
    let mut x = vec![0.0; sm(2.0)];
    relay(&mut x, 0.0, 1.0, r);
    let (mut ph, fall) = (r.f(), r.range(0.13, 0.21));
    let mut b = Svf::new(2600.0, 0.6);
    for (i, v) in x.iter_mut().enumerate() {
        let t = i as f32 / SR;
        // timebase runs down
        ph = (ph + 15625.0 * (-t / fall).exp() / SR).fract();
        *v += (ph * TAU).sin() * 0.035 * smoothstep(0.0, 0.01, t) * (1.0 - smoothstep(0.35, 0.75, t));
        *v += b.bp(white(r)) * 0.45 * (-t / 0.018).exp();
    }
    let (f, a) = (r.range(80.0, 108.0), r.range(0.3, 0.5));
    tone(&mut x, 0.0, f, 0.38, 0.35, a);
    crackle(&mut x, r, (2800.0, 12000.0), (0.0006, 0.0025), 0.075, |t| 620.0 * smoothstep(0.02, 0.1, t) * (-t / 0.36).exp());
    ease_out(&mut x, 0.3);
    point(&x, 0.0)
}
/// Switch, degaussing thrum, high tension crackling over the glass, whine sliding up out of hearing.
pub fn tv_on(r: &mut Rng) -> Stereo {
    let mut x = vec![0.0; sm(2.4)];
    relay(&mut x, 0.0, 0.8, r);
    let w = mains(r, 1.5, 900.0);
    let (mut ph, mut h, mut lp) = (0.0f32, Svf::new(2400.0, 0.4), Svf::new(5200.0, 0.6));
    for (i, v) in x.iter_mut().enumerate() {
        let t = i as f32 / SR;
        let u = t - 0.05;
        if u > 0.0 {
            *v += (wave(&w, (50.0 * t).fract()) * 0.9).tanh() * 0.42 * smoothstep(0.0, 0.02, u) * (-u / 0.26).exp();
        }
        ph = (ph + 15625.0 * (1.0 - 0.75 * (-t / 0.12).exp()) / SR).fract();
        *v += (ph * TAU).sin() * 0.012 * smoothstep(0.03, 0.4, t);
        // hiss swells as the valves warm
        *v += lp.lp(h.run(white(r)).2) * 0.10 * smoothstep(0.7, 1.5, t) * (1.0 - smoothstep(1.9, 2.4, t));
    }
    crackle(&mut x, r, (2500.0, 11000.0), (0.0006, 0.0025), 0.07, |t| 800.0 * smoothstep(0.08, 0.2, t) * (-(t - 0.1) / 0.33).exp());
    ease_out(&mut x, 0.2);
    point(&x, 0.0)
}

/// Gurney at a brisk walk: four castors over lino joints, one of them shimmying, side rails chattering.
pub fn gurney(n: usize, r: &mut Rng) -> Stereo {
    let dur = n as f32 / SR;
    let s = r.u();
    // wheel turns and joints per second, fitted to the loop
    let (spin, joint) = (snap(2.9, dur), (dur / 1.32).round().max(1.0));
    let mut out = bed(n, r, |c| {
        let (mut p, mut a, mut b, mut hi) = (Pink::default(), Svf::new([96.0, 103.0][c], 1.6), Svf::new([228.0, 240.0][c], 1.2), Svf::new(1500.0, 0.6));
        move |t, q| {
            let turn = 1.0 + 0.22 * (TAU * spin * t).sin() + 0.12 * (TAU * 2.0 * spin * t + 1.0).sin() + 0.2 * wob(t, 6.0, s + c as u32);
            let x = p.run(q);
            (1.0 * a.bp(x) + 0.62 * b.bp(x) + 0.15 * hi.bp(x)) * turn * 0.55
        }
    });
    let frame = [(142.0, 0.14, 0.020), (263.0, 0.16, 0.018), (437.0, 0.18, 0.015), (712.0, 0.18, 0.012), (1184.0, 0.16, 0.009), (1935.0, 0.14, 0.007), (3120.0, 0.11, 0.005), (4870.0, 0.08, 0.003)];
    let rail = [(1630.0, 0.12, 0.010), (2480.0, 0.14, 0.012), (3710.0, 0.12, 0.010), (5350.0, 0.09, 0.007), (7600.0, 0.06, 0.004)];
    let hit = |out: &mut Stereo, t: f32, a: f32, w: f32, pan: f32, r: &mut Rng| {
        let mut e = vec![0.0; sm(0.32)];
        knock(&mut e, 0.0, w, 24.0 * a);
        knock(&mut e, r.range(0.006, 0.014), w * 0.7, 9.0 * a);
        let mut y = Body::new(&frame, 0.03, r).ring(&e);
        let mut c = vec![0.0; sm(0.32)];
        for _ in 0..3 {
            let (at, a) = (r.range(0.0, 0.06), r.range(0.4, 1.4) * a);
            knock(&mut c, at, 0.0002, a);
        }
        let z = Body::new(&rail, 0.02, r).ring(&c);
        y.iter_mut().zip(z).for_each(|(a, b)| *a += 5.0 * b);
        ease_out(&mut y, 0.08);
        out.put(sm(t.rem_euclid(dur)) % n, &y, 1.0, pan);
    };
    for i in 0..joint as usize {
        let t = (i as f32 + 0.3 + 0.03 * r.gauss()) * dur / joint;
        // front pair, then the back pair 1.25 m later; left and right never quite together
        let skew = r.range(0.004, 0.018);
        for (dt, a) in [(0.0, 0.8), (1.25 / 1.45 * 0.62, 1.0)] {
            hit(&mut out, t + dt, a, 0.0021, -0.35, r);
            hit(&mut out, t + dt + skew, a * 0.8, 0.0018, 0.35, r);
        }
    }
    // shimmy of the bad castor comes and goes
    let k = snap(9.4, dur) * dur;
    for i in 0..k as usize {
        let t = (i as f32 + 0.1 * r.gauss()) / k * dur;
        let a = smoothstep(-0.1, 0.7, wob_loop(t, dur, 0.7, s + 7));
        if a > 0.02 {
            hit(&mut out, t, 0.32 * a * r.range(0.6, 1.2), 0.0012, 0.5, r);
        }
    }
    // dry axle, once a turn
    let k = (spin * dur).round();
    for i in 0..k as usize {
        let (len, f) = (r.range(0.05, 0.09), 1180.0 * r.range(0.985, 1.015));
        let x = slips(sm(len + 0.06), r, 0.01, |t| f * (1.0 + 0.10 * (PI * t / len).sin()), |t| if t < len { (PI * t / len).sin() * 0.5 } else { 0.0 });
        let mut y = Body::new(&[(1190.0, 0.05, 0.010), (2400.0, 0.05, 0.010), (3600.0, 0.04, 0.006)], 0.01, r).ring(&x);
        ease_out(&mut y, 0.02);
        out.put(sm((i as f32 + 0.6) / k * dur) % n, &y, 0.10 * r.range(0.3, 1.0), -0.4);
    }
    out
}
