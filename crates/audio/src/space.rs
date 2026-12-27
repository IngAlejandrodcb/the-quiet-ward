//! The two rooms every sound is heard in: impulse responses from image sources and a dense coloured tail.
use crate::dsp::*;
use world::noise::Rng;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Space {
    /// Long tiled corridor, about 3.2 s.
    Hall,
    /// Small plastered room, about 0.9 s.
    Room,
}

/// True-stereo impulse response: [L to L, L to R, R to L, R to R] (the channel order of a 4-channel Web Audio convolver).
/// Unit energy per input, so a send of 1 returns about as much power as went in. Direct sound is not included.
#[allow(clippy::type_complexity)]
pub fn impulse(s: Space) -> [Vec<f32>; 4] {
    // size, wall reflection, (band centre, t60), end of the discrete part, length
    let (dim, wall, bands, mix, len): ([f32; 3], f32, &[(f32, f32)], f32, f32) = match s {
        Space::Hall => ([2.4, 3.1, 46.0], 0.93, &[(90.0, 2.5), (180.0, 2.9), (360.0, 3.2), (720.0, 3.2), (1440.0, 2.9), (2880.0, 2.2), (5760.0, 1.35), (11500.0, 0.65)], 0.11, 3.6),
        Space::Room => ([3.6, 2.8, 4.7], 0.86, &[(90.0, 1.1), (180.0, 1.0), (360.0, 0.9), (720.0, 0.85), (1440.0, 0.8), (2880.0, 0.7), (5760.0, 0.5), (11500.0, 0.3)], 0.035, 1.1),
    };
    let n = sm(len);
    let ear = [[dim[0] * 0.5 - 0.1, 1.62, dim[2] * 0.42], [dim[0] * 0.5 + 0.1, 1.62, dim[2] * 0.42]];
    let src = [[dim[0] * 0.5 - 0.75, 0.9, dim[2] * 0.42 - 1.9], [dim[0] * 0.5 + 0.75, 0.9, dim[2] * 0.42 - 1.9]];
    let mut out: [Vec<f32>; 4] = std::array::from_fn(|k| {
        let (a, e) = (src[k / 2], ear[k % 2]);
        let mut r = Rng::new(0x5eed + k as u32 * 7 + s as u32 * 100);
        let mut early = vec![0.0f32; n];
        let reach = mix * 1.6 * 343.0;
        let count = |d: f32| (reach / d) as i32 / 2 + 1;
        let direct = (0..3).map(|i| (a[i] - e[i]).powi(2)).sum::<f32>().sqrt();
        for i in -count(dim[0])..=count(dim[0]) {
            for j in -count(dim[1])..=count(dim[1]) {
                for l in -count(dim[2])..=count(dim[2]) {
                    for m in 1..=8 {
                        let f = [m & 1, m >> 1 & 1, m >> 2 & 1];
                        let k3 = [i, j, l];
                        let d = (0..3).map(|c| (2.0 * k3[c] as f32 * dim[c] + if f[c] == 1 { -a[c] } else { a[c] } - e[c]).powi(2)).sum::<f32>().sqrt();
                        let hits: i32 = (0..3).map(|c| (2 * k3[c] - f[c]).abs()).sum();
                        if hits == 0 || d > reach {
                            continue;
                        }
                        // tiles are never quite flat: jitter grows with every bounce
                        let t = (d - direct).max(0.0) / 343.0 * SR + 40.0 + hits as f32 * 1.5 * r.f();
                        let g = wall.powi(hits) / d * if r.chance(0.06) { -1.0 } else { 1.0 };
                        let (i0, fr) = (t as usize, t.fract());
                        if i0 + 1 < n {
                            early[i0] += g * (1.0 - fr);
                            early[i0 + 1] += g * fr;
                        }
                    }
                }
            }
        }
        let e0 = early[sm(mix * 0.5)..sm(mix * 1.2)].iter().map(|x| x * x).sum::<f32>() / sm(mix * 0.7) as f32;
        let tail = tail(n, bands, &mut r);
        let g = (e0 / (tail[sm(mix)..sm(mix * 2.0)].iter().map(|x| x * x).sum::<f32>() / sm(mix) as f32)).sqrt();
        let g = if s == Space::Hall { g } else { g * 0.7 };
        let mut soft = Svf::new(if s == Space::Hall { 9000.0 } else { 6500.0 }, 0.6);
        early.iter().zip(&tail).enumerate().map(|(i, (a, b))| {
            let t = i as f32 / SR;
            let k = world::noise::smoothstep(mix * 0.25, mix * 1.3, t);
            let end = 1.0 - world::noise::smoothstep(len - 0.25, len, t);
            (soft.lp(*a) * (1.0 - k) + b * g * k) * end
        }).collect()
    });
    for x in out.iter_mut() {
        highpass(x, 45.0);
    }
    for side in 0..2 {
        let e: f32 = out[side * 2..side * 2 + 2].iter().flatten().map(|x| x * x).sum::<f32>() * 0.5;
        out[side * 2..side * 2 + 2].iter_mut().flatten().for_each(|x| *x /= e.sqrt() * std::f32::consts::SQRT_2);
    }
    out
}

/// Dense reverberant noise: octave bands (centre, t60) each dying at their own pace.
pub fn tail(n: usize, bands: &[(f32, f32)], r: &mut Rng) -> Vec<f32> {
    let noise: Vec<f32> = (0..n).map(|_| r.gauss()).collect();
    let mut out = vec![0.0f32; n];
    for (b, &(f, t60)) in bands.iter().enumerate() {
        let (mut lo, mut hi) = (Svf::new(f * 1.414, 0.707), Svf::new(f * 0.707, 0.707));
        let (mut e, k) = (1.0f64, (-6.9078 / SR as f64 / t60 as f64).exp());
        for (y, x) in out.iter_mut().zip(&noise) {
            let mut v = *x;
            if b + 1 < bands.len() {
                v = lo.lp(v);
            }
            if b > 0 {
                v = hi.hp(v);
            }
            *y += v * e as f32;
            e *= k;
        }
    }
    out
}

/// Wet signal only.
pub fn reverb(x: &Stereo, s: Space) -> Stereo {
    convolve(x, &impulse(s))
}
