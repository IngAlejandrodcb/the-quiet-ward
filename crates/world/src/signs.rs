//! Lettered things: one 0..1 atlas (`T::Signs`) of enamel signs, door numbers, papers, dials and
//! the hospital's name. `cell` says where each one lives and how large the real object is.
use crate::noise::*;
use crate::tex::*;
use ab_glyph::{Font, FontRef, PxScale, ScaleFont, VariableFont, point};
use glam::{Vec2, Vec3, vec2, vec3};

/// Atlas width in pixels.
const N: usize = 2048;
/// Height range as a fraction of the atlas width.
const RELIEF: f32 = 0.0011;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Sign {
    /// "GREYHOLLOW PSYCHIATRIC HOSPITAL" cut into a stone tablet, 6 m wide.
    Name,
    Ward9,
    Hydrotherapy,
    /// Points right as read; `ArrowLeft` is the same cell mirrored.
    Arrow,
    ArrowLeft,
    Silence,
    DayRoom,
    NoExit,
    Exit,
    Reception,
    StaffOnly,
    /// Face of the nurse-call indicator board, ten windows.
    CallBoard,
    /// Door number 1..=14.
    Door(u8),
    /// Typed admission form: "ADMITTED: TONIGHT".
    Admission,
    /// Night-round check sheet with ticks.
    Rounds,
    /// Printed orders for the night staff.
    Orders,
    Visiting,
    /// Television control panel.
    TvPanel,
    /// Telephone number ring and centre label.
    Dial,
    /// Instruction card for the wall telephone.
    PhoneCard,
    /// Clock face without hands.
    Clock,
    /// Hand-lettered card.
    OutOfUse,
    /// Red paint with "FIRE", wraps once round a bucket.
    Bucket,
    /// Drawer label.
    Records,
}

/// Every cell once (all fourteen door numbers included).
pub fn all() -> Vec<Sign> {
    use Sign::*;
    let mut v = vec![Name, Ward9, Hydrotherapy, Arrow, Silence, DayRoom, NoExit, Exit, Reception, StaffOnly, CallBoard];
    v.extend((1..=14).map(Door));
    v.extend([Admission, Rounds, Orders, Visiting, TvPanel, Dial, PhoneCard, Clock, OutOfUse, Bucket, Records]);
    v
}

/// (x, y, w, h) in pixels and the real width in metres.
fn rect(s: Sign) -> (usize, usize, usize, usize, f32) {
    use Sign::*;
    match s {
        Name => (0, 0, 2048, 208, 6.0),
        Ward9 => (0, 208, 672, 224, 0.60),
        Hydrotherapy => (672, 208, 896, 224, 0.72),
        Arrow | ArrowLeft => (1568, 208, 448, 224, 0.30),
        Silence => (0, 432, 528, 176, 0.42),
        DayRoom => (528, 432, 528, 176, 0.42),
        NoExit => (1056, 432, 480, 176, 0.38),
        Exit => (1536, 432, 448, 176, 0.36),
        Reception => (0, 608, 704, 176, 0.56),
        StaffOnly => (704, 608, 528, 176, 0.42),
        CallBoard => (1232, 608, 816, 176, 0.72),
        Door(n) => ((n.clamp(1, 14) as usize - 1) * 144, 784, 144, 112, 0.108),
        Admission => (0, 896, 576, 936, 0.203),
        Rounds => (576, 896, 576, 936, 0.203),
        Orders => (1152, 896, 432, 600, 0.19),
        Visiting => (1584, 896, 464, 600, 0.21),
        TvPanel => (1152, 1496, 208, 552, 0.130),
        Dial => (1360, 1496, 304, 304, 0.082),
        PhoneCard => (1360, 1800, 304, 248, 0.11),
        Clock => (1664, 1496, 384, 384, 0.30),
        Records => (1664, 1880, 384, 168, 0.09),
        Bucket => (0, 1832, 704, 216, 0.82),
        OutOfUse => (704, 1832, 448, 216, 0.28),
    }
}

/// Where a sign lives in the atlas.
#[derive(Clone, Copy, Debug)]
pub struct Cell {
    /// Atlas uv of the top-left and bottom-right corners (v runs downwards).
    pub lo: Vec2,
    pub hi: Vec2,
    /// Real width and height in metres.
    pub size: Vec2,
}
impl Cell {
    /// `s` = 0..1 across the sign, x to the right and y down.
    pub fn uv(&self, s: Vec2) -> Vec2 {
        self.lo + (self.hi - self.lo) * s
    }
}

/// Atlas rectangle (inset by two texels) and real size.
pub fn cell(s: Sign) -> Cell {
    let (x, y, w, h, m) = rect(s);
    let k = 1.0 / N as f32;
    let (mut lo, mut hi) = (vec2(x as f32 + 2.0, y as f32 + 2.0) * k, vec2((x + w) as f32 - 2.0, (y + h) as f32 - 2.0) * k);
    if s == Sign::ArrowLeft {
        std::mem::swap(&mut lo.x, &mut hi.x);
    }
    Cell { lo, hi, size: vec2(m, m * h as f32 / w as f32) }
}

/// Screw holes in metres from the centre of an enamel sign, y up.
pub fn holes(s: Sign) -> Vec<Vec2> {
    let z = cell(s).size;
    let (x, y) = (z.x * 0.5 - 0.011, z.y * 0.5 - 0.011);
    match s {
        Sign::Door(_) => vec![vec2(-x + 0.002, 0.0), vec2(x - 0.002, 0.0)],
        _ => vec![vec2(-x, y), vec2(x, y), vec2(-x, -y), vec2(x, -y)],
    }
}

/// Television knobs: centre as a fraction of the panel (y down) and radius in metres.
pub const TV_KNOBS: [(f32, f32, f32); 6] = [(0.5, 0.262, 0.027), (0.5, 0.575, 0.020), (0.19, 0.800, 0.0085), (0.396, 0.800, 0.0085), (0.604, 0.800, 0.0085), (0.81, 0.800, 0.0085)];
/// Call-board windows: x and y as fractions of the panel, radius in metres.
pub const CALL_WINDOWS: [f32; 10] = [0.068, 0.164, 0.260, 0.356, 0.452, 0.548, 0.644, 0.740, 0.836, 0.932];
pub const CALL_WINDOW_Y: f32 = 0.60;
pub const CALL_WINDOW_R: f32 = 0.024;

// ---------------------------------------------------------------- lettering

struct Fonts {
    /// Hammersmith One: enamel signs.
    sans: FontRef<'static>,
    /// Oswald: numbers and warnings.
    cond: FontRef<'static>,
    /// Courier Prime: typewriter.
    typed: FontRef<'static>,
    /// IM Fell English SC: cut stone.
    fell: FontRef<'static>,
    /// Old Standard: letterpress forms.
    serif: FontRef<'static>,
    /// La Belle Aurore: handwriting.
    hand: FontRef<'static>,
}
macro_rules! font {
    ($f:literal) => {
        FontRef::try_from_slice(include_bytes!(concat!("../../../assets/fonts/", $f)))
    };
}
impl Fonts {
    fn load() -> Result<Fonts, ab_glyph::InvalidFont> {
        let mut cond = font!("Oswald-wght.ttf")?;
        cond.set_variation(b"wght", 560.0);
        Ok(Fonts {
            sans: font!("HammersmithOne-Regular.ttf")?,
            cond,
            typed: font!("CourierPrime-Regular.ttf")?,
            fell: font!("IMFeENsc28P.ttf")?,
            serif: font!("OldStandardTT-Regular.ttf")?,
            hand: font!("LaBelleAurore.ttf")?,
        })
    }
}

