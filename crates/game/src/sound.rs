//! Sound front end: loops that fade, one-shots, pan, gain and distance, over cpal or WebAudio. The desktop
//! synthesises its sounds, the browser fetches the same ones as files.
use std::collections::{HashMap, HashSet, VecDeque};
use std::sync::Arc;
use world::film::Sfx;
use world::*;

pub const RATE: f32 = 48000.0;
/// The film's mix is lifted to this over the sounds' own level.
const LIFT: f32 = 2.0;

/// Files hold sounds at this level, so that rooms ringing on top of a bang do not clip.
pub const HEAD: f32 = 0.5;
/// Loops are stored with this much of themselves, seconds, repeated at both ends: codecs add silence there.
pub const LAP: f32 = 0.2;

pub struct Clip {
    #[cfg(not(target_arch = "wasm32"))]
    pub l: Vec<f32>,
    #[cfg(not(target_arch = "wasm32"))]
    pub r: Vec<f32>,
    #[cfg(target_arch = "wasm32")]
    pub buf: web_sys::AudioBuffer,
    /// Length of a loop without its overlaps, seconds.
    #[cfg(target_arch = "wasm32")]
    pub period: f32,
    pub looped: bool,
}
impl Clip {
    fn secs(&self) -> f32 {
        #[cfg(not(target_arch = "wasm32"))]
        return self.l.len() as f32 / RATE;
        #[cfg(target_arch = "wasm32")]
        return self.buf.duration() as f32;
    }
}

pub fn is_loop(s: Sfx) -> bool {
    use Sfx::*;
    matches!(s, RainOutside | RainInside | Wind | RoomTone | CorridorTone | WaterDrips | TvStatic | LampBuzz | Drone | DroneHigh | Whispers | HeartBeat | Breath | BreathRun | CleanHum | GurneyRoll)
}
/// Subtitle for sounds that matter to the story.
pub fn caption(s: Sfx) -> Option<&'static str> {
    use Sfx::*;
    Some(match s {
        Thunder => "distant thunder",
        DoorCreak => "a door creaks",
        DoorSlam => "a door slams",
        WheelSqueak => "a wheel squeaks",
        LampOn => "a lamp clicks on",
        LampOff | LampBurst => "a lamp goes out",
        BedCreak => "bed springs, overhead",
        SheetRustle => "a sheet rustles",
        WaterRipple => "water stirs",
        MetalGroan => "metal groans",
        TvStatic => "television static",
        TvOff => "the television dies",
        Whispers => "whispering",
        HeartBeat => "heartbeat",
        TorchFlicker => "the torch stutters",
        Gasp => "a breath, close by",
        SheetPull => "a sheet is drawn up",
        GurneyRoll => "wheels rolling on lino",
        _ => return None,
    })
}

/// A sound and which of its recordings: steps come in several so that walking does not tick.
type Take = (Sfx, u8);
fn takes(s: Sfx) -> u8 {
    if matches!(s, Sfx::StepGrass | Sfx::StepWet | Sfx::StepTile | Sfx::StepRun) { 5 } else { 1 }
}
pub fn file_name(sfx: Sfx, take: u8) -> String {
    format!("{sfx:?}{take}").to_lowercase()
}
#[cfg(not(target_arch = "wasm32"))]
pub use native::*;
#[cfg(not(target_arch = "wasm32"))]
mod native {
    use super::*;
    use audio::{Space, Stereo, space::reverb};
    pub fn everything() -> Vec<Take> {
        audio::ALL.iter().filter(|s| **s != Sfx::Silence).flat_map(|s| (0..takes(*s)).map(|k| (*s, k))).collect()
    }
    /// A sound with the corridor and the small room already around it. What rings past the end of a loop goes
    /// round to its beginning.
    pub fn raw((sfx, take): Take) -> Stereo {
        let sp = audio::spec(sfx);
        let x = audio::synth(sfx, 0.0, sfx as u32 * 16 + take as u32 + 1);
        let n = x.len();
        let mut o = Stereo::new(if is_loop(sfx) { n } else { n + (1.4 * RATE) as usize });
        o.add(&x, 1.0);
        for (send, room) in [(sp.hall, Space::Hall), (sp.room, Space::Room)] {
            if send > 0.0 {
                let y = reverb(&x, room);
                let m = o.len();
                for i in 0..y.len() {
                    let (j, k) = if is_loop(sfx) { (i % n, send) } else { (i, send * ((m as f32 - i as f32) / RATE).clamp(0.0, 1.0)) };
                    if j < m {
                        o.l[j] += y.l[i] * k;
                        o.r[j] += y.r[i] * k;
                    }
                }
            }
        }
        o
    }
    pub fn make(t: Take) -> Clip {
        let x = raw(t);
        Clip { l: x.l, r: x.r, looped: is_loop(t.0) }
    }
}

