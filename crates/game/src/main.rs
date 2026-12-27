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

/// The program as given to players: no console, data files beside it.
pub const SHIPPED: bool = cfg!(all(windows, not(feature = "pack")));

/// Tell the player why the game cannot go on, and end it.
#[cfg(not(target_arch = "wasm32"))]
pub fn fail(s: &str) -> ! {
    log(s);
    #[cfg(windows)]
    {
        #[link(name = "user32")]
        unsafe extern "system" {
            fn MessageBoxW(owner: *mut std::ffi::c_void, text: *const u16, title: *const u16, kind: u32) -> i32;
        }
        let wide = |s: &str| s.encode_utf16().chain([0]).collect::<Vec<u16>>();
        let (text, title) = (wide(s), wide("The Quiet Ward"));
        // on its own thread: this one may be in the middle of a window message
        // SAFETY: both strings end in 0 and outlive the call; 0x10 is the error icon
        let _ = std::thread::spawn(move || unsafe { MessageBoxW(std::ptr::null_mut(), text.as_ptr(), title.as_ptr(), 0x10) }).join();
    }
    std::process::exit(1)
}

#[cfg(not(target_arch = "wasm32"))]
fn main() {
    if SHIPPED {
        std::panic::set_hook(Box::new(|p| fail(&format!("The game has stopped because of a mistake in it:\n\n{p}"))));
        if files::dir().is_none() {
            fail("The \"data\" folder is missing.\n\nUnzip the whole download first, and keep the folder beside the program.");
        }
    }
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
    std::panic::set_hook(Box::new(|p| {
        console_error_panic_hook::hook(p);
        web_state("The game has stopped. Reload the page to try again.");
    }));
    app::run(app::Options::default());
}
