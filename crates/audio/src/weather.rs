//! Night outside and the sound of the empty building: rain, wind, thunder, rooms, drips.
use crate::dsp::*;
use std::array::from_fn;
use world::noise::{Rng, smoothstep};

/// Two independent channels of noise shaped by `f(channel)`, closed into a loop of `n` samples.
pub fn bed<F: FnMut(f32, &mut Rng) -> f32>(n: usize, r: &mut Rng, f: impl Fn(usize) -> F) -> Stereo {
    let m = n + spare(n);
    let [l, rr] = from_fn(|c| {
        let (mut q, mut g) = (Rng::new(r.u()), f(c));
        seam((0..m).map(|i| g(i as f32 / SR, &mut q)).collect(), n)
    });
    Stereo { l, r: rr }
}
/// A stock of short sounds to scatter.
pub fn pool(k: usize, r: &mut Rng, secs: f32, mut f: impl FnMut(&mut Vec<f32>, &mut Rng)) -> Vec<Vec<f32>> {
    (0..k).map(|_| { let mut x = vec![0.0; sm(secs)]; f(&mut x, r); x }).collect()
}
/// Scatter grains over a loop as if they fell uniformly on the ground: most far and faint, a few near and loud.
pub fn scatter(out: &mut Stereo, p: &[Vec<f32>], per_sec: f32, a: f32, near: f32, width: f32, r: &mut Rng) {
    let n = out.len();
    for _ in 0..(per_sec * out.secs()) as usize {
        let g = a * r.f().max(1e-6).powf(-0.5).min(near);
        out.put((r.f() as f64 * n as f64) as usize, &p[r.below(p.len())], if r.chance(0.5) { g } else { -g }, width * white(r));
    }
}

/// Heavy rain on wet grass, gravel and the listener's hood.
pub fn rain_outside(n: usize, r: &mut Rng) -> Stereo {
    let gust = r.u();
    let mut out = bed(n, r, |c| {
        let (mut p, mut hp, mut lp, mut mid, mut low) = (Pink::default(), Svf::new(480.0, 0.6), Svf::new(7200.0, 0.5), Svf::new(2600.0, 0.5), Svf::new(190.0, 0.5));
        move |t, q| {
            let g = 1.0 + 0.20 * wob(t, 0.27, gust) + 0.12 * wob(t, 0.9, gust + 1 + c as u32);
            let w = white(q);
            let x = p.run(q) + 0.12 * w;
            (lp.lp(hp.hp(x)) + 0.5 * mid.bp(w) + 0.16 * low.bp(x)) * g * 0.115
        }
    });
    // leaves and grass blades, stone, puddles
    let leaf = pool(160, r, 0.02, |x, r| {
        let f = r.range(500.0, 2200.0);
        tone(x, 0.0, f, r.range(0.004, 0.011), 0.8, 0.7);
        puff(x, 0.0, 0.0002, r.range(0.002, 0.007), f * 2.5, 0.8, 1.2, r);
    });
    let stone = pool(160, r, 0.012, |x, r| puff(x, 0.0, 0.0001, r.range(0.0012, 0.005), r.range(2500.0, 9500.0), 1.1, 1.6, r));
    let pond = pool(160, r, 0.05, |x, r| {
        puff(x, 0.0, 0.0001, 0.0015, 6000.0, 0.8, 0.8, r);
        let (at, mm, rise) = (r.range(0.002, 0.009), r.range(0.55, 2.1), r.range(0.02, 0.12));
        bubble(x, at, mm, rise, 0.9);
    });
    scatter(&mut out, &leaf, 1500.0, 0.0048, 24.0, 1.0, r);
    scatter(&mut out, &stone, 1100.0, 0.0056, 34.0, 1.0, r);
    scatter(&mut out, &pond, 420.0, 0.0058, 22.0, 0.9, r);
    // drops on the hood, right by the ears
    let hood = pool(40, r, 0.05, |x, r| {
        tone(x, 0.0, r.range(190.0, 420.0), r.range(0.014, 0.03), 0.7, 1.0);
        puff(x, 0.0, 0.0003, r.range(0.004, 0.012), r.range(900.0, 2400.0), 0.7, 0.9, r);
    });
    scatter(&mut out, &hood, 9.0, 0.028, 3.0, 1.0, r);
    out
}