/// A playing sound as the mixer sees it.
trait Out {
    fn start(&mut self, id: u32, c: &Arc<Clip>, gain: f32, pan: f32);
    /// Glide to a new gain and pan over about `t` seconds. A looping voice at zero may stop.
    fn set(&mut self, id: u32, gain: f32, pan: f32, t: f32);
    fn master(&mut self, gain: f32);
}

struct Voice {
    id: u32,
    sfx: Sfx,
    take: u8,
    gain: f32,
    at: Option<Vec3>,
    pan: f32,
    fade: f32,
    playing: bool,
    /// Seconds a one-shot has left (or how late it may start).
    left: f32,
}

pub struct Sound {
    out: Option<Box<dyn Out>>,
    clips: HashMap<Take, Arc<Clip>>,
    waiting: HashSet<Take>,
    queue: VecDeque<Take>,
    voices: Vec<Voice>,
    next: u32,
    ear: (Vec3, Vec3),
    /// Captions since last asked.
    pub said: Vec<&'static str>,
    /// Somebody asked for sound, and how soon to look for a device again.
    wanted: bool,
    again: f32,
    /// Recordings that would not come, and how often they were asked for.
    failed: HashMap<Take, u8>,
    #[cfg(not(target_arch = "wasm32"))]
    maker: Option<(std::sync::mpsc::Sender<Take>, std::sync::mpsc::Receiver<(Take, Clip)>)>,
}
impl Sound {
    pub fn new() -> Sound {
        Sound { out: None, clips: HashMap::new(), waiting: HashSet::new(), queue: VecDeque::new(), voices: vec![], next: 1, ear: (Vec3::ZERO, Vec3::X), said: vec![], wanted: false, again: 0.0, failed: HashMap::new(), #[cfg(not(target_arch = "wasm32"))] maker: None }
    }
    /// Open the device. In the browser call this from a click.
    pub fn open(&mut self) {
        self.wanted = true;
        if self.out.is_none() {
            self.out = backend::open();
        }
    }
    pub fn ready(&self) -> bool {
        self.out.is_some()
    }
    /// Silence at once, until the next update.
    pub fn mute(&mut self) {
        if let Some(o) = &mut self.out {
            o.master(0.0);
        }
    }
    /// The page went out of sight, or came back.
    #[allow(unused_variables)]
    pub fn sleep(&self, hidden: bool) {
        #[cfg(target_arch = "wasm32")]
        backend::sleep(hidden);
    }
    fn need(&mut self, s: Take) {
        // on the desktop a device may still turn up
        let on = self.out.is_some() || self.wanted && cfg!(not(target_arch = "wasm32"));
        if on && s.0 != Sfx::Silence && self.failed.get(&s).is_none_or(|n| *n < 3) && !self.clips.contains_key(&s) && self.waiting.insert(s) {
            self.queue.push_back(s);
        }
    }
    /// Synthesise ahead of time.
    pub fn prepare(&mut self, list: &[Sfx]) {
        for s in list {
            (0..takes(*s)).for_each(|k| self.need((*s, k)));
        }
    }
    /// Clips still to be made.
    pub fn pending(&self) -> usize {
        self.waiting.len()
    }
    /// Make sounds on a thread, or collect the ones that have been fetched.
    fn pump(&mut self) {
        #[cfg(not(target_arch = "wasm32"))]
        {
            let (tx, rx) = self.maker.get_or_insert_with(|| {
                let (tx, jobs) = std::sync::mpsc::channel::<Take>();
                let (done, rx) = std::sync::mpsc::channel();
                std::thread::spawn(move || jobs.iter().all(|s| done.send((s, make(s))).is_ok()));
                (tx, rx)
            });
            for s in self.queue.drain(..) {
                let _ = tx.send(s);
            }
            let done: Vec<_> = rx.try_iter().collect();
            for (s, c) in done {
                self.waiting.remove(&s);
                self.clips.insert(s, Arc::new(c));
            }
        }
        #[cfg(target_arch = "wasm32")]
        {
            for s in std::mem::take(&mut self.queue) {
                backend::fetch(s, file_name(s.0, s.1));
            }
            for (s, buf) in backend::fetched() {
                self.waiting.remove(&s);
                if buf.is_none() {
                    *self.failed.entry(s).or_default() += 1;
                }
                if let Some(buf) = buf {
                    self.clips.insert(s, Arc::new(Clip { buf, period: audio::spec(s.0).len, looped: is_loop(s.0) }));
                }
            }
        }
    }
    fn add(&mut self, sfx: Sfx, gain: f32, at: Option<Vec3>, fade: f32) {
        if let Some(c) = caption(sfx) {
            self.said.push(c);
        }
        let id = self.next;
        self.next += 1;
        // never the same recording twice running
        let n = takes(sfx) as u32;
        let take = (id * 7 / 2 % n) as u8;
        self.need((sfx, take));
        self.voices.push(Voice { id, sfx, take, gain, at, pan: 0.0, fade, playing: false, left: if is_loop(sfx) { f32::MAX } else { 0.5 } });
    }
    /// One-shot in the listener's head.
    pub fn play(&mut self, sfx: Sfx, gain: f32) {
        self.add(sfx, gain, None, 0.0);
    }
    /// Set the pan of the sound started or kept last.
    pub fn pan(&mut self, sfx: Sfx, pan: f32) {
        if let Some(v) = self.voices.iter_mut().rfind(|v| v.sfx == sfx) {
            v.pan = pan;
        }
    }
    /// One-shot somewhere in the room.
    pub fn play_at(&mut self, sfx: Sfx, gain: f32, p: Vec3) {
        self.add(sfx, gain, Some(p), 0.0);
    }
    /// Keep a loop at a level; 0 fades it out. Call as often as you like.
    pub fn keep(&mut self, sfx: Sfx, gain: f32, at: Option<Vec3>, fade: f32) {
        match self.voices.iter_mut().find(|v| v.sfx == sfx && v.left == f32::MAX) {
            Some(v) => (v.gain, v.at, v.fade) = (gain, at, fade),
            None if gain > 0.0 => self.add(sfx, gain, at, fade),
            None => (),
        }
    }
    /// Fade every loop that is not in `but`.
    pub fn hush(&mut self, but: &[Sfx], fade: f32) {
        for v in self.voices.iter_mut().filter(|v| v.left == f32::MAX && !but.contains(&v.sfx)) {
            (v.gain, v.fade) = (0.0, fade);
        }
    }
    fn mix(&self, v: &Voice) -> (f32, f32) {
        match v.at {
            None => (v.gain, v.pan),
            Some(p) => {
                let d = p - self.ear.0;
                let l = d.length();
                // walls and air: a little steeper than the inverse law
                (v.gain * (1.6 / (1.6 + l)).powf(1.25), (d.dot(self.ear.1) / (l + 0.6)).clamp(-0.9, 0.9))
            }
        }
    }
    pub fn update(&mut self, dt: f32, ear: Vec3, right: Vec3, volume: f32) {
        self.ear = (ear, right);
        self.pump();
        #[cfg(not(target_arch = "wasm32"))]
        if self.wanted && (self.out.is_none() || backend::BROKEN.load(std::sync::atomic::Ordering::Relaxed)) {
            // no device yet, or it was unplugged
            self.again -= dt;
            if self.again <= 0.0 {
                self.again = 2.0;
                self.out = None;
                backend::BROKEN.store(false, std::sync::atomic::Ordering::Relaxed);
                self.out = backend::open();
                self.voices.retain(|v| v.left == f32::MAX);
                self.voices.iter_mut().for_each(|v| v.playing = false);
            }
        }
        let Some(mut out) = self.out.take() else {
            self.voices.clear();
            return;
        };
        out.master(volume * LIFT);
        for i in 0..self.voices.len() {
            let (g, p) = self.mix(&self.voices[i]);
            let v = &mut self.voices[i];
            match self.clips.get(&(v.sfx, v.take)) {
                Some(c) if !v.playing => {
                    v.playing = true;
                    if !c.looped {
                        v.left = c.secs();
                    }
                    out.start(v.id, c, if c.looped { 0.0 } else { g }, p);
                }
                Some(_) => out.set(v.id, g, p, if v.left == f32::MAX { v.fade.max(0.08) } else { 0.05 }),
                None => (),
            }
            if v.left < f32::MAX {
                v.left -= dt;
            }
        }
        self.voices.retain(|v| v.left > 0.0);
        self.out = Some(out);
    }
}

#[cfg(not(target_arch = "wasm32"))]
mod backend {
    use super::*;
    use cpal::traits::*;
    use std::sync::Mutex;
    use std::sync::atomic::{AtomicBool, Ordering};

