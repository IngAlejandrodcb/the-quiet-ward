//! Shoots, develops and joins the film. `film` alone prints the options.
//!
//! One thread traces, the other denoises, steadies, finishes and encodes, so neither waits for the other's serial
//! parts. Everything a frame shows depends only on its number: segments can be rendered in any order, by several
//! processes (`part=`), and stopped at any time.
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::{Arc, mpsc};
use std::time::Instant;
use tracer::denoise::Denoiser;
use tracer::post::{Eye, Info, Post};
use tracer::temporal::{Temporal, View};
use tracer::*;
use world::film::{FPS, LENGTH, Shot};
use world::*;

const USAGE: &str = "\
film render from=0 to=180 w=1280 h=720 spp=8 jobs=<threads> out=out/segments
            also gi=1 (samples that follow bounced light, 0 = all) fog= bounces= warm=8 crf=14 preset=medium part=1/2 force=1
            whole 2 s segments; finished ones are skipped, so run it again to resume
film still  t=30 out=out/still.png            one finished 1920x1080 frame
            try things on it: glitch= fade= white= text=... exposure= rain= dust= torch=
film tv     t=30 snow=0.1 out=out/tv.png      what the CRT would show, seen by the shot's own camera
film sheet  n=24 out=out/sheet.png            contact sheet; from= to= or times=1,2.5,.. w= h= spp= cols=
film mux    dir=out/segments wav=out/film.wav out=out/the-quiet-ward.mp4      wav=none for silent, partial=1
            joins without loss; crf=20 encodes again for a smaller file
film cut    list=0-6,14-18.5,... wav=out/cut.wav out=out/teaser.mp4           list=@file also works
film check  mode=still,walk,pan,whip,lamp,torch,move ref=96 out=out/check     measures the temporal filter";

/// Frames per segment file (2 s).
const SEG: u32 = 48;
/// How far back the light meter looks when it starts in the middle of a shot, in frames.
const MEMORY: u32 = 144;

type Res<T> = Result<T, String>;

/// key=value arguments; the last one of a kind counts.
struct Args(Vec<String>);
impl Args {
    fn get(&self, k: &str) -> Option<&str> {
        self.0.iter().rev().find_map(|s| s.strip_prefix(k)?.strip_prefix('='))
    }
    fn num(&self, k: &str, d: f32) -> Res<f32> {
        self.get(k).map_or(Ok(d), |s| s.parse().map_err(|_| format!("{k}={s} is not a number")))
    }
    fn opts(&self, w: f32, h: f32, spp: f32) -> Res<Opts> {
        let d = Opts::default();
        let o = Opts { w: self.num("w", w)? as usize, h: self.num("h", h)? as usize, spp: self.num("spp", spp)? as u32, bounces: self.num("bounces", d.bounces as f32)? as u32, gi: self.num("gi", 1.0)? as u32, fog: self.num("fog", d.fog as f32)? as u32, ..d };
        if o.w < 16 || o.h < 16 || o.spp == 0 { Err("w, h or spp is too small".into()) } else { Ok(o) }
    }
}

fn total() -> u32 {
    (LENGTH * FPS).round() as u32
}
fn shot(n: u32) -> Shot {
    film::at(n as f32 / FPS)
}
/// `FILM_TIMES=1` prints what each step of a frame costs.
fn lap(t: &mut Instant, what: &str) {
    static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    if *ON.get_or_init(|| std::env::var_os("FILM_TIMES").is_some()) {
        eprintln!("  {what:9} {:7.0} ms", t.elapsed().as_secs_f32() * 1e3);
    }
    *t = Instant::now();
}
/// First frame of the shot that `n` belongs to, looking back at most `max` frames.
fn shot_start(n: u32, max: u32) -> u32 {
    let s = shot(n);
    (0..=max.min(n)).take_while(|b| { let p = shot(n - b); p.cut == s.cut && p.set == s.set }).last().map_or(n, |b| n - b)
}

/// A traced frame on its way to the lab.
struct Take {
    index: u32,
    shot: Shot,
    next: Option<Camera>,
    env: Env,
    ev: f32,
    /// None: black frame.
    buf: Option<Buffers>,
}

