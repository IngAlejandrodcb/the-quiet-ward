//! From linear light to a finished camera image: lens, sensor, film curve, signal and titles.
//!
//! `Post::frame` takes the renderer's HDR buffers at any size and returns 8-bit RGB at delivery size.
//! The rest are small tools for previews (`simple`), metering (`meter`, `Eye`) and the CRT (`crt`).
use crate::render::{Buffers, lum};
use crate::temporal::{boxed, project};
use ab_glyph::{Font, FontRef, PxScale, point};
use glam::{Vec2, Vec3, vec2, vec3};
use rayon::prelude::*;
use std::f32::consts::{PI, TAU};
use world::noise::{Rng, hash, hash3, lerp, smoothstep, unit, vnoise2, wobble};
use world::{Camera, Env, Frame, Torch, film::Look};

/// Surface light behind the fog.
pub fn composite(b: &Buffers) -> Vec<Vec3> {
    b.color.iter().zip(&b.fog).map(|(c, f)| *c * f.w + f.truncate()).collect()
}
/// Log-average exposure weighted to the centre.
pub fn exposure(img: &[Vec3], w: usize, h: usize) -> f32 {
    let (mut s, mut n) = (0.0, 0.0);
    for y in (0..h).step_by(4) {
        for x in (0..w).step_by(4) {
            let (a, b) = (x as f32 / w as f32 - 0.5, y as f32 / h as f32 - 0.5);
            let k = (-(a * a + b * b) * 5.0).exp();
            s += (lum(img[y * w + x]) + 1e-3).ln() * k;
            n += k;
        }
    }
    (0.11 / (s / n).exp()).clamp(0.3, 4.0)
}
pub fn tonemap(c: Vec3) -> Vec3 {
    // ACES fit (Hill)
    let a = vec3(0.59719 * c.x + 0.35458 * c.y + 0.04823 * c.z, 0.076 * c.x + 0.90834 * c.y + 0.01566 * c.z, 0.0284 * c.x + 0.13383 * c.y + 0.83777 * c.z);
    let b = (a * (a + 0.0245786) - 0.000090537) / (a * (0.983729 * a + 0.432951) + 0.238081);
    vec3(1.60475 * b.x - 0.53108 * b.y - 0.07367 * b.z, -0.10208 * b.x + 1.10813 * b.y - 0.00605 * b.z, -0.00327 * b.x - 0.07276 * b.y + 1.07602 * b.z).clamp(Vec3::ZERO, Vec3::ONE)
}
/// Plain preview: ACES and sRGB, no camera.
pub fn simple(img: &[Vec3], ev: f32) -> Vec<u8> {
    img.iter()
        .flat_map(|c| {
            let c = tonemap(*c * ev);
            [c.x, c.y, c.z].map(|v| (world::tex::to_srgb(v) * 255.0 + 0.5) as u8)
        })
        .collect()
}

// ---- exposure ------------------------------------------------------------------------------------------------

/// Light meter: centre-weighted log average of a small noisy render, averaged in blocks first so that the noise
/// does not read as darkness.
pub fn meter(img: &[Vec3], w: usize, h: usize) -> f32 {
    const B: usize = 5;
    let (mut s, mut n) = (0.0, 0.0);
    for y in (0..h).step_by(B) {
        for x in (0..w).step_by(B) {
            let (mut c, mut k) = (0.0, 0.0);
            for j in y..(y + B).min(h) {
                for i in x..(x + B).min(w) {
                    c += lum(img[j * w + i]).min(2.0);
                    k += 1.0;
                }
            }
            let (a, b) = ((x + B / 2) as f32 / w as f32 - 0.5, (y + B / 2) as f32 / h as f32 - 0.5);
            let g = (-(a * a + b * b) * 5.0).exp();
            s += (c / k + 1e-3).ln() * g;
            n += g;
        }
    }
    (s / n).exp()
}

/// The camcorder's auto exposure: quick to close, slow to open, and never enough to lift a dark room into grey.
#[derive(Clone, Copy, Debug, Default)]
pub struct Eye {
    /// log2 of the exposure; none before the first frame of a shot.
    ev: Option<f32>,
}
impl Eye {
    /// Lowest and highest exposure for a set, and the average it aims for.
    fn limits(set: &str) -> (f32, f32, f32) {
        match set {
            "clean" => (0.3, 2.2, 0.20),
            "exterior" => (0.8, 4.5, 0.10),
            "dayroom" | "hydro" | "ward" => (0.8, 4.0, 0.105),
            _ => (0.6, 4.0, 0.11),
        }
    }
    pub fn reset(&mut self) {
        self.ev = None;
    }
    /// Advance by `dt` seconds with the metered average; gives the exposure multiplier.
    pub fn step(&mut self, set: &str, avg: f32, dt: f32) -> f32 {
        let (lo, hi, key) = Self::limits(set);
        let want = (key / avg.max(1e-5)).clamp(lo, hi).log2();
        let ev = self.ev.map_or(want, |e| e + (want - e) * (1.0 - (-dt / if want < e { 0.22 } else { 1.1 }).exp()));
        self.ev = Some(ev);
        ev.exp2()
    }
}

/// Noise as tape and tubes have it: independent from line to line, smeared along the line over `len` dots. -0.5..0.5
#[inline]
fn streaky(x: f32, line: usize, tick: i32, len: f32, k: u32) -> f32 {
    let q = x / len + unit(hash3(line as i32, tick, 0, k));
    let (i, f) = (q.floor(), q.fract());
    let n = |d: i32| unit(hash3(i as i32 + d, line as i32, tick, k));
    lerp(n(0), n(1), f * f * (3.0 - 2.0 * f)) - 0.5
}

// ---- the frame -----------------------------------------------------------------------------------------------

