//! Everything slow, cut into steps: textures, set building, packing, probe baking.
//! A thread runs the steps on the desktop; the browser runs a few of them every frame.
use crate::bake::Baker;
use crate::files;
use crate::geo::{self, Geo};
use std::collections::HashMap;
use web_time::{Duration, Instant};
use world::*;

/// A location, ready to be sent to the GPU.
pub struct Scene {
    pub name: String,
    pub set: Set,
    pub geo: Geo,
    pub bake: Baker,
}

/// Textures by id, shared between loads.
#[derive(Default)]
pub struct TexStore {
    pub sets: HashMap<u16, TexSet>,
}
impl TexStore {
    pub fn means(&self) -> Vec<Vec3> {
        T::ALL.iter().map(|t| self.sets.get(&(*t as u16)).map_or(Vec3::splat(0.5), |s| {
            let c = s.mips.last().unwrap().a[0];
            vec3(c[0] as f32, c[1] as f32, c[2] as f32).map(|v| world::tex::to_linear(v / 255.0))
        })).collect()
    }
}
/// The textures a set's materials need.
pub fn needs(set: &Set) -> Vec<T> {
    let lib = material::library();
    let mut mats: Vec<M> = set.meshes.iter().flat_map(|m| m.m.iter().copied()).collect();
    mats.sort_unstable();
    mats.dedup();
    let mut t: Vec<T> = mats.iter().flat_map(|m| {
        let l = &lib[*m as usize];
        [Some(l.tex), l.over.map(|o| o.tex)]
    }).flatten().collect();
    t.sort_unstable_by_key(|t| *t as u16);
    t.dedup();
    t
}

/// The set, or the game's own test room in its place (`WARD_DEMO=1`).
fn build_set(name: &str) -> Set {
    #[cfg(not(target_arch = "wasm32"))]
    if name == "demo" || std::env::var_os("WARD_DEMO").is_some() {
        return crate::demo::build();
    }
    sets::by_name(name)
}

fn tex_files(t: T) -> [String; 2] {
    ["c", "n"].map(|k| format!("tex/{}_{k}.jpg", t.name()))
}
/// A texture from its two files; `None` while they are not there.
fn packed_tex(t: T, half: &mut Option<Vec<u8>>) -> Option<Result<TexSet, String>> {
    let [c, n] = tex_files(t);
    if half.is_none() {
        match files::take(&c)? {
            Ok(b) => *half = Some(b),
            Err(e) => return Some(Err(e)),
        }
    }
    let n = files::take(&n)?;
    let c = half.take()?;
    Some(n.and_then(|n| crate::pack::read_tex(&c, &n)))
}

