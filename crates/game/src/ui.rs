//! Text and flat shapes, laid out in pixels and drawn as quads from one glyph atlas.
use ab_glyph::{Font, FontRef, PxScale, ScaleFont};
use bytemuck::{Pod, Zeroable};
use std::collections::HashMap;
use std::rc::Rc;

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
pub struct UiVert {
    pub p: [f32; 2],
    pub uv: [f32; 2],
    pub c: [f32; 4],
}
pub type Color = [f32; 4];
pub const INK: Color = [0.86, 0.85, 0.80, 1.0];

const SIDE: usize = 1024;
/// Rasterised heights; the nearest one above the wanted size is used.
const SIZES: [f32; 3] = [24.0, 44.0, 92.0];
const EXTRA: &str = "\u{2019}\u{2018}\u{201c}\u{201d}\u{2013}\u{2014}\u{2026}\u{b7}\u{2022}\u{e9}\u{b0}\u{d7}\u{2190}\u{2192}";

#[derive(Clone, Copy)]
struct Glyph {
    uv: [f32; 4],
    /// Offset from the pen and size, in units of the font height.
    at: [f32; 4],
}
pub struct Atlas {
    pub pixels: Vec<u8>,
    font: FontRef<'static>,
    glyphs: HashMap<(usize, char), Glyph>,
    disc: [f32; 4],
    ring: [f32; 4],
}
impl Atlas {
    pub fn size(&self) -> (u32, u32) {
        (SIDE as u32, SIDE as u32)
    }
    pub fn new() -> Atlas {
        let font = FontRef::try_from_slice(include_bytes!("../assets/LibertinusSerif-Regular.otf")).unwrap();
        let mut px = vec![0u8; SIDE * SIDE];
        // a white corner for rectangles
        (0..4).for_each(|y| px[y * SIDE..y * SIDE + 4].fill(255));
        let (mut x, mut y, mut tall) = (6, 0, 6);
        let mut place = |w: usize, h: usize| {
            if x + w + 2 > SIDE {
                (x, y, tall) = (0, y + tall, 0);
            }
            let r = (x, y);
            x += w + 2;
            tall = tall.max(h + 2);
            r
        };
        let uv = |x: usize, y: usize, w: usize, h: usize| [x, y, x + w, y + h].map(|v| v as f32 / SIDE as f32);
        let mut glyphs = HashMap::new();
        for (i, s) in SIZES.iter().enumerate() {
            let scale = PxScale::from(*s);
            for c in (' '..='~').chain(EXTRA.chars()) {
                let Some(o) = font.outline_glyph(font.glyph_id(c).with_scale(scale)) else { continue };
                let b = o.px_bounds();
                let (w, h) = (b.width().ceil() as usize + 1, b.height().ceil() as usize + 1);
                let (gx, gy) = place(w, h);
                o.draw(|dx, dy, v| px[(gy + dy as usize) * SIDE + gx + dx as usize] = (v.clamp(0.0, 1.0) * 255.0) as u8);
                glyphs.insert((i, c), Glyph { uv: uv(gx, gy, w, h), at: [b.min.x / s, b.min.y / s, w as f32 / s, h as f32 / s] });
            }
        }
        const R: usize = 96;
        let mut round = |inner: f32| {
            let (gx, gy) = place(R, R);
            for y in 0..R {
                for x in 0..R {
                    let d = ((x as f32 - 47.5).powi(2) + (y as f32 - 47.5).powi(2)).sqrt();
                    px[(gy + y) * SIDE + gx + x] = ((46.5 - d).clamp(0.0, 1.0).min((d - inner).clamp(0.0, 1.0)) * 255.0) as u8;
                }
            }
            uv(gx, gy, R, R)
        };
        let (disc, ring) = (round(-1.0), round(43.0));
        Atlas { pixels: px, font, glyphs, disc, ring }
    }
}