/// The renderer's side: one set at a time, the light meter and the closed-circuit camera.
struct Stage {
    tx: Arc<shade::Textures>,
    set: Option<(&'static str, Tracer, bool)>,
    opts: Opts,
    eye: Eye,
    /// Last metered frame.
    metered: Option<u32>,
    dn: Option<Denoiser>,
}
impl Stage {
    fn new(opts: Opts) -> Stage {
        Stage { tx: Arc::new(shade::Textures::load()), set: None, opts, eye: Eye::default(), metered: None, dn: None }
    }
    fn load(&mut self, name: &'static str) {
        if self.set.as_ref().is_some_and(|s| s.0 == name) {
            return;
        }
        self.set = None; // free the old one first
        self.metered = None;
        let mut tr = Tracer::new(sets::by_name(name), self.tx.clone());
        let tv = tr.set.meshes.iter().any(|m| m.m.iter().any(|m| self.tx.mats[*m as usize].kind == Kind::Screen));
        if tv {
            tr.screen = Some(post::crt(&[], 0, 0, 0.0, 1.0));
        }
        self.set = Some((name, tr, tv));
    }
    /// Exposure for frame `n`. Metered on tiny renders of its own, so it does not depend on where rendering began.
    fn expose(&mut self, n: u32, s: &Shot) -> f32 {
        let Some((name, tr, _)) = &mut self.set else { return 1.0 };
        let start = shot_start(n, MEMORY);
        let mut meter = |eye: &mut Eye, k: u32, f: &Frame, dt: f32| {
            tr.pose(f);
            let o = Opts { w: 120, h: 68, spp: 3, gi: 0, fog: 2, bounces: 1, shutter: 0.0, seed: k };
            eye.step(name, post::meter(&post::composite(&render(tr, f, None, &o)), o.w, o.h), dt)
        };
        if self.metered.is_none_or(|m| m + 1 != n || start == n) {
            // run the meter in from the start of the shot
            self.eye.reset();
            for k in (start..n).step_by(3) {
                meter(&mut self.eye, k, &shot(k).frame, 3.0 / FPS);
            }
        }
        self.metered = Some(n);
        meter(&mut self.eye, n, &s.frame, 1.0 / FPS)
    }
    fn shoot(&mut self, n: u32) -> Take {
        let s = shot(n);
        if s.set.is_empty() {
            self.metered = None;
            return Take { index: n, shot: s, next: None, env: Env::default(), ev: 1.0, buf: None };
        }
        let mut clock = Instant::now();
        self.load(s.set);
        lap(&mut clock, "load");
        let ev = self.expose(n, &s);
        lap(&mut clock, "meter");
        // the camera a frame later, for motion blur; at the end of a shot, where it was heading
        let same = |k: u32| Some(shot(k)).filter(|q| q.cut == s.cut && q.set == s.set).map(|q| q.frame.cam);
        let next = (n + 1 < total()).then(|| same(n + 1)).flatten().or_else(|| n.checked_sub(1).and_then(same).map(|p| p.lerp(&s.frame.cam, 2.0)));
        let seed = n.wrapping_mul(0x9e37).wrapping_add(11);
        let Some((_, tr, tv)) = &mut self.set else { unreachable!("a set was just loaded") };
        if *tv {
            let (mut px, mut w, mut h) = (vec![], 0, 0);
            if let Some(m) = &s.monitor {
                // the closed-circuit camera sees its own version of the room
                let o = Opts { w: 176, h: 132, spp: self.opts.spp.max(4), fog: 3, seed, ..self.opts };
                tr.pose(m);
                let mut b = render(tr, m, None, &o);
                if self.dn.is_none() {
                    self.dn = Denoiser::new();
                }
                if let Some(d) = &mut self.dn {
                    d.run(&mut b);
                }
                (px, w, h) = (post::composite(&b), o.w, o.h);
            }
            let snow = if px.is_empty() { 1.0 } else { s.snow }.max(s.look.glitch * 0.8);
            tr.screen = Some(post::crt(&px, w, h, n as f32 / FPS, snow));
        }
        lap(&mut clock, "monitor");
        tr.pose(&s.frame);
        lap(&mut clock, "pose");
        let b = render(tr, &s.frame, next.as_ref(), &Opts { seed, ..self.opts });
        lap(&mut clock, "trace");
        Take { index: n, env: tr.set.env, shot: s, next, ev, buf: Some(b) }
    }
}

/// The other side: denoise, steady, finish.
struct Lab {
    dn: Option<Denoiser>,
    tm: Temporal,
    set: &'static str,
    post: Post,
}
impl Lab {
    fn new(w: usize, h: usize) -> Lab {
        Lab { dn: Denoiser::new(), tm: Temporal::new(), set: "", post: Post::new(w, h) }
    }
    /// Finished RGB, or nothing for a warm-up frame that only feeds the temporal filter.
    fn develop(&mut self, t: Take, keep: bool) -> Option<Vec<u8>> {
        let Take { index, shot, next, env, ev, mut buf } = t;
        if self.set != shot.set || buf.is_none() {
            self.tm.reset();
            self.set = shot.set;
        }
        let mut clock = Instant::now();
        if let Some(b) = &mut buf {
            if let Some(raw) = self.dn.as_mut().and_then(|d| d.run(b)) {
                lap(&mut clock, "denoise");
                self.tm.run(&raw, b, View::new(&shot.frame, next.as_ref(), self.post.shutter, shot.cut));
            }
        }
        lap(&mut clock, "steady");
        let px = keep.then(|| self.post.frame(buf.as_ref(), &Info { frame: &shot.frame, next: next.as_ref(), env: &env, look: &shot.look, ev, index }));
        lap(&mut clock, "finish");
        px
    }
}

/// ffmpeg reading raw frames; the file gets its real name only when it is complete.
struct Reel {
    child: Child,
    tmp: PathBuf,
    path: PathBuf,
}
impl Reel {
    fn open(path: &Path, w: usize, h: usize, crf: &str, preset: &str) -> Res<Reel> {
        let tmp = path.with_extension(format!("{}.part.mp4", std::process::id()));
        let child = Command::new("ffmpeg")
            .args(["-y", "-loglevel", "error", "-f", "rawvideo", "-pix_fmt", "rgb24", "-s", &format!("{w}x{h}"), "-r", &FPS.to_string(), "-i", "-"])
            .args(["-vf", "scale=in_range=full:out_range=tv:out_color_matrix=bt709:flags=lanczos+accurate_rnd+full_chroma_int,format=yuv420p"])
            .args(["-c:v", "libx264", "-profile:v", "high", "-preset", preset, "-crf", crf, "-g", &SEG.to_string(), "-aq-mode", "3"])
            .args(BT709)
            .args(["-video_track_timescale", "24000", "-an"])
            .arg(&tmp)
            .stdin(Stdio::piped())
            .spawn()
            .map_err(|e| format!("ffmpeg: {e}"))?;
        Ok(Reel { child, tmp, path: path.into() })
    }
    fn put(&mut self, px: &[u8]) -> Res<()> {
        self.child.stdin.as_mut().ok_or("ffmpeg has no input")?.write_all(px).map_err(|e| format!("ffmpeg stopped: {e}"))
    }
    fn close(mut self) -> Res<()> {
        drop(self.child.stdin.take());
        let s = self.child.wait().map_err(|e| format!("ffmpeg: {e}"))?;
        if !s.success() {
            return Err(format!("ffmpeg failed ({s}) on {}", self.path.display()));
        }
        std::fs::rename(&self.tmp, &self.path).map_err(|e| format!("{}: {e}", self.path.display()))
    }
}
const BT709: [&str; 8] = ["-color_primaries", "bt709", "-color_trc", "bt709", "-colorspace", "bt709", "-color_range", "tv"];

/// Remove what renderers that were killed left behind.
fn sweep(dir: &Path) {
    for e in std::fs::read_dir(dir).into_iter().flatten().flatten() {
        let name = e.file_name().to_string_lossy().into_owned();
        let pid = name.strip_suffix(".part.mp4").and_then(|s| s.rsplit_once('.')).map(|s| s.1.to_string());
        if pid.is_some_and(|p| p.parse::<u32>().is_ok() && Path::new("/proc/self").exists() && !Path::new("/proc").join(p).exists()) {
            let _ = std::fs::remove_file(e.path());
        }
    }
}
fn seg_path(dir: &Path, k: u32) -> PathBuf {
    dir.join(format!("seg-{k:04}.mp4"))
}
fn mkdir(d: &Path) -> Res<()> {
    std::fs::create_dir_all(d).map_err(|e| format!("{}: {e}", d.display()))
}

enum Job {
    Open(u32),
    Frame(Box<Take>, bool),
    Close,
}

fn render_film(a: &Args) -> Res<()> {
    let o = a.opts(1280.0, 720.0, 8.0)?;
    let (ow, oh) = (a.num("ow", 1920.0)? as usize, a.num("oh", 1080.0)? as usize);
    let warm = a.num("warm", 8.0)? as u32;
    let dir = PathBuf::from(a.get("out").unwrap_or("out/segments"));
    let (crf, preset) = (a.get("crf").unwrap_or("14"), a.get("preset").unwrap_or("medium"));
    mkdir(&dir)?;
    sweep(&dir);
    // a directory holds one version of the film
    let note = format!("{}x{} spp {} gi {} fog {} bounces {} to {ow}x{oh} crf {crf}\n", o.w, o.h, o.spp, o.gi, o.fog, o.bounces);
    let force = a.num("force", 0.0)? > 0.0;
    let settings = dir.join("settings.txt");
    match std::fs::read_to_string(&settings) {
        Ok(s) if s != note && !force => return Err(format!("{} was made with other settings ({}); choose another out= or say force=1", dir.display(), s.trim())),
        _ => std::fs::write(&settings, &note).map_err(|e| format!("{}: {e}", settings.display()))?,
    }
    let (first, last) = ((a.num("from", 0.0)? * FPS / SEG as f32) as u32, ((a.num("to", LENGTH)?.min(LENGTH) * FPS / SEG as f32).ceil() as u32).min(total().div_ceil(SEG)));
    let (part, parts) = match a.get("part") {
        Some(p) => p.split_once('/').and_then(|(i, n)| Some((i.parse::<u32>().ok()?, n.parse::<u32>().ok()?))).filter(|(i, n)| (1..=*n).contains(i)).ok_or("part= looks like 1/3")?,
        None => (1, 1),
    };
    let todo: Vec<u32> = (first..last).filter(|k| k % parts == part - 1 && (force || !seg_path(&dir, *k).exists())).collect();
    let frames = |k: u32| k * SEG..((k + 1) * SEG).min(total());
    let all: u32 = todo.iter().map(|k| frames(*k).len() as u32).sum();
    eprintln!("{} of {} segments to render, {all} frames", todo.len(), last.saturating_sub(first));
    if todo.is_empty() {
        return Ok(());
    }
    let t0 = Instant::now();
    let (tx, rx) = mpsc::sync_channel::<Job>(1);
    std::thread::scope(|sc| {
        let lab = sc.spawn(|| -> Res<()> {
            let rx = rx; // dropped on error, which stops the renderer
            let mut lab = Lab::new(ow, oh);
            let (mut reel, mut done) = (None::<Reel>, 0u32);
            for job in rx {
                match job {
                    Job::Open(k) => reel = Some(Reel::open(&seg_path(&dir, k), ow, oh, crf, preset)?),
                    Job::Frame(t, keep) => {
                        let n = t.index;
                        if let (Some(px), Some(r)) = (lab.develop(*t, keep), &mut reel) {
                            r.put(&px)?;
                            done += 1;
                            if done % 8 == 0 || done == all {
                                let rate = done as f32 / t0.elapsed().as_secs_f32();
                                let left = ((all - done) as f32 / rate) as u32;
                                eprintln!("frame {n} ({:.1} s)  {done}/{all}  {:.1} frames/min  {}:{:02}:{:02} left", n as f32 / FPS, rate * 60.0, left / 3600, left / 60 % 60, left % 60);
                            }
                        }
                    }
                    Job::Close => {
                        if let Some(r) = reel.take() {
                            r.close()?;
                        }
                    }
                }
            }
            Ok(())
        });
        let mut stage = Stage::new(o);
        let mut at = u32::MAX; // frame the lab's history stands at
        'film: for k in todo {
            let r = frames(k);
            let lead = if at == r.start { r.start } else { shot_start(r.start, warm) };
            if tx.send(Job::Open(k)).is_err() {
                break;
            }
            for n in lead..r.end {
                if tx.send(Job::Frame(Box::new(stage.shoot(n)), n >= r.start)).is_err() {
                    break 'film;
                }
            }
            at = r.end;
            if tx.send(Job::Close).is_err() {
                break;
            }
        }
        drop(tx);
        lab.join().map_err(|_| "the lab thread panicked".to_string())?
    })
}