/// What the finishing needs to know about the frame besides its pixels.
pub struct Info<'a> {
    pub frame: &'a Frame,
    /// Camera at the end of the frame interval, for the blur of dust and rain.
    pub next: Option<&'a Camera>,
    pub env: &'a Env,
    pub look: &'a Look,
    /// From `Eye`.
    pub ev: f32,
    /// Frame number: seeds grain and signal trouble.
    pub index: u32,
}

const FONT: &[u8] = include_bytes!("../../../assets/fonts/IMFeENsc28P.ttf");
const GRAIN: usize = 512;
/// Barrel distortion at the corner.
const BARREL: f32 = 0.045;

pub struct Post {
    pub w: usize,
    pub h: usize,
    /// Shutter as a fraction of the frame interval, as in `Opts`.
    pub shutter: f32,
    font: Option<FontRef<'static>>,
    /// Tile of unit-variance noise, a little softer than one pixel: luma, and two weaker chroma channels.
    grain: Vec<Vec3>,
}

/// Smaller copy, [1 3 3 1] filtered.
fn half(src: &[Vec3], w: usize, h: usize) -> (Vec<Vec3>, usize, usize) {
    let (nw, nh) = (w.div_ceil(2), h.div_ceil(2));
    const K: [f32; 4] = [0.125, 0.375, 0.375, 0.125];
    let mut out = vec![Vec3::ZERO; nw * nh];
    out.par_chunks_mut(nw).enumerate().for_each(|(y, row)| {
        for (x, o) in row.iter_mut().enumerate() {
            for (j, kj) in K.iter().enumerate() {
                let r = (2 * y + j).saturating_sub(1).min(h - 1) * w;
                for (i, ki) in K.iter().enumerate() {
                    *o += src[r + (2 * x + i).saturating_sub(1).min(w - 1)] * (kj * ki);
                }
            }
        }
    });
    (out, nw, nh)
}
/// Bilinear lookup, position 0..1.
#[inline]
fn smooth(src: &[Vec3], w: usize, h: usize, u: f32, v: f32) -> Vec3 {
    let (x, y) = ((u * w as f32 - 0.5).clamp(0.0, w as f32 - 1.001), (v * h as f32 - 0.5).clamp(0.0, h as f32 - 1.001));
    let (i, j) = (x as usize, y as usize);
    let (fx, fy) = (x - i as f32, y - j as f32);
    let (i1, j1) = ((i + 1).min(w - 1), (j + 1).min(h - 1));
    src[j * w + i].lerp(src[j * w + i1], fx).lerp(src[j1 * w + i].lerp(src[j1 * w + i1], fx), fy)
}
/// Bilinear with a tent on top: no blocks when a small level is enlarged.
fn tent(src: &[Vec3], w: usize, h: usize, u: f32, v: f32) -> Vec3 {
    let (a, b) = (0.5 / w as f32, 0.5 / h as f32);
    (smooth(src, w, h, u - a, v - b) + smooth(src, w, h, u + a, v - b) + smooth(src, w, h, u - a, v + b) + smooth(src, w, h, u + a, v + b)) * 0.25
}
/// Cubic weights with a = -0.68: Catmull-Rom with a touch of sharpening.
#[inline]
fn crisp(f: f32) -> [f32; 4] {
    const A: f32 = -0.68;
    let near = |x: f32| ((A + 2.0) * x - (A + 3.0)) * x * x + 1.0;
    let far = |x: f32| ((A * x - 5.0 * A) * x + 8.0 * A) * x - 4.0 * A;
    [far(1.0 + f), near(f), near(1.0 - f), far(2.0 - f)]
}

/// Film response, display-coded: a long soft toe that holds detail down to 3%, a slow shoulder.
#[inline]
fn curve(x: f32) -> f32 {
    let x = x.max(0.0);
    let x = (x + 0.25 * x * x).powf(0.91);
    x / (x + 0.345)
}
/// Curve and colour grade. Linear exposed light in, display code 0..1 out.
#[inline]
pub fn develop(c: Vec3) -> Vec3 {
    // dye crosstalk: strong colours give way to white instead of clipping
    let c = c.max(Vec3::ZERO);
    let c = c * 0.9 + Vec3::splat(lum(c) * 0.1);
    let mut d = c.map(curve);
    let y = d.dot(vec3(0.2627, 0.678, 0.0593));
    d = Vec3::splat(y).lerp(d, 0.90);
    // cool green-cyan shadows, warm highlights
    let t = smoothstep(0.03, 0.62, y);
    d *= vec3(0.90, 1.01, 1.02).lerp(vec3(1.045, 1.0, 0.925), t);
    // base density: black is a very dark blue-green, not a hole
    let base = vec3(0.0085, 0.0125, 0.0135);
    base + d * (Vec3::ONE - base)
}

/// Bloom at half size, and lens ghosts at an eighth.
struct Glare {
    bloom: (Vec<Vec3>, usize, usize),
    ghost: Option<(Vec<Vec3>, usize, usize)>,
}

impl Post {
    /// `w`, `h`: delivery size.
    pub fn new(w: usize, h: usize) -> Post {
        let mut r = Rng::new(0x9a1);
        let raw: Vec<Vec3> = (0..GRAIN * GRAIN).map(|_| vec3(r.gauss(), r.gauss(), r.gauss())).collect();
        // wrap-around cross filter: grain has a size
        let at = |x: usize, y: usize| raw[(y % GRAIN) * GRAIN + x % GRAIN];
        let mut grain: Vec<Vec3> = (0..GRAIN * GRAIN)
            .map(|i| {
                let (x, y) = (i % GRAIN + GRAIN, i / GRAIN + GRAIN);
                at(x, y) + (at(x + 1, y) + at(x - 1, y) + at(x, y + 1) + at(x, y - 1)) * 0.34 + (at(x + 1, y + 1) + at(x - 1, y - 1) + at(x + 1, y - 1) + at(x - 1, y + 1)) * 0.1
            })
            .collect();
        let sd = (grain.iter().map(|g| g.x * g.x).sum::<f32>() / grain.len() as f32).sqrt();
        grain.iter_mut().for_each(|g| *g /= sd);
        Post { w, h, shutter: 0.5, font: FontRef::try_from_slice(FONT).ok(), grain }
    }

