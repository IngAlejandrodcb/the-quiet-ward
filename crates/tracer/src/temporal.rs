//! Keeps the picture still. A denoised frame of a few samples per pixel is clean but "boils": its low-frequency
//! error changes from frame to frame. Here the previous result is carried over by surface position, relit for the
//! torch that moved, limited to what the new frame can plausibly be, and averaged in.
//!
//! Nothing is taken on trust: depth, normal and albedo reject history that belongs to another surface, and a
//! statistical test on the raw (unbiased) samples rejects history whose light has really changed.
use crate::render::{Buffers, lum};
use rayon::prelude::*;
use std::f32::consts::PI;
use world::noise::{lerp, smoothstep};
use world::*;

/// Beyond this distance a pixel is sky.
const FAR: f32 = 500.0;
/// Weight of the new frame once history has settled.
const REST: f32 = 0.11;

/// What the filter must know about how a frame was shot.
#[derive(Clone, Copy)]
pub struct View {
    /// Camera at the middle of the exposure (surfaces are blurred around it).
    pub cam: Camera,
    /// Camera at the start of the exposure: the fog is traced from there.
    pub fog_cam: Camera,
    pub torch: Torch,
    pub cut: u32,
}
impl View {
    pub fn new(f: &Frame, next: Option<&Camera>, shutter: f32, cut: u32) -> View {
        View { cam: next.map_or(f.cam, |n| f.cam.lerp(n, shutter * 0.5)), fog_cam: f.cam, torch: f.torch, cut }
    }
}

struct Past {
    w: usize,
    h: usize,
    view: View,
    color: Vec<Vec3>,
    fog: Vec<Vec3>,
    albedo: Vec<Vec3>,
    normal: Vec<Vec3>,
    depth: Vec<f32>,
    /// Relative noise variance of the raw samples.
    var: Vec<f32>,
    /// Frames accumulated.
    age: Vec<f32>,
}

#[derive(Default)]
pub struct Temporal {
    past: Option<Past>,
}

/// Mean over a (2r+1)^2 window, cropped at the borders.
pub fn boxed<T>(src: &[T], w: usize, h: usize, r: usize) -> Vec<T>
where
    T: Copy + Default + Send + Sync + std::ops::Add<Output = T> + std::ops::Sub<Output = T> + std::ops::Mul<f32, Output = T>,
{
    let mut a = vec![T::default(); w * h];
    a.par_chunks_mut(w).zip(src.par_chunks(w)).for_each(|(o, s)| {
        let mut sum = s[..r.min(w)].iter().fold(T::default(), |x, y| x + *y);
        for x in 0..w {
            if x + r < w {
                sum = sum + s[x + r];
            }
            if x > r {
                sum = sum - s[x - r - 1];
            }
            o[x] = sum * (1.0 / ((x + r).min(w - 1) - x.saturating_sub(r) + 1) as f32);
        }
    });
    let mut b = vec![T::default(); w * h];
    b.par_chunks_mut(w).enumerate().for_each(|(y, o)| {
        let (y0, y1) = (y.saturating_sub(r), (y + r).min(h - 1));
        for q in y0..=y1 {
            for (o, s) in o.iter_mut().zip(&a[q * w..(q + 1) * w]) {
                *o = *o + *s;
            }
        }
        let k = 1.0 / (y1 - y0 + 1) as f32;
        o.iter_mut().for_each(|o| *o = *o * k);
    });
    b
}

/// Two boxes: close to a Gaussian, so that a single bright sample leaves no square behind.
fn soft<T>(src: &[T], w: usize, h: usize, r: usize) -> Vec<T>
where
    T: Copy + Default + Send + Sync + std::ops::Add<Output = T> + std::ops::Sub<Output = T> + std::ops::Mul<f32, Output = T>,
{
    boxed(&boxed(src, w, h, r), w, h, r)
}