/// One finished frame, after the frames before it that the temporal filter needs.
fn still(a: &Args) -> Res<()> {
    let n = ((a.num("t", 0.0)? * FPS).round() as u32).min(total() - 1);
    let (w, h) = (a.num("ow", 1920.0)? as usize, a.num("oh", 1080.0)? as usize);
    let (mut stage, mut lab) = (Stage::new(a.opts(1280.0, 720.0, 8.0)?), Lab::new(w, h));
    for k in shot_start(n, a.num("warm", 8.0)? as u32)..n {
        lab.develop(stage.shoot(k), false);
    }
    let mut t = stage.shoot(n);
    let l = &mut t.shot.look;
    (l.glitch, l.fade, l.white, l.exposure) = (a.num("glitch", l.glitch)?, a.num("fade", l.fade)?, a.num("white", l.white)?, a.num("exposure", l.exposure)?);
    (t.env.rain, t.env.dust) = (a.num("rain", t.env.rain)?, a.num("dust", t.env.dust)?);
    if let Some(s) = a.get("text") {
        // leaked, but this is a command that ends here
        let lines = s.split('/').enumerate().map(|(i, s)| (&*Box::leak(s.trim().to_string().into_boxed_str()), if i == 0 { 0.075 } else { 0.042 }, 0.46 + 0.10 * i as f32, 1.0));
        l.text.extend(lines);
    }
    let px = lab.develop(t, true).unwrap_or_default();
    save(a.get("out").unwrap_or("out/still.png"), w, h, &px)
}