    /// Where a delivered pixel (0..1) looks in the rendered picture (0..1).
    #[inline]
    fn warp(&self, u: f32, v: f32, zoom: f32) -> (f32, f32) {
        let asp = self.w as f32 / self.h as f32;
        let (x, y) = ((u - 0.5) * 2.0 * asp, (v - 0.5) * 2.0);
        let r2 = (x * x + y * y) / (asp * asp + 1.0);
        let k = (1.0 + BARREL * r2) / (1.0 + BARREL) * zoom;
        (0.5 + (u - 0.5) * k, 0.5 + (v - 0.5) * k)
    }
    /// The other way round: from the rendered picture to a delivered pixel position.
    fn unwarp(&self, u: f32, v: f32) -> Vec2 {
        let (mut a, mut b) = (u, v);
        for _ in 0..4 {
            let (x, y) = self.warp(a, b, 1.0);
            a += u - x;
            b += v - y;
        }
        vec2(a * self.w as f32, b * self.h as f32)
    }

    /// One finished frame, 8-bit RGB, row-major. No picture (`None`) gives black with titles.
    pub fn frame(&self, b: Option<&Buffers>, i: &Info) -> Vec<u8> {
        let mut out = match b.filter(|_| i.look.fade > 0.0) {
            Some(b) => self.picture(b, i),
            None => vec![Vec3::ZERO; self.w * self.h],
        };
        self.titles(&mut out, i);
        self.sensor(&mut out, i.index);
        if i.look.glitch > 0.0 {
            out = self.trouble(&out, i.look.glitch.min(1.0), i.index);
        }
        out.par_iter().flat_map_iter(|c| [c.x, c.y, c.z].map(|v| (v * 255.0 + 0.5) as u8)).collect()
    }

    /// Lens and film: linear buffers to display code, at delivery size.
    fn picture(&self, b: &Buffers, i: &Info) -> Vec<Vec3> {
        let (w, h) = (b.w, b.h);
        let k = i.ev * i.look.exposure * i.look.fade * (1.0 + 12.0 * i.look.white * i.look.white);
        let img: Vec<Vec3> = b.color.par_iter().zip(&b.fog).map(|(c, f)| (*c * f.w + f.truncate()) * k).collect();
        let glare = self.glare(&img, w, h);
        let motes = self.motes(b, i, k);
        // resample in a log space, where a lamp next to darkness does not ring
        let code: Vec<Vec3> = img.par_iter().map(|c| (Vec3::ONE + *c * 6.0).map(f32::ln)).collect();
        let half_fov = (i.frame.cam.fov * 0.5).tan();
        let asp = self.w as f32 / self.h as f32;
        let shade = |u: f32, v: f32| {
            let (x, y) = ((u - 0.5) * 2.0 * asp * half_fov, (v - 0.5) * 2.0 * half_fov);
            lerp(1.0, 1.0 / (1.0 + x * x + y * y).powi(2), 0.42)
        };
        let (white, fade) = (i.look.white.clamp(0.0, 1.0), smoothstep(0.0, 0.35, i.look.fade));
        let mut out = vec![Vec3::ZERO; self.w * self.h];
        out.par_chunks_mut(self.w).enumerate().for_each(|(y, row)| {
            let v = (y as f32 + 0.5) / self.h as f32;
            for (x, o) in row.iter_mut().enumerate() {
                let u = (x as f32 + 0.5) / self.w as f32;
                // red, green and blue are focused at slightly different sizes: up to a pixel and a half in the corners
                let mut c = Vec3::ZERO;
                for (ch, zoom) in [(0, 1.00105), (1, 1.0), (2, 0.9991)] {
                    let (a, b) = self.warp(u, v, zoom);
                    let (px, py) = (a * w as f32 - 0.5, b * h as f32 - 0.5);
                    let (xf, yf) = (px.floor(), py.floor());
                    let (kx, ky) = (crisp(px - xf), crisp(py - yf));
                    let mut s = 0.0;
                    for (j, ky) in ky.iter().enumerate() {
                        let r = (yf as i32 + j as i32 - 1).clamp(0, h as i32 - 1) as usize * w;
                        for (n, kx) in kx.iter().enumerate() {
                            s += code[r + (xf as i32 + n as i32 - 1).clamp(0, w as i32 - 1) as usize][ch] * (kx * ky);
                        }
                    }
                    c[ch] = (s.max(0.0).exp() - 1.0) / 6.0;
                }
                let (a, b) = self.warp(u, v, 1.0);
                let (g, gw, gh) = &glare.bloom;
                c = c * 0.93 + smooth(g, *gw, *gh, a, b);
                if let Some((g, gw, gh)) = &glare.ghost {
                    c += smooth(g, *gw, *gh, a, b);
                }
                c = (c + motes[y * self.w + x]) * shade(a, b);
                let d = develop(c).lerp(Vec3::ONE, white * white);
                *o = d * fade;
            }
        });
        out
    }