    /// The stream has ended by itself.
    pub static BROKEN: AtomicBool = AtomicBool::new(false);

    struct Live {
        id: u32,
        clip: Arc<Clip>,
        at: f64,
        /// Current and target gains, left and right, and glide per second.
        g: [f32; 2],
        to: [f32; 2],
        rate: f32,
    }
    #[derive(Default)]
    struct Mixer {
        live: Vec<Live>,
        master: f32,
        now: f32,
    }
    struct Dev {
        m: Arc<Mutex<Mixer>>,
        _stream: cpal::Stream,
    }
    fn gains(g: f32, p: f32) -> [f32; 2] {
        let a = (p + 1.0) * std::f32::consts::FRAC_PI_4;
        [g * a.cos() * 1.4142, g * a.sin() * 1.4142]
    }
    impl Out for Dev {
        fn start(&mut self, id: u32, c: &Arc<Clip>, gain: f32, pan: f32) {
            let g = gains(gain, pan);
            self.m.lock().unwrap().live.push(Live { id, clip: c.clone(), at: 0.0, g, to: g, rate: 20.0 });
        }
        fn set(&mut self, id: u32, gain: f32, pan: f32, t: f32) {
            if let Some(l) = self.m.lock().unwrap().live.iter_mut().find(|l| l.id == id) {
                (l.to, l.rate) = (gains(gain, pan), 1.0 / t.max(0.01));
            }
        }
        fn master(&mut self, gain: f32) {
            self.m.lock().unwrap().master = gain;
        }
    }
    impl Mixer {
        fn run(&mut self, out: &mut [f32], ch: usize, step: f64) {
            let dt = step as f32 / RATE;
            for f in out.chunks_mut(ch) {
                self.now += (self.master - self.now) * (dt * 30.0).min(1.0);
                let mut s = [0.0f32; 2];
                for l in &mut self.live {
                    let n = l.clip.l.len();
                    let (i, k) = (l.at as usize, l.at.fract() as f32);
                    if i + 1 >= n && !l.clip.looped || n == 0 {
                        continue;
                    }
                    let j = (i + 1) % n;
                    let e = (dt * l.rate * 2.3).min(1.0);
                    for (c, b) in [&l.clip.l, &l.clip.r].into_iter().enumerate() {
                        l.g[c] += (l.to[c] - l.g[c]) * e;
                        s[c] += (b[i] + (b[j] - b[i]) * k) * l.g[c];
                    }
                    l.at += step;
                    if l.clip.looped && l.at >= n as f64 {
                        l.at -= n as f64;
                    }
                }
                // soft limiter
                let o = s.map(|x| (x * self.now * 0.9).tanh());
                for (c, v) in f.iter_mut().enumerate() {
                    *v = if ch == 1 { (o[0] + o[1]) * 0.5 } else if c < 2 { o[c] } else { 0.0 };
                }
            }
            self.live.retain(|l| l.clip.looped || (l.at as usize) + 1 < l.clip.l.len());
        }
    }
    pub fn open() -> Option<Box<dyn Out>> {
        let dev = cpal::default_host().default_output_device()?;
        let cfg = dev.default_output_config().ok()?;
        let (ch, rate) = (cfg.channels() as usize, cfg.sample_rate());
        let m = Arc::new(Mutex::new(Mixer::default()));
        let (a, step) = (m.clone(), RATE as f64 / rate as f64);
        let conf = cpal::StreamConfig { channels: ch as u16, sample_rate: rate, buffer_size: cpal::BufferSize::Default };
        let stream = dev.build_output_stream(conf, move |out: &mut [f32], _: &cpal::OutputCallbackInfo| a.lock().unwrap().run(out, ch, step), |e| {
            if !matches!(e.kind(), cpal::ErrorKind::Xrun | cpal::ErrorKind::RealtimeDenied) {
                crate::log(&format!("sound: {e}"));
                BROKEN.store(true, Ordering::Relaxed);
            }
        }, None).ok()?;
        stream.play().ok()?;
        Some(Box::new(Dev { m, _stream: stream }))
    }
}

#[cfg(target_arch = "wasm32")]
mod backend {
    use super::*;
    use std::cell::RefCell;
    use wasm_bindgen::{JsCast, JsValue};
    use wasm_bindgen_futures::JsFuture;
    use web_sys::*;

