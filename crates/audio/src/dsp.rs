//! Signal toolbox: stereo buffers, filters, resonators, noise, grains, FFT convolution.
use std::f32::consts::{FRAC_PI_4, PI, TAU};
use world::noise::{Rng, hash3, lerp, smooth, unit};

/// Sample rate of everything in this crate.
pub const SR: f32 = 48000.0;

/// Seconds to samples.
#[inline]
pub fn sm(t: f32) -> usize {
    (t.max(0.0) * SR).round() as usize
}
#[inline]
pub fn db(x: f32) -> f32 {
    10f32.powf(x / 20.0)
}

/// Two channels at 48 kHz.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Stereo {
    pub l: Vec<f32>,
    pub r: Vec<f32>,
}
impl Stereo {
    pub fn new(n: usize) -> Self {
        Stereo { l: vec![0.0; n], r: vec![0.0; n] }
    }
    pub fn mono(x: Vec<f32>) -> Self {
        Stereo { l: x.clone(), r: x }
    }
    pub fn len(&self) -> usize {
        self.l.len()
    }
    pub fn is_empty(&self) -> bool {
        self.l.is_empty()
    }
    pub fn secs(&self) -> f32 {
        self.len() as f32 / SR
    }
    pub fn peak(&self) -> f32 {
        self.l.iter().chain(&self.r).fold(0.0, |m, x| m.max(x.abs()))
    }
    pub fn scale(&mut self, g: f32) {
        self.l.iter_mut().chain(&mut self.r).for_each(|x| *x *= g);
    }
    pub fn add(&mut self, o: &Stereo, g: f32) {
        self.l.iter_mut().zip(&o.l).for_each(|(a, b)| *a += b * g);
        self.r.iter_mut().zip(&o.r).for_each(|(a, b)| *a += b * g);
    }
    /// LRLR..., as sound cards and WAV files want it.
    pub fn interleaved(&self) -> Vec<f32> {
        self.l.iter().zip(&self.r).flat_map(|(a, b)| [*a, *b]).collect()
    }
    /// Add a mono sound at sample `at`: constant-power pan plus the delay between the ears.
    /// Indices wrap round, so events near the end of a loop ring on at its start; one-shots never reach the end.
    pub fn put(&mut self, at: usize, x: &[f32], g: f32, pan: f32) {
        let n = self.len();
        if n == 0 {
            return;
        }
        let a = (pan.clamp(-1.0, 1.0) + 1.0) * FRAC_PI_4;
        let late = |p: f32| (p.max(0.0) * 26.0) as usize;
        for (ch, g, d) in [(&mut self.l, g * a.cos(), late(pan)), (&mut self.r, g * a.sin(), late(-pan))] {
            let mut i = (at + d) % n;
            for v in x {
                ch[i] += v * g;
                i += 1;
                if i == n {
                    i = 0;
                }
            }
        }
    }
    /// Scale to a peak of `p`, then saturate softly: above 1 it packs the sound together.
    pub fn drive(&mut self, p: f32) {
        let g = p / self.peak().max(1e-9);
        self.map(|_, l, r| ((l * g).tanh(), (r * g).tanh()));
    }
    /// Per-sample edit with time in seconds.
    pub fn map(&mut self, mut f: impl FnMut(f32, f32, f32) -> (f32, f32)) {
        for (i, (l, r)) in self.l.iter_mut().zip(&mut self.r).enumerate() {
            (*l, *r) = f(i as f32 / SR, *l, *r);
        }
    }
}