enum Stage {
    Build,
    Tex(Vec<T>),
    Pack,
    Bake,
    Done,
}
/// One location on its way in.
pub struct Load {
    name: String,
    stage: Stage,
    set: Option<Set>,
    geo: Option<Geo>,
    bake: Option<Baker>,
    /// Colour half of a texture whose other half is still on its way.
    half: Option<Vec<u8>>,
    tex_total: usize,
    probes: usize,
    /// Nothing to do until a file arrives.
    pub idle: bool,
    /// Finished textures not yet handed over.
    pub fresh: Vec<(T, TexSet)>,
    pub timing: Vec<(&'static str, Duration)>,
}

impl Load {
    pub fn new(name: &str, probes: usize) -> Load {
        Load { name: name.into(), stage: Stage::Build, set: None, geo: None, bake: None, half: None, tex_total: 0, probes, idle: false, fresh: vec![], timing: vec![] }
    }
    pub fn what(&self) -> &'static str {
        match &self.stage {
            Stage::Build => "building the rooms",
            Stage::Tex(_) => "peeling the paint",
            Stage::Pack => "moving the furniture",
            Stage::Bake => "letting in the dark",
            Stage::Done => "",
        }
    }
    pub fn progress(&self) -> f32 {
        match &self.stage {
            Stage::Build => 0.02,
            Stage::Tex(v) => 0.12 + 0.5 * (1.0 - v.len() as f32 / self.tex_total.max(1) as f32),
            Stage::Pack => 0.63,
            Stage::Bake => 0.7 + 0.3 * self.bake.as_ref().map_or(0.0, |b| b.progress()),
            Stage::Done => 1.0,
        }
    }
    fn time(&mut self, k: &'static str, d: Duration) {
        match self.timing.iter_mut().find(|t| t.0 == k) {
            Some(t) => t.1 += d,
            None => self.timing.push((k, d)),
        }
    }
    /// Do one piece of work. Returns the finished scene at the end.
    pub fn step(&mut self, store: &mut TexStore) -> Option<Scene> {
        let t0 = Instant::now();
        self.idle = false;
        match &mut self.stage {
            Stage::Build => {
                let set = match files::take(&format!("{}.ward", self.name)).map(|f| f.and_then(|b| crate::pack::read(&b))) {
                    Some(Ok(set)) => set,
                    Some(Err(e)) if cfg!(target_arch = "wasm32") => panic!("{}: {e}", self.name),
                    None if cfg!(target_arch = "wasm32") => {
                        self.idle = true;
                        return None;
                    }
                    _ => {
                        let mut set = build_set(&self.name);
                        crate::story::dress(&mut set, &self.name);
                        set
                    }
                };
                let mut need = needs(&set);
                need.retain(|t| !store.sets.contains_key(&(*t as u16)));
                need.iter().flat_map(|t| tex_files(*t)).for_each(|f| files::ask(&f));
                self.tex_total = need.len();
                self.set = Some(set);
                self.stage = Stage::Tex(need);
                self.time("build", t0.elapsed());
            }
            Stage::Tex(need) => {
                if need.is_empty() {
                    self.stage = Stage::Pack;
                    return None;
                }
                let t = need[0];
                let set = match packed_tex(t, &mut self.half) {
                    Some(Ok(s)) => s,
                    Some(Err(e)) if cfg!(target_arch = "wasm32") => panic!("{}: {e}", t.name()),
                    None if cfg!(target_arch = "wasm32") => {
                        self.idle = true;
                        return None;
                    }
                    _ => {
                        self.half = None;
                        TexSet::load(t)
                    }
                };
                need.remove(0);
                self.fresh.push((t, set.clone()));
                // only the smallest level is needed again on this side
                store.sets.insert(t as u16, TexSet { size: set.size, mips: vec![set.mips.last().unwrap().clone()] });
                self.time("textures", t0.elapsed());
            }
            Stage::Pack => {
                let set = self.set.as_mut().unwrap();
                let lib = material::library();
                let geo = geo::build(set, &lib);
                self.bake = Some(Baker::new(set, &geo.glows, geo.lo, geo.hi, &lib, &store.means(), self.probes));
                // the source meshes are not needed any more
                set.meshes = vec![];
                self.geo = Some(geo);
                self.stage = Stage::Bake;
                self.time("pack", t0.elapsed());
            }
            Stage::Bake => {
                let n = if cfg!(target_arch = "wasm32") { 24 } else { 100_000 };
                if self.bake.as_mut().unwrap().step(&self.geo.as_ref().unwrap().bvh, n) {
                    self.stage = Stage::Done;
                }
                self.time("bake", t0.elapsed());
            }
            Stage::Done => return Some(Scene { name: self.name.clone(), set: self.set.take()?, geo: self.geo.take()?, bake: self.bake.take()? }),
        }
        None
    }
}