    struct Node {
        src: AudioBufferSourceNode,
        gain: GainNode,
        pan: StereoPannerNode,
    }
    struct Web {
        ctx: AudioContext,
        master: GainNode,
        nodes: HashMap<u32, Node>,
    }
    thread_local! {
        static CTX: RefCell<Option<AudioContext>> = RefCell::default();
        static GOT: RefCell<Vec<(Take, Option<AudioBuffer>)>> = RefCell::default();
    }
    /// Fetch and decode a sound; see `fetched`.
    pub fn fetch(t: Take, name: String) {
        let Some(ctx) = CTX.with_borrow(|c| c.clone()) else { return };
        wasm_bindgen_futures::spawn_local(async move {
            let get = async || -> Result<AudioBuffer, JsValue> {
                let w = web_sys::window().ok_or("no window")?;
                let r: Response = JsFuture::from(w.fetch_with_str(&format!("data/snd/{name}.mp3"))).await?.dyn_into()?;
                if !r.ok() {
                    return Err(format!("the server said {}", r.status()).into());
                }
                let b: js_sys::ArrayBuffer = JsFuture::from(r.array_buffer()?).await?.dyn_into()?;
                JsFuture::from(ctx.decode_audio_data(&b)?).await?.dyn_into()
            };
            let r = get().await;
            if let Err(e) = &r {
                crate::log(&format!("sound {name}: {e:?}"));
            }
            GOT.with_borrow_mut(|g| g.push((t, r.ok())));
        });
    }
    pub fn sleep(hidden: bool) {
        CTX.with_borrow(|c| {
            if let Some(c) = c {
                let _ = if hidden { c.suspend() } else { c.resume() };
            }
        });
    }
    pub fn fetched() -> Vec<(Take, Option<AudioBuffer>)> {
        GOT.with_borrow_mut(std::mem::take)
    }
    impl Out for Web {
        fn start(&mut self, id: u32, c: &Arc<Clip>, gain: f32, pan: f32) {
            let mut go = || -> Result<(), wasm_bindgen::JsValue> {
                let src = self.ctx.create_buffer_source()?;
                src.set_buffer(Some(&c.buf));
                if c.looped {
                    // the overlap at both ends hides whatever the codec did there
                    src.set_loop(true);
                    src.set_loop_start(LAP as f64 * 0.5);
                    src.set_loop_end(LAP as f64 * 0.5 + c.period as f64);
                }
                let g = self.ctx.create_gain()?;
                g.gain().set_value(gain);
                let p = self.ctx.create_stereo_panner()?;
                p.pan().set_value(pan);
                src.connect_with_audio_node(&g)?;
                g.connect_with_audio_node(&p)?;
                p.connect_with_audio_node(&self.master)?;
                if c.looped { src.start_with_when_and_grain_offset(0.0, LAP as f64 * 0.5)? } else { src.start()? }
                self.nodes.insert(id, Node { src, gain: g, pan: p });
                Ok(())
            };
            if let Err(e) = go() {
                crate::log(&format!("sound: {e:?}"));
            }
            if self.nodes.len() > 60 {
                // forget the oldest one-shots
                let old = id - 50;
                self.nodes.retain(|k, n| *k > old || n.src.loop_());
            }
        }
        fn set(&mut self, id: u32, gain: f32, pan: f32, t: f32) {
            if let Some(n) = self.nodes.get(&id) {
                let now = self.ctx.current_time();
                let _ = n.gain.gain().set_target_at_time(gain, now, t as f64 / 2.3);
                let _ = n.pan.pan().set_target_at_time(pan, now, 0.05);
            }
        }
        fn master(&mut self, gain: f32) {
            self.master.gain().set_value(gain * 0.9 / HEAD);
        }
    }
    pub fn open() -> Option<Box<dyn Out>> {
        let ctx = AudioContext::new().ok()?;
        let master = ctx.create_gain().ok()?;
        let lim = ctx.create_dynamics_compressor().ok()?;
        master.connect_with_audio_node(&lim).ok()?;
        lim.connect_with_audio_node(&ctx.destination()).ok()?;
        let _ = ctx.resume();
        // Safari only lets sound start inside a real tap or key press; phone calls stop it again
        if let Some(w) = web_sys::window() {
            let c = ctx.clone();
            let go = wasm_bindgen::closure::Closure::<dyn Fn()>::new(move || {
                let _ = c.resume();
            });
            for e in ["pointerup", "touchend", "click", "keydown"] {
                let _ = w.add_event_listener_with_callback(e, go.as_ref().unchecked_ref());
            }
            go.forget();
        }
        CTX.with_borrow_mut(|c| *c = Some(ctx.clone()));
        Some(Box::new(Web { ctx, master, nodes: HashMap::new() }))
    }
}