/// Smooth random control in -1..1 that changes about `rate` times a second.
#[inline]
pub fn wob(t: f32, rate: f32, seed: u32) -> f32 {
    world::noise::wobble(t * rate, seed)
}
/// The same, closing on itself every `dur` seconds.
#[inline]
pub fn wob_loop(t: f32, dur: f32, rate: f32, seed: u32) -> f32 {
    let c = (rate * dur).round().max(1.0);
    let x = t / dur * c;
    let i = x.floor();
    let g = |k: i32| unit(hash3(k.rem_euclid(c as i32), 0, 0, seed)) * 2.0 - 1.0;
    lerp(g(i as i32), g(i as i32 + 1), smooth(x - i))
}
/// Nearest frequency that completes whole cycles in `dur`.
pub fn snap(f: f32, dur: f32) -> f32 {
    (f * dur).round().max(1.0) / dur
}
/// How much extra to render so that `seam` can close a loop of `n` samples.
pub fn spare(n: usize) -> usize {
    (n / 3).min(sm(1.5))
}
/// Close a loop: the part beyond `n` is faded into the start (equal power, for uncorrelated noise).
pub fn seam(mut x: Vec<f32>, n: usize) -> Vec<f32> {
    let k = x.len() - n;
    for i in 0..k {
        let (s, c) = ((i as f32 + 0.5) / k as f32 * PI * 0.5).sin_cos();
        x[i] = x[i] * s + x[n + i] * c;
    }
    x.truncate(n);
    x
}
/// Rise in `a` seconds, then fall by 60 dB in `d`.
#[inline]
pub fn ad(t: f32, a: f32, d: f32) -> f32 {
    if t < 0.0 {
        0.0
    } else if t < a {
        let x = t / a;
        x * x * (3.0 - 2.0 * x)
    } else {
        (-6.9078 * (t - a) / d).exp()
    }
}

/// White noise in -1..1.
#[inline]
pub fn white(r: &mut Rng) -> f32 {
    r.f() * 2.0 - 1.0
}
/// Pink noise (Kellet's filter), about -12 dB RMS.
#[derive(Clone, Default)]
pub struct Pink([f32; 4]);
impl Pink {
    #[inline]
    pub fn run(&mut self, r: &mut Rng) -> f32 {
        let (w, b) = (white(r), &mut self.0);
        b[0] = 0.99765 * b[0] + w * 0.099046;
        b[1] = 0.963 * b[1] + w * 0.2965164;
        b[2] = 0.57 * b[2] + w * 1.0526913;
        (b[0] + b[1] + b[2] + w * 0.1848) * 0.22
    }
}

/// Two-pole state-variable filter, steady under fast modulation. The band output peaks at 1.
#[derive(Clone, Copy, Default)]
pub struct Svf {
    g: f32,
    k: f32,
    d: f32,
    a: f32,
    b: f32,
}
impl Svf {
    pub fn new(f: f32, q: f32) -> Self {
        let mut s = Svf::default();
        s.set(f, q);
        s
    }
    #[inline]
    pub fn set(&mut self, f: f32, q: f32) {
        self.g = (PI * f.clamp(5.0, SR * 0.46) / SR).tan();
        self.k = 1.0 / q;
        self.d = 1.0 / (1.0 + self.g * (self.g + self.k));
    }
    /// (low, band, high)
    #[inline]
    pub fn run(&mut self, x: f32) -> (f32, f32, f32) {
        let h = (x - (self.k + self.g) * self.a - self.b) * self.d;
        let v = self.g * h;
        let b = v + self.a;
        self.a = b + v + 1e-20;
        let w = self.g * b;
        let l = w + self.b;
        self.b = l + w + 1e-20;
        (l, b * self.k, h)
    }
    #[inline]
    pub fn lp(&mut self, x: f32) -> f32 {
        self.run(x).0
    }
    #[inline]
    pub fn bp(&mut self, x: f32) -> f32 {
        self.run(x).1
    }
    #[inline]
    pub fn hp(&mut self, x: f32) -> f32 {
        self.run(x).2
    }
}
/// Fourth-order Butterworth low-pass over a buffer.
pub fn lowpass(x: &mut [f32], f: f32) {
    let (mut a, mut b) = (Svf::new(f, 0.541), Svf::new(f, 1.307));
    x.iter_mut().for_each(|v| *v = b.lp(a.lp(*v)));
}
/// Second-order high-pass over a buffer.
pub fn highpass(x: &mut [f32], f: f32) {
    let mut a = Svf::new(f, 0.707);
    x.iter_mut().for_each(|v| *v = a.hp(*v));
}
/// Run a filter twice round a loop so that its state closes too.
pub fn filter_loop(x: &mut [f32], mut f: impl FnMut(f32) -> f32) {
    for v in x.iter() {
        f(*v);
    }
    x.iter_mut().for_each(|v| *v = f(*v));
}

