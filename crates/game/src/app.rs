//! Window, input devices and the frame loop, on the desktop and in a browser tab.
use crate::game::*;
use crate::gpu::*;
use crate::player::Input;
use crate::render::*;
use crate::ui::Atlas;
use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::rc::Rc;
use std::sync::Arc;
use web_time::Instant;
use wgpu::{CurrentSurfaceTexture, Instance, InstanceDescriptor, PresentMode, Surface, SurfaceConfiguration};
use winit::application::ApplicationHandler;
use winit::event::*;
use winit::event_loop::*;
use winit::keyboard::{KeyCode, PhysicalKey};
use winit::window::*;
use world::{Vec2, vec2};

struct View {
    game: Game,
    surface: Surface<'static>,
    config: SurfaceConfiguration,
}
struct Finger {
    start: Vec2,
    now: Vec2,
    last: Vec2,
    /// 0 walks, 1 looks, 2 is on a button.
    job: u8,
}

pub struct App {
    win: Option<Arc<Window>>,
    view: Rc<RefCell<Option<View>>>,
    keys: HashSet<KeyCode>,
    pressed: Vec<KeyCode>,
    look: Vec2,
    pointer: Vec2,
    clicked: bool,
    held: bool,
    fingers: HashMap<u64, Finger>,
    last: Instant,
    locked: bool,
    /// Browser: the pointer was locked last frame, and clicks that failed to lock it.
    #[cfg(target_arch = "wasm32")]
    lock: (bool, u32),
    /// Options from the command line.
    opt: Options,
}
#[derive(Clone, Default)]
pub struct Options {
    pub quality: Option<usize>,
    pub start: Option<usize>,
    pub size: Option<(u32, u32)>,
    /// Leave after this many frames.
    pub frames: u32,
}

/// Build the game around a surface.
async fn connect(win: Arc<Window>, opt: Options) -> Result<View, String> {
    let inst = Instance::new(InstanceDescriptor::new_without_display_handle_from_env());
    let surface = inst.create_surface(win.clone()).map_err(|e| format!("no surface: {e}"))?;
    let (gpu, ad) = Gpu::new(&inst, Some(&surface)).await?;
    crate::log(&gpu.name);
    let size = win.inner_size();
    let mut config = surface.get_default_config(&ad, size.width.max(1), size.height.max(1)).ok_or("surface not supported")?;
    let caps = surface.get_capabilities(&ad);
    // the grade writes display values itself
    if let Some(f) = caps.formats.iter().find(|f| f.remove_srgb_suffix() == **f) {
        config.format = *f;
    }
    config.present_mode = PresentMode::AutoVsync;
    surface.configure(&gpu.dev, &config);
    let atlas = Rc::new(Atlas::new());
    let (w, h) = atlas.size();
    let qi = opt.quality.unwrap_or(if gpu.software { 0 } else if cfg!(target_arch = "wasm32") { 1 } else { 2 });
    let r = Renderer::new(gpu, QUALITY[qi], config.format, (w, h, &atlas.pixels));
    let mut game = Game::new(r, atlas, if cfg!(target_arch = "wasm32") { 1300 } else { 2600 });
    game.set.quality = qi;
    if let Some(s) = opt.start {
        game.start(s);
    }
    Ok(View { game, surface, config })
}