/// Pixel position of a point in camera space; none behind the lens.
#[inline]
pub fn project(c: &Camera, w: usize, h: usize, p: Vec3) -> Option<Vec2> {
    let q = c.rot.conjugate() * (p - c.pos);
    if q.z > -1e-4 {
        return None;
    }
    let k = 1.0 / ((c.fov * 0.5).tan() * -q.z);
    Some(vec2((q.x * k * h as f32 / w as f32 + 1.0) * 0.5 * w as f32, (1.0 - q.y * k) * 0.5 * h as f32))
}
/// Unit direction through a pixel position.
#[inline]
pub fn unproject(c: &Camera, w: usize, h: usize, x: f32, y: f32) -> Vec3 {
    let k = (c.fov * 0.5).tan();
    (c.rot * vec3((x / w as f32 * 2.0 - 1.0) * k * w as f32 / h as f32, (1.0 - y / h as f32 * 2.0) * k, -1.0)).normalize()
}
/// Catmull-Rom weights for the taps at -1, 0, 1, 2.
#[inline]
pub fn cubic(f: f32) -> [f32; 4] {
    let (f2, f3) = (f * f, f * f * f);
    [-0.5 * f3 + f2 - 0.5 * f, 1.5 * f3 - 2.5 * f2 + 1.0, -1.5 * f3 + 2.0 * f2 + 0.5 * f, 0.5 * f3 - 0.5 * f2]
}
/// Bicubic lookup at a pixel position (centres at .5), held near the range of the four nearest pixels.
#[inline]
pub fn sharp(src: &[Vec3], w: usize, h: usize, p: Vec2) -> Vec3 {
    let (x, y) = (p.x - 0.5, p.y - 0.5);
    let (xf, yf) = (x.floor(), y.floor());
    let (kx, ky) = (cubic(x - xf), cubic(y - yf));
    let (mut s, mut lo, mut hi) = (Vec3::ZERO, Vec3::INFINITY, Vec3::NEG_INFINITY);
    for (j, ky) in ky.iter().enumerate() {
        let row = (yf as i32 + j as i32 - 1).clamp(0, h as i32 - 1) as usize * w;
        for (i, kx) in kx.iter().enumerate() {
            let c = src[row + (xf as i32 + i as i32 - 1).clamp(0, w as i32 - 1) as usize];
            s += c * (kx * ky);
            if (1..3).contains(&i) && (1..3).contains(&j) {
                lo = lo.min(c);
                hi = hi.max(c);
            }
        }
    }
    // a little overshoot keeps edges crisp through many frames; the limits below stop it from growing
    let slack = (hi - lo) * 0.2;
    s.clamp((lo - slack).max(Vec3::ZERO), hi + slack)
}

/// Torch light arriving at a surface, as the renderer has it (without shadows).
#[inline]
fn torch_on(t: &Torch, p: Vec3, n: Vec3) -> f32 {
    let d = p - t.pos;
    let r2 = d.length_squared().max(1e-4);
    let d = d / r2.sqrt();
    t.level * Torch::cookie(d.dot(t.dir)) * (-n.dot(d)).max(0.0) / (r2 + 0.25)
}

impl Temporal {
    pub fn new() -> Temporal {
        Temporal::default()
    }
    pub fn reset(&mut self) {
        self.past = None;
    }
    /// Steady `b.color` and `b.fog` in place. `raw` is the colour before the denoiser.
    pub fn run(&mut self, raw: &[Vec3], b: &mut Buffers, v: View) {
        let (w, h) = (b.w, b.h);
        // log-like space scaled to the scene: equal steps look equal in a dark picture and in a bright one
        let key = b.color.par_iter().map(|c| (lum(*c) + 1e-4).ln()).sum::<f32>() / (w * h) as f32;
        let key = 8.0 / key.exp();
        let to = |c: Vec3| (Vec3::ONE + c.max(Vec3::ZERO) * key).map(f32::ln);
        let from = |c: Vec3| (c.map(f32::exp) - 1.0) / key;
        let eps = 0.5 / key;

        let rel: Vec<f32> = (0..w * h).into_par_iter().map(|i| ((lum(raw[i]) - lum(b.color[i])) / (lum(b.color[i]) + eps)).powi(2).min(9.0)).collect();
        let mut var = soft(&rel, w, h, 4);
        let albedo = boxed(&b.albedo, w, h, 1);
        let past = self.past.take().filter(|p| p.w == w && p.h == h && p.view.cut == v.cut);
        let mut age = vec![1.0; w * h];
        if let Some(past) = &past {
            self.blend(past, b, &v, &albedo, &mut var, &mut age, (to, from, eps));
        }
        self.past = Some(Past { w, h, view: v, color: b.color.clone(), fog: b.fog.iter().map(|f| f.truncate()).collect(), albedo, normal: b.normal.clone(), depth: b.depth.clone(), var, age });
    }

