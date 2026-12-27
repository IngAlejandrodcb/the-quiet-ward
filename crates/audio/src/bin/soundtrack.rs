//! Writes the soundtrack, or single sounds for listening and measuring.
//!
//!     soundtrack                                   out/film.wav from world::film::cues() (the stand-in sheet if that is empty)
//!     soundtrack out=out/short.wav cut=0-6,14-24   only these seconds of the film, crossfaded
//!     soundtrack test=1 length=60                  the stand-in sheet, first minute
//!     soundtrack one=DoorCreak dur=4 seed=2 out=out/creak.wav
//!     soundtrack all=out/sfx seed=1                every sound as its own file, with measurements
//!     soundtrack ir=out/ir                         the two rooms as impulse responses, left source and right source
use audio::{ALL, Space, Stereo, impulse, loud, mix_edit, sheet, spec, synth, wav};
use std::time::Instant;

fn save(path: &str, x: &Stereo) {
    if let Some(d) = std::path::Path::new(path).parent() {
        std::fs::create_dir_all(d).expect("cannot create the output folder");
    }
    std::fs::write(path, wav(x)).unwrap_or_else(|e| panic!("cannot write {path}: {e}"));
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let get = |k: &str| args.iter().find_map(|a| a.strip_prefix(k)?.strip_prefix('='));
    let num = |k: &str, d: f32| get(k).map_or(d, |v| v.parse().unwrap_or_else(|_| panic!("{k}= needs a number")));
    let seed = num("seed", 1.0) as u32;
    let t0 = Instant::now();
    if let Some(dir) = get("all") {
        println!("{:<13} {:>6} {:>7} {:>7} {:>7} {:>7}", "sound", "sec", "peak dB", "level", "target", "ms");
        for s in ALL {
            let t = Instant::now();
            let x = synth(s, num("dur", 0.0), seed);
            let ms = t.elapsed().as_millis();
            let sp = spec(s);
            let level = if sp.looped { loud::windows(&x, x.secs()).into_iter().fold(-120.0, f32::max) } else { loud::max_loudness(&x, 0.1) };
            println!("{:<13} {:>6.2} {:>7.1} {:>7.1} {:>7.1} {:>7}", format!("{s:?}"), x.secs(), 20.0 * x.peak().max(1e-9).log10(), level, sp.level, ms);
            save(&format!("{dir}/{s:?}.wav"), &x);
        }
        return;
    }
    if let Some(dir) = get("ir") {
        for s in [Space::Hall, Space::Room] {
            let [ll, lr, rl, rr] = impulse(s);
            save(&format!("{dir}/{s:?}_left.wav"), &Stereo { l: ll, r: lr });
            save(&format!("{dir}/{s:?}_right.wav"), &Stereo { l: rl, r: rr });
        }
        return;
    }
    if let Some(name) = get("one") {
        let s = *ALL.iter().find(|s| format!("{s:?}").eq_ignore_ascii_case(name)).unwrap_or_else(|| panic!("no sound called {name}"));
        save(get("out").unwrap_or("out/one.wav"), &synth(s, num("dur", 0.0), seed));
        return;
    }
    let mut cues = world::film::cues();
    let mut length = world::film::LENGTH;
    if cues.is_empty() || get("test").is_some() {
        println!("using the stand-in cue sheet");
        (cues, length) = (sheet::cues(), sheet::LENGTH);
    }
    let length = num("length", length);
    let ranges: Vec<(f32, f32)> = match get("cut") {
        Some(list) => list.split(',').map(|r| {
            let (a, b) = r.split_once('-').unwrap_or_else(|| panic!("cut= needs ranges like 0-6,14-24.5, not {r}"));
            let p = |s: &str| s.trim().parse::<f32>().unwrap_or_else(|_| panic!("bad time {s}"));
            assert!(p(b) > p(a), "range {r} is empty");
            (p(a), p(b))
        }).collect(),
        None => vec![(0.0, length)],
    };
    let x = mix_edit(&cues, &ranges);
    let out = get("out").unwrap_or("out/film.wav");
    save(out, &x);
    println!("{out}: {:.2} s, {:.1} LUFS, {:.2} dBTP, {} cues, {:.1} s to make", x.secs(), loud::integrated(&x), loud::true_peak(&x), cues.len(), t0.elapsed().as_secs_f32());
}
