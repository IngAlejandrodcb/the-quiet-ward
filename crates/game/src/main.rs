//! THE QUIET WARD, playable. Desktop: `game [quality=High] [start=<location>] [size=1280x720]`,
//! `game shot …` for one frame off screen, `game bot …` for a scripted run through everything.
#![cfg_attr(any(target_arch = "wasm32", not(feature = "pack")), allow(dead_code))]
#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]
mod app;
mod bake;
mod bvh;
#[cfg(not(target_arch = "wasm32"))]
mod demo;
mod files;
mod game;
mod geo;
mod gpu;
mod load;
mod pack;
mod player;
mod render;
mod sound;
mod story;
#[cfg(not(target_arch = "wasm32"))]
mod tools;
mod ui;

pub fn log(s: &str) {
    #[cfg(not(target_arch = "wasm32"))]
    eprintln!("{s}");
    #[cfg(target_arch = "wasm32")]
    web_sys::console::log_1(&s.into());
}
pub fn lum(c: world::Vec3) -> f32 {
    c.dot(world::vec3(0.2126, 0.7152, 0.0722))
}

#[cfg(not(target_arch = "wasm32"))]
fn main() {
    let a: Vec<String> = std::env::args().skip(1).collect();
    match a.first().map(|s| s.as_str()) {
        Some("shot") => tools::shot(&a[1..]),
        Some("bot") => tools::bot(&a[1..]),
        #[cfg(feature = "pack")]
        Some("pack") => {
            let g = tools::Args(&a[1..]);
            pack::make::all(std::path::Path::new(g.get("out").unwrap_or("out/data")), g.num("err", 0.0015), g.num("jpeg", 90.0) as u8, g.get("only"));
        }
        _ => {
            let g = tools::Args(&a);
            app::run(app::Options {
                quality: g.get("quality").and_then(|n| render::QUALITY.iter().position(|q| q.name.eq_ignore_ascii_case(n))),
                start: g.get("start").and_then(|n| story::CHAIN.iter().position(|c| c.0 == n)),
                size: g.get("size").and_then(|s| s.split_once('x')).and_then(|(w, h)| Some((w.parse().ok()?, h.parse().ok()?))),
                frames: g.num("frames", 0.0) as u32,
            });
        }
    }
}

/// Tell the page how it went: "ready", or why not.
#[cfg(target_arch = "wasm32")]
pub fn web_state(s: &str) {
    if let Some(e) = web_sys::window().and_then(|w| w.document()).and_then(|d| d.document_element()) {
        let _ = e.set_attribute("data-ward", s);
    }
    log(s);
}
#[cfg(target_arch = "wasm32")]
fn main() {
    console_error_panic_hook::set_once();
    app::run(app::Options::default());
}