    /// Light scattered in the glass (bloom), bounced off the film base (halation) and between elements (ghosts).
    fn glare(&self, img: &[Vec3], w: usize, h: usize) -> Glare {
        // share of each octave: fine glow strongest, a wide veil at the end; sums to 0.07, the light taken from the image
        const SHARE: [f32; 7] = [0.018, 0.014, 0.011, 0.009, 0.0075, 0.006, 0.0045];
        let mut lv = vec![half(img, w, h)];
        while lv.len() < SHARE.len() {
            let (p, a, b) = &lv[lv.len() - 1];
            if *a < 4 || *b < 4 {
                break;
            }
            let n = half(p, *a, *b);
            lv.push(n);
        }
        // halation: only light well above white gets through the emulsion and comes back red, a few pixels wide
        let hot = |c: Vec3| {
            let l = lum(c);
            c * (smoothstep(1.2, 5.0, l) * (6.0 / l.max(6.0)))
        };
        let mut acc: Option<(Vec<Vec3>, usize, usize)> = None;
        for (n, (p, a, b)) in lv.iter().enumerate().rev() {
            let warm = match n {
                1 => 0.012,
                2 => 0.020,
                3 => 0.012,
                _ => 0.0,
            };
            let low = acc.take();
            let mut o = vec![Vec3::ZERO; a * b];
            o.par_chunks_mut(*a).enumerate().for_each(|(y, row)| {
                for (x, o) in row.iter_mut().enumerate() {
                    let c = p[y * a + x];
                    *o = c * SHARE[n];
                    if warm > 0.0 {
                        *o += hot(c) * vec3(1.0, 0.30, 0.10) * warm;
                    }
                    if let Some((l, lw, lh)) = &low {
                        *o += tent(l, *lw, *lh, (x as f32 + 0.5) / *a as f32, (y as f32 + 0.5) / *b as f32);
                    }
                }
            });
            acc = Some((o, *a, *b));
        }
        let bloom = acc.unwrap_or((vec![Vec3::ZERO], 1, 1));
        // ghosts: faint inverted images of anything that glares straight back at the lens
        let ghost = lv.get(2).and_then(|(p, a, b)| {
            let bright: Vec<Vec3> = p.par_iter().map(|c| *c * (smoothstep(2.5, 9.0, lum(*c)) * 12.0 / lum(*c).max(12.0))).collect();
            if bright.iter().all(|c| *c == Vec3::ZERO) {
                return None;
            }
            let soft = boxed(&boxed(&bright, *a, *b, 2), *a, *b, 2);
            const G: [(f32, f32, Vec3); 5] = [
                (-0.42, 0.012, vec3(0.55, 1.0, 0.85)),
                (-0.95, 0.007, vec3(1.0, 0.72, 0.45)),
                (-1.7, 0.010, vec3(0.45, 0.70, 1.0)),
                (0.38, 0.008, vec3(0.9, 0.8, 1.0)),
                (-3.1, 0.006, vec3(0.6, 1.0, 0.75)),
            ];
            let mut o = vec![Vec3::ZERO; a * b];
            o.par_chunks_mut(*a).enumerate().for_each(|(y, row)| {
                for (x, o) in row.iter_mut().enumerate() {
                    let (u, v) = ((x as f32 + 0.5) / *a as f32 - 0.5, (y as f32 + 0.5) / *b as f32 - 0.5);
                    for (s, k, tint) in G {
                        let (p, q) = (u / s, v / s);
                        let edge = (1.0 - 3.6 * (p * p + q * q)).max(0.0);
                        if edge > 0.0 {
                            *o += smooth(&soft, *a, *b, 0.5 + p, 0.5 + q) * tint * (k * edge);
                        }
                    }
                }
            });
            Some((o, *a, *b))
        });
        Glare { bloom, ghost }
    }

    // ---- dust and rain ----

    /// Dust and rain in the air, at delivery size, already exposed by `k`.
    fn motes(&self, b: &Buffers, i: &Info, k: f32) -> Vec<Vec3> {
        let mut air = Air { p: self, b, i, out: vec![Vec3::ZERO; self.w * self.h], end: i.next.map_or(i.frame.cam, |n| i.frame.cam.lerp(n, self.shutter)), k };
        if i.env.dust > 0.0 {
            air.dust();
        }
        if i.env.rain > 0.0 {
            air.rain();
        }
        air.out
    }

    // ---- sensor, signal, titles ----

    /// Grain: fine, stronger in the mid-tones than in black or white, mostly luma.
    fn sensor(&self, px: &mut [Vec3], index: u32) {
        let s = hash(index.wrapping_mul(0x632be5ab));
        let (ox, oy, flip) = (s as usize % GRAIN, (s >> 10) as usize % GRAIN, s >> 30 & 1 == 1);
        px.par_chunks_mut(self.w).enumerate().for_each(|(y, row)| {
            // offset every tile row differently so nothing repeats down the frame
            let ty = y + oy;
            let shift = ox + (hash(s ^ (ty / GRAIN) as u32) as usize % GRAIN);
            for (x, c) in row.iter_mut().enumerate() {
                let tx = (x + shift) % GRAIN;
                let g = self.grain[(ty % GRAIN) * GRAIN + if flip { GRAIN - 1 - tx } else { tx }];
                let y = c.dot(vec3(0.2126, 0.7152, 0.0722)).clamp(0.0, 1.0);
                let a = 0.0032 + 0.0145 * y.sqrt() * (1.0 - y * 0.85);
                let n = Vec3::splat(g.x) + vec3(g.y, -0.25 * (g.y + g.z), g.z) * 0.42;
                *c = (*c + n * a).clamp(Vec3::ZERO, Vec3::ONE);
            }
        });
    }