/// The CRT picture on its own.
fn tv(a: &Args) -> Res<()> {
    let t = a.num("t", 0.0)?;
    let mut stage = Stage::new(Opts { shutter: 0.0, ..a.opts(176.0, 132.0, 8.0)? });
    let mut take = stage.shoot(((t * FPS) as u32).min(total() - 1));
    // the picture itself where the film has a station
    if let (Some(_), Some((_, tr, _))) = (&take.shot.monitor, &stage.set) {
        if let Some((w, h, px)) = &tr.screen {
            let px: Vec<u8> = px.iter().flat_map(|c| [c.x, c.y, c.z].map(|v| (tex::to_srgb(v.min(1.0)) * 255.0) as u8)).collect();
            return save(a.get("out").unwrap_or("out/tv.png"), *w, *h, &px);
        }
    }
    let Some(b) = &mut take.buf else { return Err("nothing to see at that time".into()) };
    if let Some(mut d) = Denoiser::new() {
        d.run(b);
    }
    let (w, h, px) = post::crt(&post::composite(b), b.w, b.h, t, a.num("snow", 0.08)?);
    let px: Vec<u8> = px.iter().flat_map(|c| [c.x, c.y, c.z].map(|v| (tex::to_srgb(v.min(1.0)) * 255.0) as u8)).collect();
    save(a.get("out").unwrap_or("out/tv.png"), w, h, &px)
}