/// Flattened outlines of `text` in the carved-stone face, for cast letters: one list of closed
/// contours per glyph, in units of the capital height, baseline at y = 0, starting at x = 0.
pub fn outlines(text: &str) -> Vec<Vec<Vec<Vec2>>> {
    use ab_glyph::OutlineCurve::*;
    let Ok(f) = Fonts::load() else { return vec![] };
    let f = &f.fell;
    let k = 1.0 / cap_units(f);
    let v = |p: ab_glyph::Point, x: f32| vec2(p.x * k + x, p.y * k);
    let mut x = 0.0;
    let mut out = vec![];
    for ch in text.chars() {
        let id = f.glyph_id(ch);
        let mut cs: Vec<Vec<Vec2>> = vec![];
        for c in f.outline(id).map(|o| o.curves).unwrap_or_default() {
            let (a, pts): (Vec2, Vec<Vec2>) = match c {
                Line(a, b) => (v(a, x), vec![v(b, x)]),
                Quad(a, b, c) => {
                    let (a, b, c) = (v(a, x), v(b, x), v(c, x));
                    (a, (1..=4).map(|i| i as f32 / 4.0).map(|t| a.lerp(b, t).lerp(b.lerp(c, t), t)).collect())
                }
                Cubic(a, b, c, d) => {
                    let (a, b, c, d) = (v(a, x), v(b, x), v(c, x), v(d, x));
                    let q = |t: f32| a.lerp(b, t).lerp(b.lerp(c, t), t).lerp(b.lerp(c, t).lerp(c.lerp(d, t), t), t);
                    (a, (1..=5).map(|i| q(i as f32 / 5.0)).collect())
                }
            };
            match cs.last_mut() {
                Some(l) if l.last().is_some_and(|e| e.distance(a) < 1e-4) => l.extend(pts),
                _ => cs.push(std::iter::once(a).chain(pts).collect()),
            }
        }
        for c in &mut cs {
            c.dedup_by(|a, b| a.distance(*b) < 1e-3);
            if c.len() > 1 && c[0].distance(c[c.len() - 1]) < 1e-3 {
                c.pop();
            }
            // the face is a scan of worn type: keep its shape, not every speck
            let far = (0..c.len()).max_by(|a, b| c[*a].distance_squared(c[0]).total_cmp(&c[*b].distance_squared(c[0]))).unwrap_or(0);
            let back: Vec<Vec2> = c[far..].iter().chain(c.first()).copied().collect();
            let (mut a, b) = (thin(&c[..=far.min(c.len() - 1)], 0.0045), thin(&back, 0.0045));
            a.extend(&b[1..b.len() - 1]);
            *c = a;
        }
        out.push(cs);
        x += f.h_advance_unscaled(id) * k + 0.06;
    }
    out
}

/// Douglas-Peucker: drop points closer than `tol` to the line they sit on.
fn thin(p: &[Vec2], tol: f32) -> Vec<Vec2> {
    let (Some(&a), Some(&b)) = (p.first(), p.last()) else { return vec![] };
    let d = (b - a).normalize_or(Vec2::X).perp();
    let (i, m) = p.iter().enumerate().map(|(i, q)| (i, (*q - a).dot(d).abs())).fold((0, 0.0), |s, v| if v.1 > s.1 { v } else { s });
    if m <= tol || p.len() < 3 {
        return if p.len() > 1 { vec![a, b] } else { vec![a] };
    }
    let mut l = thin(&p[..=i], tol);
    l.pop();
    l.extend(thin(&p[i..], tol));
    l
}
fn cap_units(f: &FontRef) -> f32 {
    f.outline(f.glyph_id('H')).map_or(700.0, |o| (o.bounds.max.y - o.bounds.min.y).abs().max(1.0))
}

/// Coverage image the painters read their ink from.
#[derive(Clone)]
struct Mask {
    w: usize,
    h: usize,
    a: Vec<f32>,
}
/// Alignment, letter spacing in cap heights, and typewriter unevenness.
#[derive(Clone, Copy)]
struct Set {
    align: f32,
    track: f32,
    jitter: f32,
}
const LEFT: Set = Set { align: 0.0, track: 0.0, jitter: 0.0 };
const MID: Set = Set { align: 0.5, track: 0.04, jitter: 0.0 };
const TYPED: Set = Set { align: 0.0, track: 0.0, jitter: 1.0 };

impl Mask {
    fn new(w: usize, h: usize) -> Mask {
        Mask { w, h, a: vec![0.0; w * h] }
    }
    fn put(&mut self, x: i32, y: i32, v: f32) {
        if x >= 0 && y >= 0 && (x as usize) < self.w && (y as usize) < self.h {
            let k = &mut self.a[y as usize * self.w + x as usize];
            *k = k.max(v);
        }
    }
    /// Bilinear, zero outside.
    fn get(&self, x: f32, y: f32) -> f32 {
        let (x, y) = (x - 0.5, y - 0.5);
        let (xf, yf) = (x.floor(), y.floor());
        let g = |i: i32, j: i32| if i >= 0 && j >= 0 && (i as usize) < self.w && (j as usize) < self.h { self.a[j as usize * self.w + i as usize] } else { 0.0 };
        let (i, j) = (xf as i32, yf as i32);
        lerp(lerp(g(i, j), g(i + 1, j), x - xf), lerp(g(i, j + 1), g(i + 1, j + 1), x - xf), y - yf)
    }
    /// Width in pixels of `t` with capitals `cap` pixels tall.
    fn measure(f: &FontRef, cap: f32, track: f32, t: &str) -> f32 {
        let s = f.as_scaled(scale(f, cap));
        let ids: Vec<_> = t.chars().map(|c| f.glyph_id(c)).collect();
        let k: f32 = ids.windows(2).map(|w| s.kern(w[0], w[1])).sum();
        ids.iter().map(|g| s.h_advance(*g) + track * cap).sum::<f32>() + k - track * cap
    }
    /// Draw a line of text with its baseline at `y`; returns where it ended.
    fn text(&mut self, f: &FontRef, cap: f32, x: f32, y: f32, o: Set, t: &str) -> f32 {
        let sc = scale(f, cap);
        let s = f.as_scaled(sc);
        let mut x = x - o.align * Self::measure(f, cap, o.track, t);
        let mut r = Rng::new(t.len() as u32 * 7919 + y as u32 * 31 + x as u32);
        let mut prev = None;
        for c in t.chars() {
            let id = f.glyph_id(c);
            if let Some(p) = prev {
                x += s.kern(p, id);
            }
            prev = Some(id);
            let j = vec2(r.gauss() * 0.025, r.gauss() * 0.035) * cap * o.jitter;
            let press = 1.0 - o.jitter * r.f() * 0.45;
            if let Some(g) = f.outline_glyph(id.with_scale_and_position(sc, point(x + j.x, y + j.y))) {
                let b = g.px_bounds();
                g.draw(|i, k, v| self.put(b.min.x as i32 + i as i32, b.min.y as i32 + k as i32, v.min(1.0) * press));
            }
            x += s.h_advance(id) + o.track * cap;
        }
        x
    }
    /// Text as large as `cap` allows without exceeding `w` pixels, centred on (x, y).
    fn fit(&mut self, f: &FontRef, cap: f32, w: f32, x: f32, y: f32, track: f32, t: &str) -> f32 {
        let cap = cap.min(cap * w / Self::measure(f, cap, track, t));
        self.text(f, cap, x, y + cap * 0.5, Set { track, ..MID }, t);
        cap
    }
    /// Round-ended pen stroke through `pts`, `w` pixels wide.
    fn stroke(&mut self, pts: &[Vec2], w: f32) {
        for s in pts.windows(2) {
            let (a, b) = (s[0], s[1]);
            let (lo, hi) = (a.min(b) - w - 1.0, a.max(b) + w + 1.0);
            let d = b - a;
            for y in lo.y as i32..=hi.y as i32 {
                for x in lo.x as i32..=hi.x as i32 {
                    let p = vec2(x as f32 + 0.5, y as f32 + 0.5);
                    let t = ((p - a).dot(d) / d.length_squared().max(1e-6)).clamp(0.0, 1.0);
                    self.put(x, y, (w * 0.5 + 0.5 - p.distance(a + d * t)).clamp(0.0, 1.0));
                }
            }
        }
    }
    fn rule(&mut self, x0: f32, y0: f32, x1: f32, y1: f32, w: f32) {
        self.stroke(&[vec2(x0, y0), vec2(x1, y1)], w);
    }
    fn dots(&mut self, x0: f32, x1: f32, y: f32) {
        let n = ((x1 - x0) / 6.0) as i32;
        for i in 0..n {
            let x = x0 + i as f32 * 6.0;
            self.stroke(&[vec2(x, y), vec2(x + 0.4, y)], 1.5);
        }
    }
    fn frame(&mut self, x0: f32, y0: f32, x1: f32, y1: f32, w: f32) {
        self.stroke(&[vec2(x0, y0), vec2(x1, y0), vec2(x1, y1), vec2(x0, y1), vec2(x0, y0)], w);
    }
    /// Three box passes.
    fn blur(&self, r: usize) -> Mask {
        let mut m = self.clone();
        let k = 1.0 / (2 * r + 1) as f32;
        for _ in 0..3 {
            for (n, len, step, line) in [(m.h, m.w, 1, m.w), (m.w, m.h, m.w, 1)] {
                for i in 0..n {
                    let src: Vec<f32> = (0..len).map(|j| m.a[i * line + j * step]).collect();
                    let g = |j: isize| src[j.clamp(0, len as isize - 1) as usize];
                    let mut s: f32 = (-(r as isize)..=r as isize).map(g).sum();
                    for j in 0..len {
                        m.a[i * line + j * step] = s * k;
                        s += g(j as isize + r as isize + 1) - g(j as isize - r as isize);
                    }
                }
            }
        }
        m
    }
    /// The same picture turned by `a` radians about its centre and moved.
    fn turned(&self, w: usize, h: usize, at: Vec2, a: f32) -> Mask {
        let (s, c) = a.sin_cos();
        let mut m = Mask::new(w, h);
        for y in 0..h {
            for x in 0..w {
                let d = vec2(x as f32 + 0.5, y as f32 + 0.5) - at;
                m.a[y * w + x] = self.get(d.x * c + d.y * s + self.w as f32 * 0.5, d.y * c - d.x * s + self.h as f32 * 0.5);
            }
        }
        m
    }
}
fn scale(f: &FontRef, cap: f32) -> PxScale {
    PxScale::from(cap / cap_units(f) * f.height_unscaled())
}