/// Runs loads in the background and reports on them.
pub struct Loader {
    pub done: HashMap<String, Scene>,
    pub fresh: Vec<(T, TexSet)>,
    /// (location, step, 0..1)
    pub status: Option<(String, &'static str, f32)>,
    queue: Vec<String>,
    #[cfg(not(target_arch = "wasm32"))]
    link: Option<(std::sync::mpsc::Sender<String>, std::sync::mpsc::Receiver<Msg>)>,
    #[cfg(target_arch = "wasm32")]
    now: Option<Load>,
    #[cfg(target_arch = "wasm32")]
    store: TexStore,
    probes: usize,
}
#[cfg(not(target_arch = "wasm32"))]
enum Msg {
    Status(String, &'static str, f32),
    Tex(T, TexSet),
    Done(Box<Scene>, Vec<(&'static str, Duration)>),
}

impl Loader {
    pub fn new(probes: usize) -> Loader {
        Loader {
            done: HashMap::new(),
            fresh: vec![],
            status: None,
            queue: vec![],
            #[cfg(not(target_arch = "wasm32"))]
            link: None,
            #[cfg(target_arch = "wasm32")]
            now: None,
            #[cfg(target_arch = "wasm32")]
            store: TexStore::default(),
            probes,
        }
    }
    /// Ask for a location. Loading order is request order.
    pub fn want(&mut self, name: &str) {
        if self.done.contains_key(name) || self.queue.iter().any(|q| q == name) {
            return;
        }
        self.queue.push(name.into());
        files::ask(&format!("{name}.ward"));
        #[cfg(not(target_arch = "wasm32"))]
        {
            let probes = self.probes;
            let (tx, _) = self.link.get_or_insert_with(|| {
                let (tx, jobs) = std::sync::mpsc::channel::<String>();
                let (out, rx) = std::sync::mpsc::channel();
                std::thread::spawn(move || {
                    let mut store = TexStore::default();
                    for name in jobs {
                        let mut l = Load::new(&name, probes);
                        loop {
                            let r = l.step(&mut store);
                            for (t, s) in l.fresh.drain(..) {
                                let _ = out.send(Msg::Tex(t, s));
                            }
                            if let Some(s) = r {
                                let _ = out.send(Msg::Done(Box::new(s), std::mem::take(&mut l.timing)));
                                break;
                            }
                            if out.send(Msg::Status(name.clone(), l.what(), l.progress())).is_err() {
                                return;
                            }
                        }
                    }
                });
                (tx, rx)
            });
            let _ = tx.send(name.into());
        }
    }
    pub fn busy(&self) -> bool {
        !self.queue.is_empty()
    }
    fn finish(&mut self, s: Scene, timing: &[(&'static str, Duration)]) {
        crate::log(&format!(
            "{}: {} tris, {} draws, {} probes; {}",
            s.name,
            s.geo.triangles,
            s.geo.items.len(),
            s.bake.grid.len(),
            timing.iter().map(|t| format!("{} {:.2?}", t.0, t.1)).collect::<Vec<_>>().join(", ")
        ));
        self.queue.retain(|q| *q != s.name);
        self.status = None;
        self.done.insert(s.name.clone(), s);
    }
    /// Collect results; in the browser also work for about `ms`.
    #[cfg(not(target_arch = "wasm32"))]
    pub fn poll(&mut self, _ms: f32) {
        let Some((_, rx)) = &self.link else { return };
        let mut msgs = vec![];
        loop {
            match rx.try_recv() {
                Ok(m) => msgs.push(m),
                Err(std::sync::mpsc::TryRecvError::Empty) => break,
                Err(_) => crate::fail("The rooms could not be loaded. The data files may be damaged: unzip the download again."),
            }
        }
        for m in msgs {
            match m {
                Msg::Status(n, w, p) => self.status = Some((n, w, p)),
                Msg::Tex(t, s) => self.fresh.push((t, s)),
                Msg::Done(s, t) => self.finish(*s, &t),
            }
        }
    }
    #[cfg(target_arch = "wasm32")]
    pub fn poll(&mut self, ms: f32) {
        let t0 = Instant::now();
        while t0.elapsed().as_secs_f32() * 1000.0 < ms {
            if self.now.is_none() {
                match self.queue.first() {
                    Some(q) => self.now = Some(Load::new(q, self.probes)),
                    None => return,
                }
            }
            let mut l = self.now.take().unwrap();
            let r = l.step(&mut self.store);
            let idle = l.idle;
            self.fresh.append(&mut l.fresh);
            self.status = Some((l.name.clone(), l.what(), l.progress()));
            match r {
                Some(s) => self.finish(s, &l.timing),
                None => self.now = Some(l),
            }
            if idle {
                return;
            }
        }
    }
}