    #[allow(clippy::too_many_arguments)]
    fn blend(&self, past: &Past, b: &mut Buffers, v: &View, albedo: &[Vec3], var: &mut [f32], age: &mut [f32], (to, from, eps): (impl Fn(Vec3) -> Vec3 + Sync, impl Fn(Vec3) -> Vec3 + Sync, f32)) {
        let (w, h) = (b.w, b.h);
        let spread = 2.0 * (v.cam.fov * 0.5).tan() / h as f32;
        // 1. bring history to this frame: colour, noise, age (0 = no history), speed in pixels
        let old: Vec<(Vec3, f32, f32, f32)> = (0..w * h)
            .into_par_iter()
            .map(|i| {
                let none = (Vec3::ZERO, var[i], 0.0, 0.0);
                let (x, y) = ((i % w) as f32 + 0.5, (i / w) as f32 + 0.5);
                let (d, n) = (b.depth[i], b.normal[i].normalize_or_zero());
                let ray = unproject(&v.cam, w, h, x, y);
                let sky = d > FAR;
                let p = if sky { past.view.cam.pos + ray * 1e4 } else { v.cam.pos + ray * d };
                let Some(q) = project(&past.view.cam, w, h, p) else { return none };
                if q.x < 0.0 || q.y < 0.0 || q.x >= w as f32 || q.y >= h as f32 {
                    return none;
                }
                let want = p.distance(past.view.cam.pos);
                let tol = 0.015 * d + 2.5 * d * spread / n.dot(-ray).abs().max(0.06);
                let ok = |j: usize| {
                    let (dj, nj) = (past.depth[j], past.normal[j]);
                    if sky || dj > FAR { sky == (dj > FAR) } else { (dj - want).abs() < tol && (n.dot(nj) > 0.6 * nj.length() || nj.length() < 0.3 || n == Vec3::ZERO) }
                };
                let (fx, fy) = (q.x - 0.5, q.y - 0.5);
                let (x0, y0) = (fx.floor(), fy.floor());
                let (fx, fy) = (fx - x0, fy - y0);
                let at = |dx: i32, dy: i32| (y0 as i32 + dy).clamp(0, h as i32 - 1) as usize * w + (x0 as i32 + dx).clamp(0, w as i32 - 1) as usize;
                let (mut c, mut vr, mut ag, mut al, mut ws, mut all) = (Vec3::ZERO, 0.0, 0.0, Vec3::ZERO, 0.0, true);
                for (dx, dy, k) in [(0, 0, (1.0 - fx) * (1.0 - fy)), (1, 0, fx * (1.0 - fy)), (0, 1, (1.0 - fx) * fy), (1, 1, fx * fy)] {
                    let j = at(dx, dy);
                    if ok(j) {
                        c += past.color[j] * k;
                        vr += past.var[j] * k;
                        ag += past.age[j] * k;
                        al += past.albedo[j] * k;
                        ws += k;
                    } else {
                        all &= k < 0.02;
                    }
                }
                if ws < 0.15 {
                    return none;
                }
                (c, vr, ag, al) = (c / ws, vr / ws, ag / ws, al / ws);
                if all {
                    c = sharp(&past.color, w, h, q);
                }
                // another material, or a picture that changes (the CRT)
                let a = albedo[i];
                let da = ((al - a).abs() / (al + a + 0.08)).max_element();
                ag *= 1.0 - smoothstep(0.07, 0.22, da);
                // the torch has moved: scale the part of the light that can be the torch's
                if !sky {
                    let (e0, e1) = (torch_on(&past.view.torch, p, n), torch_on(&v.torch, p, n));
                    if e0 > 1e-6 {
                        let part = c.min((b.albedo[i] - 0.04).max(Vec3::ZERO) * (0.95 / PI) * Torch::COLOR * e0);
                        c += part * ((e1 / e0).min(4.0) - 1.0);
                        // a big correction is a guess: lean on the new frame
                        ag *= 1.0 - smoothstep(0.15, 1.0, (e1.max(1e-9) / e0).ln().abs() * part.length() / (c.length() + eps));
                    }
                }
                (c, vr, ag, q.distance(vec2(x, y)))
            })
            .collect();
        // 2. has the light changed? The mean difference over a soft window, against what the noise explains
        let diff: Vec<Vec2> = (0..w * h).into_par_iter().map(|i| if old[i].2 > 0.0 { vec2((lum(b.color[i]) - lum(old[i].0)) / (lum(b.color[i]) + eps), 1.0) } else { Vec2::ZERO }).collect();
        let diff = soft(&diff, w, h, 3);
        // 3. limit and average
        let p: Vec<Vec3> = b.color.par_iter().map(|c| to(*c)).collect();
        let m1 = boxed(&p, w, h, 2);
        let m2 = boxed(&p.par_iter().map(|c| *c * *c).collect::<Vec<_>>(), w, h, 2);
        let out: Vec<(Vec3, f32, f32)> = (0..w * h)
            .into_par_iter()
            .map(|i| {
                let (c, vr, ag, speed) = old[i];
                if ag <= 0.0 {
                    return (b.color[i], 1.0, var[i]);
                }
                let vr = lerp(vr, var[i], 0.2).max(var[i]);
                let lost = smoothstep(1.0, 2.5, (diff[i].x / diff[i].y.max(1e-3)).abs() / (0.015 + 0.08 * vr.sqrt()));
                let sd = (m2[i] - m1[i] * m1[i]).max(Vec3::ZERO).map(f32::sqrt);
                let l = lum(b.color[i]) / eps * 0.5;
                let give = l / (1.0 + l) * vr.sqrt().min(3.0) * 0.1 + 0.01;
                let half = (sd * 0.9 + give) * (1.0 - 0.8 * lost);
                let old = to(c).clamp(m1[i] - half, m1[i] + half);
                let ag = ag.min(40.0) * (1.0 - lost) + 1.0;
                let k = (1.0 / ag).max(lerp(REST, 0.3, smoothstep(3.0, 40.0, speed)));
                (from(old.lerp(p[i], k)), ag, vr)
            })
            .collect();
        for (i, (c, a, v)) in out.into_iter().enumerate() {
            (b.color[i], age[i], var[i]) = (c, a, v);
        }
        self.haze(past, b, v, (to, from));
    }