// ---------------------------------------------------------------- surfaces

const WHITE: Vec3 = vec3(0.70, 0.67, 0.57);
const BLACK: Vec3 = vec3(0.016, 0.016, 0.018);
const NAVY: Vec3 = vec3(0.016, 0.034, 0.115);
const GREEN: Vec3 = vec3(0.016, 0.085, 0.048);
const RED: Vec3 = vec3(0.36, 0.022, 0.016);

fn rust(q: Vec2) -> Vec3 {
    let a = fbm2(q * 160.0, 0, 4, 501);
    let b = fbm2(q * 34.0, 0, 3, 502);
    vec3(0.060, 0.028, 0.016).lerp(vec3(0.33, 0.120, 0.034), smoothstep(0.30, 0.72, a * 0.6 + b * 0.4))
}
/// Signed distance (metres, positive inside) to the edge of a rounded plate.
fn inside(p: Vec2, size: Vec2, r: f32) -> f32 {
    let d = (p - size * 0.5).abs() - size * 0.5 + r;
    -(d.max(Vec2::ZERO).length() + d.x.max(d.y).min(0.0) - r)
}

/// Vitreous enamel on iron: stencilled ink over a field, chipped at the rim, round the screws and
/// where stones have hit it, weeping rust.
fn enamel(k: Sign, field: Vec3, ink_col: Vec3, ink: &Mask, wear: f32, seed: u32) -> Vec<Px> {
    let (w, h) = (ink.w, ink.h);
    let c = cell(k);
    let ppm = w as f32 / c.size.x;
    let mut r = Rng::new(seed);
    let screws: Vec<Vec2> = holes(k).iter().map(|q| vec2(q.x, -q.y) + c.size * 0.5).collect();
    let hits: Vec<(Vec2, f32)> = (0..1 + (wear * 4.0) as usize).map(|_| (vec2(r.f(), r.f()) * c.size, r.range(0.004, 0.004 + 0.012 * wear))).collect();
    let off = vec2(seed as f32 * 0.731, seed as f32 * 0.317);
    let at = |i: usize| vec2((i % w) as f32 + 0.5, (i / w) as f32 + 0.5) / ppm;
    // how far each point is into a chip (positive = enamel gone)
    let chip: Vec<f32> = (0..w * h)
        .map(|i| {
            let p = at(i);
            let q = p + off;
            let d = inside(p, c.size, 0.006).max(0.0);
            let s = screws.iter().map(|s| s.distance(p)).fold(9.0f32, f32::min);
            let mut thr = 0.90 - 0.10 * wear - (0.15 + 0.13 * wear) * (-d / (0.003 + 0.004 * wear)).exp() - 0.30 * (-(s - 0.0055).max(0.0) / 0.005).exp();
            let mut n = fbm2(q * 90.0, 0, 4, seed) * 0.75 + fbm2(q * 24.0, 0, 2, seed + 9) * 0.25;
            for (o, rad) in &hits {
                let v = p - *o;
                let e = v.length() / rad;
                if e < 3.0 {
                    n += 0.05 * (v.y.atan2(v.x) * 7.0 + rad * 4000.0).sin() * (1.0 - e / 3.0);
                    thr -= 0.55 * (-e * e * 1.4).exp();
                }
            }
            n - thr
        })
        .collect();
    // rust weeps downwards from every bare patch
    let mut weep = vec![0.0f32; w * h];
    for x in 0..w {
        let mut s = 0.0f32;
        for y in 0..h {
            let i = y * w + x;
            let q = at(i) + off;
            let fall = 0.965 + 0.030 * fbm2(vec2(q.x * 260.0, q.y * 9.0), 0, 2, seed + 3);
            s = (s * fall.powf(1200.0 / ppm)).max(smoothstep(0.02, 0.08, chip[i]));
            weep[i] = s;
        }
    }
    let weep = Mask { w, h, a: weep }.blur(1);
    let halo = Mask { w, h, a: chip.iter().map(|c| smoothstep(0.0, 0.05, *c)).collect() }.blur((0.0018 * ppm) as usize + 1);
    (0..w * h)
        .map(|i| {
            let p = at(i);
            let q = p + off;
            let m = ink.a[i];
            let big = fbm2(q * 7.0, 0, 4, seed + 5);
            let fine = fbm2(q * 300.0, 0, 2, seed + 6);
            let chalk = smoothstep(0.42, 0.75, big);
            // sun and scrubbing have thinned the ink, unevenly
            let ink_c = ink_col.lerp(Vec3::splat(ink_col.length() * 0.45 + 0.05), 0.10 + 0.22 * chalk);
            let mut col = field.lerp(field * 0.55 + Vec3::splat(0.16), 0.30 * chalk).lerp(ink_c, m * (0.93 + 0.07 * fine));
            col *= 0.90 + 0.16 * fine;
            let mut rough = 0.13 + 0.26 * chalk + 0.10 * (fine - 0.5);
            // hairline crazing
            let (f1, f2, _) = worley2(q * 95.0 + Vec2::splat(big * 3.0), 0, 0.95, seed + 7);
            let craze = (1.0 - smoothstep(0.0, 0.035, f2 - f1)) * smoothstep(0.50, 0.62, fbm2(q * 13.0, 0, 3, seed + 8));
            col *= 1.0 - 0.35 * craze;
            // dirt: run marks, gathered towards the rim
            let d = inside(p, c.size, 0.006);
            let run = fbm2(vec2(q.x * 95.0, q.y * 6.0), 0, 3, seed + 11);
            let dirt = 0.55 * smoothstep(0.48, 0.80, run) * (0.35 + 0.65 * p.y / c.size.y) + 0.55 * (-d.max(0.0) / 0.006).exp() + 0.25 * smoothstep(0.5, 0.8, fbm2(q * 28.0, 0, 4, seed + 12));
            col *= Vec3::ONE.lerp(vec3(0.42, 0.33, 0.22), dirt.min(1.0) * 0.8);
            rough += 0.30 * dirt.min(1.0);
            // stain, then the chip itself: dark ground coat, then rusted iron
            let st = (weep.a[i] * 0.75 + halo.a[i] * 0.6).min(1.0);
            col = col.lerp(vec3(0.19, 0.072, 0.022) * (0.7 + 0.6 * run), st * 0.80);
            rough = lerp(rough, 0.75, st * 0.8);
            let ch = chip[i];
            let mut hgt = 0.62 + 0.03 * m + 0.02 * (fbm2(q * 60.0, 0, 2, seed + 13) - 0.5) - 0.02 * craze;
            if ch > 0.0 {
                let bare = smoothstep(0.030, 0.045, ch);
                col = col.lerp(vec3(0.012, 0.013, 0.020), smoothstep(0.0, 0.008, ch)).lerp(rust(q), bare);
                rough = lerp(lerp(rough, 0.45, smoothstep(0.0, 0.008, ch)), 0.93, bare);
                hgt = lerp(hgt, 0.34 + 0.25 * (fbm2(q * 240.0, 0, 3, seed + 14) - 0.5) * bare, smoothstep(0.0, 0.02, ch));
            }
            if d < 0.0009 {
                col = rust(q) * 0.6;
                rough = 0.9;
            }
            Px { c: col, r: rough, h: hgt }
        })
        .collect()
}