/// The same rain heard through roof and walls, with taps on the panes, a dripping gutter and a gurgling downpipe.
pub fn rain_inside(n: usize, r: &mut Rng) -> Stereo {
    let gust = r.u();
    let mut out = bed(n, r, |c| {
        let (mut p, mut cut, mut a, mut b, mut air) = (Pink::default(), Svf::new(85.0, 0.7), Svf::new(420.0, 0.55), Svf::new(620.0, 0.6), Svf::new(3000.0, 0.4));
        let (mut m1, mut m2) = (Svf::new(if c == 0 { 131.0 } else { 137.0 }, 3.0), Svf::new(if c == 0 { 246.0 } else { 238.0 }, 3.0));
        move |t, q| {
            let g = 1.0 + 0.25 * wob(t, 0.27, gust) + 0.10 * wob(t, 1.1, gust + 1 + c as u32);
            let x = p.run(q);
            (0.8 * b.lp(a.lp(cut.hp(x))) + 0.35 * m1.bp(x) + 0.3 * m2.bp(x) + 0.05 * air.bp(x)) * g * 0.3
        }
    });
    let roof = pool(120, r, 0.05, |x, r| {
        tone(x, 0.0, r.range(140.0, 620.0), r.range(0.012, 0.035), 0.85, 1.0);
        puff(x, 0.0, 0.0008, 0.006, 700.0, 0.7, 0.5, r);
    });
    scatter(&mut out, &roof, 340.0, 0.0026, 9.0, 1.0, r);
    let pane = pool(60, r, 0.04, |x, r| {
        let f = r.range(1700.0, 3300.0);
        tone(x, 0.0, f, r.range(0.006, 0.016), 1.0, 0.7);
        tone(x, 0.0, f * 1.83, 0.006, 1.0, 0.35);
        tone(x, 0.0, r.range(320.0, 520.0), 0.014, 0.9, 0.5);
    });
    scatter(&mut out, &pane, 16.0, 0.0020, 6.0, 0.8, r);
    // gutter: two leaks onto sheet metal, never quite regular
    for (pan, every) in [(0.72, r.range(0.55, 0.8)), (-0.6, r.range(1.1, 1.7))] {
        let k = (n as f32 / SR / every).round().max(1.0);
        let f = r.range(620.0, 980.0);
        for i in 0..k as usize {
            let mut x = vec![0.0; sm(0.35)];
            knock(&mut x, 0.0, 0.0006, 30.0);
            puff(&mut x, 0.0, 0.0003, 0.004, 3000.0, 0.7, 0.6, r);
            let mut tin = Body::new(&[(f, 0.09, 0.05), (f * 1.62, 0.07, 0.04), (f * 2.41, 0.05, 0.035), (f * 3.9, 0.03, 0.02), (210.0, 0.05, 0.06)], 0.012, r);
            let mut x = tin.ring(&x);
            let (at, mm) = (r.range(0.012, 0.03), r.range(1.6, 3.2));
            bubble(&mut x, at, mm, 0.08, 0.06);
            let at = ((i as f32 + 0.5 + 0.16 * r.gauss()) / k).rem_euclid(1.0);
            out.put((at * n as f32) as usize, &x, 0.05 * r.range(0.45, 1.0), pan);
        }
    }
    let gurgle = pool(80, r, 0.12, |x, r| bubble(x, 0.0, r.range(3.2, 9.0), r.range(0.03, 0.15), 1.0));
    let (s, dur) = (r.u(), n as f32 / SR);
    for _ in 0..(38.0 * dur) as usize {
        let u = r.f();
        let g = 0.5 + 0.5 * wob_loop(u * dur, dur, 0.8, s);
        out.put((u * n as f32) as usize, &gurgle[r.below(80)], 0.0045 * g * g * r.range(0.3, 1.0), -0.75 + 0.1 * white(r));
    }
    out
}