/// A resonance: `new(f, t60, a)` rings at amplitude `a` after a unit impulse.
#[derive(Clone, Copy)]
pub struct Mode {
    a1: f64,
    a2: f64,
    g: f64,
    y1: f64,
    y2: f64,
}
impl Mode {
    pub fn new(f: f32, t60: f32, a: f32) -> Self {
        let mut m = Mode { a1: 0.0, a2: 0.0, g: 0.0, y1: 0.0, y2: 0.0 };
        m.set(f, t60, a);
        m
    }
    pub fn set(&mut self, f: f32, t60: f32, a: f32) {
        let w = f.min(SR * 0.45) as f64 * std::f64::consts::TAU / SR as f64;
        let r = (-6.9078 / (t60 as f64 * SR as f64)).exp();
        (self.a1, self.a2, self.g) = (2.0 * r * w.cos(), -r * r, a as f64 * w.sin());
    }
    #[inline]
    pub fn run(&mut self, x: f64) -> f64 {
        // the tiny offset flushes denormals
        let y = x * self.g + self.a1 * self.y1 + self.a2 * self.y2 + 1e-30 - 1e-30;
        self.y2 = self.y1;
        self.y1 = y;
        y
    }
}
/// A resonating object: a list of (frequency, t60, amplitude), each detuned by up to `spread`.
pub struct Body(pub Vec<Mode>);
impl Body {
    pub fn new(modes: &[(f32, f32, f32)], spread: f32, r: &mut Rng) -> Self {
        Body(modes.iter().map(|m| Mode::new(m.0 * (1.0 + spread * white(r)), m.1 * r.range(0.8, 1.25), m.2 * r.range(0.7, 1.3))).collect())
    }
    #[inline]
    pub fn run(&mut self, x: f32) -> f32 {
        let x = x as f64;
        self.0.iter_mut().map(|m| m.run(x)).sum::<f64>() as f32
    }
    /// Answer to an excitation signal.
    pub fn ring(&mut self, x: &[f32]) -> Vec<f32> {
        x.iter().map(|v| self.run(*v)).collect()
    }
}

