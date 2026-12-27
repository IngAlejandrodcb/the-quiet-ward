//! THE QUIET WARD, playable.
mod bake;
mod bvh;
mod geo;
mod gpu;
mod load;
mod render;
#[cfg(not(target_arch = "wasm32"))]
mod tools;
mod ui;

pub fn log(s: &str) {
    #[cfg(not(target_arch = "wasm32"))]
    eprintln!("{s}");
}
pub fn lum(c: world::Vec3) -> f32 {
    c.dot(world::vec3(0.2126, 0.7152, 0.0722))
}
#[cfg(not(target_arch = "wasm32"))]
fn main() {
    let a: Vec<String> = std::env::args().skip(1).collect();
    match a.first().map(|s| s.as_str()) {
        Some("shot") => tools::shot(&a[1..]),
        _ => (),
    }
}
