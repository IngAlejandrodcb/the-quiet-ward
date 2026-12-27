//! Sound front end: loops that fade, one-shots, pan, gain and distance, over cpal or WebAudio.
//! To plug in the audio crate: `const SYNTH: Synth = |s, d, k| { let x = audio::synth(s, d, k); (x.l, x.r) };`
//! and `SEAMLESS = true`.
use std::collections::{HashMap, HashSet, VecDeque};
use std::sync::Arc;
use world::film::Sfx;
use world::*;

/// Makes a sound: left and right at 48 kHz. `dur` is only used by loops.
pub type Synth = fn(Sfx, f32, u32) -> (Vec<f32>, Vec<f32>);
pub const SYNTH: Synth = stub;
/// Loops from `SYNTH` already repeat without a seam.
const SEAMLESS: bool = false;
const RATE: f32 = 48000.0;
/// Length of loops, seconds, and of the seam where the end melts into the beginning.
const LOOP: f32 = 14.0;
const SEAM: f32 = if SEAMLESS { 0.0 } else { 1.5 };

pub struct Clip {
    pub l: Vec<f32>,
    pub r: Vec<f32>,
    pub looped: bool,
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
fn make((sfx, take): Take) -> Clip {
    let lp = is_loop(sfx);
    let (mut l, mut r) = SYNTH(sfx, if lp { LOOP + SEAM } else { 0.0 }, sfx as u32 * 16 + take as u32 + 1);
    if lp && !SEAMLESS {
        for c in [&mut l, &mut r] {
            let n = c.len();
            let s = ((SEAM * RATE) as usize).min(n / 3);
            for i in 0..s {
                let k = (i as f32 / s as f32 * std::f32::consts::FRAC_PI_2).sin_cos();
                c[i] = c[i] * k.0 + c[n - s + i] * k.1;
            }
            c.truncate(n - s);
        }
    }
    Clip { l, r, looped: lp }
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
    #[cfg(not(target_arch = "wasm32"))]
    maker: Option<(std::sync::mpsc::Sender<Take>, std::sync::mpsc::Receiver<(Take, Clip)>)>,
}
impl Sound {
    pub fn new() -> Sound {
        Sound { out: None, clips: HashMap::new(), waiting: HashSet::new(), queue: VecDeque::new(), voices: vec![], next: 1, ear: (Vec3::ZERO, Vec3::X), said: vec![], #[cfg(not(target_arch = "wasm32"))] maker: None }
    }
    /// Open the device. In the browser call this from a click.
    pub fn open(&mut self) {
        if self.out.is_none() {
            self.out = backend::open();
        }
    }
    pub fn ready(&self) -> bool {
        self.out.is_some()
    }
    fn need(&mut self, s: Take) {
        if self.out.is_some() && !self.clips.contains_key(&s) && self.waiting.insert(s) {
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
    /// Make sounds: on a thread natively, at most one per call in the browser.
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
        if let Some(s) = self.queue.pop_front() {
            self.waiting.remove(&s);
            self.clips.insert(s, Arc::new(make(s)));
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
        let Some(mut out) = self.out.take() else {
            self.voices.clear();
            return;
        };
        out.master(volume);
        for i in 0..self.voices.len() {
            let (g, p) = self.mix(&self.voices[i]);
            let v = &mut self.voices[i];
            match self.clips.get(&(v.sfx, v.take)) {
                Some(c) if !v.playing => {
                    v.playing = true;
                    if !c.looped {
                        v.left = c.l.len() as f32 / RATE;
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
        let stream = dev.build_output_stream(conf, move |out: &mut [f32], _: &cpal::OutputCallbackInfo| a.lock().unwrap().run(out, ch, step), |e| crate::log(&format!("sound: {e}")), None).ok()?;
        stream.play().ok()?;
        Some(Box::new(Dev { m, _stream: stream }))
    }
}

#[cfg(target_arch = "wasm32")]
mod backend {
    use super::*;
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
        bufs: HashMap<usize, AudioBuffer>,
    }
    impl Out for Web {
        fn start(&mut self, id: u32, c: &Arc<Clip>, gain: f32, pan: f32) {
            let mut go = || -> Result<(), wasm_bindgen::JsValue> {
                let key = Arc::as_ptr(c) as usize;
                if !self.bufs.contains_key(&key) {
                    let b = self.ctx.create_buffer(2, c.l.len().max(1) as u32, RATE)?;
                    b.copy_to_channel(&c.l, 0)?;
                    b.copy_to_channel(&c.r, 1)?;
                    self.bufs.insert(key, b);
                }
                let src = self.ctx.create_buffer_source()?;
                src.set_buffer(Some(&self.bufs[&key]));
                src.set_loop(c.looped);
                let g = self.ctx.create_gain()?;
                g.gain().set_value(gain);
                let p = self.ctx.create_stereo_panner()?;
                p.pan().set_value(pan);
                src.connect_with_audio_node(&g)?;
                g.connect_with_audio_node(&p)?;
                p.connect_with_audio_node(&self.master)?;
                src.start()?;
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
            self.master.gain().set_value(gain * 0.9);
        }
    }
    pub fn open() -> Option<Box<dyn Out>> {
        let ctx = AudioContext::new().ok()?;
        let master = ctx.create_gain().ok()?;
        let lim = ctx.create_dynamics_compressor().ok()?;
        master.connect_with_audio_node(&lim).ok()?;
        lim.connect_with_audio_node(&ctx.destination()).ok()?;
        let _ = ctx.resume();
        Some(Box::new(Web { ctx, master, nodes: HashMap::new(), bufs: HashMap::new() }))
    }
}

/// Stand-in sounds: shaped noise and a few sines, enough to judge timing.
fn stub(sfx: Sfx, dur: f32, seed: u32) -> (Vec<f32>, Vec<f32>) {
    use Sfx::*;
    // level, seconds (0 = dur), low-pass Hz, tone Hz, tone share, slow swell Hz
    let (g, sec, lp, hz, tone, swell) = match sfx {
        RainOutside => (0.20, 0.0, 5200.0, 0.0, 0.0, 0.05),
        RainInside => (0.10, 0.0, 900.0, 0.0, 0.0, 0.05),
        Wind => (0.30, 0.0, 260.0, 0.0, 0.0, 0.13),
        RoomTone | CorridorTone => (0.16, 0.0, 150.0, 48.0, 0.25, 0.08),
        WaterDrips => (0.10, 0.0, 500.0, 0.0, 0.0, 0.9),
        TvStatic => (0.12, 0.0, 7000.0, 0.0, 0.0, 0.7),
        LampBuzz | CleanHum => (0.06, 0.0, 400.0, 100.0, 0.8, 0.0),
        Drone => (0.30, 0.0, 120.0, 41.0, 0.7, 0.06),
        DroneHigh => (0.07, 0.0, 700.0, 622.0, 0.8, 0.21),
        Whispers => (0.10, 0.0, 3000.0, 0.0, 0.0, 1.7),
        HeartBeat => (0.70, 0.0, 70.0, 45.0, 0.6, 1.2),
        Breath | BreathRun => (0.10, 0.0, 1400.0, 0.0, 0.0, 0.45),
        GurneyRoll => (0.18, 0.0, 300.0, 0.0, 0.0, 3.0),
        Thunder => (0.8, 5.0, 110.0, 0.0, 0.0, 0.0),
        TorchClick | LampOn | LampOff | TvOff | TvOn => (0.35, 0.05, 4000.0, 900.0, 0.3, 0.0),
        TorchFlicker => (0.12, 0.12, 5000.0, 0.0, 0.0, 0.0),
        StepGrass => (0.18, 0.18, 1800.0, 0.0, 0.0, 0.0),
        StepWet => (0.22, 0.20, 2600.0, 0.0, 0.0, 0.0),
        StepTile | StepRun => (0.24, 0.12, 900.0, 120.0, 0.2, 0.0),
        DoorCreak => (0.20, 1.8, 900.0, 210.0, 0.7, 0.0),
        DoorSlam => (0.95, 1.2, 180.0, 55.0, 0.4, 0.0),
        WheelSqueak => (0.10, 0.6, 2000.0, 1450.0, 0.9, 0.0),
        Stinger => (0.40, 2.6, 900.0, 233.0, 0.6, 0.0),
        SubDrop => (0.80, 2.5, 60.0, 34.0, 0.8, 0.0),
        ReverseSwell => (0.30, 2.0, 700.0, 110.0, 0.5, 0.0),
        LampBurst => (0.45, 0.5, 6000.0, 0.0, 0.0, 0.0),
        Silence => (0.0, 0.1, 100.0, 0.0, 0.0, 0.0),
        _ => (0.22, 0.7, 1200.0, 180.0, 0.4, 0.0),
    };
    let n = ((if sec > 0.0 { sec } else { dur }) * RATE) as usize;
    let mut rng = world::noise::Rng::new(seed);
    let k = 1.0 - (-std::f32::consts::TAU * lp / RATE).exp();
    let boost = (0.35 / k).sqrt().min(9.0);
    let mut chan = |side: f32| -> Vec<f32> {
        let (mut a, mut b) = (0.0f32, 0.0f32);
        (0..n).map(|i| {
            let t = i as f32 / RATE;
            a += (rng.f() * 2.0 - 1.0 - a) * k;
            b += (a - b) * k;
            let s = (std::f32::consts::TAU * hz * t * (1.0 + 0.002 * side)).sin();
            let env = if sec == 0.0 { 1.0 - 0.6 * (0.5 + 0.5 * (std::f32::consts::TAU * swell * t + side).sin()) * (swell > 0.0) as u32 as f32 } else { let u = t / sec; (u * 60.0).min(1.0) * (1.0 - u).powi(2) };
            (b * boost * (1.0 - tone) + s * tone * 0.5) * env * g
        }).collect()
    };
    (chan(0.0), chan(1.0))
}