    /// A tape that is being chewed: tearing, late colour, dropouts, a rolling bar.
    fn trouble(&self, px: &[Vec3], g: f32, index: u32) -> Vec<Vec3> {
        let (w, h) = (self.w, self.h);
        let mut r = Rng::new(index ^ 0x7a3e);
        let t = index as f32 / world::film::FPS;
        const LINES: usize = 486;
        // torn bands: centre, height, throw
        let tears: Vec<(f32, f32, f32)> = (0..2 + (g * 7.0) as usize)
            .map(|_| (r.f() * 1.1 - 0.05, r.range(0.004, 0.05) * (0.4 + g), r.gauss() * 0.045 * g * g * if r.chance(0.25) { 3.0 } else { 1.0 }))
            .collect();
        let sway = wobble(t * 9.0, 5) * 0.006 * g;
        let roll = if g > 0.8 && r.chance(0.5) { r.range(0.0, 0.35) * (g - 0.8) * 5.0 } else { 0.0 };
        let shift: Vec<f32> = (0..LINES)
            .map(|l| {
                let v = l as f32 / LINES as f32;
                let mut d = sway * (v * 5.0 + t * 3.0).sin() + r.gauss() * 0.0007 * g;
                for (c, s, a) in &tears {
                    let e = (v - c) / s;
                    // a tear snaps in and relaxes downwards
                    if e > -0.12 {
                        d += a * (-e.max(0.0) * 1.6).exp() * smoothstep(-0.12, 0.0, e);
                    }
                }
                // head switching: the last lines never line up
                let foot = smoothstep(1.0 - 0.012 - 0.02 * g, 1.0, v);
                d + foot * (0.05 + 0.05 * r.f()) * g.sqrt()
            })
            .collect();
        // dropouts: line, start, length, brightness
        let mut drops: Vec<Vec<(f32, f32, f32)>> = vec![vec![]; LINES];
        for _ in 0..(g * g * 90.0) as usize {
            let l = r.below(LINES);
            let near = if r.chance(0.6) && !tears.is_empty() { ((tears[r.below(tears.len())].0 + r.gauss() * 0.02).clamp(0.0, 0.999) * LINES as f32) as usize } else { l };
            drops[near].push((r.f() * 1.1 - 0.1, r.range(0.01, 0.16), if r.chance(0.8) { r.range(0.35, 0.95) } else { -0.6 }));
        }
        let bar = (t * 0.31).fract() * 1.4 - 0.2;
        let ycc = |c: Vec3| {
            let y = c.dot(vec3(0.299, 0.587, 0.114));
            vec3(y, c.z - y, c.x - y)
        };
        let mut out = vec![Vec3::ZERO; w * h];
        out.par_chunks_mut(w).enumerate().for_each(|(y, row)| {
            let v = y as f32 / h as f32;
            let l = ((v * LINES as f32) as usize).min(LINES - 1);
            let src = (((v + roll).fract()) * h as f32) as usize % h;
            let line: Vec<Vec3> = px[src * w..(src + 1) * w].iter().map(|c| ycc(*c)).collect();
            let at = |x: f32| line[(x.clamp(0.0, w as f32 - 1.0)) as usize];
            let d = shift[l] * w as f32;
            let late = (2.0 + 13.0 * g) * w as f32 / 1920.0;
            let smear = 1 + (g * 14.0 * w as f32 / 1920.0) as i32;
            let in_bar = (-((v - bar) / 0.055).powi(2)).exp() * g;
            let noise = |x: usize, len: f32, k: u32| streaky(x as f32 * 720.0 / w as f32, l, index as i32, len, k);
            for (x, o) in row.iter_mut().enumerate() {
                let sx = x as f32 - d;
                let mut yy = at(sx).x;
                // tape bandwidth
                yy = lerp(yy, (at(sx - 1.5).x + at(sx + 1.5).x) * 0.5, 0.5 * g);
                let mut c = Vec2::ZERO;
                for n in 0..4 {
                    let q = at(sx - late - (n * smear) as f32);
                    c += vec2(q.y, q.z) * 0.25;
                }
                // tape hiss, and in the bar long white scratches of it
                let hiss = noise(x, 1.6, 1);
                let long = (noise(x, 26.0, 4) + 0.5).powi(4) * (0.4 + noise(x, 3.0, 5)).max(0.0);
                yy += hiss * (0.09 * g * g + 0.16 * in_bar) + in_bar * (0.02 + 1.6 * long);
                c = c * (1.0 - 0.75 * in_bar) + vec2(noise(x, 14.0, 2), noise(x, 14.0, 3)) * 0.13 * g * g;
                let u = x as f32 / w as f32;
                for (a, len, k) in &drops[l] {
                    let e = (u - a) / len;
                    if (0.0..1.0).contains(&e) {
                        // comet: bright head, ragged tail
                        yy = lerp(yy, k.max(0.0), k.abs() * (1.0 - e) * (0.55 + 0.9 * unit(hash3((x / 5) as i32, l as i32, index as i32, 9))).min(1.0));
                        c *= e;
                    }
                }
                let (b, r) = (yy + c.x, yy + c.y);
                *o = vec3(r, (yy - 0.299 * r - 0.114 * b) / 0.587, b).clamp(Vec3::ZERO, Vec3::ONE);
            }
        });
        out
    }

