//! Loudness (ITU-R BS.1770), true peak, bus compressor and limiter.
use crate::dsp::*;

/// Mean square of consecutive K-weighted 25 ms slices, both channels summed.
fn slices(x: &Stereo) -> Vec<f64> {
    let w = sm(0.025);
    let mut out = vec![0.0f64; x.len().div_ceil(w)];
    for ch in [&x.l, &x.r] {
        let (mut a, mut b) = ([0.0f64; 2], [0.0f64; 2]);
        for (i, v) in ch.iter().map(|v| *v as f64).enumerate() {
            // high shelf, then the RLB high-pass (coefficients for 48 kHz)
            let y = 1.53512485958697 * v + a[0];
            a[0] = -2.69169618940638 * v + 1.69065929318241 * y + a[1];
            a[1] = 1.19839281085285 * v - 0.73248077421585 * y;
            let z = y + b[0];
            b[0] = -2.0 * y + 1.99004745483398 * z + b[1];
            b[1] = y - 0.99007225036621 * z;
            out[i / w] += z * z / w as f64;
        }
    }
    out
}
fn lufs(ms: f64) -> f32 {
    (-0.691 + 10.0 * ms.max(1e-12).log10()) as f32
}
/// Loudness in windows of `len` seconds every 25 ms. 0.4 = momentary, 3 = short-term.
pub fn windows(x: &Stereo, len: f32) -> Vec<f32> {
    let s = slices(x);
    let k = ((len / 0.025).round() as usize).clamp(1, s.len().max(1));
    s.windows(k).map(|w| lufs(w.iter().sum::<f64>() / k as f64)).collect()
}
pub fn max_loudness(x: &Stereo, len: f32) -> f32 {
    windows(x, len).into_iter().fold(-120.0, f32::max)
}
/// Gated integrated loudness, LUFS.
pub fn integrated(x: &Stereo) -> f32 {
    let s = slices(x);
    let blocks: Vec<f64> = s.windows(16.min(s.len().max(1))).step_by(4).map(|w| w.iter().sum::<f64>() / w.len() as f64).collect();
    let mean = |gate: f32| {
        let k: Vec<f64> = blocks.iter().copied().filter(|b| lufs(*b) > gate).collect();
        if k.is_empty() { 0.0 } else { k.iter().sum::<f64>() / k.len() as f64 }
    };
    lufs(mean(lufs(mean(-70.0)) - 10.0))
}

/// 4x oversampling filter: 4 phases of 12 taps, windowed sinc.
fn phases() -> [[f32; 12]; 4] {
    std::array::from_fn(|p| {
        let mut h: [f32; 12] = std::array::from_fn(|i| {
            let t = i as f32 - 5.0 - p as f32 * 0.25;
            let s = if t.abs() < 1e-6 { 1.0 } else { (std::f32::consts::PI * t).sin() / (std::f32::consts::PI * t) };
            s * (0.5 + 0.5 * (std::f32::consts::PI * t / 6.6).cos())
        });
        let g: f32 = h.iter().sum();
        h.iter_mut().for_each(|v| *v /= g);
        h
    })
}
/// Largest inter-sample magnitude next to every sample, over both channels.
pub fn envelope(x: &Stereo) -> Vec<f32> {
    let h = phases();
    let n = x.len();
    let k = 1 << 16;
    par(n.div_ceil(k), |b| {
        let mut out = vec![0.0f32; k.min(n - b * k)];
        for c in [&x.l, &x.r] {
            for (j, o) in out.iter_mut().enumerate() {
                let i = b * k + j;
                *o = o.max(c[i].abs());
                if i >= 5 && i + 7 <= n {
                    let w = &c[i - 5..i + 7];
                    for p in &h[1..] {
                        *o = o.max(w.iter().zip(p).map(|(a, b)| a * b).sum::<f32>().abs());
                    }
                }
            }
        }
        out
    }).concat()
}
/// True peak in dBTP.
pub fn true_peak(x: &Stereo) -> f32 {
    20.0 * envelope(x).into_iter().fold(1e-9, f32::max).log10()
}

/// Look-ahead limiter: never lets the true peak above `ceil` dBTP.
pub fn limit(x: &mut Stereo, ceil: f32) {
    let env = envelope(x);
    limit_known(x, &env, ceil);
    let over = true_peak(x) - ceil;
    if over > 0.0 {
        x.scale(db(-over));
    }
}
/// The same when the envelope is already at hand; leaves 0.15 dB of margin instead of checking again.
pub fn limit_known(x: &mut Stereo, env: &[f32], ceil: f32) {
    let (c, n, look) = (db(ceil - 0.15), x.len(), sm(0.004));
    if env.iter().all(|e| *e <= c) {
        return;
    }
    // smallest gain needed in the next `look` samples, with a slow release, then averaged over the same time
    let mut need = vec![1.0f32; n + look];
    let mut q: std::collections::VecDeque<(usize, f32)> = Default::default();
    let mut rel = 1.0f32;
    let k = 1.0 - (-1.0 / (0.16 * SR)).exp();
    for i in 0..n + look {
        let g = if i < n { (c / env[i].max(1e-9)).min(1.0) } else { 1.0 };
        while q.back().is_some_and(|b| b.1 >= g) {
            q.pop_back();
        }
        q.push_back((i, g));
        if q[0].0 + look < i {
            q.pop_front();
        }
        rel = (rel + (1.0 - rel) * k).min(q[0].1);
        need[i] = rel;
    }
    let mut sum: f64 = look as f64;
    for i in 0..n + look {
        sum += need[i] as f64 - if i >= look { need[i - look] as f64 } else { 1.0 };
        if i >= look {
            let g = (sum / look as f64) as f32;
            x.l[i - look] *= g;
            x.r[i - look] *= g;
        }
    }
}

/// Gentle stereo-linked bus compressor. Returns the largest reduction in dB.
pub fn compress(x: &mut Stereo, thresh: f32, ratio: f32, attack: f32, release: f32) -> f32 {
    let co = |t: f32| 1.0 - (-1.0 / (t * SR)).exp();
    let (a, r, knee) = (co(attack), co(release), 8.0f32);
    let (mut p, mut g, mut most) = (0.0f32, 0.0f32, 0.0f32);
    let kp = co(0.012);
    x.map(|_, l, rr| {
        p += (0.5 * (l * l + rr * rr) - p) * kp;
        let over = 10.0 * p.max(1e-12).log10() - thresh;
        let want = (1.0 - 1.0 / ratio) * if over > knee * 0.5 { over } else if over > -knee * 0.5 { (over + knee * 0.5).powi(2) / (2.0 * knee) } else { 0.0 };
        g += (want - g) * if want > g { a } else { r };
        most = most.max(g);
        let k = db(-g);
        (l * k, rr * k)
    });
    most
}
