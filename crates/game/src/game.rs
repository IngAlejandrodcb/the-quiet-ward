//! The game around the directors: title, loading, menus, play, cinema mode, end cards.
use crate::load::Loader;
use crate::player::*;
use crate::render::*;
use crate::sound::Sound;
use crate::story::*;
use crate::ui::*;
use std::collections::HashMap;
use wgpu::TextureView;
use world::film::{self, Sfx};
use world::noise::smoothstep;
use world::*;

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Mode {
    Boot,
    Title,
    Play,
    Pause,
    /// Settings, and where to go back to.
    Settings(bool),
    Film,
    End,
}

#[derive(Clone, Copy)]
pub struct Settings {
    pub quality: usize,
    pub sens: f32,
    pub invert: bool,
    pub bright: f32,
    pub volume: f32,
    /// Fewer flashes and flickers.
    pub calm: bool,
    pub captions: bool,
}
impl Default for Settings {
    fn default() -> Self {
        Settings { quality: 2, sens: 1.0, invert: false, bright: 1.0, volume: 0.8, calm: false, captions: true }
    }
}

/// How the render scale follows the frame rate.
struct Pace {
    /// Seconds and pictures in the present window.
    sum: f32,
    n: f32,
    /// Mean and scale when the present run of reductions began, and how many there were.
    first: Option<(f32, f32)>,
    steps: u32,
    /// Fewer pixels did not help: something else sets the rate.
    off: bool,
    /// Do not climb back above this part of the full scale.
    best: f32,
    good: u32,
    size: (f32, f32),
}
impl Default for Pace {
    fn default() -> Self {
        Pace { sum: 0.0, n: 0.0, first: None, steps: 0, off: false, best: 1.0, good: 0, size: (0.0, 0.0) }
    }
}