    /// Letter-spaced titles that sit in the picture: soft optical edge, faint glow, slight gate weave.
    fn titles(&self, px: &mut [Vec3], i: &Info) {
        let Some(font) = &self.font else { return };
        let (w, h) = (self.w, self.h);
        let t = i.index as f32 / world::film::FPS;
        let px1 = h as f32 / 1080.0;
        let weave = vec2(wobble(t * 1.3, 31) * 1.1 + wobble(t * 9.0, 32) * 0.35, wobble(t * 1.1, 33) * 0.9 + wobble(t * 8.0, 34) * 0.3) * px1;
        for (text, size, y, alpha) in &i.look.text {
            if *alpha <= 0.0 || text.is_empty() {
                continue;
            }
            let em = font.units_per_em().unwrap_or(1000.0);
            let s = size * h as f32;
            let (scale, space) = (PxScale::from(s * font.height_unscaled() / em), s * 0.13);
            let ids: Vec<_> = text.chars().map(|c| font.glyph_id(c)).collect();
            let mut pen = vec![0.0];
            for (n, g) in ids.iter().enumerate() {
                let kern = ids.get(n + 1).map_or(0.0, |k| font.kern_unscaled(*g, *k));
                pen.push(pen[n] + (font.h_advance_unscaled(*g) + kern) / em * s + space);
            }
            let left = (w as f32 - (pen[ids.len()] - space)) * 0.5;
            let base = y * h as f32 + 0.35 * s;
            // coverage in a strip with room for the glow
            let pad = (s * 1.6) as usize + 4;
            let top = (base - s) as i32 - pad as i32;
            let sh = (s * 1.5) as usize + 2 * pad;
            let mut ink = vec![0.0f32; w * sh];
            for (n, g) in ids.iter().enumerate() {
                let at = point(left + pen[n] + weave.x, base - top as f32 + weave.y);
                if let Some(o) = font.outline_glyph(g.with_scale_and_position(scale, at)) {
                    let r = o.px_bounds();
                    o.draw(|gx, gy, c| {
                        let (x, y) = (r.min.x as i32 + gx as i32, r.min.y as i32 + gy as i32);
                        if x >= 0 && y >= 0 && (x as usize) < w && (y as usize) < sh {
                            let p = &mut ink[y as usize * w + x as usize];
                            *p = (*p + c).min(1.0);
                        }
                    });
                }
            }
            let blur = |src: &[f32], r: f32| {
                let r = (r.round() as usize).max(1);
                boxed(&boxed(&boxed(src, w, sh, r), w, sh, r), w, sh, r)
            };
            let near = blur(&ink, 0.8 * px1);
            let (glow, wide) = (blur(&ink, s * 0.07), blur(&ink, s * 0.32));
            let breathe = 1.0 + 0.05 * wobble(t * 6.0, 35);
            for sy in 0..sh {
                let y = top + sy as i32;
                if y < 0 || y >= h as i32 {
                    continue;
                }
                for x in 0..w {
                    let j = sy * w + x;
                    // printed type is never quite even
                    let wear = 0.90 + 0.18 * vnoise2(vec2(x as f32, sy as f32) / (3.5 * px1), 0, 77);
                    let ink = (lerp(near[j], ink[j], 0.55) * wear).min(1.0) * alpha;
                    let halo = (glow[j] * 0.24 + wide[j] * 0.30) * alpha * breathe;
                    let p = &mut px[y as usize * w + x];
                    *p = p.lerp(vec3(0.93, 0.925, 0.89), ink) + vec3(0.62, 0.74, 0.76) * halo * (1.0 - ink);
                }
            }
        }
    }
}

