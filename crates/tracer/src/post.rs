//! From linear light to a finished camera image.
use crate::render::{Buffers, lum};
use glam::{Vec3, vec3};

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
pub fn simple(img: &[Vec3], ev: f32) -> Vec<u8> {
    img.iter()
        .flat_map(|c| {
            let c = tonemap(*c * ev);
            [c.x, c.y, c.z].map(|v| (world::tex::to_srgb(v) * 255.0 + 0.5) as u8)
        })
        .collect()
}