/// One pass of ink: coverage, colour, opacity.
struct Ink(Mask, Vec3, f32);
/// Paper: `age` 0..1 browns it, `folds` are crease positions as fractions (vertical list, horizontal list).
fn paper(k: Sign, base: Vec3, age: f32, folds: (&[f32], &[f32]), inks: &[Ink], seed: u32) -> Vec<Px> {
    let (_, _, w, h, _) = rect(k);
    let c = cell(k);
    let ppm = w as f32 / c.size.x;
    let off = vec2(seed as f32 * 0.531, seed as f32 * 0.417);
    (0..w * h)
        .map(|i| {
            let p = vec2((i % w) as f32 + 0.5, (i / w) as f32 + 0.5) / ppm;
            let q = p + off;
            let d = inside(p, c.size, 0.0005).max(0.0);
            let blot = fbm2(q * 22.0, 0, 4, seed);
            let fibre = fbm2(q * vec2(900.0, 500.0), 0, 2, seed + 1);
            let brown = (age * (0.20 + 0.75 * (-d / 0.016).exp() * (0.5 + blot) + 0.45 * smoothstep(0.45, 0.8, blot))).min(1.0);
            let mut col = base.lerp(base * vec3(0.70, 0.54, 0.35), brown) * (1.03 + 0.14 * fibre);
            // tide marks left by leaks
            let t = fbm2(q * 9.0, 0, 5, seed + 2) + 0.30 * (p.y / c.size.y - 0.55) + 0.10 * (1.0 - smoothstep(0.0, 0.03, d));
            let wet = t - (0.72 - 0.10 * age);
            let warp = 0.004 + 0.004 * blot;
            col *= Vec3::ONE.lerp(vec3(0.82, 0.70, 0.52), smoothstep(-0.004, 0.03, wet) * 0.75);
            col *= Vec3::ONE.lerp(vec3(0.50, 0.33, 0.18), 0.8 * (-(wet / warp) * (wet / warp)).exp());
            // foxing
            let (f1, _, id) = worley2(q * 95.0, 0, 1.0, seed + 3);
            let gather = smoothstep(0.46, 0.66, fbm2(q * 16.0, 0, 3, seed + 4));
            let fox = smoothstep(0.90 - 0.28 * gather, 1.0, id) * (1.0 - smoothstep(0.02, 0.10 + 0.24 * (id * 57.0).fract(), f1 + 0.22 * (blot - 0.5)));
            col *= Vec3::ONE.lerp(vec3(0.62, 0.40, 0.22), fox * 0.75);
            for (n, Ink(m, ic, op)) in inks.iter().enumerate() {
                let v = m.a[i] * op * (0.70 + 0.6 * fbm2(q * 420.0, 0, 2, seed + 20 + n as u32)).min(1.0);
                // water carries the ink away
                col = col.lerp(*ic, v.min(1.0) * (1.0 - 0.55 * smoothstep(0.0, 0.05, wet)));
            }
            let mut hgt = 0.5 + 0.05 * (fibre - 0.5) + 0.25 * (blot - 0.5);
            for (l, x) in folds.0.iter().map(|f| (f * c.size.x, p.x)).chain(folds.1.iter().map(|f| (f * c.size.y, p.y))) {
                let e = (x - l + 0.0006 * (blot - 0.5)).abs();
                let crease = (-e / 0.0005).exp();
                hgt -= 0.30 * (-e / 0.0015).exp();
                col = col * (1.0 - 0.30 * (-e / 0.0035).exp() * blot) * (1.0 - 0.25 * crease) + base * 0.10 * crease;
            }
            Px { c: col.max(Vec3::splat(0.004)), r: 0.86, h: hgt }
        })
        .collect()
}

// ---------------------------------------------------------------- the individual cells

const TYPE_INK: Vec3 = vec3(0.022, 0.022, 0.030);
const PEN_INK: Vec3 = vec3(0.020, 0.028, 0.085);
const PRINT_INK: Vec3 = vec3(0.028, 0.025, 0.022);
const STAMP_INK: Vec3 = vec3(0.30, 0.035, 0.045);

fn words(s: Sign) -> &'static str {
    use Sign::*;
    match s {
        Ward9 => "WARD 9",
        Hydrotherapy => "HYDROTHERAPY",
        Silence => "SILENCE",
        DayRoom => "DAY ROOM",
        NoExit => "NO EXIT",
        Exit => "EXIT",
        Reception => "RECEPTION",
        StaffOnly => "STAFF ONLY",
        _ => "",
    }
}