/// Particles in world space, seen through the lens.
struct Air<'a> {
    p: &'a Post,
    b: &'a Buffers,
    i: &'a Info<'a>,
    out: Vec<Vec3>,
    /// Camera when the shutter closes.
    end: Camera,
    k: f32,
}
impl Air<'_> {
    /// Lens opening in metres and focus distance: a small sensor, but near motes still turn into discs.
    fn lens(&self) -> (f32, f32) {
        let c = &self.i.frame.cam;
        (c.aperture.max(0.0028), c.focus.clamp(1.2, 5.0))
    }
    /// Delivered pixel, distance, and whether the point is in front of the scene.
    fn see(&self, c: &Camera, p: Vec3) -> Option<(Vec2, f32, bool)> {
        let q = project(c, self.b.w, self.b.h, p)?;
        let (w, h) = (self.b.w as f32, self.b.h as f32);
        if q.x < -0.06 * w || q.y < -0.06 * h || q.x > 1.06 * w || q.y > 1.06 * h {
            return None;
        }
        let d = p.distance(c.pos);
        let (x, y) = (q.x.clamp(0.0, w - 1.0) as usize, q.y.clamp(0.0, h - 1.0) as usize);
        Some((self.p.unwarp(q.x / w, q.y / h), d, self.b.depth[y * self.b.w + x] > d))
    }
    /// Torch light on a point in the air.
    fn lit(&self, p: Vec3) -> f32 {
        let t = &self.i.frame.torch;
        let d = p - t.pos;
        let r2 = d.length_squared();
        t.level * Torch::cookie(d.dot(t.dir) / r2.sqrt().max(1e-4)) / (r2 + 0.25)
    }
    /// Additive disc with an even face, a slightly brighter rim when large, and a soft edge. `flux` is the sum over
    /// its pixels.
    fn disc(&mut self, c: Vec2, r: f32, flux: Vec3) {
        let (w, h) = (self.p.w as i32, self.p.h as i32);
        let e = r + 0.8;
        let (x0, x1) = (((c.x - e).floor() as i32).max(0), ((c.x + e).ceil() as i32).min(w));
        let (y0, y1) = (((c.y - e).floor() as i32).max(0), ((c.y + e).ceil() as i32).min(h));
        let rim = 0.35 * smoothstep(3.0, 9.0, r);
        let v = flux / (PI * (r * r + 0.3) * (1.0 + 0.5 * rim));
        for y in y0..y1 {
            for x in x0..x1 {
                let d = c.distance(vec2(x as f32 + 0.5, y as f32 + 0.5));
                let a = ((e - d) / 1.6).clamp(0.0, 1.0);
                if a > 0.0 {
                    let q = (d / r.max(0.5)).min(1.0);
                    self.out[(y * w + x) as usize] += v * (a * a * (3.0 - 2.0 * a) * (1.0 + rim * q * q));
                }
            }
        }
    }
    /// Draw a particle that goes from `a` to `b` while the shutter is open. `bead` 0..1 makes it glitter on the way,
    /// as a falling drop does that changes shape.
    fn streak(&mut self, a: Vec3, b: Vec3, size: f32, flux: Vec3, bead: f32) {
        let (Some((p, d, va)), Some((q, _, vb))) = (self.see(&self.i.frame.cam, a), self.see(&self.end, b)) else { return };
        if !(va || vb) || d < 0.1 {
            return;
        }
        let fpx = self.p.h as f32 * 0.5 / (self.i.frame.cam.fov * 0.5).tan();
        let (ap, focus) = self.lens();
        let r = (ap * (1.0 / d - 1.0 / focus).abs() * fpx).max(size * fpx / d).clamp(0.45, 40.0);
        let n = ((p.distance(q) / (r * 0.75 + 0.35)).ceil() as usize).clamp(1, 160);
        for s in 0..n {
            let t = (s as f32 + 0.5) / n as f32;
            if if t < 0.5 { va } else { vb } {
                let k = if bead > 0.0 { 0.35 + 1.3 * (t * (5.0 + 6.0 * bead) + bead * 40.0).sin().powi(2) } else { 1.0 };
                self.disc(p.lerp(q, t), r, flux * (k / n as f32));
            }
        }
    }

    /// Dust: a few dozen motes per cubic metre, each wandering about its own place in the building.
    fn dust(&mut self) {
        const CELL: f32 = 0.34;
        const REACH: f32 = 4.2;
        let (cam, t) = (self.i.frame.cam, self.i.frame.time);
        let dt = self.p.shutter / world::film::FPS;
        let c = (cam.pos / CELL).floor().as_ivec3();
        let n = (REACH / CELL) as i32 + 1;
        let fpx = self.p.h as f32 * 0.5 / (cam.fov * 0.5).tan();
        let fwd = cam.fwd();
        for z in -n..=n {
            for y in -n..=n {
                for x in -n..=n {
                    let q = c + glam::ivec3(x, y, z);
                    let mid = (q.as_vec3() + 0.5) * CELL;
                    let to = mid - cam.pos;
                    if to.dot(fwd) < -CELL || to.length() > REACH {
                        continue;
                    }
                    let mut r = Rng::new(hash3(q.x, q.y, q.z, 0xd057));
                    for _ in 0..4 {
                        if !r.chance(self.i.env.dust * 0.8) {
                            continue;
                        }
                        let home = (q.as_vec3() + vec3(r.f(), r.f(), r.f())) * CELL;
                        let (ph, sp, am) = (vec3(r.f(), r.f(), r.f()) * TAU, vec3(r.range(0.2, 0.75), r.range(0.15, 0.5), r.range(0.2, 0.75)), vec3(0.075, 0.055, 0.075));
                        let at = |t: f32| home + am * vec3((t * sp.x + ph.x).sin() + 0.3 * (t * sp.x * 2.7 + ph.y).sin(), (t * sp.y + ph.y).sin(), (t * sp.z + ph.z).cos() + 0.3 * (t * sp.z * 2.3 + ph.x).sin());
                        let p = at(t);
                        let e = self.lit(p);
                        if e < 2e-3 {
                            continue;
                        }
                        let d = p.distance(cam.pos);
                        // most are specks, a few are lint; flakes turn and catch the light
                        let size = 0.00006 * (r.gauss() * 0.55).exp();
                        let turn = 0.45 + 0.9 * (t * r.range(0.4, 2.2) + ph.z).sin().powi(2);
                        let area = PI * (size * fpx / d) * (size * fpx / d);
                        let fade = smoothstep(0.12, 0.5, d) * (1.0 - smoothstep(REACH * 0.7, REACH, d));
                        let flux = Torch::COLOR * (e * area * turn * fade * self.k * 4.0);
                        self.streak(p, at(t + dt), size, flux, 0.0);
                    }
                }
            }
        }
    }

    /// Rain: each column of air drops its beads at 7 m/s; every fall lands somewhere else.
    fn rain(&mut self) {
        const CELL: f32 = 0.16;
        const SPEED: f32 = 7.2;
        const GAP: f32 = 0.9;
        const REACH: f32 = 8.0;
        let (cam, t) = (self.i.frame.cam, self.i.frame.time);
        let dt = self.p.shutter / world::film::FPS;
        let wind = vec3(0.55 + 0.25 * wobble(t * 0.5, 41), -SPEED, 0.2 + 0.2 * wobble(t * 0.4, 42));
        let fpx = self.p.h as f32 * 0.5 / (cam.fov * 0.5).tan();
        let (cx, cz) = ((cam.pos.x / CELL).floor() as i32, (cam.pos.z / CELL).floor() as i32);
        let n = (REACH / CELL) as i32;
        let sky = (self.i.env.horizon + self.i.env.zenith) * 0.5;
        for z in -n..=n {
            for x in -n..=n {
                let col = hash3(cx + x, 0, cz + z, 0x4a17);
                if (x * x + z * z) > n * n || unit(col) > self.i.env.rain {
                    continue;
                }
                // `f` counts gaps fallen since time zero; drop number k is at height (k - f) * GAP
                let f = t * SPEED / GAP + unit(hash(col));
                let (k0, k1) = (((cam.pos.y - 3.0) / GAP + f).ceil() as i32, ((cam.pos.y + 4.0) / GAP + f).floor() as i32);
                for k in k0..=k1 {
                    let mut r = Rng::new(hash3(cx + x, k, cz + z, 0x7a1d));
                    let y = (k as f32 - f) * GAP;
                    if y < 0.0 {
                        continue;
                    }
                    // lean with the wind about eye height so that columns stay put
                    let lean = (y - cam.pos.y) / wind.y;
                    let p = vec3((cx + x) as f32 * CELL + r.f() * CELL + wind.x * lean, y, (cz + z) as f32 * CELL + r.f() * CELL + wind.z * lean);
                    let d = p.distance(cam.pos);
                    if d < 0.35 || d > REACH || (p - cam.pos).dot(cam.fwd()) < 0.0 {
                        continue;
                    }
                    // many fine drops, a few heavy ones
                    let size = 0.00055 * (r.gauss() * 0.4).exp();
                    let area = PI * (size * fpx / d) * (size * fpx / d);
                    let fade = smoothstep(0.35, 0.9, d) * (1.0 - smoothstep(REACH * 0.7, REACH, d));
                    // a drop is a lens: it sends the torch back far better than a white speck would
                    let light = Torch::COLOR * (self.lit(p) * 1.5) + sky * 0.8;
                    let flux = light * (area * fade * self.k * r.range(0.5, 1.6));
                    if flux.max_element() > 0.004 {
                        self.streak(p, p + wind * dt, size * 0.5, flux, r.range(0.05, 1.0));
                    }
                }
            }
        }
    }
}