/// Wind round the building: buffeting, tree wash and hollow whistles that rise with each gust.
pub fn wind(n: usize, r: &mut Rng) -> Stereo {
    let (s, tune) = (r.u(), from_fn::<f32, 3, _>(|_| r.range(0.92, 1.08)));
    bed(n, r, |c| {
        let c = c as u32;
        let (mut p, mut low, mut wash, mut leaf, mut leaf2) = (Pink::default(), Svf::new(70.0, 0.5), Svf::new(400.0, 0.6), Svf::new(2600.0, 0.5), Svf::new(6500.0, 0.5));
        let mut howl = [Svf::new(300.0, 16.0); 3];
        let mut k = 0u32;
        let (mut g, mut fine) = (0.0, 0.0);
        move |t, q| {
            if k % 32 == 0 {
                // the right ear hears the gust a moment later
                let u = t - 0.12 * c as f32;
                g = (0.5 + 0.42 * wob(u, 0.17, s) + 0.24 * wob(u, 0.43, s + 1) + 0.10 * wob(u, 1.7, s + 2 + c)).clamp(0.05, 1.3);
                fine = 1.0 + 0.4 * wob(t, 7.0, s + 5 + c);
                wash.set(220.0 + 620.0 * g, 0.6);
                for (i, (h, f)) in howl.iter_mut().zip([268.0, 402.0, 655.0]).enumerate() {
                    h.set(f * tune[i] * (0.58 + 0.72 * g + 0.03 * wob(t, 2.3, s + 9 + i as u32)), 13.0 + 5.0 * i as f32);
                }
            }
            k += 1;
            let x = p.run(q);
            let w = howl[0].bp(x) * [0.9, 0.35][c as usize] + howl[1].bp(x) * [0.3, 0.8][c as usize] + howl[2].bp(x) * 0.28;
            (0.8 * low.bp(x) * g * fine + 0.55 * wash.bp(x) * g + 8.0 * w * g * g * g + 0.5 * leaf2.lp(leaf.hp(x)) * g * g * fine) * 0.5
        }
    })
}

/// Far thunder: a tortuous channel is thousands of N-waves arriving one after another through the wet air.
pub fn thunder(dur: f32, r: &mut Rng) -> Stereo {
    let n = sm(dur);
    let mut x = vec![0.0f32; n];
    let mut t = 0.05;
    let mut a = 0.75;
    while t < dur * 0.62 {
        // one peal
        let len = r.range(0.25, 0.9);
        for _ in 0..(len * 95.0) as usize {
            let u = r.f() * r.f();
            let (at, w) = (sm(t + u * len), sm(r.range(0.006, 0.024)));
            let g = a * (1.0 - 0.7 * u) * r.f().max(0.02).powf(-0.35) * if r.chance(0.5) { 1.0 } else { -1.0 };
            for i in 0..w {
                if let Some(v) = x.get_mut(at + i) {
                    let p = i as f32 / w as f32;
                    *v += g * (1.0 - 2.0 * p) * smoothstep(0.0, 0.12, p) * (1.0 - smoothstep(0.88, 1.0, p));
                }
            }
        }
        t += r.range(0.25, 1.1);
        a *= r.range(0.55, 1.15);
    }
    // echoes off hills and cloud, different for each ear
    let ir: [Vec<f32>; 4] = from_fn(|k| {
        let mut f = Svf::new(420.0, 0.5);
        (0..sm(2.8)).map(|i| { let t = i as f32 / SR; let e = ad(t, 0.05, 2.6) * 0.05; f.lp(r.gauss()) * e + if i == 0 && k % 3 == 0 { 0.55 } else { 0.0 } }).collect()
    });
    let mut out = convolve(&Stereo::mono(x), &ir);
    out.l.truncate(n);
    out.r.truncate(n);
    let s = r.u();
    for (c, ch) in [&mut out.l, &mut out.r].into_iter().enumerate() {
        let (mut f, mut g, mut sub, mut hp, mut p) = (Svf::new(300.0, 0.6), Svf::new(300.0, 0.6), Svf::new(52.0, 0.9), Svf::new(24.0, 0.7), Pink::default());
        let mut q = Rng::new(s + 77 * c as u32);
        for (i, v) in ch.iter_mut().enumerate() {
            let t = i as f32 / SR;
            if i % 32 == 0 {
                let fc = 130.0 + 950.0 * (-t / 1.2).exp();
                f.set(fc, 0.6);
                g.set(fc * 1.4, 0.6);
            }
            let roll = smoothstep(0.0, 0.5, t) * (0.6 + 0.4 * wob(t, 2.2, s)) * (-t / (dur * 0.35)).exp();
            *v = hp.hp(g.lp(f.lp(*v)) + 2.2 * sub.lp(p.run(&mut q)) * roll) * (1.0 - smoothstep(dur * 0.7, dur, t));
        }
    }
    out
}