pub struct Game {
    pub r: Renderer,
    pub mode: Mode,
    pub set: Settings,
    pub loader: Loader,
    pub scenes: HashMap<String, GpuScene>,
    pub ui: Ui,
    pub snd: Sound,
    pub stage: Option<Stage>,
    pub player: Player,
    pub cards: [bool; 6],
    pub caught: bool,
    /// Finger controls are in use.
    pub touch: bool,
    pub quit: bool,
    /// Follow the frame rate with the render scale.
    pub adapt: bool,
    /// Think without drawing (the bot).
    pub blind: bool,
    /// Mouse-look is on although the pointer could not be locked.
    pub loose: bool,
    menu: usize,
    t: f32,
    time: f32,
    /// Leaving the present location: progress and reason.
    leave: Option<(f32, End)>,
    /// Location being waited for.
    waiting: Option<usize>,
    reading: Option<(usize, f32)>,
    subs: Vec<(&'static str, f32)>,
    help: f32,
    cut: bool,
    film_t: f32,
    film_cut: (u32, &'static str),
    film_loops: Vec<(Sfx, f32, f32)>,
    pace: Pace,
    /// Pictures a second the screen can show.
    pub refresh: f32,
    /// The browser waits for a click before it hands over the mouse.
    pub unlocked: bool,
    pub trail: Vec<(usize, Vec<&'static str>)>,
}

const DIM: Color = [0.86, 0.85, 0.80, 0.55];
fn fade(c: Color, k: f32) -> Color {
    [c[0], c[1], c[2], c[3] * k.clamp(0.0, 1.0)]
}

impl Game {
    pub fn new(r: Renderer, atlas: std::rc::Rc<Atlas>, probes: usize) -> Game {
        let mut loader = Loader::new(probes);
        loader.want(CHAIN[0].1);
        Game {
            r,
            mode: Mode::Boot,
            set: Settings::default(),
            loader,
            scenes: HashMap::new(),
            ui: Ui::new(atlas),
            snd: Sound::new(),
            stage: None,
            player: Player::new(Vec3::ZERO, 0.0),
            cards: [false; 6],
            caught: false,
            touch: false,
            quit: false,
            adapt: true,
            blind: false,
            loose: false,
            menu: 0,
            t: 0.0,
            time: 0.0,
            leave: None,
            waiting: None,
            reading: None,
            subs: vec![],
            help: 0.0,
            cut: true,
            film_t: 0.0,
            film_cut: (u32::MAX, ""),
            film_loops: vec![],
            pace: Pace::default(),
            refresh: 60.0,
            unlocked: false,
            trail: vec![],
        }
    }
    pub fn is_reading(&self) -> bool {
        self.reading.is_some()
    }
    /// Should the mouse steer the view?
    pub fn steering(&self) -> bool {
        self.mode == Mode::Play && self.waiting.is_none()
    }
    fn to(&mut self, m: Mode) {
        self.mode = m;
        self.menu = 0;
        self.t = 0.0;
    }
    pub fn pause(&mut self) {
        if self.mode == Mode::Play {
            self.to(Mode::Pause);
        }
    }
    /// Start at a location of the chain.
    pub fn start(&mut self, at: usize) {
        self.cards = [false; 6];
        self.caught = false;
        self.trail.clear();
        self.stage = None;
        self.subs.clear();
        self.help = 9.0;
        self.snd.hush(&[], 0.5);
        self.waiting = Some(at);
        self.to(Mode::Play);
    }
    fn enter(&mut self, at: usize) {
        let name = CHAIN[at].1;
        let s = &self.scenes[name];
        let st = Stage::new(at, &s.cpu, self.set.calm);
        self.player = Player::new(st.spawn.0, st.spawn.1);
        self.stage = Some(st);
        self.cut = true;
        self.waiting = None;
        self.leave = None;
        self.reading = None;
        self.snd.hush(&[], 1.0);
        // the next room, and forget the ones behind
        if let Some(n) = CHAIN.get(at + 1) {
            self.want(n.1);
            self.snd.prepare(&sounds(at + 1));
        }
        let keep: Vec<&str> = CHAIN[at..(at + 2).min(CHAIN.len())].iter().map(|c| c.1).collect();
        self.scenes.retain(|k, _| keep.contains(&k.as_str()));
    }
    fn want(&mut self, n: &str) {
        if !n.is_empty() && !self.scenes.contains_key(n) {
            self.loader.want(n);
        }
    }
    fn absorb(&mut self, ms: f32) {
        self.loader.poll(ms);
        for (t, s) in std::mem::take(&mut self.loader.fresh) {
            self.r.upload_tex(t, &s);
        }
        let done: Vec<_> = self.loader.done.drain().collect();
        for (n, s) in done {
            let g = self.r.scene(s);
            self.scenes.insert(n, g);
        }
    }

    /// One frame: think, then draw into `out`.
    pub fn frame(&mut self, mut i: Input, dt: f32, size: (u32, u32), out: &TextureView) {
        let real = dt;
        let dt = dt.clamp(0.001, 0.1);
        self.time += dt;
        self.t += dt;
        self.ui.begin(size.0 as f32, size.1 as f32);
        let idle = match self.mode {
            Mode::Play => self.waiting.is_some(),
            _ => true,
        };
        // the browser has one thread: it builds rooms between rooms, and only fetches while someone is walking
        self.absorb(if idle { 40.0 } else if cfg!(target_arch = "wasm32") { 0.0 } else { 4.0 });
        if cfg!(target_arch = "wasm32") && idle && self.loader.busy() {
            // building rooms, not drawing, takes the time
            (self.pace.sum, self.pace.n) = (0.0, 0.0);
        } else {
            self.adapt_scale(real);
        }
        i.look *= self.set.sens;
        if self.set.invert {
            i.look.y = -i.look.y;
        }
        let shot = match self.mode {
            Mode::Boot => {
                self.boot();
                None
            }
            Mode::Title => Some(self.title(&i)),
            Mode::Play => self.play(&i, dt),
            Mode::Pause => self.paused(&i),
            Mode::Settings(from_play) => self.settings(&i, from_play),
            Mode::Film => self.film(&i, dt),
            Mode::End => {
                self.ending(&i);
                None
            }
        };
        let (ear, right) = match &shot {
            Some((_, f)) => (f.frame.cam.pos, f.frame.cam.rot * Vec3::X),
            None => (Vec3::ZERO, Vec3::X),
        };
        let quiet = if matches!(self.mode, Mode::Pause | Mode::Settings(true)) { 0.25 } else { 1.0 };
        self.snd.update(dt, ear, right, self.set.volume * self.set.volume * quiet);
        self.captions(dt);
        if self.blind {
            return;
        }
        match shot {
            Some((name, mut f)) => {
                f.dt = dt;
                f.brightness = self.set.bright;
                f.cut |= std::mem::take(&mut self.cut);
                let gs = self.scenes.get_mut(&name);
                self.r.draw(gs, &f, out, size, &self.ui);
            }
            None => {
                let f = FrameIn::new(blank());
                self.r.draw(None, &f, out, size, &self.ui);
            }
        }
    }
    /// Give up resolution before giving up smoothness.
    fn adapt_scale(&mut self, dt: f32) {
        if !self.adapt || self.mode == Mode::Boot || self.waiting.is_some() {
            return;
        }
        let (p, full) = (&mut self.pace, self.r.q.scale);
        if p.size != (self.ui.w, self.ui.h) {
            *p = Pace { size: (self.ui.w, self.ui.h), ..Pace::default() };
        }
        let dt = dt.clamp(0.001, 1.0);
        // one long picture is a hitch, not a rate
        if p.off || p.n > 8.0 && dt > 4.0 * p.sum / p.n {
            return;
        }
        (p.sum, p.n) = (p.sum + dt, p.n + 1.0);
        if p.sum < 2.0 {
            return;
        }
        let mean = p.sum / p.n;
        (p.sum, p.n) = (0.0, 0.0);
        if mean > (1.15 / self.refresh.clamp(20.0, 60.0)).max(1.0 / 50.0) {
            p.good = 0;
            let first = *p.first.get_or_insert((mean, self.r.scale));
            if (p.steps >= 3 || self.r.scale <= 0.4) && mean > first.0 * 0.93 {
                self.r.scale = first.1;
                p.off = true;
            } else if self.r.scale > 0.4 {
                p.steps += 1;
                p.best = (self.r.scale / full - 0.01).max(0.3);
                self.r.scale = (self.r.scale * (1.0 / 58.0 / mean).sqrt().clamp(0.75, 0.93)).max(0.4);
            }
        } else {
            (p.first, p.steps) = (None, 0);
            p.good = if mean < 1.0 / 57.0 { p.good + 1 } else { 0 };
            if p.good >= 6 && self.r.scale * 1.08 < full * p.best {
                self.r.scale *= 1.08;
                p.good = 0;
            }
        }
    }

    // ---- drawing helpers
    /// Interface unit: 1 at 1080 lines, never too small for a phone nor too wide for one held upright.
    fn unit(&self) -> f32 {
        (self.ui.h / 1080.0).max(self.ui.w / 2400.0).min(self.ui.w / 1200.0).max(0.4)
    }
    /// A column of choices; returns the one picked.
    fn choose(&mut self, items: &[String], x: f32, y: f32, align: f32, i: &Input) -> Option<usize> {
        let u = self.unit();
        let (size, gap) = (42.0 * u, 66.0 * u);
        let n = items.len();
        self.menu = (self.menu as i32 + i.down).rem_euclid(n as i32) as usize;
        let mut hit = i.ok.then_some(self.menu);
        for (k, s) in items.iter().enumerate() {
            let w = self.ui.width(s, size);
            let (x0, y0) = (x - w * align, y + gap * k as f32);
            if let Some((p, down)) = i.pointer {
                if p.x > x0 - 40.0 * u && p.x < x0 + w + 40.0 * u && p.y > y0 - gap * 0.68 && p.y < y0 + gap * 0.32 {
                    self.menu = k;
                    if down {
                        hit = Some(k);
                    }
                }
            }
            let on = self.menu == k;
            self.ui.shadowed(s, x, y0, size, align, if on { INK } else { DIM });
            if on {
                self.ui.rect(x0, y0 + 13.0 * u, w, 1.5 * u, fade(INK, 0.6));
            }
        }
        hit
    }
    fn progress(&mut self, k: f32) {
        let (w, h, u) = (self.ui.w, self.ui.h, self.unit());
        let st = self.loader.status.clone();
        let (what, p) = st.map_or(("", 0.0), |s| (s.1, s.2));
        self.ui.text(what, 64.0 * u, h - 74.0 * u, 26.0 * u, 0.0, fade(DIM, k));
        self.ui.rect(64.0 * u, h - 52.0 * u, w - 128.0 * u, 2.0 * u, fade(DIM, 0.3 * k));
        self.ui.rect(64.0 * u, h - 52.0 * u, (w - 128.0 * u) * p, 2.0 * u, fade(INK, k));
    }
    fn captions(&mut self, dt: f32) {
        let new = std::mem::take(&mut self.snd.said);
        if !self.set.captions || !matches!(self.mode, Mode::Play | Mode::Film) {
            self.subs.clear();
            return;
        }
        for s in new {
            self.subs.retain(|q| q.0 != s);
            self.subs.push((s, 2.6));
        }
        self.subs.iter_mut().for_each(|s| s.1 -= dt);
        self.subs.retain(|s| s.1 > 0.0);
        let (w, h, u) = (self.ui.w, self.ui.h, self.unit());
        for (k, (s, t)) in self.subs.clone().iter().rev().take(3).enumerate() {
            self.ui.shadowed(&format!("[{s}]"), w * 0.5, h - (92.0 + 40.0 * k as f32) * u, 30.0 * u, 0.5, fade(INK, t * 2.0));
        }
    }

    // ---- screens
    fn boot(&mut self) {
        let (w, h, u) = (self.ui.w, self.ui.h, self.unit());
        self.ui.text_tracked("THE QUIET WARD", w * 0.5, h * 0.48, 64.0 * u, 0.5, 14.0 * u, fade(INK, self.t * 0.6));
        self.progress(1.0);
        if self.scenes.contains_key(CHAIN[0].1) && self.t > 0.5 {
            self.to(Mode::Title);
            self.cut = true;
        }
    }
    fn title(&mut self, i: &Input) -> (String, FrameIn) {
        let (w, h, u) = (self.ui.w, self.ui.h, self.unit());
        self.want(CHAIN[0].1);
        if !self.scenes.contains_key(CHAIN[0].1) {
            self.progress(1.0);
        } else {
            self.want(CHAIN[1].1);
        }
        let k = smoothstep(0.3, 2.5, self.t);
        self.ui.text_tracked("THE QUIET WARD", w * 0.08, h * 0.30, 92.0 * u, 0.0, 16.0 * u, fade(INK, k));
        self.ui.text("Greyhollow Psychiatric Hospital, closed 1974", w * 0.08 + 4.0 * u, h * 0.30 + 52.0 * u, 32.0 * u, 0.0, fade(DIM, k));
        let mut items: Vec<String> = ["Walk in", "Watch the film", "Settings"].map(String::from).into();
        if cfg!(not(target_arch = "wasm32")) {
            items.push("Leave".into());
        }
        if self.t > 0.6 {
            match self.choose(&items, w * 0.08, h * 0.60, 0.0, i) {
                Some(0) => self.start(0),
                Some(1) => {
                    (self.film_t, self.film_cut) = (0.0, (u32::MAX, ""));
                    self.film_loops.clear();
                    self.snd.hush(&[], 0.5);
                    self.film_sets().into_iter().for_each(|n| self.want(n));
                    self.to(Mode::Film);
                }
                Some(2) => self.to(Mode::Settings(false)),
                Some(_) => self.quit = true,
                None => (),
            }
        }
        self.ui.text("Headphones. A dark room. Contains darkness and sudden sounds.", w * 0.08, h - 56.0 * u, 25.0 * u, 0.0, fade(DIM, k * 0.8));
        self.snd.keep(Sfx::RainOutside, 0.6, None, 2.0);
        self.snd.keep(Sfx::Wind, 0.4, None, 2.0);
        self.snd.prepare(&sounds(0));
        // the building, waiting
        let name = CHAIN[0].1.to_string();
        let mut f = FrameIn::new(blank());
        if let Some(s) = self.scenes.get(&name) {
            let sp = s.cpu.set.find_mark("title").or(s.cpu.set.find_mark("spawn")).unwrap_or((vec3((s.cpu.geo.lo.x + s.cpu.geo.hi.x) * 0.5, 0.0, s.cpu.geo.hi.z - 0.7), 0.0));
            let mut p = Player::new(sp.0, sp.1 + (self.time * 0.05).sin() * 0.06 + 0.12);
            p.pitch = 0.05;
            p.torch_on = false;
            f.frame.cam = p.view().0;
            f.frame.cam.pos.y += 0.02 * (self.time * 0.4).sin();
        }
        f.frame.time = self.time;
        f.look[1] = 0.75 * smoothstep(0.0, 2.0, self.t);
        (name, f)
    }
    fn settings(&mut self, i: &Input, from_play: bool) -> Option<(String, FrameIn)> {
        let (w, h, u) = (self.ui.w, self.ui.h, self.unit());
        let shot = if from_play { self.still() } else { None };
        self.ui.rect(0.0, 0.0, w, h, [0.0, 0.0, 0.0, 0.6]);
        self.ui.text("Settings", w * 0.5, h * 0.17, 60.0 * u, 0.5, INK);
        let s = &self.set;
        let yn = |b: bool| if b { "on" } else { "off" };
        let items = [
            format!("Quality   \u{2190} {} \u{2192}", QUALITY[s.quality].name),
            format!("Look speed   \u{2190} {:.1} \u{2192}", s.sens),
            format!("Invert look   {}", yn(s.invert)),
            format!("Brightness   \u{2190} {:.2} \u{2192}", s.bright),
            format!("Volume   \u{2190} {:.0}% \u{2192}", s.volume * 100.0),
            format!("Reduced flashing   {}", yn(s.calm)),
            format!("Captions   {}", yn(s.captions)),
            "Back".to_string(),
        ];
        let hit = self.choose(&items, w * 0.5, h * 0.30, 0.5, i);
        // clicking the left half of a line turns it down
        let side = match (i.side, hit) {
            (0, Some(_)) => if i.pointer.is_some_and(|p| p.1 && p.0.x < w * 0.5) { -1 } else { 1 },
            (s, _) => s,
        };
        if side != 0 {
            let s = &mut self.set;
            let k = side as f32;
            match self.menu {
                0 => {
                    s.quality = (s.quality as i32 + side).rem_euclid(QUALITY.len() as i32) as usize;
                    self.r.set_quality(QUALITY[s.quality]);
                    self.pace = Pace::default();
                }
                1 => s.sens = (s.sens + 0.1 * k).clamp(0.2, 3.0),
                2 => s.invert = !s.invert,
                3 => s.bright = (s.bright + 0.05 * k).clamp(0.6, 1.8),
                4 => s.volume = (s.volume + 0.1 * k).clamp(0.0, 1.0),
                5 => s.calm = !s.calm,
                6 => s.captions = !s.captions,
                _ => (),
            }
        }
        if i.back || hit == Some(7) {
            self.to(if from_play { Mode::Pause } else { Mode::Title });
        }
        if let Some(st) = &mut self.stage {
            st.calm = self.set.calm;
        }
        shot
    }
    /// The paused picture.
    fn still(&self) -> Option<(String, FrameIn)> {
        let st = self.stage.as_ref()?;
        Some((CHAIN[st.at].1.to_string(), self.compose()))
    }
    fn paused(&mut self, i: &Input) -> Option<(String, FrameIn)> {
        let (w, h, u) = (self.ui.w, self.ui.h, self.unit());
        let shot = self.still();
        self.ui.rect(0.0, 0.0, w, h, [0.0, 0.0, 0.0, 0.55]);
        self.ui.text("Paused", w * 0.5, h * 0.28, 64.0 * u, 0.5, INK);
        let n = self.cards.iter().filter(|c| **c).count();
        self.ui.text(&format!("Index cards {n} of 6"), w * 0.5, h * 0.28 + 48.0 * u, 28.0 * u, 0.5, DIM);
        let items = ["Go on", "Start this room again", "Settings", "Give up"].map(String::from);
        match self.choose(&items, w * 0.5, h * 0.48, 0.5, i) {
            Some(0) => self.to(Mode::Play),
            Some(1) => {
                self.waiting = self.stage.as_ref().map(|s| s.at).or(self.waiting);
                self.stage = None;
                self.to(Mode::Play);
            }
            Some(2) => self.to(Mode::Settings(true)),
            Some(3) => {
                self.stage = None;
                self.waiting = None;
                self.snd.hush(&[], 0.5);
                self.want(CHAIN[0].1);
                self.to(Mode::Title);
            }
            _ if i.back => self.to(Mode::Play),
            _ => (),
        }
        shot
    }

    fn play(&mut self, i: &Input, dt: f32) -> Option<(String, FrameIn)> {
        if let Some(at) = self.waiting {
            self.want(CHAIN[at].1);
            self.snd.prepare(&sounds(at));
            if i.back {
                self.pause();
                return None;
            }
            // the browser fetches them, which may take longer than the room
            let quiet = cfg!(not(target_arch = "wasm32")) || self.snd.pending() == 0;
            if quiet && self.scenes.contains_key(CHAIN[at].1) {
                self.enter(at);
            } else {
                if self.t > 0.6 {
                    self.progress(1.0);
                }
                return None;
            }
        }
        // Esc puts a card back before it stops the game
        if i.back && self.reading.take().is_none() {
            self.pause();
            return self.still();
        }
        let mut st = self.stage.take()?;
        let at = st.at;
        let cpu = &self.scenes[CHAIN[at].1].cpu;
        // reading a card stops the walk, not the room
        let mut inp = *i;
        if let Some((_, t)) = &mut self.reading {
            *t += dt;
            inp.walk = Vec2::ZERO;
            if *t > 0.5 && (i.act || i.ok || i.pointer.is_some_and(|p| p.1)) || *t > 12.0 {
                self.reading = None;
                inp.act = false;
            }
        }
        if self.leave.is_some() {
            inp.walk *= 0.3;
        }
        {
            let gates = std::mem::take(&mut st.out.gates);
            let ph = Phys::new(cpu, &gates);
            if self.player.pace > 0.0 {
                self.player.update(&inp, dt, &ph);
            } else {
                self.player.update(&Input { walk: Vec2::ZERO, ..inp }, dt, &ph);
            }
            st.out.gates = gates;
        }
        if inp.torch && st.out.torch > 0.1 {
            self.player.torch_on = !self.player.torch_on;
            self.snd.play(Sfx::TorchClick, 0.6);
        }
        if let Some((g, run)) = self.player.step {
            let s = match (g, run) {
                (Ground::Grass, _) => Sfx::StepGrass,
                (Ground::Wet, _) => Sfx::StepWet,
                (_, true) => Sfx::StepRun,
                _ => Sfx::StepTile,
            };
            self.snd.play(s, if run { 0.7 } else { 0.4 });
        }
        st.update(&mut Cx { s: cpu, p: &mut self.player, snd: &mut self.snd, dt });
        if let Some(d) = st.gurney_view() {
            // the head can turn a little on the pillow
            let (y, p) = (self.player.yaw, self.player.pitch);
            self.player.face(d);
            let _ = (y, p);
        }
        self.player.fov += (st.out.fov - self.player.fov) * (1.0 - (-dt * 3.0).exp());
        if self.player.effort > 0.35 && CHAIN[at].0 != "chase" {
            self.snd.keep(Sfx::BreathRun, (self.player.effort - 0.3) * 0.8, None, 0.8);
        }

        // ---- index card in reach?
        let mut aim = false;
        if let Some((c, p)) = st.card {
            let to = p - self.player.eye();
            if to.length() < 2.3 && self.player.fwd().angle_between(to) < 0.28 {
                aim = true;
                if inp.act {
                    self.cards[c] = true;
                    self.reading = Some((c, 0.0));
                    st.card = None;
                    self.snd.play(Sfx::PaperFlutter, 0.8);
                }
            }
        }
        self.hud(&st, aim, dt);

        // ---- leaving
        if let (Some(e), None) = (st.ended, self.leave) {
            self.leave = Some((0.0, e));
            self.trail.push((at, st.seen.clone()));
        }
        if let Some((t, e)) = &mut self.leave {
            *t += dt;
            let (t, e) = (*t, *e);
            let long = if CHAIN[at].0 == "chase" { 1.0 } else { 0.8 };
            if t > long {
                self.caught |= e == End::Caught;
                self.leave = None;
                if at + 1 < CHAIN.len() {
                    self.waiting = Some(at + 1);
                    self.t = 0.0;
                } else {
                    self.snd.hush(&[], 1.0);
                    self.to(Mode::End);
                    return None;
                }
            }
        }
        self.stage = Some(st);
        self.still()
    }
    /// Turn the state of play into a frame for the renderer.
    fn compose(&self) -> FrameIn {
        let st = self.stage.as_ref().unwrap();
        let o = &st.out;
        let (cam, mut torch) = self.player.view();
        torch.level *= o.torch;
        let frame = Frame {
            cam,
            torch,
            moves: o.moves.iter().map(|m| (m.0.clone(), *m.1)).collect(),
            shows: o.shows.iter().map(|m| (m.0.clone(), *m.1)).collect(),
            levels: o.levels.iter().map(|m| (m.0.clone(), *m.1)).collect(),
            ripple: o.ripple.clone(),
            time: st.t,
            fog_mul: 1.0,
        };
        let mut f = FrameIn::new(frame);
        f.monitor = o.monitor.map(|cam| {
            let mut m = f.frame.clone();
            m.cam = cam;
            for (n, x, v) in &o.tape {
                m.moves.push((n.clone(), *x));
                m.shows.push((n.clone(), *v));
            }
            Box::new(m)
        });
        f.crt = o.crt;
        f.mirror_levels = o.mirror.iter().map(|m| (m.0.clone(), *m.1)).collect();
        let (mut fade, mut white) = (o.fade, o.white);
        if let Some((t, e)) = self.leave {
            // through the doors into white; everything else goes to black
            if CHAIN[st.at].0 == "chase" && e == End::Next {
                white = white.max(smoothstep(0.0, 0.7, t));
            } else {
                fade *= 1.0 - smoothstep(0.0, 0.7, t);
            }
        }
        if self.waiting.is_some() {
            fade = 0.0;
        }
        f.look = [1.0, fade, white, o.glitch];
        // the eye adapts, but not enough to make the dark safe
        f.exposure = eye_limits(CHAIN[st.at].1);
        f.exposure.1 *= 0.7;
        f
    }
    fn hud(&mut self, st: &Stage, aim: bool, dt: f32) {
        let (w, h, u) = (self.ui.w, self.ui.h, self.unit());
        if let Some((c, t)) = self.reading {
            self.card(c, t);
            return;
        }
        if aim {
            self.ui.disc(w * 0.5, h * 0.5, 3.5 * u, fade(INK, 0.8));
            let s = if self.touch { "Take the card" } else { "E   Take the card" };
            self.ui.shadowed(s, w * 0.5, h * 0.57, 34.0 * u, 0.5, INK);
        } else if !st.out.hint.is_empty() {
            self.ui.shadowed(st.out.hint, w * 0.5, h * 0.62, 36.0 * u, 0.5, INK);
        } else if self.unlocked && !self.loose {
            self.ui.shadowed("Click to look around", w * 0.5, h * 0.62, 36.0 * u, 0.5, INK);
        }
        if self.help > 0.0 {
            self.help -= dt;
            let k = (self.help.min(1.0)) * ((9.0 - self.help) * 0.8).clamp(0.0, 1.0);
            let s = if self.touch { "Left thumb walks, far out runs.  Right thumb looks." } else { "WASD walk    Mouse look    Shift run    F torch    E take    Esc pause" };
            self.ui.shadowed(s, w * 0.5, h * 0.88, 28.0 * u, 0.5, fade(INK, k));
        }
        if self.touch {
            for (k, s) in ["torch", "take", "\u{2022}\u{2022}"].iter().enumerate() {
                let c = touch_button(k, w, h);
                self.ui.ring(c.x, c.y, c.z, fade(INK, 0.35));
                self.ui.text(s, c.x, c.y + 8.0 * u, 24.0 * u, 0.5, fade(INK, 0.55));
            }
        }
    }
    fn card(&mut self, c: usize, t: f32) {
        let (w, h, u) = (self.ui.w, self.ui.h, self.unit());
        let k = smoothstep(0.0, 0.35, t);
        self.ui.rect(0.0, 0.0, w, h, [0.0, 0.0, 0.0, 0.45 * k]);
        let (cw, ch) = (760.0 * u, 440.0 * u);
        let (x, y) = ((w - cw) * 0.5, (h - ch) * 0.5 + (1.0 - k) * 40.0 * u);
        self.ui.rect(x + 6.0 * u, y + 8.0 * u, cw, ch, [0.0, 0.0, 0.0, 0.4 * k]);
        self.ui.rect(x, y, cw, ch, [0.80, 0.75, 0.61, k]);
        let ink = |a: f32| [0.10, 0.09, 0.12, a * k];
        self.ui.rect(x, y + 92.0 * u, cw, 2.0 * u, [0.62, 0.20, 0.17, 0.7 * k]);
        for l in 0..5 {
            self.ui.rect(x, y + (152.0 + 54.0 * l as f32) * u, cw, 1.0 * u, [0.25, 0.35, 0.5, 0.3 * k]);
        }
        let (_, name, date, lines) = CARDS[c];
        self.ui.text(name, x + 36.0 * u, y + 68.0 * u, 48.0 * u, 0.0, ink(0.95));
        self.ui.text(&format!("Ward 9 / {}", c + 1), x + cw - 32.0 * u, y + 64.0 * u, 28.0 * u, 1.0, ink(0.6));
        self.ui.text(date, x + 36.0 * u, y + 142.0 * u, 32.0 * u, 0.0, ink(0.8));
        for (l, s) in lines.iter().enumerate() {
            self.ui.text(s, x + 36.0 * u, y + (196.0 + 54.0 * l as f32) * u, 36.0 * u, 0.0, ink(0.9));
        }
        let n = self.cards.iter().filter(|c| **c).count();
        let s = if self.touch { "Tap to put it back" } else { "E   Put it back" };
        self.ui.shadowed(s, w * 0.5, y + ch + 62.0 * u, 28.0 * u, 0.5, fade(INK, 0.8 * k));
        self.ui.text(&format!("{n} of 6"), x + cw - 32.0 * u, y + ch - 28.0 * u, 26.0 * u, 1.0, ink(0.55));
    }
    fn ending(&mut self, i: &Input) {
        let (w, h, u) = (self.ui.w, self.ui.h, self.unit());
        let t = self.t;
        let up = |a: f32| smoothstep(a, a + 1.6, t);
        let n = self.cards.iter().filter(|c| **c).count();
        self.ui.text_tracked("THE QUIET WARD", w * 0.5, h * 0.40, 88.0 * u, 0.5, 18.0 * u, fade(INK, up(1.0)));
        let lines: Vec<String> = match n {
            6 => vec!["Ward 9 / 7".into(), "Name: yours.   Admitted tonight.".into(), "Sleeps well.".into()],
            0 => vec!["Six patients of Ward 9 were never accounted for.".into(), "Neither were you.".into()],
            _ => vec![format!("{n} of 6 patients accounted for."), if self.caught { "You did not reach the door.".into() } else { "The others know your name.".into() }],
        };
        for (k, s) in lines.iter().enumerate() {
            self.ui.text(s, w * 0.5, h * 0.55 + 54.0 * u * k as f32, 36.0 * u, 0.5, fade(if n == 6 { INK } else { DIM }, up(3.4 + 1.3 * k as f32)));
        }
        self.want(CHAIN[0].1);
        if t > 14.0 || t > 4.0 && (i.ok || i.back || i.act || i.pointer.is_some_and(|p| p.1)) {
            self.stage = None;
            self.to(Mode::Title);
        }
    }

    // ---- cinema
    /// Sets in the order the film visits them.
    fn film_sets(&self) -> Vec<&'static str> {
        let mut v: Vec<&'static str> = vec![];
        for k in 0..(film::LENGTH * 2.0) as usize {
            let s = film::at(k as f32 * 0.5).set;
            if !s.is_empty() && !v.contains(&s) {
                v.push(s);
            }
        }
        v
    }
    fn film(&mut self, i: &Input, dt: f32) -> Option<(String, FrameIn)> {
        // no finger can press Esc
        let tap = self.touch && self.t > 1.0 && i.pointer.is_some_and(|p| p.1);
        if i.back || tap || self.film_t >= film::LENGTH {
            self.film_loops.clear();
            self.snd.hush(&[], 0.8);
            self.want(CHAIN[0].1);
            let keep: Vec<&str> = vec![CHAIN[0].1, CHAIN[1].1];
            self.scenes.retain(|k, _| keep.contains(&k.as_str()));
            self.to(Mode::Title);
            self.cut = true;
            return None;
        }
        // hold until the shot (and in the browser every shot) can be shown
        let shot = film::at(self.film_t);
        let missing = |g: &Self, s: &str| !s.is_empty() && !g.scenes.contains_key(s);
        if self.film_t == 0.0 {
            // in the order they are heard
            let mut s: Vec<Sfx> = vec![];
            film::cues().iter().for_each(|c| if !s.contains(&c.sfx) { s.push(c.sfx) });
            self.snd.prepare(&s);
        }
        let first = self.film_t == 0.0;
        let ready = if first && (self.snd.pending() > 0 || cfg!(target_arch = "wasm32") && self.loader.busy()) { false } else { !missing(self, shot.set) && !missing(self, film::at(self.film_t + 0.5).set) };
        if self.t < 5.0 || !ready {
            let (w, h, u) = (self.ui.w, self.ui.h, self.unit());
            let s = if self.touch { "Tap to leave" } else { "Esc to leave" };
            self.ui.shadowed(s, w - 64.0 * u, h - 74.0 * u, 26.0 * u, 1.0, fade(DIM, (5.0 - self.t).max(!ready as u32 as f32)));
        }
        if !ready {
            self.want(shot.set);
            self.progress(1.0);
            self.snd.hush(&[], 0.3);
            return None;
        }
        let t0 = self.film_t;
        self.film_t += dt;
        for c in film::cues() {
            if c.t >= t0 && c.t < self.film_t {
                if c.dur > 0.0 && crate::sound::is_loop(c.sfx) {
                    self.film_loops.push((c.sfx, c.t + c.dur, c.gain));
                    self.snd.keep(c.sfx, c.gain, None, 0.6);
                } else {
                    self.snd.play(c.sfx, c.gain);
                }
                self.snd.pan(c.sfx, c.pan);
            }
        }
        let now = self.film_t;
        let over: Vec<Sfx> = self.film_loops.iter().filter(|l| l.1 - 0.5 < now).map(|l| l.0).collect();
        self.film_loops.retain(|l| l.1 - 0.5 >= now);
        for s in over {
            if !self.film_loops.iter().any(|l| l.0 == s) {
                self.snd.keep(s, 0.0, None, 0.6);
            }
        }
        let l = &shot.look;
        for (s, size, y, a) in &l.text {
            let (w, h) = (self.ui.w, self.ui.h);
            let k = h.min(w * 0.9) * size;
            self.ui.text_tracked(s, w * 0.5, h * y, k, 0.5, k * 0.12, fade(INK, *a));
        }
        if shot.set.is_empty() {
            return None;
        }
        let mut f = FrameIn::new(shot.frame);
        f.monitor = shot.monitor;
        f.crt.1 = shot.snow.max(l.glitch * 0.8);
        f.look = [l.exposure, l.fade, l.white, l.glitch];
        f.exposure = eye_limits(shot.set);
        f.cut = (shot.cut, shot.set) != self.film_cut;
        self.film_cut = (shot.cut, shot.set);
        Some((shot.set.to_string(), f))
    }
}

/// Automatic exposure of a set: least, most, target average. The film's values (tracer/src/post.rs, `Eye::limits`).
fn eye_limits(set: &str) -> (f32, f32, f32) {
    match set {
        "clean" => (0.3, 2.2, 0.20),
        "exterior" => (0.8, 4.5, 0.10),
        "dayroom" | "hydro" | "ward" => (0.8, 4.0, 0.105),
        _ => (0.6, 4.0, 0.11),
    }
}

/// Finger buttons: torch, take, pause. Centre and radius in pixels.
pub fn touch_button(k: usize, w: f32, h: f32) -> Vec3 {
    let r = (h.min(w) * 0.07).max(28.0);
    match k {
        0 => vec3(w - r * 1.6, h - r * 4.4, r),
        1 => vec3(w - r * 1.6, h - r * 1.9, r),
        _ => vec3(w - r * 1.3, r * 1.3, r * 0.7),
    }
}
fn blank() -> Frame {
    let cam = Camera { pos: Vec3::ZERO, rot: Quat::IDENTITY, fov: 1.1, focus: 1.0, aperture: 0.0 };
    Frame { cam, torch: Torch { pos: Vec3::ZERO, dir: Vec3::NEG_Z, level: 0.0 }, moves: vec![], shows: vec![], levels: vec![], ripple: vec![], time: 0.0, fog_mul: 1.0 }
}