pub struct Ui {
    pub verts: Vec<UiVert>,
    pub w: f32,
    pub h: f32,
    atlas: Rc<Atlas>,
}
impl Ui {
    pub fn new(atlas: Rc<Atlas>) -> Ui {
        Ui { verts: vec![], w: 1.0, h: 1.0, atlas }
    }
    pub fn begin(&mut self, w: f32, h: f32) {
        self.verts.clear();
        (self.w, self.h) = (w, h);
    }
    fn quad(&mut self, x: f32, y: f32, w: f32, h: f32, uv: [f32; 4], c: Color) {
        let p = |a: f32, b: f32| [a / self.w * 2.0 - 1.0, 1.0 - b / self.h * 2.0];
        let v = [([x, y], [uv[0], uv[1]]), ([x + w, y], [uv[2], uv[1]]), ([x, y + h], [uv[0], uv[3]]), ([x + w, y + h], [uv[2], uv[3]])].map(|(q, uv)| UiVert { p: p(q[0], q[1]), uv, c });
        self.verts.extend([v[0], v[1], v[2], v[2], v[1], v[3]]);
    }
    pub fn rect(&mut self, x: f32, y: f32, w: f32, h: f32, c: Color) {
        let k = 2.0 / SIDE as f32;
        self.quad(x, y, w, h, [k; 4], c);
    }
    pub fn disc(&mut self, x: f32, y: f32, r: f32, c: Color) {
        let uv = self.atlas.disc;
        self.quad(x - r, y - r, 2.0 * r, 2.0 * r, uv, c);
    }
    pub fn ring(&mut self, x: f32, y: f32, r: f32, c: Color) {
        let uv = self.atlas.ring;
        self.quad(x - r, y - r, 2.0 * r, 2.0 * r, uv, c);
    }
    pub fn width(&self, s: &str, size: f32) -> f32 {
        let f = self.atlas.font.as_scaled(PxScale::from(size));
        let mut last = None;
        s.chars().map(|c| {
            let g = f.glyph_id(c);
            let k = last.map_or(0.0, |l| f.kern(l, g));
            last = Some(g);
            k + f.h_advance(g)
        }).sum()
    }
    /// One line with its baseline at `y`. `align`: 0 left, 0.5 centred, 1 right of `x`. `track` spaces letters.
    pub fn text_tracked(&mut self, s: &str, x: f32, y: f32, size: f32, align: f32, track: f32, c: Color) {
        let atlas = self.atlas.clone();
        let f = atlas.font.as_scaled(PxScale::from(size));
        let lvl = SIZES.iter().position(|v| *v >= size * 0.98).unwrap_or(SIZES.len() - 1);
        let n = s.chars().count() as f32;
        let mut pen = x - (self.width(s, size) + track * (n - 1.0).max(0.0)) * align;
        let mut last = None;
        for ch in s.chars() {
            let g = f.glyph_id(ch);
            pen += last.map_or(0.0, |l| f.kern(l, g));
            if let Some(q) = atlas.glyphs.get(&(lvl, ch)) {
                self.quad(pen + q.at[0] * size, y + q.at[1] * size, q.at[2] * size, q.at[3] * size, q.uv, c);
            }
            pen += f.h_advance(g) + track;
            last = Some(g);
        }
    }
    pub fn text(&mut self, s: &str, x: f32, y: f32, size: f32, align: f32, c: Color) {
        self.text_tracked(s, x, y, size, align, 0.0, c);
    }
    /// Light text that stays readable over a picture.
    pub fn shadowed(&mut self, s: &str, x: f32, y: f32, size: f32, align: f32, c: Color) {
        let o = (size * 0.05).max(1.0);
        for d in [[o, o], [-o, o], [o, -o], [-o, -o]] {
            self.text(s, x + d[0], y + d[1], size, align, [0.0, 0.0, 0.0, c[3] * 0.45]);
        }
        self.text(s, x, y, size, align, c);
    }
}