// ---- the television ------------------------------------------------------------------------------------------

/// A small linear picture on an old black-and-white tube: 4:3 crop, own automatic gain, scanlines that swell with
/// brightness, phosphor glow, noise, hum bar and vertical roll. `snow` 0..1 mixes in static (1 = no station).
/// Returns (width, height, pixels) for `Tracer::screen`; linear, white about 1, the average near 0.2.
pub fn crt(src: &[Vec3], sw: usize, sh: usize, time: f32, snow: f32) -> (usize, usize, Vec<Vec3>) {
    const W: usize = 480;
    const LINES: usize = 180;
    const H: usize = LINES * 2;
    let snow = if src.is_empty() || sw * sh != src.len() { 1.0 } else { snow.clamp(0.0, 1.0) };
    let tick = (time * world::film::FPS).round() as i32;
    let mut r = Rng::new(hash(tick as u32) ^ 0xc47);
    // station picture, gained like a cheap camera does it
    let grey: Vec<Vec3> = src.iter().map(|c| Vec3::splat(lum(*c))).collect();
    let gain = if snow < 1.0 { (0.17 / meter(&grey, sw, sh)).clamp(0.5, 60.0) } else { 0.0 };
    // crop to 4:3 with a little overscan
    let (kx, ky) = {
        let a = sw as f32 / sh.max(1) as f32 / (4.0 / 3.0);
        if a > 1.0 { (0.96 / a, 0.96) } else { (0.96, 0.96 * a) }
    };
    // vertical hold: slips now and then, and all the time without a station
    let slip = smoothstep(0.35, 0.9, snow) * (time * 0.9).fract() + if wobble(time * 1.7, 51) > 0.86 - 0.5 * snow { 0.12 * wobble(time * 6.0, 52).abs() } else { 0.0 };
    let bar = 1.2 - (time * 0.23).fract() * 1.4;
    let burst = 0.5 + 0.5 * wobble(time * 7.0, 53);
    let lines: Vec<(f32, f32)> = (0..LINES).map(|_| (r.gauss(), r.f())).collect();
    let beam: Vec<f32> = (0..W * LINES)
        .into_par_iter()
        .map(|i| {
            let (x, l) = (i % W, i / W);
            let (u, v) = ((x as f32 + 0.5) / W as f32, (l as f32 + 0.5) / LINES as f32);
            let v2 = v + slip;
            let blank = v2 > 1.0 && v2 < 1.045; // the black bar between two pictures
            let v2 = v2.fract();
            // flagging at the top, line jitter
            let u2 = u + 0.02 * (-v * 14.0).exp() * (1.0 + wobble(time * 5.0, 54)) + lines[l].0 * (0.0012 + 0.012 * snow * snow);
            let mut y = 0.0;
            if snow < 1.0 && !blank && (0.0..1.0).contains(&u2) {
                let (a, b) = (0.5 + (u2 - 0.5) * kx, 0.5 + (v2 - 0.5) * ky);
                let g = |d: f32| {
                    let c = smooth(&grey, sw, sh, a + d, b).x * gain;
                    (c / (c + 0.42)).powf(1.45) * 1.25
                };
                // ringing of a cheap amplifier: a dark echo to the right of anything bright
                y = 0.02 + (g(0.0) * 1.22 - g(-0.014) * 0.22).max(0.0);
            }
            // snow: soft horizontal grains, clumps that come and go, a few hard sparks
            let n = |len: f32, k: u32| streaky(x as f32, l, tick, len, k);
            let grain = 0.5 + n(2.6, 1) * 0.75 + n(7.0, 2) * 0.45;
            let clump = 0.75 + 0.5 * vnoise2(vec2(u * 5.0, v * 9.0 + time * 23.0), 0, 5);
            let spark = 1.1 * smoothstep(0.47, 0.5, n(4.0, 3));
            let s = (smoothstep(0.32, 1.05, grain) * 1.1 + spark) * clump * (0.62 + 0.38 * lines[l].1) * (0.75 + 0.35 * burst);
            y = lerp(y, s, snow) + (grain - 0.5) * 0.09 * (1.0 - snow);
            // hum bar
            y * (1.0 + 0.22 * (-((v - bar) / 0.13).powi(2)).exp()) + 0.008
        })
        .collect();
    // glow of the phosphor and of the glass
    let near = boxed(&boxed(&beam, W, LINES, 1), W, LINES, 1);
    let far = boxed(&boxed(&beam, W, LINES, 9), W, LINES, 9);
    let px = (0..W * H)
        .into_par_iter()
        .map(|i| {
            let (x, y) = (i % W, i / W);
            let j = (y / 2) * W + x;
            // the beam gets fatter as it gets brighter and fills the gap under the line
            let b = beam[j];
            let gap = if y % 2 == 0 { 1.12 } else { lerp(0.42, 0.95, (b * 0.8).min(1.0)) };
            let (u, v) = ((x as f32 + 0.5) / W as f32 * 2.0 - 1.0, (y as f32 + 0.5) / H as f32 * 2.0 - 1.0);
            let edge = 1.0 - 0.28 * (u * u * u * u + v * v * v * v);
            let l = (b * gap * 0.78 + near[j] * 0.16 + far[j] * 0.14).max(0.0) * edge;
            // P4 phosphor: blue-white, a little yellow where it is driven hard
            vec3(0.80, 0.93, 1.06).lerp(vec3(0.98, 1.0, 0.96), (l * 0.7).min(1.0)) * l
        })
        .collect();
    (W, H, px)
}