fn sheet(a: &Args) -> Res<()> {
    let o = a.opts(384.0, 216.0, 6.0)?;
    let times: Vec<f32> = a.get("times").map_or(vec![], |s| s.split(',').filter_map(|x| x.parse().ok()).collect());
    let n = if times.is_empty() { (a.num("n", 24.0)? as usize).max(1) } else { times.len() };
    let cols = (a.num("cols", (n as f32 * 1.3).sqrt().ceil())? as usize).clamp(1, n);
    let (from, to) = (a.num("from", 0.0)?, a.num("to", LENGTH)?);
    let (mut stage, mut lab) = (Stage::new(Opts { ..o }), Lab::new(o.w, o.h));
    const GAP: usize = 4;
    let (sw, sh) = (cols * (o.w + GAP) + GAP, n.div_ceil(cols) * (o.h + GAP) + GAP);
    let mut out = vec![12u8; sw * sh * 3];
    for i in 0..n {
        let t = times.get(i).copied().unwrap_or(from + (to - from) * (i as f32 + 0.5) / n as f32);
        let mut take = stage.shoot(((t * FPS) as u32).min(total() - 1));
        // time in the corner; leaked, but this is a command that ends here
        take.shot.look.text.push((Box::leak(format!("{t:.1}").into_boxed_str()), 0.07, 0.94, 0.8));
        let px = lab.develop(take, true).unwrap_or_default();
        let (x0, y0) = (GAP + i % cols * (o.w + GAP), GAP + i / cols * (o.h + GAP));
        for (y, row) in px.chunks_exact(o.w * 3).enumerate() {
            let p = ((y0 + y) * sw + x0) * 3;
            out[p..p + row.len()].copy_from_slice(row);
        }
        eprintln!("{}/{n}", i + 1);
    }
    save(a.get("out").unwrap_or("out/sheet.png"), sw, sh, &out)
}