fn paint(s: Sign, f: &Fonts) -> Vec<Px> {
    use Sign::*;
    let (_, _, w, h, _) = rect(s);
    let (wf, hf) = (w as f32, h as f32);
    let ppm = wf / cell(s).size.x;
    match s {
        Name => stone(f, w, h, ppm),
        Ward9 | Hydrotherapy | Silence | DayRoom | NoExit | Exit | Reception | StaffOnly => {
            let mut m = Mask::new(w, h);
            let (face, field, ink, wear, seed) = match s {
                Ward9 => (&f.sans, WHITE, BLACK, 0.75, 9),
                Hydrotherapy => (&f.sans, WHITE, GREEN, 0.9, 21),
                Silence => (&f.sans, NAVY, WHITE, 0.55, 33),
                DayRoom => (&f.sans, WHITE, BLACK, 0.45, 41),
                Reception => (&f.sans, NAVY, WHITE, 0.4, 57),
                NoExit => (&f.cond, RED, WHITE, 0.8, 63),
                Exit => (&f.cond, GREEN, WHITE, 0.6, 77),
                _ => (&f.cond, WHITE, RED, 0.5, 85),
            };
            m.fit(face, hf * 0.47, wf - 0.070 * ppm, wf * 0.5, hf * 0.5, if s == StaffOnly { 0.12 } else { 0.07 }, words(s));
            // painted line just inside the rim, broken at the screws
            let (e, r) = (0.0065 * ppm, 0.011 * ppm);
            for (a, b) in [((r * 1.9, e), (wf - r * 1.9, e)), ((r * 1.9, hf - e), (wf - r * 1.9, hf - e)), ((e, r * 1.9), (e, hf - r * 1.9)), ((wf - e, r * 1.9), (wf - e, hf - r * 1.9))] {
                m.rule(a.0, a.1, b.0, b.1, 0.0022 * ppm);
            }
            enamel(s, field, ink, &m, wear, seed)
        }
        Arrow | ArrowLeft => {
            let mut m = Mask::new(w, h);
            let (y, t) = (hf * 0.5, hf * 0.062);
            // drawn like a sign-writer's arrow: long shaft, swept barbs
            m.rule(wf * 0.15, y, wf * 0.80, y, t * 2.0);
            for k in 0..40 {
                let a = k as f32 / 39.0;
                for sgn in [-1.0, 1.0] {
                    let tip = vec2(wf * 0.86 - wf * 0.19 * a, y + sgn * hf * 0.27 * a);
                    m.stroke(&[tip, tip - vec2(wf * 0.055 * (0.3 + a), 0.0)], t * 0.9);
                }
            }
            enamel(s, WHITE, BLACK, &m, 0.65, 101)
        }
        Door(n) => {
            let mut m = Mask::new(w, h);
            m.text(&f.cond, hf * 0.56, wf * 0.5, hf * 0.78, MID, &n.to_string());
            m.frame(6.0, 6.0, wf - 6.0, hf - 6.0, 2.0);
            let wear = 0.25 + 0.75 * unit(hash(n as u32 * 77 + 5));
            enamel(s, WHITE, BLACK, &m, wear, 200 + n as u32)
        }
        Admission => {
            let (mut p, mut t, mut n, mut st) = (Mask::new(w, h), Mask::new(w, h), Mask::new(w, h), Mask::new(260, 110));
            let l = 46.0;
            p.fit(&f.fell, 21.0, wf - 90.0, wf * 0.5, 52.0, 0.08, "Greyhollow Psychiatric Hospital");
            p.rule(l, 78.0, wf - l, 78.0, 2.4);
            p.rule(l, 83.0, wf - l, 83.0, 1.0);
            p.fit(&f.serif, 30.0, wf - 120.0, wf * 0.5, 114.0, 0.13, "PATIENT ADMISSION");
            p.text(&f.serif, 9.5, l, 151.0, LEFT, "FORM 9A");
            p.text(&f.serif, 9.5, wf - l, 151.0, Set { align: 1.0, ..LEFT }, "To be completed in duplicate");
            let rows: [(&str, &str); 9] = [
                ("Surname", "not given"),
                ("Christian names", "not given"),
                ("Age", "as found"),
                ("Brought by", "came alone, on foot"),
                ("Effects", "one torch, lit"),
                ("Ward", "9"),
                ("Bed", "the one by the window"),
                ("Next of kin", "none will be told"),
                ("Medical officer", ""),
            ];
            let mut y = 198.0;
            for (i, (a, b)) in rows.iter().enumerate() {
                let e = p.text(&f.serif, 13.0, l, y, LEFT, a);
                p.dots(e + 8.0, wf - l, y + 1.0);
                t.text(&f.typed, 14.0, (e + 22.0).max(214.0), y - 3.0 + (i % 3) as f32, TYPED, b);
                y += 42.0;
            }
            p.frame(l, y - 8.0, wf - l, y + 74.0, 2.0);
            t.text(&f.typed, 24.0, l + 26.0, y + 44.0, TYPED, "ADMITTED: TONIGHT");
            // struck twice, a hair apart
            t.text(&f.typed, 24.0, l + 27.0, y + 44.6, TYPED, "ADMITTED: TONIGHT");
            y += 108.0;
            p.text(&f.serif, 13.0, l, y, LEFT, "Observations");
            for (i, s) in ["Patient is calm. Patient insists he is", "only visiting. They all do.", "", "Discharge:  x x x x x x x x"].iter().enumerate() {
                let yy = y + 32.0 + i as f32 * 29.0;
                p.dots(l, wf - l, yy + 5.0);
                t.text(&f.typed, 12.5, l + 6.0, yy, TYPED, s);
            }
            n.text(&f.hand, 22.0, 236.0, 534.0, LEFT, "E. Marrow");
            n.stroke(&[vec2(228.0, 541.0), vec2(300.0, 545.0), vec2(392.0, 536.0)], 1.7);
            st.frame(6.0, 6.0, 254.0, 104.0, 5.0);
            st.fit(&f.cond, 40.0, 210.0, 130.0, 42.0, 0.10, "RECEIVED");
            st.fit(&f.cond, 17.0, 210.0, 130.0, 83.0, 0.10, "31 OCT 1974");
            let st = st.turned(w, h, vec2(424.0, 848.0), -0.13);
            paper(s, vec3(0.74, 0.68, 0.52), 0.65, (&[], &[0.335, 0.668]), &[Ink(p, PRINT_INK, 0.92), Ink(t, TYPE_INK, 0.95), Ink(n, PEN_INK, 0.95), Ink(st, STAMP_INK, 0.62)], 301)
        }
        Rounds => {
            let (mut p, mut n) = (Mask::new(w, h), Mask::new(w, h));
            let (l, r) = (36.0, wf - 36.0);
            p.fit(&f.serif, 25.0, wf - 120.0, wf * 0.5, 44.0, 0.12, "NIGHT ROUND");
            p.text(&f.serif, 12.0, l, 88.0, LEFT, "Ward");
            p.text(&f.serif, 12.0, 330.0, 88.0, LEFT, "Date");
            p.dots(80.0, 300.0, 90.0);
            p.dots(374.0, r, 90.0);
            n.text(&f.hand, 19.0, 140.0, 86.0, LEFT, "9");
            n.text(&f.hand, 16.0, 392.0, 86.0, LEFT, "31st Oct.");
            let cols = [l, 92.0, 156.0, 220.0, 284.0, 348.0, 412.0, r];
            let (top, step) = (108.0, 45.0);
            for (i, t) in ["Bed", "10", "12", "2", "4", "6", "Remarks"].iter().enumerate() {
                p.text(&f.serif, 11.5, (cols[i] + cols[i + 1]) * 0.5, top + 27.0, MID, t);
            }
            for i in 0..=15 {
                let y = top + 40.0 * (i > 0) as i32 as f32 + step * (i as f32 - 1.0).max(0.0);
                p.rule(l, y, r, y, if i < 2 { 2.0 } else { 1.0 });
            }
            let bottom = top + 40.0 + step * 14.0;
            for x in cols {
                p.rule(x, top, x, bottom, 1.2);
            }
            let mut g = Rng::new(909);
            for b in 1..=14 {
                let y = top + 40.0 + step * (b as f32 - 0.5);
                p.text(&f.serif, 14.0, (cols[0] + cols[1]) * 0.5, y + 7.0, MID, &b.to_string());
                for c in 1..=5 {
                    // nobody ticked anything after two o'clock
                    let x = (cols[c] + cols[c + 1]) * 0.5 + g.range(-7.0, 7.0);
                    let y = y + g.range(-4.0, 4.0);
                    let z = g.range(0.8, 1.25);
                    if b == 9 && c >= 2 {
                        if c == 2 {
                            n.stroke(&[vec2(x - 9.0, y - 9.0), vec2(x + 9.0, y + 9.0)], 2.2);
                            n.stroke(&[vec2(x + 10.0, y - 8.0), vec2(x - 9.0, y + 10.0)], 2.2);
                        } else if c == 3 {
                            n.text(&f.hand, 22.0, x - 6.0, y + 9.0, LEFT, "?");
                        }
                    } else if c <= 3 && !(c == 3 && b > 9) {
                        n.stroke(&[vec2(x - 8.0 * z, y - 1.0), vec2(x - 2.0 * z, y + 8.0 * z), vec2(x + 4.0 * z, y - 4.0 * z), vec2(x + 13.0 * z, y - 13.0 * z)], g.range(1.8, 2.6));
                    }
                }
            }
            for (b, t) in [(2, "asleep"), (5, "restless"), (8, "asleep"), (9, "not in bed"), (10, "says 9 is"), (11, "stood by him")] {
                n.text(&f.hand, 12.0, 420.0, top + 40.0 + step * (b as f32 - 0.5) + 6.0, LEFT, t);
            }
            p.text(&f.serif, 12.0, l, bottom + 44.0, LEFT, "Signed");
            p.dots(92.0, r, bottom + 46.0);
            p.text(&f.serif, 9.0, l, bottom + 78.0, LEFT, "Beds are to be counted on entering and on leaving the ward.");
            n.text(&f.hand, 17.0, 120.0, bottom + 42.0, LEFT, "N. Pell   (nights)");
            paper(s, vec3(0.70, 0.67, 0.55), 0.55, (&[0.5], &[0.5]), &[Ink(p, vec3(0.05, 0.06, 0.075), 0.85), Ink(n, PEN_INK, 0.95)], 331)
        }
        Orders => {
            let mut p = Mask::new(w, h);
            p.frame(18.0, 18.0, wf - 18.0, hf - 18.0, 3.0);
            p.frame(24.0, 24.0, wf - 24.0, hf - 24.0, 1.0);
            p.fit(&f.cond, 34.0, wf - 90.0, wf * 0.5, 70.0, 0.06, "NOTICE TO NIGHT STAFF");
            p.rule(wf * 0.36, 104.0, wf * 0.64, 104.0, 1.6);
            let mut y = 148.0;
            for t in [
                "1.  Count the beds on entering the ward.",
                "2.  Count them again on leaving.",
                "3.  If the two do not agree, do not",
                "     count a third time.",
                "4.  Lamps are to be left as they are found.",
                "5.  A patient who is standing is not to be",
                "     spoken to, nor lit.",
                "6.  Close every door that you did not open.",
            ] {
                y += if t.starts_with(' ') { 23.0 } else { 45.0 };
                p.text(&f.serif, 12.8, 42.0, y - 45.0 + 23.0, LEFT, t);
            }
            p.text(&f.serif, 12.0, wf - 44.0, 500.0, Set { align: 1.0, ..LEFT }, "By order,");
            p.text(&f.serif, 12.0, wf - 44.0, 524.0, Set { align: 1.0, ..LEFT }, "THE MEDICAL SUPERINTENDENT");
            p.text(&f.serif, 8.0, 44.0, 558.0, LEFT, "Greyhollow, March 1951");
            paper(s, vec3(0.72, 0.63, 0.44), 0.95, (&[], &[0.5]), &[Ink(p, PRINT_INK, 0.92)], 351)
        }
        Visiting => {
            let (mut p, mut q) = (Mask::new(w, h), Mask::new(w, h));
            p.fit(&f.fell, 17.0, wf - 110.0, wf * 0.5, 52.0, 0.1, "Greyhollow");
            p.rule(60.0, 76.0, wf - 60.0, 76.0, 1.4);
            p.fit(&f.cond, 66.0, wf - 76.0, wf * 0.5, 138.0, 0.04, "VISITING");
            p.fit(&f.cond, 66.0, wf - 76.0, wf * 0.5, 224.0, 0.10, "HOURS");
            p.rule(60.0, 280.0, wf - 60.0, 280.0, 3.0);
            p.fit(&f.serif, 24.0, wf - 90.0, wf * 0.5, 320.0, 0.05, "Sundays only, 2 to 4");
            p.fit(&f.serif, 15.0, wf - 90.0, wf * 0.5, 364.0, 0.03, "Visitors must leave by the door");
            p.fit(&f.serif, 15.0, wf - 90.0, wf * 0.5, 392.0, 0.03, "through which they entered.");
            q.fit(&f.cond, 32.0, wf - 80.0, wf * 0.5, 462.0, 0.06, "NO VISITORS");
            q.fit(&f.cond, 32.0, wf - 80.0, wf * 0.5, 512.0, 0.06, "TO WARD 9");
            paper(s, vec3(0.70, 0.66, 0.54), 0.8, (&[], &[]), &[Ink(p, PRINT_INK, 0.9), Ink(q, vec3(0.32, 0.04, 0.03), 0.85)], 371)
        }
        PhoneCard => {
            let mut p = Mask::new(w, h);
            p.frame(10.0, 10.0, wf - 10.0, hf - 10.0, 2.0);
            p.fit(&f.cond, 20.0, wf - 50.0, wf * 0.5, 38.0, 0.08, "INTERNAL ONLY");
            for (i, (a, b)) in [("Porter's lodge", "2"), ("Night sister", "4"), ("Hydrotherapy", "7"), ("Ward 9", "")].iter().enumerate() {
                let y = 84.0 + i as f32 * 34.0;
                let e = p.text(&f.serif, 13.0, 26.0, y, LEFT, a);
                p.dots(e + 6.0, 246.0, y);
                p.text(&f.serif, 14.0, 268.0, y, MID, b);
            }
            p.text(&f.serif, 9.0, wf * 0.5, 224.0, MID, "Do not answer after midnight");
            paper(s, vec3(0.74, 0.70, 0.56), 0.7, (&[], &[]), &[Ink(p, PRINT_INK, 0.9)], 391)
        }
        OutOfUse => {
            let mut n = Mask::new(w, h);
            // brush lettering: the sans drawn twice with a wobble
            n.fit(&f.sans, 62.0, wf - 60.0, wf * 0.5, 74.0, 0.02, "OUT OF USE");
            n.fit(&f.hand, 24.0, wf - 90.0, wf * 0.5, 160.0, 0.0, "it turns itself on");
            paper(s, vec3(0.42, 0.33, 0.21), 0.6, (&[], &[]), &[Ink(n, vec3(0.02, 0.02, 0.03), 0.9)], 411)
        }
        Records => {
            let (mut p, mut t) = (Mask::new(w, h), Mask::new(w, h));
            p.frame(12.0, 12.0, wf - 12.0, hf - 12.0, 2.0);
            p.fit(&f.serif, 17.0, wf - 60.0, wf * 0.5, 44.0, 0.1, "PATIENT RECORDS");
            t.text(&f.typed, 28.0, 104.0, 116.0, TYPED, "WARD 9");
            paper(s, vec3(0.72, 0.68, 0.56), 0.7, (&[], &[]), &[Ink(p, PRINT_INK, 0.9), Ink(t, TYPE_INK, 0.95)], 431)
        }
        Bucket => {
            let mut m = Mask::new(w, h);
            m.fit(&f.cond, 104.0, 230.0, wf * 0.5, hf * 0.46, 0.08, "FIRE");
            bucket(&m, ppm)
        }
        Clock => clock(f, w),
        Dial => dial(f, w),
        TvPanel => tv_panel(f, w, h, ppm),
        CallBoard => call_panel(f, w, h, ppm),
    }
}