    /// The same for the fog, which has no surface: the beam is fixed to the camera, the glow round a lamp to the
    /// world. Whichever history agrees with the new frame is used.
    fn haze(&self, past: &Past, b: &mut Buffers, v: &View, (to, from): (impl Fn(Vec3) -> Vec3 + Sync, impl Fn(Vec3) -> Vec3 + Sync)) {
        let (w, h) = (b.w, b.h);
        const R: usize = 4;
        let p: Vec<Vec3> = b.fog.par_iter().map(|c| to(c.truncate())).collect();
        let m1 = soft(&p, w, h, R);
        let m2 = soft(&p.par_iter().map(|c| *c * *c).collect::<Vec<_>>(), w, h, R);
        b.fog.par_iter_mut().enumerate().for_each(|(i, f)| {
            let (x, y) = ((i % w) as f32 + 0.5, (i / w) as f32 + 0.5);
            let sd = (m2[i] - m1[i] * m1[i]).max(Vec3::ZERO).map(f32::sqrt);
            let fixed = to(past.fog[i]);
            let at = v.fog_cam.pos + unproject(&v.fog_cam, w, h, x, y) * b.depth[i].min(4.0);
            let inside = |q: &Vec2| q.x >= 0.0 && q.y >= 0.0 && q.x < w as f32 && q.y < h as f32;
            let moved = project(&past.view.fog_cam, w, h, at).filter(inside).map(|q| to(sharp(&past.fog, w, h, q)));
            let old = match moved {
                Some(m) if m.distance_squared(m1[i]) < fixed.distance_squared(m1[i]) => m,
                _ => fixed,
            };
            let half = sd * 1.1 + 0.02;
            let c = from(old.clamp(m1[i] - half, m1[i] + half).lerp(p[i], 0.12));
            *f = c.extend(f.w);
        });
    }
}