/// Smooth force pulse `w` seconds wide with unit area times `a`: short is bright, long is dull.
pub fn knock(x: &mut [f32], at: f32, w: f32, a: f32) {
    let (i0, k) = (sm(at), sm(w).max(2));
    for i in 0..k {
        if let Some(v) = x.get_mut(i0 + i) {
            *v += a * (1.0 - (TAU * (i as f32 + 0.5) / k as f32).cos()) / k as f32;
        }
    }
}
/// Decaying burst of band-passed noise.
#[allow(clippy::too_many_arguments)]
pub fn puff(x: &mut [f32], at: f32, att: f32, dec: f32, f: f32, q: f32, a: f32, r: &mut Rng) {
    let mut b = Svf::new(f, q);
    for (i, v) in x.iter_mut().skip(sm(at)).take(sm(att + dec * 1.3)).enumerate() {
        *v += a * ad(i as f32 / SR, att, dec) * b.bp(white(r));
    }
}
/// Decaying sine whose pitch moves by the factor `bend` over the decay.
pub fn tone(x: &mut [f32], at: f32, f: f32, dec: f32, bend: f32, a: f32) {
    let mut ph = 0.0f32;
    let att = (0.6 / f).min(0.004);
    for (i, v) in x.iter_mut().skip(sm(at)).take(sm(att + dec * 1.2)).enumerate() {
        let t = i as f32 / SR;
        ph = (ph + f * (1.0 + (bend - 1.0) * (t / dec).min(1.0)) / SR).fract();
        *v += a * ad(t, att, dec) * (ph * TAU).sin();
    }
}
/// Air bubble closing under water: radius in millimetres sets pitch and damping (Minnaert, van den Doel).
pub fn bubble(x: &mut [f32], at: f32, mm: f32, rise: f32, a: f32) {
    let r = mm * 1e-3;
    let d = 0.13 / r + 0.0072 * r.powf(-1.5);
    tone(x, at, 3.0 / r, 6.9 / d, 1.0 + rise, a);
}
/// Many tiny ticks (grit, grass, glass dust, cotton): `rate(t)` per second, power-law loudness.
pub fn crackle(x: &mut [f32], r: &mut Rng, f: (f32, f32), dec: (f32, f32), a: f32, rate: impl Fn(f32) -> f32) {
    let end = x.len() as f32 / SR;
    let most = (0..=64).map(|i| rate(i as f32 / 64.0 * end)).fold(1.0, f32::max);
    let mut t = 0.0;
    loop {
        t -= (1.0 - r.f()).ln() / most;
        if t >= end {
            break;
        }
        let d = (rate(t) / most).clamp(0.0, 1.0);
        if r.f() < d {
            // a thin crowd is also a gentle one
            let g = a * r.f().max(0.006).powf(-0.42) * 0.42 * d.powf(0.4);
            let g = if r.chance(0.5) { g } else { -g };
            let (f, dec) = (f.0 * (f.1 / f.0).powf(r.f()), r.range(dec.0, dec.1));
            tone(x, t, f, dec, r.range(0.8, 1.1), g);
        }
    }
}
/// Stick-slip friction: a train of sudden releases, `rate(t)` per second, harder the longer it stuck.
pub fn slips(n: usize, r: &mut Rng, jitter: f32, rate: impl Fn(f32) -> f32, force: impl Fn(f32) -> f32) -> Vec<f32> {
    let mut x = vec![0.0; n];
    let end = n as f32 / SR;
    let mut t = 0.0;
    while t < end {
        let hz = rate(t);
        let gap = (1.0 + jitter * r.gauss()).max(0.2) / hz.max(4.0);
        let a = force(t) * (gap * 60.0).powf(0.35) * (1.0 + 0.6 * jitter * r.gauss()).max(0.1);
        if a > 0.0 {
            let w = r.range(0.00012, 0.0003);
            knock(&mut x, t, w, a);
            knock(&mut x, t + w * r.range(1.0, 2.5), w * 2.5, -a * 0.85);
        }
        t += gap;
    }
    x
}

/// Steady sine by rotation: `hz`, starting phase 0..1.
pub struct Spin([f64; 4]);
impl Spin {
    pub fn new(hz: f32, phase: f32) -> Self {
        let tau = std::f64::consts::TAU;
        let ((s, c), (ds, dc)) = ((phase as f64 * tau).sin_cos(), (hz as f64 / SR as f64 * tau).sin_cos());
        Spin([s, c, ds, dc])
    }
    #[allow(clippy::should_implement_trait)]
    #[inline]
    pub fn next(&mut self) -> f32 {
        let [s, c, ds, dc] = self.0;
        (self.0[0], self.0[1]) = (s * dc + c * ds, c * dc - s * ds);
        s as f32
    }
}

/// Band-limited sawtooth step; `p` phase 0..1, `dp` phase increment.
#[inline]
pub fn saw(p: f32, dp: f32) -> f32 {
    let mut y = 2.0 * p - 1.0;
    if p < dp {
        let t = p / dp;
        y -= 2.0 * t - t * t - 1.0;
    } else if p > 1.0 - dp {
        let t = (p - 1.0) / dp;
        y -= t * t + 2.0 * t + 1.0;
    }
    y
}