impl App {
    pub fn new(opt: Options) -> App {
        App { win: None, view: Rc::new(RefCell::new(None)), keys: HashSet::new(), pressed: vec![], look: Vec2::ZERO, pointer: Vec2::ZERO, clicked: false, held: false, fingers: HashMap::new(), last: Instant::now(), locked: false, #[cfg(target_arch = "wasm32")] lock: (false, 0), opt }
    }
    /// Take or release the mouse, as the game wishes.
    fn hold_mouse(&mut self, want: bool, game: &mut Game) {
        let Some(w) = &self.win else { return };
        if want && !self.locked && (self.clicked || cfg!(not(target_arch = "wasm32"))) && !game.touch {
            let ok = w.set_cursor_grab(CursorGrabMode::Locked).or_else(|_| w.set_cursor_grab(CursorGrabMode::Confined)).is_ok();
            w.set_cursor_visible(false);
            self.locked = true;
            game.loose = !ok;
        } else if !want && self.locked {
            let _ = w.set_cursor_grab(CursorGrabMode::None);
            w.set_cursor_visible(true);
            self.locked = false;
        }
        #[cfg(target_arch = "wasm32")]
        {
            // the browser releases the pointer on Esc without telling us
            let has = web_sys::window().and_then(|w| w.document()).and_then(|d| d.pointer_lock_element()).is_some();
            if want && self.locked && !has && !game.loose {
                if self.lock.0 {
                    game.pause();
                    self.locked = false;
                } else if self.clicked {
                    // refused (sandboxed frame): look by dragging
                    self.lock.1 += 1;
                    if self.lock.1 > 1 {
                        game.loose = true;
                    }
                }
            }
            self.lock.0 = has;
        }
    }
    fn input(&mut self, game: &mut Game) -> Input {
        let key = |k: KeyCode| self.keys.contains(&k);
        let axis = |a: KeyCode, b: KeyCode, c: KeyCode, d: KeyCode| (key(a) || key(b)) as i32 as f32 - (key(c) || key(d)) as i32 as f32;
        let mut i = Input {
            walk: vec2(axis(KeyCode::KeyD, KeyCode::ArrowRight, KeyCode::KeyA, KeyCode::ArrowLeft), axis(KeyCode::KeyW, KeyCode::ArrowUp, KeyCode::KeyS, KeyCode::ArrowDown)).clamp_length_max(1.0),
            look: std::mem::take(&mut self.look) * 0.0021,
            run: key(KeyCode::ShiftLeft) || key(KeyCode::ShiftRight),
            pointer: Some((self.pointer, self.clicked)),
            ..Input::default()
        };
        for k in self.pressed.drain(..) {
            match k {
                KeyCode::KeyF => i.torch = true,
                KeyCode::KeyE => i.act = true,
                KeyCode::Escape | KeyCode::KeyP => i.back = true,
                KeyCode::Enter | KeyCode::Space => i.ok = true,
                KeyCode::ArrowDown | KeyCode::KeyS => i.down += 1,
                KeyCode::ArrowUp | KeyCode::KeyW => i.down -= 1,
                KeyCode::ArrowRight | KeyCode::KeyD => i.side += 1,
                KeyCode::ArrowLeft | KeyCode::KeyA => i.side -= 1,
                _ => (),
            }
        }
        if game.steering() {
            i.act |= self.clicked && self.locked && !game.touch;
            for f in self.fingers.values_mut() {
                match f.job {
                    0 => {
                        let r = (game.ui.h.min(game.ui.w) * 0.11).max(40.0);
                        let d = (f.now - f.start) / r;
                        i.walk = vec2(d.x, -d.y).clamp_length_max(1.0);
                        i.run |= d.length() > 1.7;
                    }
                    1 => {
                        let d = f.now - f.last;
                        i.look += vec2(d.x, -d.y) * (2.6 / game.ui.h);
                    }
                    _ => (),
                }
                f.last = f.now;
            }
        }
        self.clicked = false;
        i
    }
    fn tap(&mut self, p: Vec2, game: &mut Game) -> u8 {
        game.touch = true;
        self.pointer = p;
        self.clicked = true;
        if !game.steering() {
            return 2;
        }
        for (k, key) in [KeyCode::KeyF, KeyCode::KeyE, KeyCode::Escape].into_iter().enumerate() {
            let c = touch_button(k, game.ui.w, game.ui.h);
            if p.distance(vec2(c.x, c.y)) < c.z * 1.3 {
                self.pressed.push(key);
                self.clicked = false;
                return 2;
            }
        }
        (p.x > game.ui.w * 0.5) as u8
    }
    fn draw(&mut self, el: &ActiveEventLoop) {
        let cell = self.view.clone();
        let mut b = cell.borrow_mut();
        let Some(v) = b.as_mut() else { return };
        let Some(win) = self.win.clone() else { return };
        let size = win.inner_size();
        if size.width == 0 || size.height == 0 {
            return;
        }
        if (size.width, size.height) != (v.config.width, v.config.height) {
            (v.config.width, v.config.height) = (size.width, size.height);
            v.surface.configure(&v.game.r.gpu.dev, &v.config);
        }
        let tex = match v.surface.get_current_texture() {
            CurrentSurfaceTexture::Success(t) => t,
            CurrentSurfaceTexture::Suboptimal(t) => t,
            CurrentSurfaceTexture::Outdated | CurrentSurfaceTexture::Lost => {
                v.surface.configure(&v.game.r.gpu.dev, &v.config);
                return;
            }
            _ => return,
        };
        let now = Instant::now();
        let dt = (now - self.last).as_secs_f32();
        self.last = now;
        let want = v.game.steering();
        self.hold_mouse(want, &mut v.game);
        let i = self.input(&mut v.game);
        let out = tex.texture.create_view(&Default::default());
        v.game.frame(i, dt, (size.width, size.height), &out);
        win.pre_present_notify();
        v.game.r.gpu.queue.present(tex);
        if self.opt.frames > 0 {
            self.opt.frames -= 1;
            if self.opt.frames == 0 {
                v.game.quit = true;
            }
        }
        if v.game.quit {
            el.exit();
        }
    }
}

impl ApplicationHandler for App {
    fn resumed(&mut self, el: &ActiveEventLoop) {
        if self.win.is_some() {
            return;
        }
        let mut at = Window::default_attributes().with_title("The Quiet Ward");
        #[cfg(not(target_arch = "wasm32"))]
        {
            let (w, h) = self.opt.size.unwrap_or((1280, 720));
            at = at.with_inner_size(winit::dpi::PhysicalSize::new(w, h));
        }
        #[cfg(target_arch = "wasm32")]
        {
            use wasm_bindgen::JsCast;
            use winit::platform::web::WindowAttributesExtWebSys;
            let c = web_sys::window().and_then(|w| w.document()).and_then(|d| d.get_element_by_id("ward")).and_then(|e| e.dyn_into().ok());
            at = at.with_canvas(c).with_focusable(true).with_prevent_default(true);
        }
        let win = Arc::new(el.create_window(at).expect("window"));
        self.win = Some(win.clone());
        #[cfg(not(target_arch = "wasm32"))]
        match pollster::block_on(connect(win, self.opt.clone())) {
            Ok(mut v) => {
                v.game.snd.open();
                *self.view.borrow_mut() = Some(v);
            }
            Err(e) => {
                crate::log(&e);
                el.exit();
            }
        }
        #[cfg(target_arch = "wasm32")]
        {
            let (cell, opt) = (self.view.clone(), self.opt.clone());
            wasm_bindgen_futures::spawn_local(async move {
                match connect(win, opt).await {
                    Ok(v) => {
                        crate::web_state("ready");
                        *cell.borrow_mut() = Some(v);
                    }
                    Err(e) => crate::web_state(&e),
                }
            });
        }
        self.last = Instant::now();
    }
    fn window_event(&mut self, el: &ActiveEventLoop, _: WindowId, e: WindowEvent) {
        let cell = self.view.clone();
        match e {
            WindowEvent::RedrawRequested => {
                self.draw(el);
                return;
            }
            WindowEvent::CloseRequested => el.exit(),
            WindowEvent::KeyboardInput { event, .. } => {
                if let PhysicalKey::Code(k) = event.physical_key {
                    if event.state.is_pressed() {
                        if !event.repeat {
                            self.pressed.push(k);
                        }
                        self.keys.insert(k);
                    } else {
                        self.keys.remove(&k);
                    }
                }
            }
            WindowEvent::Focused(false) => {
                self.keys.clear();
                if let Some(v) = cell.borrow_mut().as_mut() {
                    v.game.pause();
                }
            }
            WindowEvent::CursorMoved { position, .. } => {
                let p = vec2(position.x as f32, position.y as f32);
                if let Some(v) = cell.borrow().as_ref() {
                    if v.game.loose && self.held && v.game.steering() {
                        self.look += vec2(p.x - self.pointer.x, self.pointer.y - p.y) * 1.6;
                    }
                }
                self.pointer = p;
            }
            WindowEvent::MouseInput { state, button: MouseButton::Left, .. } => {
                self.held = state.is_pressed();
                self.clicked |= self.held;
            }
            WindowEvent::Touch(t) => {
                let p = vec2(t.location.x as f32, t.location.y as f32);
                if let Some(v) = cell.borrow_mut().as_mut() {
                    match t.phase {
                        TouchPhase::Started => {
                            let job = self.tap(p, &mut v.game);
                            self.fingers.insert(t.id, Finger { start: p, now: p, last: p, job });
                        }
                        TouchPhase::Moved => {
                            if let Some(f) = self.fingers.get_mut(&t.id) {
                                f.now = p;
                            }
                        }
                        _ => drop(self.fingers.remove(&t.id)),
                    }
                }
            }
            _ => return,
        }
        // sound may only start from a gesture in the browser
        if self.clicked || !self.pressed.is_empty() {
            if let Some(v) = cell.borrow_mut().as_mut() {
                if !v.game.snd.ready() && cfg!(target_arch = "wasm32") {
                    v.game.snd.open();
                }
            }
        }
    }
    fn device_event(&mut self, _: &ActiveEventLoop, _: DeviceId, e: DeviceEvent) {
        if let DeviceEvent::MouseMotion { delta } = e {
            if self.locked {
                let loose = self.view.borrow().as_ref().is_some_and(|v| v.game.loose);
                if !loose {
                    self.look += vec2(delta.0 as f32, -delta.1 as f32);
                }
            }
        }
    }
    fn about_to_wait(&mut self, el: &ActiveEventLoop) {
        el.set_control_flow(ControlFlow::Poll);
        if let Some(w) = &self.win {
            w.request_redraw();
        }
    }
}

pub fn run(opt: Options) {
    let el = EventLoop::new().expect("event loop");
    let app = App::new(opt);
    #[cfg(not(target_arch = "wasm32"))]
    {
        let mut app = app;
        el.run_app(&mut app).expect("event loop");
    }
    #[cfg(target_arch = "wasm32")]
    {
        use winit::platform::web::EventLoopExtWebSys;
        el.spawn_app(app);
    }
}