/// V-cut capitals in a weathered sandstone tablet, the last of the black paint still in them.
fn stone(f: &Fonts, w: usize, h: usize, ppm: f32) -> Vec<Px> {
    let mut m = Mask::new(w, h);
    let (wf, hf) = (w as f32, h as f32);
    m.fit(&f.fell, 110.0, wf - 170.0, wf * 0.5, hf * 0.5, 0.10, "GREYHOLLOW PSYCHIATRIC HOSPITAL");
    let mut edge = Mask::new(w, h);
    edge.frame(14.0, 14.0, wf - 14.0, hf - 14.0, 5.0);
    let (deep, soft, edge) = (m.blur(2), m.blur(7), edge.blur(1));
    // soot runs from the lower edge of every letter
    let mut run = vec![0.0f32; w * h];
    for x in 0..w {
        let mut s = 0.0f32;
        for y in 0..h {
            let k = 0.955 + 0.04 * fbm2(vec2(x as f32 * 0.09, y as f32 * 0.01), 0, 2, 611);
            s = (s * k).max(m.a[y * w + x]);
            run[y * w + x] = s;
        }
    }
    let run = Mask { w, h, a: run }.blur(1);
    (0..w * h)
        .map(|i| {
            let p = vec2((i % w) as f32, (i / w) as f32) / ppm;
            let big = fbm2(p * 3.0, 0, 5, 601);
            let grain = fbm2(p * 130.0, 0, 2, 602);
            let bed = fbm2(vec2(p.x * 2.0, p.y * 22.0), 0, 4, 603);
            let mut c = vec3(0.40, 0.345, 0.265) * (0.62 + 0.45 * big + 0.25 * (grain - 0.5) + 0.25 * (bed - 0.5));
            let soot = 0.35 * smoothstep(0.42, 0.8, fbm2(vec2(p.x * 5.0, p.y * 0.9), 0, 4, 604)) + 0.45 * run.a[i] * (0.4 + big) + 0.35 * (1.0 - smoothstep(0.0, 0.12, p.y));
            c *= Vec3::ONE.lerp(vec3(0.24, 0.23, 0.21), soot.min(1.0));
            let (f1, _, id) = worley2(p * 9.0, 0, 1.0, 605);
            let moss = smoothstep(0.70, 0.95, id) * (1.0 - smoothstep(0.18, 0.42, f1 + 0.5 * (fbm2(p * 40.0, 0, 3, 606) - 0.5)));
            c = c.lerp(vec3(0.16, 0.18, 0.11), moss * 0.7);
            // paint survives deep in the cut
            let left = smoothstep(0.34, 0.50, fbm2(p * 26.0, 0, 3, 607) + 0.30 * (deep.a[i] - 0.5));
            c = c.lerp(vec3(0.020, 0.019, 0.018), m.a[i] * (0.35 + 0.62 * left));
            c *= 1.0 - 0.45 * edge.a[i];
            let pit = smoothstep(0.62, 0.8, fbm2(p * 55.0, 0, 2, 608));
            Px { c, r: 0.93 - 0.2 * m.a[i] * left, h: 0.75 + 0.12 * (big - 0.5) + 0.05 * (grain - 0.5) - 0.06 * pit - 0.62 * (0.5 * deep.a[i] + 0.5 * soft.a[i]) - 0.4 * edge.a[i] }
        })
        .collect()
}

