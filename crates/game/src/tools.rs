//! Command-line helpers: single frames off screen, and a robot that plays the game.
use crate::gpu::*;
use crate::load::*;
use crate::render::*;
use crate::ui::*;
use std::rc::Rc;
use std::time::Instant;
use wgpu::*;
use world::*;

pub struct Args<'a>(pub &'a [String]);
impl Args<'_> {
    pub fn get(&self, k: &str) -> Option<&str> {
        self.0.iter().find_map(|s| s.strip_prefix(k)?.strip_prefix('='))
    }
    pub fn num(&self, k: &str, d: f32) -> f32 {
        self.get(k).and_then(|s| s.parse().ok()).unwrap_or(d)
    }
    fn v3(&self, k: &str, d: Vec3) -> Vec3 {
        self.get(k).map(|s| s.split(',').filter_map(|x| x.parse::<f32>().ok()).collect::<Vec<_>>()).filter(|v| v.len() == 3).map_or(d, |v| vec3(v[0], v[1], v[2]))
    }
}
pub const OUT: TextureFormat = TextureFormat::Rgba8Unorm;

pub fn quality(a: &Args) -> Quality {
    let q = a.get("quality").and_then(|n| QUALITY.iter().find(|q| q.name.eq_ignore_ascii_case(n))).copied().unwrap_or(QUALITY[2]);
    Quality { scale: a.num("scale", q.scale), ..q }
}
/// A renderer without a window.
pub fn headless(q: Quality) -> (Renderer, Rc<Atlas>) {
    let inst = Instance::new(InstanceDescriptor::new_without_display_handle_from_env());
    let (gpu, _) = pollster::block_on(Gpu::new(&inst, None)).expect("graphics");
    crate::log(&gpu.name);
    let atlas = Rc::new(Atlas::new());
    let (w, h) = atlas.size();
    (Renderer::new(gpu, q, OUT, (w, h, &atlas.pixels)), atlas)
}
/// Load a location on this thread.
pub fn load(r: &mut Renderer, name: &str, store: &mut TexStore) -> GpuScene {
    let mut l = Load::new(name, 2600);
    loop {
        let s = l.step(store);
        for (t, s) in l.fresh.drain(..) {
            r.upload_tex(t, &s);
        }
        if let Some(s) = s {
            crate::log(&format!("{name}: {} tris, {} items, {} probes, {:?}, floor {:?}, water {:?}", s.geo.triangles, s.geo.items.len(), s.bake.grid.len(), l.timing, s.geo.floor, s.geo.water));
            return r.scene(s);
        }
    }
}
/// Copy an 8-bit target back to memory.
pub fn read(g: &Gpu, t: &Texture) -> Vec<u8> {
    let (w, h) = (t.width(), t.height());
    let row = (w * 4).next_multiple_of(256);
    let b = g.dev.create_buffer(&BufferDescriptor { label: None, size: (row * h) as u64, usage: BufferUsages::COPY_DST | BufferUsages::MAP_READ, mapped_at_creation: false });
    let mut e = g.dev.create_command_encoder(&Default::default());
    e.copy_texture_to_buffer(t.as_image_copy(), TexelCopyBufferInfo { buffer: &b, layout: TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(row), rows_per_image: None } }, t.size());
    g.queue.submit([e.finish()]);
    b.map_async(MapMode::Read, .., |r| r.unwrap());
    g.dev.poll(PollType::wait_indefinitely()).unwrap();
    let m = b.get_mapped_range(..).unwrap();
    m.chunks(row as usize).flat_map(|r| r[..w as usize * 4].iter().copied()).collect()
}
pub fn save(path: &str, w: u32, h: u32, px: &[u8]) {
    if let Some(d) = std::path::Path::new(path).parent() {
        let _ = std::fs::create_dir_all(d);
    }
    let rgb: Vec<u8> = px.chunks(4).flat_map(|p| [p[0], p[1], p[2]]).collect();
    image::save_buffer(path, &rgb, w, h, image::ColorType::Rgb8).unwrap();
}

/// `game shot set=<name> eye= at= fov= torch= level=<light>:<v> show=<object>:<mask> frames= ev= out=`
pub fn shot(a: &[String]) {
    let a = Args(a);
    let (w, h) = (a.num("w", 960.0) as u32, a.num("h", 540.0) as u32);
    let (mut r, atlas) = headless(quality(&a));
    let mut gs = load(&mut r, a.get("set").unwrap_or("test"), &mut TexStore::default());
    let cam = Camera::look(a.v3("eye", vec3(0.0, 1.62, -0.6)), a.v3("at", vec3(0.0, 1.3, -6.0)), a.num("fov", 62.0));
    let torch = Torch { pos: cam.pos + cam.rot * vec3(0.16, -0.22, -0.1), dir: (cam.rot * vec3(-0.02, 0.0, -1.0)).normalize(), level: a.num("torch", 1.0) };
    let pairs = |k: &str| -> Vec<(String, f32)> { a.0.iter().filter_map(|s| s.strip_prefix(k)).filter_map(|s| s.split_once(':')).map(|(n, v)| (n.into(), v.parse().unwrap())).collect() };
    let shows = pairs("show=").into_iter().map(|(n, v)| (n, v as u8)).collect();
    let frame = Frame { cam, torch, moves: vec![], shows, levels: pairs("level="), ripple: if a.num("ripple", 0.0) > 0.0 { vec![(a.v3("drop", Vec3::ZERO), a.num("ripple", 0.0), 1.0)] } else { vec![] }, time: a.num("t", 0.0), fog_mul: a.num("fog", 1.0) };
    let mut f = FrameIn::new(frame);
    f.mirror_levels = pairs("mirror=");
    if a.get("mon").is_some() {
        f.monitor = Some(Camera::look(a.v3("mon", Vec3::ZERO), a.v3("monat", Vec3::NEG_Z), 60.0));
    }
    f.exposure = match a.get("ev") {
        Some(_) => (a.num("ev", 1.0), a.num("ev", 1.0)),
        None => (0.3, 4.0),
    };
    f.grain = a.num("grain", 0.0);
    f.raw = a.num("raw", 0.0) > 0.0;
    let t = r.gpu.tex("out", w, h, 1, 1, OUT, TextureUsages::RENDER_ATTACHMENT | TextureUsages::COPY_SRC);
    let v = t.create_view(&Default::default());
    let mut ui = Ui::new(atlas);
    ui.begin(w as f32, h as f32);
    let t0 = Instant::now();
    let n = a.num("frames", 16.0) as u32;
    for i in 0..n {
        f.cut = i == 0;
        f.frame.time += 1.0 / 60.0;
        r.draw(Some(&mut gs), &f, &v, (w, h), &ui);
        r.gpu.dev.poll(PollType::wait_indefinitely()).unwrap();
    }
    let dt = t0.elapsed() / n;
    let px = read(&r.gpu, &t);
    save(a.get("out").unwrap_or("out/shot.png"), w, h, &px);
    crate::log(&format!("{dt:.2?} per frame, {} draws, {} triangles, {} GPU errors", r.stats.get().0, r.stats.get().1, ERRORS.load(std::sync::atomic::Ordering::Relaxed)));
}
