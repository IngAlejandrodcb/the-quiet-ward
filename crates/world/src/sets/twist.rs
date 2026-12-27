use crate::geom::*;
use crate::noise::*;
use crate::props::*;
use crate::*;

/// Roll of the building about its long axis at depth `z`.
pub fn angle(z: f32) -> f32 {
    let k = ((-z - 6.0) / 56.0).clamp(0.0, 1.0);
    std::f32::consts::TAU * k * k * (3.0 - 2.0 * k)
}
/// Straight corridor space to corkscrew space: turn about the axis x = 0, y = 1.6.
pub fn warp(p: Vec3) -> Vec3 {
    let (s, c) = angle(p.z).sin_cos();
    let y = p.y - 1.6;
    vec3(p.x * c - y * s, 1.6 + p.x * s + y * c, p.z)
}

pub fn build() -> Set {
    super::test()
}
