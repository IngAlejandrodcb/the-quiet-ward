//! Command-line helpers: single frames off screen, and a robot that plays the game.
use crate::game::*;
use crate::gpu::*;
use crate::load::*;
use crate::player::*;
use crate::render::*;
use crate::story::*;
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
        let mut m = f.frame.clone();
        m.cam = Camera::look(a.v3("mon", Vec3::ZERO), a.v3("monat", Vec3::NEG_Z), 60.0);
        m.shows.extend(pairs("tape=").into_iter().map(|(n, v)| (n, v as u8)));
        f.monitor = Some(Box::new(m));
    }
    f.exposure = match a.get("ev") {
        Some(_) => (a.num("ev", 1.0), a.num("ev", 1.0), 0.11),
        None => (0.3, 4.0, 0.11),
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

/// `game bot [w=160 h=90] [every=6] [stills=<dir>] [late=<seconds>] [limit=<seconds>] [wander=<seconds>]`: play the whole chain by script,
/// first running about at random for a while in each room to see whether the walls hold.
/// Exits with an error if a phase never happens, the bot gets stuck, or the GPU complains.
pub fn bot(a: &[String]) {
    let a = Args(a);
    let (w, h) = (a.num("w", 160.0) as u32, a.num("h", 90.0) as u32);
    let q = Quality { dust: 60, ..quality(&Args(&["quality=low".into()])) };
    let (r, atlas) = headless(q);
    let t = r.gpu.tex("out", w, h, 1, 1, OUT, TextureUsages::RENDER_ATTACHMENT | TextureUsages::COPY_SRC);
    let v = t.create_view(&Default::default());
    let mut g = Game::new(r, atlas, 700);
    g.adapt = false;
    let first = a.get("start").and_then(|n| CHAIN.iter().position(|c| c.0 == n)).unwrap_or(0);
    let last = a.get("end").and_then(|n| CHAIN.iter().position(|c| c.0 == n)).unwrap_or(CHAIN.len() - 1);
    let dodge = a.get("caught").is_none();
    let dt = 1.0 / 30.0;
    let mut bot = Bot::default();
    let mut bad = vec![];
    let (mut n, mut clock) = (0u32, 0.0);
    let every = a.num("every", 8.0) as u32;
    let wander = a.num("wander", 0.0);
    let mut dice = world::noise::Rng::new(a.num("seed", 1.0) as u32);
    let mut way = Vec2::ZERO;
    let mut out = vec![(0u32, Vec3::MAX, Vec3::MIN); CHAIN.len()];
    g.start(first);
    let t0 = Instant::now();
    while g.mode == Mode::Play {
        if g.stage.is_none() {
            // loading; wait for the thread
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        let at = g.stage.as_ref().map_or(99, |s| s.at);
        if at != 99 && at > last {
            break;
        }
        let mut i = bot.think(&g, dt, dodge);
        if let Some(s) = g.stage.as_ref().filter(|s| s.t < wander) {
            if n % 40 == 0 {
                way = Vec2::from_angle(dice.range(0.0, std::f32::consts::TAU));
            }
            // the same way whichever way we look
            let f = g.player.view().0.rot.inverse() * vec3(way.x, 0.0, way.y);
            (i.walk, i.run) = (vec2(f.x, -f.z).normalize_or_zero(), true);
            let c = &g.scenes[CHAIN[s.at].1].cpu;
            let p = g.player.pos;
            let o = &mut out[s.at];
            (o.1, o.2) = (o.1.min(p), o.2.max(p));
            if c.name != "twist" && CHAIN[s.at].0 != "clean" && c.geo.bvh.hit(p + Vec3::Y * 0.9, Vec3::NEG_Y, 4.0).is_none() {
                if o.0 % 10 == 0 {
                    crate::log(&format!("{}: nothing below {p:.2?}", CHAIN[s.at].0));
                }
                o.0 += 1;
            }
        }
        // thinking is cheap, drawing is not: draw some frames for real
        g.blind = n % every != 0;
        g.frame(i, dt, (w, h), &v);
        if !g.blind {
            g.r.gpu.dev.poll(PollType::wait_indefinitely()).unwrap();
            if let (Some(d), Some(s)) = (a.get("stills"), &g.stage) {
                if s.pt > a.num("late", 0.5) && bot.stilled != (s.at, s.seen.len()) {
                    bot.stilled = (s.at, s.seen.len());
                    save(&format!("{d}/{}_{}_{}.png", s.at, CHAIN[s.at].0, s.phase), w, h, &read(&g.r.gpu, &t));
                }
            }
        }
        n += 1;
        if let Some(s) = &g.stage {
            clock += dt;
            if s.t > a.num("limit", 150.0) {
                bad.push(format!("stuck in {}/{} at {:.1?}, goal {:.1?}, exit {:.1?}", CHAIN[s.at].0, s.phase, g.player.pos, s.out.goal, s.exit));
                let k = s.at + 1;
                g.trail.push((s.at, s.seen.clone()));
                if k >= CHAIN.len() {
                    break;
                }
                g.start(k);
            }
        }
    }
    for (at, o) in out.iter().enumerate().filter(|o| o.1.2.x > f32::MIN) {
        crate::log(&format!("{:9} wandered {:.2?} to {:.2?}, {} frames over nothing", CHAIN[at].0, o.1, o.2, o.0));
        if o.0 > 0 {
            bad.push(format!("no floor in {}", CHAIN[at].0));
        }
    }
    for (at, seen) in &g.trail {
        let missed: Vec<_> = PHASES[*at].iter().filter(|p| !seen.contains(p)).collect();
        crate::log(&format!("{:9} {}", CHAIN[*at].0, seen.join(" > ")));
        if !missed.is_empty() {
            bad.push(format!("{} never reached {missed:?}", CHAIN[*at].0));
        }
    }
    if g.mode != Mode::End && last == CHAIN.len() - 1 {
        bad.push("no ending".into());
    }
    let e = ERRORS.load(std::sync::atomic::Ordering::Relaxed);
    crate::log(&format!("{n} frames, {:.0} s of play in {:.0?}; cards {:?}, caught {}, {e} GPU errors", clock, t0.elapsed(), g.cards, g.caught));
    if e > 0 || !bad.is_empty() {
        bad.iter().for_each(|b| crate::log(&format!("FAIL {b}")));
        std::process::exit(1);
    }
    crate::log("bot: all well");
}

/// Walks where the director points, picks up the card, looks at what it should look at.
#[derive(Default)]
struct Bot {
    path: Vec<Vec3>,
    to: Vec3,
    at: usize,
    stilled: (usize, usize),
    still: f32,
    last: Vec3,
}
impl Bot {
    fn think(&mut self, g: &Game, dt: f32, run: bool) -> Input {
        let mut i = Input::default();
        let Some(st) = &g.stage else { return i };
        let s = &g.scenes[CHAIN[st.at].1].cpu;
        let p = &g.player;
        let twist = s.name == "twist";
        // the card first, once the room has had its say
        let card = st.card.map(|c| c.1).filter(|_| CHAIN[st.at].0 != "chase" && (st.phase == "open" || twist));
        let goal = card.unwrap_or(st.out.goal);
        let moved = p.pos.distance(self.last);
        self.last = p.pos;
        self.still = if moved < 0.2 * dt && goal.distance(p.pos) > 1.0 { self.still + dt } else { 0.0 };
        if self.at != st.at + 1 || self.to.distance(goal) > 0.6 || self.still > 1.5 {
            (self.at, self.to, self.still) = (st.at + 1, goal, 0.0);
            self.path = if twist { vec![goal] } else { Reach::new(&Phys::new(s, &st.out.gates), p.pos).path(goal) };
        }
        while self.path.len() > 1 && self.path[0].distance(p.pos) < 0.45 {
            self.path.remove(0);
        }
        let next = *self.path.first().unwrap_or(&goal);
        let d = next - p.pos;
        let d = d - p.up * d.dot(p.up);
        let near_card = card.filter(|c| c.distance(p.eye()) < 2.1);
        // turn towards what matters
        let ahead = p.eye() + d.normalize_or(p.ahead()) * 3.0 - p.up * 0.35;
        let look = near_card.or(st.out.gaze).unwrap_or(ahead);
        let v = p.view().0.rot.inverse() * (look - p.eye());
        let (yaw, pitch) = (v.x.atan2(-v.z), v.y.atan2(vec2(v.x, v.z).length()));
        let k = (dt * 5.0).min(1.0);
        i.look = vec2(yaw, pitch) * k;
        if near_card.is_some_and(|c| p.fwd().angle_between(c - p.eye()) < 0.25) {
            i.act = true;
        } else if d.length() > 0.15 && goal.distance(p.pos) > 0.3 {
            let l = p.view().0.rot.inverse() * d.normalize();
            i.walk = vec2(l.x, -l.z).normalize_or_zero();
            i.run = run && CHAIN[st.at].0 == "chase";
        }
        i.act |= st.t > 0.0 && g.is_reading();
        i
    }
}