/// Red gloss paint over galvanised iron.
fn bucket(ink: &Mask, ppm: f32) -> Vec<Px> {
    let (w, h) = (ink.w, ink.h);
    (0..w * h)
        .map(|i| {
            let (x, y) = ((i % w) as f32 + 0.5, (i / w) as f32 + 0.5);
            let p = vec2(x, y) / ppm;
            // noise wraps with the bucket: 10 periods round
            let t = vec2(x / w as f32 * 16.0, p.y * 19.5);
            let v = y / h as f32;
            let n = fbm2(t * 4.0, 64, 5, 701);
            let big = fbm2(t, 16, 4, 702);
            let run = fbm2(vec2(x / w as f32 * 96.0, p.y * 5.0), 96, 3, 703);
            let mut c = vec3(0.30, 0.020, 0.014).lerp(vec3(0.36, 0.055, 0.035), smoothstep(0.4, 0.8, big));
            c = c.lerp(vec3(0.62, 0.58, 0.48), ink.a[i] * (0.80 + 0.2 * n));
            c *= 1.0 - 0.45 * smoothstep(0.45, 0.85, run) - 0.35 * smoothstep(0.80, 1.0, v);
            let thr = 0.74 - 0.24 * smoothstep(0.82, 1.0, v) - 0.20 * (1.0 - smoothstep(0.0, 0.08, v)) - 0.06 * big;
            let k = smoothstep(0.0, 0.012, n - thr);
            let deep = smoothstep(0.03, 0.05, n - thr);
            c = c.lerp(vec3(0.20, 0.20, 0.19), k).lerp(rust(p), deep);
            Px { c, r: lerp(0.30 + 0.25 * big, 0.75, k), h: 0.6 + 0.02 * ink.a[i] - 0.25 * k + 0.04 * (n - 0.5) }
        })
        .collect()
}

fn clock(f: &Fonts, w: usize) -> Vec<Px> {
    let c = w as f32 * 0.5;
    let mut m = Mask::new(w, w);
    let dir = |a: f32| vec2(a.sin(), -a.cos());
    for i in 0..60 {
        let d = dir(i as f32 / 60.0 * std::f32::consts::TAU);
        let (r0, wd) = if i % 5 == 0 { (0.855, 4.2) } else { (0.885, 1.5) };
        m.stroke(&[d * c * r0 + c, d * c * 0.925 + c], wd);
    }
    for i in 0..96 {
        let (a, b) = (i as f32 / 96.0 * std::f32::consts::TAU, (i + 1) as f32 / 96.0 * std::f32::consts::TAU);
        m.stroke(&[dir(a) * c * 0.925 + c, dir(b) * c * 0.925 + c], 1.3);
    }
    for n in 1..=12 {
        let p = dir(n as f32 / 12.0 * std::f32::consts::TAU) * c * 0.70 + c;
        // drawn twice, a hair apart: the face is too light at this size
        for k in [-0.6, 0.6] {
            m.text(&f.serif, 33.0, p.x + k, p.y + 16.5, Set { track: 0.0, ..MID }, &n.to_string());
        }
    }
    m.text(&f.fell, 9.0, c, c * 0.62, Set { track: 0.1, ..MID }, "Hallam & Sons, Leeds");
    (0..w * w)
        .map(|i| {
            let p = vec2((i % w) as f32 + 0.5, (i / w) as f32 + 0.5);
            let q = p / w as f32;
            let r = p.distance(Vec2::splat(c)) / c;
            let big = fbm2(q * 5.0, 0, 5, 801);
            let mut col = vec3(0.66, 0.61, 0.48) * (0.80 + 0.35 * big);
            col *= Vec3::ONE.lerp(vec3(0.50, 0.36, 0.20), smoothstep(0.55, 1.0, r + 0.5 * (big - 0.5)) * 0.7);
            // damp has crept in at the bottom of the case
            let t = fbm2(q * 5.0, 0, 5, 806) + 0.55 * (q.y - 0.5) + 0.18 * r - 0.86;
            col *= Vec3::ONE.lerp(vec3(0.72, 0.56, 0.36), smoothstep(-0.01, 0.10, t) * 0.8) * (1.0 - 0.28 * (-(t / 0.012) * (t / 0.012)).exp());
            col = col.lerp(BLACK, m.a[i] * (0.80 + 0.2 * fbm2(q * 160.0, 0, 2, 803)));
            Px { c: col, r: 0.42 + 0.2 * big, h: 0.5 + 0.03 * m.a[i] }
        })
        .collect()
}

/// Number ring (1 at one o'clock, running anticlockwise) and paper centre label.
fn dial(f: &Fonts, w: usize) -> Vec<Px> {
    let c = w as f32 * 0.5;
    let (mut m, mut t) = (Mask::new(w, w), Mask::new(w, w));
    for k in 0..10 {
        let a = (60.0 + 30.0 * k as f32).to_radians();
        let p = vec2(a.cos(), -a.sin()) * c * 0.705 + c;
        m.text(&f.sans, 25.0, p.x, p.y + 12.5, Set { track: 0.0, ..MID }, &((k + 1) % 10).to_string());
    }
    t.text(&f.sans, 11.0, c, c - 22.0, MID, "GREYHOLLOW");
    t.text(&f.typed, 17.0, c, c + 12.0, MID, "WARD 9");
    t.text(&f.serif, 8.5, c, c + 36.0, MID, "EXT. 0");
    (0..w * w)
        .map(|i| {
            let p = vec2((i % w) as f32 + 0.5, (i / w) as f32 + 0.5);
            let q = p / w as f32;
            let r = p.distance(Vec2::splat(c)) / c;
            let n = fbm2(q * 12.0, 0, 4, 811);
            if r < 0.43 {
                let col = vec3(0.62, 0.56, 0.42) * (0.75 + 0.4 * n);
                return Px { c: col.lerp(BLACK, t.a[i] * 0.9), r: 0.7, h: 0.5 };
            }
            Px { c: vec3(0.022, 0.021, 0.020).lerp(vec3(0.60, 0.56, 0.45), m.a[i] * (0.7 + 0.3 * n)), r: 0.30 + 0.3 * n, h: 0.5 }
        })
        .collect()
}