// ---- joining -------------------------------------------------------------------------------------------------

/// Write a concat list for segments `r` and return its path.
fn reel_list(dir: &Path, name: &str, r: std::ops::Range<u32>) -> Res<PathBuf> {
    let mut s = String::new();
    for k in r {
        let p = seg_path(dir, k);
        let p = p.canonicalize().map_err(|_| format!("{} is missing; run film render again", p.display()))?;
        s += &format!("file '{}'\n", p.display().to_string().replace('\'', "'\\''"));
    }
    let p = dir.join(name);
    std::fs::write(&p, s).map_err(|e| format!("{}: {e}", p.display()))?;
    Ok(p)
}
/// Run ffmpeg into a temporary file and rename it.
fn ffmpeg(c: &mut Command, out: &Path) -> Res<()> {
    mkdir(out.parent().unwrap_or(Path::new(".")))?;
    let tmp = out.with_extension("part.mp4");
    let s = c.arg(&tmp).status().map_err(|e| format!("ffmpeg: {e}"))?;
    if !s.success() {
        return Err(format!("ffmpeg failed ({s})"));
    }
    std::fs::rename(&tmp, out).map_err(|e| format!("{}: {e}", out.display()))?;
    println!("{}", out.display());
    Ok(())
}
/// Sound track option: a file that exists, or none by request.
fn wav<'a>(a: &'a Args, default: &'a str) -> Res<Option<&'a str>> {
    match a.get("wav").unwrap_or(default) {
        "none" => Ok(None),
        p if Path::new(p).exists() => Ok(Some(p)),
        p => Err(format!("no sound at {p}; make it first, or say wav=none")),
    }
}
/// The encoder overshoots on loud noise, so leave it room: a crackle would spoil the scares.
const AAC: [&str; 8] = ["-c:a", "aac", "-b:a", "320k", "-ar", "48000", "-af", "alimiter=limit=0.708:level=disabled:attack=3:release=80"];

fn mux(a: &Args) -> Res<()> {
    let dir = PathBuf::from(a.get("dir").unwrap_or("out/segments"));
    let mut n = total().div_ceil(SEG);
    if a.num("partial", 0.0)? > 0.0 {
        n = (0..n).take_while(|k| seg_path(&dir, *k).exists()).count() as u32;
    }
    let list = reel_list(&dir, "film.txt", 0..n)?;
    let mut c = Command::new("ffmpeg");
    c.args(["-y", "-loglevel", "error", "-f", "concat", "-safe", "0", "-i"]).arg(list);
    if let Some(w) = wav(a, "out/film.wav")? {
        c.args(["-i", w, "-map", "0:v", "-map", "1:a"]).args(AAC);
    }
    let secs = (n * SEG).min(total()) as f32 / FPS;
    match a.get("crf") {
        // grain is dear: a second pass over the joined film makes a file that is easier to send
        Some(crf) => c.args(["-c:v", "libx264", "-profile:v", "high", "-preset", a.get("preset").unwrap_or("slow"), "-crf", crf, "-maxrate", "20M", "-bufsize", "30M", "-pix_fmt", "yuv420p", "-aq-mode", "3"]).args(BT709),
        None => c.args(["-c:v", "copy"]),
    };
    c.args(["-t", &secs.to_string(), "-movflags", "+faststart"]);
    ffmpeg(&mut c, Path::new(a.get("out").unwrap_or("out/the-quiet-ward.mp4")))
}

