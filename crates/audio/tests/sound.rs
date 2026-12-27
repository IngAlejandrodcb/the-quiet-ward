//! Measurements that stand in for ears.
use audio::*;
use world::film::{Cue, Sfx};

const LOOPS: usize = 16;

/// Every sound once, at natural length (loops shortened to keep the test quick).
fn all(seed: u32) -> Vec<(Sfx, Stereo)> {
    dsp::par(ALL.len(), |i| (ALL[i], synth(ALL[i], if spec(ALL[i]).looped { 5.0 } else { 0.0 }, seed)))
}

#[test]
fn list_is_complete() {
    assert!(ALL.iter().enumerate().all(|(i, s)| *s as usize == i));
    assert_eq!(*ALL.last().unwrap(), Sfx::Silence);
    assert_eq!(ALL.iter().filter(|s| spec(**s).looped).count(), LOOPS);
}

#[test]
fn clean_and_level() {
    for seed in [1, 7] {
        for (s, x) in all(seed) {
            if s == Sfx::Silence {
                assert_eq!(x.peak(), 0.0);
                continue;
            }
            assert!(x.l.iter().chain(&x.r).all(|v| v.is_finite()), "{s:?} is not finite");
            assert!(x.peak() < 0.9, "{s:?} peaks at {}", x.peak());
            let dc = |c: &[f32]| (c.iter().map(|v| *v as f64).sum::<f64>() / c.len() as f64).abs();
            assert!(dc(&x.l).max(dc(&x.r)) < 1e-3, "{s:?} has an offset");
            let sp = spec(s);
            let level = if sp.looped { loud::max_loudness(&x, x.secs()) } else { loud::max_loudness(&x, 0.1) };
            assert!((level - sp.level).abs() < 2.5, "{s:?} is at {level:.1}, wanted {:.1}", sp.level);
        }
    }
}

/// A step where the loop closes would stand out in the second difference.
#[test]
fn loops_close() {
    for (s, x) in all(3).iter().filter(|(s, _)| spec(*s).looped) {
        for c in [&x.l, &x.r] {
            let n = c.len();
            let d = |i: usize| (c[(i + 1) % n] - 2.0 * c[i % n] + c[(i + n - 1) % n]).abs();
            let seam = (n - 3..n + 3).map(d).fold(0.0, f32::max);
            let mut rest: Vec<f32> = (0..n / 6).map(|k| (k * 6..k * 6 + 6).map(d).fold(0.0, f32::max)).collect();
            rest.sort_by(f32::total_cmp);
            assert!(seam <= rest[rest.len() * 999 / 1000] * 1.5 + 1e-5, "{s:?} clicks at the seam: {seam} against {}", rest[rest.len() / 2]);
        }
    }
}

/// Everything that is not a loop has to begin and end in silence, `ReverseSwell` within three milliseconds.
#[test]
fn one_shots_end() {
    for (s, x) in all(4).iter().filter(|(s, _)| !spec(*s).looped) {
        let n = x.len();
        assert!(x.l[0].abs() + x.r[0].abs() < 0.02 * x.peak() + 1e-6, "{s:?} starts with a step");
        assert!(x.l[n - 1].abs() + x.r[n - 1].abs() < 0.004 * x.peak() + 1e-6, "{s:?} is cut off at the end");
    }
}

#[test]
fn takes_repeat_and_differ() {
    for s in ALL.into_iter().filter(|s| *s != Sfx::Silence) {
        let d = if spec(s).looped { 2.0 } else { 0.0 };
        let (a, b, c) = (synth(s, d, 5), synth(s, d, 5), synth(s, d, 6));
        assert!(a == b, "{s:?} is not deterministic");
        // same event, different take: the waveforms must not match
        let e = |x: &Stereo| x.l.iter().map(|v| (v * v) as f64).sum::<f64>();
        let dot: f64 = a.l.iter().zip(&c.l).map(|(p, q)| (p * q) as f64).sum();
        assert!(dot / (e(&a) * e(&c)).sqrt() < 0.93, "{s:?} hardly changes with the seed");
    }
}

/// Lengths from odd callers must not break anything.
#[test]
fn odd_lengths() {
    for s in ALL {
        for d in [0.01, 0.4, 1.23] {
            let x = synth(s, d, 1);
            assert!(!x.is_empty() && x.l.iter().chain(&x.r).all(|v| v.is_finite()) && x.peak() < 0.9, "{s:?} at {d} s");
        }
    }
}