/// Rare quiet events of an old building, already softened by distance.
fn settle(out: &mut Stereo, every: f32, g: f32, modes: &[(f32, f32, f32)], r: &mut Rng) {
    let n = out.len();
    for _ in 0..(out.secs() / every).round().max(1.0) as usize {
        let mut x = vec![0.0; sm(1.6)];
        let mut t = 0.02;
        for _ in 0..1 + r.below(3) {
            let (w, a) = (r.range(0.002, 0.006), r.range(0.3, 1.0));
            knock(&mut x, t, w, a * 40.0);
            t += r.range(0.05, 0.4);
        }
        let mut y = Body::new(modes, 0.15, r).ring(&x);
        lowpass(&mut y, 900.0);
        out.put(r.below(n), &y, g * r.range(0.3, 1.0), white(r));
    }
}

/// A small dead room at night: almost nothing, but not digital silence.
pub fn room_tone(n: usize, r: &mut Rng) -> Stereo {
    let mut out = bed(n, r, |c| {
        let (mut p, mut low, mut a, mut air) = (Pink::default(), Svf::new(95.0, 0.5), Svf::new([176.0, 183.0][c], 2.0), Svf::new(1500.0, 0.25));
        move |t, q| {
            let x = p.run(q);
            (0.8 * low.bp(x) + 0.25 * a.bp(x) + 0.10 * air.bp(x)) * (1.0 + 0.15 * wob(t, 0.3, 5 + c as u32)) * 0.4
        }
    });
    settle(&mut out, 5.0, 0.010, &[(210.0, 0.10, 0.05), (390.0, 0.07, 0.04), (760.0, 0.04, 0.03)], r);
    out
}

/// A long corridor breathing: air columns, a draught under a far door, pipes that knock somewhere.
pub fn corridor_tone(n: usize, r: &mut Rng) -> Stereo {
    let s = r.u();
    let mut out = bed(n, r, |c| {
        let list = [(46.0, 1.1), (57.0, 0.95), (71.5, 1.0), (92.0, 0.5), (114.0, 0.55), (143.0, 0.4), (171.0, 0.33), (214.0, 0.22), (286.0, 0.14)];
        let mut col = list.map(|(f, a)| (Svf::new(f * [1.0, 1.013][c], 11.0), a));
        let (mut p, mut air, mut d1, mut d2) = (Pink::default(), Svf::new(700.0, 0.4), Svf::new(200.0, 22.0), Svf::new(300.0, 26.0));
        let (mut k, mut g) = (0u32, 0.0);
        move |t, q| {
            if k % 48 == 0 {
                g = (0.60 + 0.6 * wob(t, 0.23, s) + 0.18 * wob(t, 0.7, s + 1)).max(0.0);
                let f = 188.0 * (1.0 + 0.10 * g + 0.012 * wob(t, 1.3, s + 2));
                d1.set(f, 24.0);
                d2.set(f * 1.498 + c as f32, 30.0);
            }
            k += 1;
            let x = p.run(q);
            let tone: f32 = col.iter_mut().map(|(f, a)| f.bp(x) * *a).sum();
            0.8 * tone + 0.10 * air.bp(x) + (3.0 * d1.bp(x) + 1.6 * d2.bp(x)) * g * g
        }
    });
    settle(&mut out, 7.0, 0.10, &[(148.0, 0.5, 0.05), (244.0, 0.7, 0.05), (411.0, 0.6, 0.04), (693.0, 0.4, 0.02)], r);
    out
}