fn cut(a: &Args) -> Res<()> {
    let dir = PathBuf::from(a.get("dir").unwrap_or("out/segments"));
    let list = a.get("list").ok_or("say which parts: list=0-6,14-18.5")?;
    let list = match list.strip_prefix('@') {
        Some(f) => std::fs::read_to_string(f).map_err(|e| format!("{f}: {e}"))?,
        None => list.to_string(),
    };
    let mut parts = vec![];
    for s in list.split([',', '\n']).map(str::trim).filter(|s| !s.is_empty()) {
        let r = s.split_once('-').and_then(|(a, b)| Some((a.trim().parse::<f32>().ok()?, b.trim().parse::<f32>().ok()?)));
        let (x, y) = r.map(|(a, b)| ((a * FPS).round() as u32, ((b * FPS).round() as u32).min(total()))).filter(|(a, b)| a < b).ok_or(format!("{s} is not a range of seconds like 14-18.5"))?;
        parts.push((x, y));
    }
    // every part reads only the segments it needs, so any order works
    let mut c = Command::new("ffmpeg");
    c.args(["-y", "-loglevel", "error"]);
    let mut graph = String::new();
    for (i, (x, y)) in parts.iter().enumerate() {
        let (s0, s1) = (x / SEG, y.div_ceil(SEG));
        c.args(["-f", "concat", "-safe", "0", "-i"]).arg(reel_list(&dir, &format!("cut-{i}.txt"), s0..s1)?);
        graph += &format!("[{i}:v]trim=start_frame={}:end_frame={},setpts=PTS-STARTPTS[v{i}];", x - s0 * SEG, y - s0 * SEG);
    }
    graph += &(0..parts.len()).map(|i| format!("[v{i}]")).collect::<String>();
    graph += &format!("concat=n={}:v=1:a=0[v]", parts.len());
    let sound = wav(a, "out/cut.wav")?;
    if let Some(w) = sound {
        c.args(["-i", w]);
    }
    c.args(["-filter_complex", &graph, "-map", "[v]"]);
    if sound.is_some() {
        c.args(["-map", &format!("{}:a", parts.len())]).args(AAC);
    }
    let n: u32 = parts.iter().map(|(x, y)| y - x).sum();
    c.args(["-c:v", "libx264", "-profile:v", "high", "-preset", a.get("preset").unwrap_or("slow"), "-crf", a.get("crf").unwrap_or("16"), "-maxrate", "20M", "-bufsize", "30M", "-pix_fmt", "yuv420p", "-aq-mode", "3"]).args(BT709);
    c.args(["-t", &(n as f32 / FPS).to_string(), "-movflags", "+faststart"]);
    ffmpeg(&mut c, Path::new(a.get("out").unwrap_or("out/teaser.mp4")))
}

// ---- helpers and measurements --------------------------------------------------------------------------------

fn save(path: &str, w: usize, h: usize, px: &[u8]) -> Res<()> {
    if let Some(d) = std::path::Path::new(path).parent() {
        std::fs::create_dir_all(d).map_err(|e| format!("{path}: {e}"))?;
    }
    image::save_buffer(path, px, w as u32, h as u32, image::ColorType::Rgb8).map_err(|e| format!("{path}: {e}"))
}

/// Mean absolute difference in 8-bit codes: whole picture, and where the first is darker than 40.
fn mad(a: &[u8], b: &[u8]) -> (f32, f32) {
    let (mut s, mut d, mut n) = (0.0, 0.0, 0.0);
    for (x, y) in a.iter().zip(b) {
        let e = x.abs_diff(*y) as f32;
        s += e;
        if *x < 40 {
            d += e;
            n += 1.0;
        }
    }
    (s / a.len() as f32, d / f32::max(n, 1.0))
}