/// True peak by another road than the limiter's own meter: 16 times oversampling through the FFT.
fn peak16(x: &Stereo) -> f32 {
    const N: usize = 1 << 13;
    let (small, big) = (dsp::Fft::new(N), dsp::Fft::new(16 * N));
    let mut most = 0.0f32;
    for c in [&x.l, &x.r] {
        for i in (0..c.len().saturating_sub(N)).step_by(N / 2) {
            let (mut re, mut im) = (c[i..i + N].to_vec(), vec![0.0; N]);
            if re.iter().all(|v| v.abs() < 0.7) {
                continue;
            }
            small.run(&mut re, &mut im);
            let (mut a, mut b) = (vec![0.0; 16 * N], vec![0.0; 16 * N]);
            for k in 0..N {
                let j = if k < N / 2 { k } else { 15 * N + k };
                (a[j], b[j]) = (re[k], im[k]);
            }
            big.run(&mut b, &mut a);
            // the edges of a block see its wrapped neighbour
            most = a[4 * N..12 * N].iter().fold(most, |m, v| m.max(v.abs() / N as f32));
        }
    }
    20.0 * most.max(1e-9).log10()
}

/// Hiss and high tones have the largest peaks between the samples: the limiter has to see those as well.
#[test]
fn limiter_holds() {
    for (seed, f, tone) in [(1, 15000.0, 0.0), (2, 9000.0, 11990.0), (3, 6000.0, 15625.0)] {
        let mut r = world::noise::Rng::new(seed);
        let mut x = Stereo::new(48000);
        x.map(|t, _, _| { let s = (std::f32::consts::TAU * tone * t + 0.8).sin(); (dsp::white(&mut r) * 1.6 + s, dsp::white(&mut r) * 1.6 + s) });
        dsp::lowpass(&mut x.l, f);
        dsp::lowpass(&mut x.r, f);
        for (what, y) in [("limit", { let mut y = x.clone(); loud::limit(&mut y, -1.0); y }), ("limit_known", { let mut y = x.clone(); loud::limit_known(&mut y, &loud::envelope(&x), -1.0); y })] {
            let (p, q) = (peak16(&y), loud::true_peak(&y));
            assert!(p <= -1.0 && p > -1.8, "{what}, noise {seed}: {p} dBTP");
            assert!((p - q).abs() < 0.12, "the meter reads {q}, the peak is {p}");
        }
    }
}

fn first(sec: f32) -> Vec<Cue> {
    sheet::cues().into_iter().filter(|c| c.t < sec).collect()
}

#[test]
fn mix_meets_the_target() {
    let x = mix(&first(62.0), 62.0);
    assert_eq!(x.len(), 62 * 48000);
    assert!(x.l.iter().chain(&x.r).all(|v| v.is_finite()));
    let (l, p) = (loud::integrated(&x), loud::true_peak(&x));
    assert!((l - mix::TARGET).abs() < 0.6, "{l} LUFS");
    let p16 = peak16(&x);
    assert!(p <= mix::CEILING && p16 <= mix::CEILING, "{p} dBTP, really {p16}");
    assert!(p16 > mix::CEILING - 1.0, "the limiter is never reached: {p16}");
    // hush before the scare, then the scare
    let m = loud::windows(&x, 0.4);
    let at = |t: f32| m[(t / 0.025) as usize];
    assert!(at(57.5) < -33.0, "the hush is at {}", at(57.5));
    assert!(at(58.1) > at(57.5) + 20.0);
    assert!(mix(&first(9.0), 9.0) == mix(&first(9.0), 9.0), "the mix is not deterministic");
}

/// A shorter version has the right length and no hard cut in a steady bed.
#[test]
fn edits_crossfade() {
    let bed = [Cue { t: 0.0, sfx: Sfx::RainOutside, dur: 40.0, gain: 1.0, pan: 0.0 }, Cue { t: 9.0, sfx: Sfx::DoorCreak, dur: 0.0, gain: 1.0, pan: 0.3 }];
    let x = mix_edit(&bed, &[(4.0, 10.0), (20.0, 26.5)]);
    assert_eq!(x.len(), dsp::sm(12.5));
    let w = loud::windows(&x, 0.1);
    let jump = |t: f32| (w[(t / 0.025) as usize] - w[((t - 0.15) / 0.025) as usize]).abs();
    assert!((56..64).all(|k| jump(k as f32 * 0.1) < 3.0), "the bed jumps at the cut");
    assert!(mix(&[], 2.0).peak() < 1e-9);
    assert!(mix(&[], 0.0).is_empty());
}