/// One drop: a faint tap, then the bubble it traps sings, then a smaller one.
fn drip(f: f32, onto_water: bool, r: &mut Rng) -> Vec<f32> {
    let mut x = vec![0.0; sm(0.4)];
    if onto_water {
        puff(&mut x, 0.0, 0.0002, 0.003, 4200.0, 0.8, 0.22, r);
        let at = r.range(0.007, 0.018);
        tone(&mut x, at, f, r.range(0.05, 0.10), 1.10, 0.9);
        tone(&mut x, at, f * 0.5, 0.05, 1.05, 0.22);
        let at = at + r.range(0.03, 0.06);
        tone(&mut x, at, f * r.range(1.25, 1.7), 0.035, 1.12, 0.32);
        puff(&mut x, at + 0.02, 0.004, 0.06, 2600.0, 0.8, 0.05, r);
    } else {
        puff(&mut x, 0.0, 0.0002, 0.009, 2300.0, 0.7, 1.3, r);
        tone(&mut x, 0.0, r.range(480.0, 700.0), 0.02, 0.8, 0.5);
        crackle(&mut x[sm(0.004)..sm(0.05)], r, (2500.0, 8000.0), (0.002, 0.006), 0.08, |_| 500.0);
    }
    x
}
/// Taps and ceilings that leak: each spot has its own pitch, place and slightly uneven clock.
pub fn drips(n: usize, r: &mut Rng) -> Stereo {
    let mut out = Stereo::new(n);
    let dur = n as f32 / SR;
    for i in 0..5 {
        let every = [1.35, 2.3, 0.86, 3.4, 5.1][i] * r.range(0.85, 1.2);
        let k = (dur / every).round().max(1.0);
        let (f, pan, g, wet) = (r.range(850.0, 2300.0), white(r) * 0.95, [1.0, 0.7, 0.28, 0.8, 1.2][i], i != 2);
        for j in 0..k as usize {
            let x = drip(f * (1.0 + 0.05 * r.gauss()), wet, r);
            let at = ((j as f32 + 0.5 + 0.07 * r.gauss()) / k + i as f32 * 0.137).rem_euclid(1.0);
            out.put((at * n as f32) as usize, &x, g * r.range(0.55, 1.0) * 0.3, pan);
        }
    }
    out
}

/// A single heavy drop falling into a deep iron tub.
pub fn water_drop(r: &mut Rng) -> Stereo {
    let mut x = vec![0.0; sm(1.1)];
    puff(&mut x, 0.0, 0.0003, 0.005, 3400.0, 0.7, 0.35, r);
    let f = r.range(620.0, 980.0);
    let at = r.range(0.012, 0.02);
    tone(&mut x, at, f, 0.13, 1.16, 1.0);
    tone(&mut x, at, f * 0.52, 0.10, 1.1, 0.4);
    tone(&mut x, at + r.range(0.05, 0.08), f * 1.55, 0.05, 1.15, 0.35);
    tone(&mut x, at + r.range(0.11, 0.16), f * 1.9, 0.04, 1.1, 0.16);
    crackle(&mut x[sm(0.09)..sm(0.4)], r, (1500.0, 5000.0), (0.006, 0.02), 0.05, |t| 60.0 * (1.0 - t / 0.35));
    let mut tub = Body::new(&[(172.0, 0.5, 0.004), (263.0, 0.45, 0.004), (418.0, 0.35, 0.003), (655.0, 0.3, 0.0025)], 0.02, r);
    let y = tub.ring(&x);
    x.iter_mut().zip(y).for_each(|(a, b)| *a += b);
    let mut out = Stereo::new(x.len() + 64);
    out.put(0, &x, 0.6, 0.12 * white(r));
    out
}

/// Something moves under the surface: slow sloshes, low bubbles, a trickle back down the enamel.
pub fn ripple(r: &mut Rng) -> Stereo {
    let mut out = Stereo::new(sm(2.8));
    for _ in 0..4 {
        let (t0, len, pan) = (r.range(0.0, 1.3), r.range(0.35, 0.9), white(r) * 0.5);
        let mut x = vec![0.0; sm(len + 0.3)];
        let (mut f, s, f0) = (Svf::new(500.0, 1.4), r.u(), r.range(330.0, 720.0));
        for (i, v) in x.iter_mut().enumerate() {
            let t = i as f32 / SR;
            if i % 32 == 0 {
                f.set(f0 * (1.0 + 0.8 * (t / len) + 0.35 * wob(t, 9.0, s)), 1.6);
            }
            let e = (std::f32::consts::PI * (t / len).min(1.0)).sin().powi(2) * (0.65 + 0.35 * wob(t, 13.0, s + 1));
            *v = f.bp(white(r)) * e * 0.35;
        }
        out.put(sm(t0), &x, 0.5, pan);
    }
    let mut x = vec![0.0; sm(2.5)];
    for _ in 0..46 {
        let (t, mm, a) = (0.1 + 1.9 * r.f() * r.f().sqrt(), r.range(1.8, 8.5), r.range(0.04, 0.3));
        bubble(&mut x, t, mm, r.range(0.04, 0.2), a);
    }
    out.put(sm(0.1), &x, 0.55, 0.1);
    out
}