/// Measure the temporal filter on the test set: flicker of a still camera, and error against a clean reference
/// for moves that could smear.
fn check(a: &Args) -> Res<()> {
    let (w, h, spp, n) = (a.num("w", 640.0)? as usize, a.num("h", 360.0)? as usize, a.num("spp", 6.0)? as u32, a.num("n", 12.0)? as u32);
    let ev = a.num("ev", 4.0)?;
    let clean = a.num("ref", 96.0)? as u32;
    let dir = a.get("out").unwrap_or("out/check");
    const DN: &str = "the check needs the denoiser";
    let mut tr = Tracer::new(sets::by_name("test"), Arc::new(shade::Textures::load()));
    let mut dn = Denoiser::new().ok_or(DN)?;
    for mode in a.get("mode").unwrap_or("still,walk,pan,whip,lamp,torch,move").split(',') {
        let at = |i: u32| -> Frame {
            let t = i as f32 / film::FPS;
            let yaw = match mode {
                "pan" => (t - 0.3) * 0.9,
                "whip" => (t - 0.45) * 5.0,
                _ => 0.0,
            };
            let z = if mode == "walk" { t * 1.4 } else { 0.0 };
            let bob = if mode == "walk" { (t * 11.0).sin() * 0.02 } else { 0.0 };
            let eye = vec3(0.0, 1.62 + bob, -0.6 - z);
            let mut cam = Camera::look(eye, eye + vec3(yaw.sin() * 5.4, -0.32, -yaw.cos() * 5.4), 62.0);
            cam.aperture = 0.0;
            let last = i + 1 >= n;
            let torch = Torch { pos: cam.pos + cam.rot * vec3(0.16, -0.22, -0.1), dir: cam.fwd(), level: if mode == "torch" && last { 0.0 } else { 1.0 } };
            let levels = if mode == "lamp" && last { vec![("bulb".to_string(), 0.0)] } else { vec![] };
            let moves = if mode == "move" { vec![("bulb".to_string(), geom::at(-0.6 + t * 1.5, 1.4, -4.0))] } else { vec![] };
            Frame { cam, torch, moves, shows: vec![], levels, ripple: vec![], time: 0.0, fog_mul: 1.0 }
        };
        let blur = matches!(mode, "walk" | "pan" | "whip");
        let (mut tm, mut last, mut flick, mut runs) = (Temporal::new(), None::<(Vec<u8>, Vec<u8>)>, [0.0; 4], 0.0);
        for i in 0..n {
            let (f, next) = (at(i), at(i + 1).cam);
            let next = blur.then_some(&next);
            tr.pose(&f);
            let o = Opts { w, h, spp, seed: 1000 + i, ..Default::default() };
            let mut b = render(&tr, &f, next, &o);
            let raw = dn.run(&mut b).ok_or(DN)?;
            let before = post::simple(&post::composite(&b), ev);
            tm.run(&raw, &mut b, View::new(&f, next, o.shutter, 0));
            let after = post::simple(&post::composite(&b), ev);
            if let Some((p, q)) = &last {
                if i > n / 2 {
                    let (x, y) = (mad(p, &before), mad(q, &after));
                    flick = [flick[0] + x.0, flick[1] + x.1, flick[2] + y.0, flick[3] + y.1];
                    runs += 1.0;
                }
            }
            last = Some((before, after));
        }
        let (before, after) = last.ok_or("n is 0")?;
        if mode == "still" {
            let [x, dx, y, dy] = flick.map(|v| v / f32::max(runs, 1.0));
            println!("{mode:6} flicker, 8-bit codes: {x:.3} -> {y:.3} ({:.1}x); dark areas {dx:.3} -> {dy:.3} ({:.1}x)", x / y, dx / dy);
        }
        let f = at(n - 1);
        let next = at(n).cam;
        tr.pose(&f);
        let mut b = render(&tr, &f, blur.then_some(&next), &Opts { w, h, spp: clean, fog: 48, seed: 7, ..Default::default() });
        dn.run(&mut b).ok_or(DN)?;
        let truth = post::simple(&post::composite(&b), ev);
        let (x, y) = (mad(&truth, &before), mad(&truth, &after));
        println!("{mode:6} error against {clean} spp: {:.3} -> {:.3}; dark areas {:.3} -> {:.3}", x.0, y.0, x.1, y.1);
        let gap = |p: &[u8]| p.iter().zip(&truth).map(|(a, b)| (128 + (*a as i32 - *b as i32) * 6).clamp(0, 255) as u8).collect::<Vec<_>>();
        for (n, p) in [("before", &before), ("after", &after), ("truth", &truth), ("diff-before", &gap(&before)), ("diff-after", &gap(&after))] {
            save(&format!("{dir}/{mode}-{n}.png"), w, h, p)?;
        }
    }
    Ok(())
}

fn main() {
    let mut a: Vec<String> = std::env::args().skip(1).collect();
    let cmd = if a.is_empty() { String::new() } else { a.remove(0) };
    let a = Args(a);
    let run = || -> Res<()> {
        let jobs = a.num("jobs", 0.0)? as usize;
        rayon::ThreadPoolBuilder::new().num_threads(jobs).build_global().map_err(|e| e.to_string())?;
        match cmd.as_str() {
            "render" => render_film(&a),
            "still" => still(&a),
            "tv" => tv(&a),
            "sheet" => sheet(&a),
            "mux" => mux(&a),
            "cut" => cut(&a),
            "check" => check(&a),
            _ => Err(USAGE.into()),
        }
    };
    if let Err(e) = run() {
        eprintln!("{e}");
        std::process::exit(1);
    }
}