/// Champagne plastic fascia with the legends round each knob.
fn tv_panel(f: &Fonts, w: usize, h: usize, ppm: f32) -> Vec<Px> {
    let (wf, hf) = (w as f32, h as f32);
    let (mut m, mut d) = (Mask::new(w, h), Mask::new(w, h));
    let at = |k: usize| vec2(TV_KNOBS[k].0 * wf, TV_KNOBS[k].1 * hf);
    m.text(&f.hand, 21.0, wf * 0.5, 42.0, MID, "Halcyon");
    let c = at(0);
    for i in 1..=13 {
        let a = (i as f32 - 7.0) * 24.0f32.to_radians();
        let p = c + vec2(a.sin(), -a.cos()) * 0.040 * ppm;
        d.text(&f.cond, 10.0, p.x, p.y + 5.0, Set { track: 0.0, ..MID }, &i.to_string());
    }
    m.text(&f.cond, 6.5, c.x, c.y + 0.0575 * ppm, Set { track: 0.18, ..MID }, "CHANNEL");
    let v = at(1);
    for i in 0..11 {
        let a = (i as f32 - 5.0) * 27.0f32.to_radians();
        let u = vec2(a.sin(), -a.cos());
        m.stroke(&[v + u * 0.0245 * ppm, v + u * (0.0270 + 0.0002 * i as f32) * ppm], 1.2 + 0.18 * i as f32);
    }
    m.text(&f.cond, 6.5, v.x, v.y + 0.038 * ppm, Set { track: 0.18, ..MID }, "VOLUME  OFF");
    for (k, t) in [(2, "BRIGHT"), (3, "CONT"), (4, "LINE"), (5, "FRAME")] {
        let p = at(k);
        m.text(&f.cond, 6.0, p.x, p.y + 0.0195 * ppm, Set { track: 0.06, ..MID }, t);
    }
    m.rule(18.0, 0.70 * hf, wf - 18.0, 0.70 * hf, 1.4);
    m.text(&f.cond, 6.0, wf * 0.5, 0.945 * hf, Set { track: 0.24, ..MID }, "625 LINE  VHF");
    let grease = |p: Vec2| (0..6).map(|k| (-(p.distance(at(k)) / ppm - TV_KNOBS[k].2).max(0.0) / 0.007).exp()).fold(0.0f32, f32::max);
    (0..w * h)
        .map(|i| {
            let p = vec2((i % w) as f32 + 0.5, (i / w) as f32 + 0.5);
            let q = p / ppm;
            let n = fbm2(q * 45.0, 0, 4, 821);
            let brush = fbm2(vec2(q.x * 30.0, q.y * 1900.0), 0, 2, 822);
            let mut c = vec3(0.40, 0.325, 0.205) * (0.72 + 0.30 * brush + 0.25 * n);
            c = c.lerp(vec3(0.03, 0.022, 0.016), m.a[i] * 0.92);
            // the channel ring is a dark escutcheon with cream figures
            let e = p.distance(at(0)) / ppm;
            let ring = smoothstep(0.0490, 0.0484, e);
            c = c.lerp(vec3(0.030, 0.022, 0.017), ring).lerp(vec3(0.62, 0.55, 0.40), d.a[i]);
            let g = grease(p) * (1.0 - 0.6 * ring);
            // dirt packs into the corners of the panel
            let d = inside(q, vec2(wf, hf) / ppm, 0.004).max(0.0);
            let grime = g * 0.7 + 0.45 * smoothstep(0.48, 0.8, n) + 0.75 * (-d / 0.007).exp() * (0.4 + n);
            c *= Vec3::ONE.lerp(vec3(0.33, 0.25, 0.16), grime.min(1.0));
            Px { c, r: lerp(0.34 + 0.25 * n, 0.22, ring), h: 0.5 + 0.02 * brush + 0.10 * ring }
        })
        .collect()
}

/// Black glass, gilt legends, ten windows; the flag in number nine has dropped.
fn call_panel(f: &Fonts, w: usize, h: usize, ppm: f32) -> Vec<Px> {
    let (wf, hf) = (w as f32, h as f32);
    let (mut g, mut k) = (Mask::new(w, h), Mask::new(w, h));
    g.fit(&f.sans, 20.0, 380.0, wf * 0.5, 26.0, 0.30, "NURSE CALL");
    g.rule(24.0, 26.0, 200.0, 26.0, 1.6);
    g.rule(wf - 200.0, 26.0, wf - 24.0, 26.0, 1.6);
    let y = CALL_WINDOW_Y * hf;
    for (i, x) in CALL_WINDOWS.iter().enumerate() {
        g.text(&f.serif, 14.0, x * wf, 62.0, Set { track: 0.0, ..MID }, &(i + 1).to_string());
        if i == 8 {
            k.text(&f.cond, 26.0, x * wf, y + 13.0, Set { track: 0.0, ..MID }, "9");
        }
    }
    (0..w * h)
        .map(|i| {
            let p = vec2((i % w) as f32 + 0.5, (i / w) as f32 + 0.5);
            let q = p / ppm;
            let n = fbm2(q * 30.0, 0, 4, 831);
            let lost = smoothstep(0.40, 0.55, fbm2(q * 160.0, 0, 3, 832) + 0.25 * (n - 0.2));
            let mut c = vec3(0.012, 0.012, 0.013).lerp(vec3(0.42, 0.29, 0.10), g.a[i] * (0.45 + 0.5 * lost));
            c += Vec3::splat(0.018) * smoothstep(0.45, 0.8, n);
            let mut r = 0.07 + 0.35 * smoothstep(0.4, 0.8, n);
            for (j, x) in CALL_WINDOWS.iter().enumerate() {
                let d = p - vec2(x * wf, y);
                let e = d.length() / ppm / CALL_WINDOW_R;
                if e < 1.0 {
                    // a recessed cup, dark, with its flag either up (hidden) or down
                    let shade = 0.35 + 0.65 * smoothstep(-1.0, 0.7, d.y / ppm / CALL_WINDOW_R);
                    c = if j == 8 { vec3(0.66, 0.60, 0.48).lerp(vec3(0.42, 0.02, 0.015), k.a[i]) * shade } else { vec3(0.050, 0.043, 0.034) * shade * (0.6 + n) };
                    c *= smoothstep(1.0, 0.86, e) * 0.85 + 0.15;
                    r = 0.35;
                }
            }
            Px { c, r, h: 0.5 }
        })
        .collect()
}

/// The atlas: 2048 x 2048, uv 0..1, never tiled.
pub fn build() -> TexSet {
    let mut px = vec![Px { c: Vec3::splat(0.3), r: 0.8, h: 0.5 }; N * N];
    let Ok(f) = Fonts::load() else { return TexSet::from_px(N, RELIEF, &px) };
    let cells = all();
    #[cfg(not(target_arch = "wasm32"))]
    let art: Vec<Vec<Px>> = {
        use rayon::prelude::*;
        cells.par_iter().map(|s| paint(*s, &f)).collect()
    };
    #[cfg(target_arch = "wasm32")]
    let art: Vec<Vec<Px>> = cells.iter().map(|s| paint(*s, &f)).collect();
    for (s, a) in cells.iter().zip(&art) {
        let (x, y, w, h, _) = rect(*s);
        for j in 0..h {
            px[(y + j) * N + x..][..w].copy_from_slice(&a[j * w..][..w]);
        }
    }
    TexSet::from_px(N, RELIEF, &px)
}