/// In-place radix-2 FFT of split complex data.
pub struct Fft {
    n: usize,
    tw: Vec<(f32, f32)>,
}
impl Fft {
    pub fn new(n: usize) -> Self {
        assert!(n.is_power_of_two());
        let tw = (0..n / 2).map(|i| { let (s, c) = (-std::f64::consts::TAU * i as f64 / n as f64).sin_cos(); (c as f32, s as f32) }).collect();
        Fft { n, tw }
    }
    /// Unscaled in both directions. The inverse is the forward transform with the parts swapped.
    pub fn run(&self, re: &mut [f32], im: &mut [f32]) {
        let n = self.n;
        let sh = usize::BITS - n.trailing_zeros();
        for i in 0..n {
            let j = i.reverse_bits() >> sh;
            if i < j {
                re.swap(i, j);
                im.swap(i, j);
            }
        }
        let mut h = 1;
        while h < n {
            let step = n / (2 * h);
            for (r, i) in re.chunks_exact_mut(2 * h).zip(im.chunks_exact_mut(2 * h)) {
                let ((r0, r1), (i0, i1)) = (r.split_at_mut(h), i.split_at_mut(h));
                for k in 0..h {
                    let (c, s) = self.tw[k * step];
                    let (x, y) = (r1[k] * c - i1[k] * s, r1[k] * s + i1[k] * c);
                    (r1[k], i1[k]) = (r0[k] - x, i0[k] - y);
                    r0[k] += x;
                    i0[k] += y;
                }
            }
            h *= 2;
        }
    }
}

/// Run a job for every index: in parallel natively, one after another in the browser. Results stay in order.
pub fn par<T: Send>(n: usize, f: impl Fn(usize) -> T + Sync + Send) -> Vec<T> {
    #[cfg(not(target_arch = "wasm32"))]
    return rayon::iter::ParallelIterator::collect(rayon::iter::ParallelIterator::map(rayon::iter::IntoParallelIterator::into_par_iter(0..n), f));
    #[cfg(target_arch = "wasm32")]
    (0..n).map(f).collect()
}

/// Convolution with a true-stereo impulse response [left to left, left to right, right to left, right to right].
pub fn convolve(x: &Stereo, ir: &[Vec<f32>; 4]) -> Stereo {
    let m = ir.iter().map(Vec::len).max().unwrap_or(0).max(1);
    let n = (2 * m).next_power_of_two().max(1024);
    let hop = n - m;
    let fft = Fft::new(n);
    let h = ir.each_ref().map(|h| {
        let (mut re, mut im) = (h.clone(), vec![0.0; n]);
        re.resize(n, 0.0);
        fft.run(&mut re, &mut im);
        (re, im)
    });
    let blocks = par(x.len().div_ceil(hop), |b| {
        let part = |s: &[f32]| { let mut v = s[b * hop..s.len().min((b + 1) * hop)].to_vec(); v.resize(n, 0.0); v };
        let (mut re, mut im) = (part(&x.l), part(&x.r));
        if re.iter().chain(&im).all(|v| *v == 0.0) {
            return (vec![], vec![]);
        }
        fft.run(&mut re, &mut im);
        let (mut or, mut oi) = (vec![0.0; n], vec![0.0; n]);
        for k in 0..n {
            let j = (n - k) & (n - 1);
            // left and right spectra out of the packed transform
            let (lr, li) = (0.5 * (re[k] + re[j]), 0.5 * (im[k] - im[j]));
            let (rr, ri) = (0.5 * (im[k] + im[j]), 0.5 * (re[j] - re[k]));
            let mul = |h: &(Vec<f32>, Vec<f32>), a: f32, b: f32| (h.0[k] * a - h.1[k] * b, h.0[k] * b + h.1[k] * a);
            let (a, b, c, d) = (mul(&h[0], lr, li), mul(&h[2], rr, ri), mul(&h[1], lr, li), mul(&h[3], rr, ri));
            or[k] = a.0 + b.0 - c.1 - d.1;
            oi[k] = a.1 + b.1 + c.0 + d.0;
        }
        fft.run(&mut oi, &mut or);
        (or, oi)
    });
    let mut out = Stereo::new(x.len() + m);
    let s = 1.0 / n as f32;
    for (b, (l, r)) in blocks.iter().enumerate() {
        out.l[b * hop..].iter_mut().zip(l).for_each(|(a, v)| *a += v * s);
        out.r[b * hop..].iter_mut().zip(r).for_each(|(a, v)| *a += v * s);
    }
    out
}
