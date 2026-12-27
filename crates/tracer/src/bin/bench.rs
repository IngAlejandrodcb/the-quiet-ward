//! Speed and noise bench: a derelict hall with about 1.5 M triangles of clutter, instances and thin geometry.
//!
//!     RAYON_NUM_THREADS=1 bench view=torch,lamps,water w=320 h=180 spp=8 save=dir ref=dir png=dir
//!
//! Prints CPU seconds, and against `ref` (raw float frames written earlier with `save`): mean ratio,
//! relative MSE before and after the denoiser, and efficiency 1 / (error * time).
use std::sync::Arc;
use tracer::*;
use world::geom::*;
use world::noise::Rng;
use world::*;

/// Iron bed with a sprung wire mesh and a rumpled sheet.
fn bed(r: &mut Rng) -> Mesh {
    let mut m = Mesh::new();
    for z in [-0.95, 0.95f32] {
        let h = if z < 0.0 { 1.05 } else { 0.8 };
        let c = bend(&[vec3(-0.44, 0.0, z), vec3(-0.44, h, z), vec3(0.44, h, z), vec3(0.44, 0.0, z)], 0.16, 8);
        m.tube(&c, 0.017, 14, M::Enamel);
        for i in 0..7 {
            let x = -0.33 + i as f32 * 0.11;
            m.tube(&[vec3(x, 0.32, z), vec3(x + r.range(-0.01, 0.01), h * 0.6, z), vec3(x, h, z)], 0.006, 10, M::Enamel);
        }
        m.tube(&[vec3(-0.44, 0.32, z), vec3(0.44, 0.32, z)], 0.012, 10, M::Rust);
    }
    for x in [-0.44, 0.44f32] {
        m.tube(&[vec3(x, 0.32, -0.95), vec3(x, 0.32, 0.95)], 0.015, 10, M::Rust);
    }
    for i in 0..24 {
        let z = -0.9 + i as f32 * 0.078;
        m.tube(&curve(&[vec3(-0.43, 0.32, z), vec3(0.0, 0.29, z), vec3(0.43, 0.32, z)], 4), 0.0015, 5, M::Steel);
    }
    let mut s = Mesh::new();
    s.quad(vec3(-0.46, 0.0, 0.92), vec3(0.92, 0.0, 0.0), vec3(0.0, 0.0, -1.84), 0.02, M::Sheet);
    let seed = r.u();
    s.deform(|p| {
        let k = noise::fbm3(p * vec3(4.0, 1.0, 2.0), 4, seed) - 0.5;
        vec3(p.x, 0.44 + k * 0.16 - 0.3 * (p.x.abs() - 0.36).max(0.0), p.z)
    });
    m.add(&s, Affine3A::IDENTITY);
    m
}

fn chair(r: &mut Rng) -> Mesh {
    let mut m = Mesh::new();
    m.bevel_box(vec3(-0.2, 0.43, -0.2), vec3(0.2, 0.46, 0.2), 0.012, M::WoodDark);
    for (x, z) in [(-0.17, -0.17), (0.17, -0.17), (-0.17, 0.17), (0.17, 0.17f32)] {
        let top = if z < 0.0 { 0.92 } else { 0.44 };
        m.tube(&curve(&[vec3(x * 1.15, 0.0, z * 1.2), vec3(x, 0.4, z), vec3(x, top, z * 1.1)], 8), 0.014, 12, M::WoodDark);
    }
    for i in 0..5 {
        let x = -0.14 + 0.07 * i as f32;
        m.tube(&[vec3(x, 0.46, -0.17), vec3(x + r.range(-0.008, 0.008), 0.9, -0.187)], 0.007, 10, M::WoodDark);
    }
    m.bevel_box(vec3(-0.19, 0.84, -0.2), vec3(0.19, 0.93, -0.17), 0.01, M::WoodDark);
    m
}

/// Low, dense rubble: paper, flakes, crumbs, cable.
fn clutter(r: &mut Rng, m: &mut Mesh, n: usize) {
    let mut crumb = Mesh::new();
    crumb.sphere(Vec3::ZERO, 1.0, 8, M::Plaster);
    for _ in 0..n {
        let (x, z) = (r.range(-4.9, 4.9), r.range(-13.9, 0.3));
        match r.below(10) {
            0 => {
                let mut p = Mesh::new();
                p.quad(vec3(-0.1, 0.0, 0.15), vec3(0.21, 0.0, 0.0), vec3(0.0, 0.0, -0.3), 0.06, M::Paper);
                let (a, b) = (r.range(0.0, 0.05), r.range(5.0, 14.0));
                p.deform(|p| p + Vec3::Y * (0.004 + a * (0.5 + 0.5 * (p.x * b + p.z * 7.0).sin())));
                m.add(&p, at_yaw(x, 0.0, z, r.range(0.0, 6.3)));
            }
            1..=5 => {
                let s = vec3(r.range(0.004, 0.03), r.range(0.002, 0.012), r.range(0.004, 0.03));
                let mut c = crumb.clone();
                let k = r.u();
                c.deform(|p| p * (0.6 + 0.8 * noise::vnoise3(p * 1.7, k)));
                let q = Quat::from_rotation_y(r.range(0.0, 6.3));
                m.add(&c.painted([M::Plaster, M::FlakeGreen, M::FlakeCream, M::WoodDark][r.below(4)]), Affine3A::from_scale_rotation_translation(s, q, vec3(x, s.y * 0.5, z)));
            }
            _ => {
                let q = Quat::from_euler(EulerRot::YXZ, r.range(0.0, 6.3), r.range(-0.5, 0.5), r.range(-0.5, 0.5));
                let s = r.range(0.01, 0.05);
                m.add(&crumb, Affine3A::from_scale_rotation_translation(vec3(s, 0.0015, s * 0.7), q, vec3(x, 0.012, z)));
            }
        }
    }
}

fn hall() -> Set {
    let mut r = Rng::new(9);
    let mut s = Set::new(Env::default());
    let (w, h, l) = (5.0, 3.6, 14.0);
    let mut m = Mesh::new();
    m.quad(vec3(-w, 0.0, 0.5), vec3(6.0, 0.0, 0.0), vec3(0.0, 0.0, -l), 0.5, M::Lino);
    m.quad(vec3(1.0, 0.0, 0.5), vec3(w - 1.0, 0.0, 0.0), vec3(0.0, 0.0, -l), 0.5, M::FloorTile);
    m.quad(vec3(-w, h, 0.5 - l), vec3(2.0 * w, 0.0, 0.0), vec3(0.0, 0.0, l), 0.5, M::Ceiling);
    for (y0, y1, a) in [(0.0, 1.3, M::PaintGreen), (1.3, h, M::PaintCream)] {
        m.quad(vec3(-w, y0, 0.5), vec3(0.0, 0.0, -l), vec3(0.0, y1 - y0, 0.0), 0.5, a);
        m.quad(vec3(w, y0, 0.5 - l), vec3(0.0, 0.0, l), vec3(0.0, y1 - y0, 0.0), 0.5, a);
        m.quad(vec3(-w, y0, 0.5 - l), vec3(2.0 * w, 0.0, 0.0), vec3(0.0, y1 - y0, 0.0), 0.5, a);
        m.quad(vec3(w, y0, 0.5), vec3(-2.0 * w, 0.0, 0.0), vec3(0.0, y1 - y0, 0.0), 0.5, a);
    }
    // tank of black water with an iron rim
    m.bevel_box(vec3(1.6, 0.0, -5.6), vec3(3.6, 0.55, -5.5), 0.02, M::Enamel);
    m.bevel_box(vec3(1.6, 0.0, -3.1), vec3(3.6, 0.55, -3.0), 0.02, M::Enamel);
    m.bevel_box(vec3(1.6, 0.0, -5.6), vec3(1.7, 0.55, -3.0), 0.02, M::Enamel);
    m.bevel_box(vec3(3.5, 0.0, -5.6), vec3(3.6, 0.55, -3.0), 0.02, M::Enamel);
    m.quad(vec3(1.7, 0.48, -3.1), vec3(1.8, 0.0, 0.0), vec3(0.0, 0.0, -2.4), 0.5, M::Water);
    m.sphere(vec3(0.6, 0.3, -3.4), 0.3, 48, M::Chrome);
    // pipes and hanging cable
    for _ in 0..10 {
        let x = -4.8 + r.range(0.0, 9.6);
        m.tube(&bend(&[vec3(x, h - 0.12, 0.4), vec3(x, h - 0.12, -9.0), vec3(x, 0.1, -9.0 - r.range(0.0, 4.0))], 0.15, 8), r.range(0.015, 0.05), 20, M::Rust);
    }
    for _ in 0..60 {
        let a = vec3(r.range(-w, w), h, r.range(-13.0, 0.0));
        let b = a + vec3(r.range(-1.5, 1.5), 0.0, r.range(-1.5, 1.5));
        let mid = (a + b) * 0.5 - Vec3::Y * r.range(0.2, 1.2);
        m.tube(&curve(&[a, mid, b], 24), 0.004, 8, M::Rubber);
    }
    // dry weeds: thin blades
    for _ in 0..22000 {
        let (x, z) = (r.range(-4.9, -3.2), r.range(-13.0, 0.0));
        let (yaw, hh) = (r.range(0.0, 6.3), r.range(0.05, 0.4));
        let d = vec3(yaw.sin(), 0.0, yaw.cos());
        let side = vec3(d.z, 0.0, -d.x) * 0.003;
        let (mut p, mut v) = (vec3(x, 0.0, z), Vec3::Y);
        let mut prev = [m.vert(p - side, d, Vec2::ZERO), m.vert(p + side, d, Vec2::ZERO)];
        for k in 1..=6 {
            p += v * hh / 6.0;
            v = (v + d * 0.25).normalize();
            let t = 1.0 - k as f32 / 6.5;
            let q = [m.vert(p - side * t, d, vec2(0.0, k as f32 * 0.05)), m.vert(p + side * t, d, vec2(0.006, k as f32 * 0.05))];
            m.tri(prev[0], prev[1], q[1], M::Grass);
            m.tri(prev[0], q[1], q[0], M::Grass);
            prev = q;
        }
    }
    clutter(&mut r, &mut m, 26000);
    s.place(m, Affine3A::IDENTITY);
    // instances
    let beds: Vec<_> = (0..4).map(|_| bed(&mut r)).map(|m| s.mesh(m)).collect();
    let chairs: Vec<_> = (0..4).map(|_| chair(&mut r)).map(|m| s.mesh(m)).collect();
    for i in 0..12 {
        let x = if i % 2 == 0 { -2.6 } else { -0.4 };
        s.actor(&format!("bed{i}"), beds[i % 4], at_yaw(x + r.range(-0.1, 0.1), 0.0, -2.6 - (i / 2) as f32 * 1.9, r.range(-0.12, 0.12) + 1.57));
    }
    for i in 0..220 {
        let (x, z) = (r.range(-4.5, 4.7), r.range(-13.2, -6.2));
        let y = (i as f32 / 220.0).powi(2) * 1.3;
        let q = Quat::from_euler(EulerRot::YXZ, r.range(0.0, 6.3), if y > 0.2 { r.range(-1.5, 1.5) } else { 0.0 }, 0.0);
        s.actor(&format!("chair{i}"), chairs[i % 4], xf(vec3(x, y, z), q, 1.0));
    }
    let mut g = Mesh::new();
    g.quad(vec3(-0.5, 0.0, 0.0), vec3(1.0, 0.0, 0.0), vec3(0.0, 1.2, 0.0), 0.5, M::Glass);
    let id = s.mesh(g);
    s.actor("pane", id, at_yaw(-1.7, 0.8, -1.9, 0.5)).vis = vis::NO_SHADOW;
    let mut f = Mesh::new();
    f.lathe(&[(0.0, 0.0), (0.22, 0.0), (0.16, 0.9), (0.2, 1.35), (0.07, 1.5), (0.11, 1.65), (0.0, 1.8)], 40, M::ClothDark);
    let id = s.mesh(f);
    s.actor("ghost", id, at(2.6, 0.0, -7.2)).vis = vis::MIRROR_ONLY;
    // lamps down the hall, some dead
    let mut b = Mesh::new();
    b.sphere(Vec3::ZERO, 0.06, 16, M::BulbWarm);
    let id = s.mesh(b);
    for i in 0..8 {
        let (x, z) = (if i % 2 == 0 { -2.4 } else { 2.4 }, -1.5 - 1.6 * i as f32);
        let n = format!("lamp{i}");
        let o = s.actor(&n, id, at(x, 2.9, z));
        o.glow = n.clone();
        o.vis = vis::NO_SHADOW;
        s.light(&n, LightKind::Point { radius: 0.06 }, vec3(x, 2.9, z), Vec3::NEG_Y, vec3(1.6, 1.0, 0.5), 0.0);
    }
    s.light("moon", LightKind::Rect { u: vec3(0.0, 0.0, 0.9), v: vec3(0.0, 0.7, 0.0) }, vec3(4.9, 2.2, -4.5), Vec3::NEG_X, vec3(0.10, 0.15, 0.22) * 2.0, 1.0);
    s
}

fn view(name: &str) -> Frame {
    let (eye, to, torch, lamps) = match name {
        "torch" => (vec3(0.4, 1.62, 0.2), vec3(-0.8, 0.8, -6.0), 1.0, 0.0),
        "lamps" => (vec3(-3.9, 1.7, 0.2), vec3(1.0, 0.7, -8.0), 0.0, 1.0),
        "water" => (vec3(2.4, 1.5, -1.6), vec3(2.6, 0.5, -5.2), 1.0, 0.3),
        "moon" => (vec3(-1.5, 1.6, 0.2), vec3(1.2, 1.0, -7.0), 0.0, 0.0),
        // the plain corridor
        _ => (vec3(0.0, 1.62, -0.6), vec3(0.0, 1.3, -6.0), 1.0, 1.0),
    };
    let cam = Camera::look(eye, to, 62.0);
    let r = cam.rot;
    let torch = Torch { pos: cam.pos + r * vec3(0.16, -0.22, -0.1), dir: (r * vec3(-0.02, 0.0, -1.0)).normalize(), level: torch };
    let levels = (0..8).map(|i| (format!("lamp{i}"), if i % 3 == 1 { 0.0 } else { lamps })).collect();
    Frame { cam, torch, moves: vec![], shows: vec![], levels, ripple: vec![(vec3(2.6, 0.48, -4.2), 0.9, 0.6)], time: 1.0, fog_mul: 1.0 }
}

/// CPU seconds of this process, user mode, all threads.
fn cpu() -> f64 {
    let s = std::fs::read_to_string("/proc/self/stat").unwrap_or_default();
    s.rsplit(')').next().and_then(|s| s.split_whitespace().nth(11)?.parse::<f64>().ok()).unwrap_or(0.0) / 100.0
}

/// Nanoseconds per ray of the bare tree: camera rays, torch shadow rays, diffuse bounces, their shadow rays.
fn rays(set: &Set, f: &Frame) {
    use bvh::*;
    let mut flat = Mesh::new();
    let mut inst = vec![];
    let mut blas: Vec<Blas> = set.meshes.iter().map(|_| Blas::new(&[])).collect();
    let tris = |m: &Mesh| m.t.iter().map(|t| t.map(|i| m.v[i as usize].p)).collect::<Vec<_>>();
    let place = |b: usize, x: Affine3A, vis: u8| Inst { blas: b, to_local: x.inverse(), to_world: x, vis, glow: 1.0, has_light: false };
    for o in &set.objects {
        if o.dynamic {
            blas[o.mesh] = Blas::new(&tris(&set.meshes[o.mesh]));
            inst.push(place(o.mesh, o.xf, o.vis));
        } else {
            flat.add(&set.meshes[o.mesh], o.xf);
        }
    }
    let c = cpu();
    blas.push(Blas::new(&tris(&flat)));
    let b = cpu() - c;
    inst.push(place(blas.len() - 1, Affine3A::IDENTITY, vis::ALL));
    let top = Tlas::new(&inst, &blas);
    let mut r = Rng::new(5);
    let shadow = |o: Vec3, to: Vec3| Ray { o, d: (to - o).normalize(), tmin: 1e-4, tmax: o.distance(to) - 2e-3 };
    let set = |name: &str, rays: Vec<Ray>, any: bool, mask: u8| -> Vec<Vec3> {
        // best of several passes over small chunks: other processes disturb the clock
        let rays: Vec<(Ray, u8)> = rays.into_iter().map(|r| (r, mask)).collect();
        for batch in [false, true] {
        let (mut hits, mut n, mut ns) = (vec![], 0, 0.0);
        for part in rays.chunks(1024) {
            let mut best = f64::MAX;
            let mut out = vec![Hit { t: 0.0, u: 0.0, v: 0.0, prim: 0, inst: u32::MAX }; part.len()];
            for k in 0..25 {
                let c = std::time::Instant::now();
                if batch {
                    let r: Vec<Ray> = part.iter().map(|r| r.0).collect();
                    let mut h = [Hit { t: 0.0, u: 0.0, v: 0.0, prim: 0, inst: 0 }; 16];
                    for r in r.chunks(16) {
                        let m = if any { top.bundle::<true>(&inst, &blas, r, mask, &mut h) } else { top.bundle::<false>(&inst, &blas, r, mask, &mut h) };
                        n += m.count_ones() as usize;
                        for (i, r) in r.iter().enumerate() {
                            if k == 0 && !any && m >> i & 1 == 1 {
                                hits.push(r.o + r.d * (h[i].t - 2e-3));
                            }
                        }
                    }
                } else {
                for (a, mask) in part {
                    if any {
                        n += top.blocked(&inst, &blas, a, *mask) as usize;
                    } else if let Some(h) = top.hit(&inst, &blas, a, *mask) {
                        n += 1;
                        if k == 0 {
                            hits.push(a.o + a.d * (h.t - 2e-3));
                        }
                    }
                }
                }
                best = best.min(c.elapsed().as_nanos() as f64);
            }
            ns += best;
        }
        print!("  {name} {:4.0} ns ({:2.0}% hit)", ns / rays.len() as f64, 100.0 * n as f64 / (25 * rays.len()) as f64);
        if batch { return hits; }
        }
        vec![]
    };
    print!("build {b:.2} s ");
    // eight samples in each of two neighbouring 720p pixels, for a scatter of such pairs
    let eye: Vec<Ray> = (0..8192usize)
        .flat_map(|i| {
            let (x, y) = (i * 37 % 640 * 2, i / 12);
            (0..16).map(move |k| (x as f32 + (k / 8) as f32 + 0.123 * k as f32 % 1.0, y as f32 + 0.377 * k as f32 % 1.0))
        })
        .map(|(x, y)| render::cam_ray(&f.cam, 1280, 720, x, y, (0.0, 0.0)))
        .collect();
    let p = set("eye", eye, false, vis::CAMERA);
    set("torch", p.iter().map(|p| shadow(*p, f.torch.pos)).collect(), true, vis::SHADOW);
    let mut dir = || vec3(r.gauss(), r.gauss(), r.gauss()).normalize_or(Vec3::Y);
    let g = set("bounce", p.iter().map(|p| Ray { o: *p, d: dir(), tmin: 0.0, tmax: 1e5 }).collect(), false, vis::GI);
    set("shadow", g.iter().map(|p| shadow(*p, f.torch.pos)).collect(), true, vis::SHADOW);
    println!();
}

fn rel_mse(a: &[Vec3], b: &[Vec3]) -> f64 {
    let floor = 0.02 * (b.iter().map(|c| render::lum(*c)).sum::<f32>() / b.len() as f32);
    let e = |a: &Vec3, b: &Vec3| ((*a - *b).length_squared() / (render::lum(*b) + floor).powi(2)).min(100.0) as f64;
    a.iter().zip(b).map(|(a, b)| e(a, b)).sum::<f64>() / a.len() as f64
}

fn main() {
    let a: Vec<String> = std::env::args().skip(1).collect();
    let get = |k: &str| a.iter().find_map(|s| s.strip_prefix(&format!("{k}=")));
    let num = |k: &str, d: f32| get(k).and_then(|s| s.parse().ok()).unwrap_or(d);
    if num("rays", 0.0) > 0.0 {
        let s = hall();
        return (0..num("rays", 0.0) as u32).for_each(|_| ["torch", "lamps"].iter().for_each(|v| rays(&s, &view(v))));
    }
    let tx = Arc::new(shade::Textures::load());
    let o = Opts { w: num("w", 320.0) as usize, h: num("h", 180.0) as usize, spp: num("spp", 8.0) as u32, seed: num("seed", 0.0) as u32, fog: num("fog", 6.0) as u32, ..Default::default() };
    let mut dn = if num("dn", 1.0) > 0.0 { denoise::Denoiser::new() } else { None };
    let mut heavy = None;
    for v in get("view").unwrap_or("torch,lamps,water,moon,test").split(',') {
        let mut plain;
        let t = if v == "test" {
            plain = Tracer::new(sets::test(), tx.clone());
            &mut plain
        } else {
            heavy.get_or_insert_with(|| {
                let (s, c) = (hall(), cpu());
                let t = Tracer::new(s, tx.clone());
                eprintln!("hall: {} triangles, build {:.2} s cpu", t.triangles(), cpu() - c);
                t
            })
        };
        let f = view(v);
        t.pose(&f);
        let c = cpu();
        let n = num("reps", 1.0) as u32;
        let mut b = render(t, &f, None, &o);
        for _ in 1..n {
            b = render(t, &f, None, &o);
        }
        let c = (cpu() - c) / n as f64;
        let raw = post::composite(&b);
        let mut out = format!("{v:6} {c:7.2} s cpu");
        let clean = dn.as_mut().and_then(|d| d.run(&mut b)).map(|_| post::composite(&b));
        if let Some(d) = get("save") {
            let bytes: Vec<u8> = raw.iter().flat_map(|c| [c.x, c.y, c.z]).flat_map(f32::to_le_bytes).collect();
            std::fs::create_dir_all(d).and_then(|_| std::fs::write(format!("{d}/{v}.f32"), bytes)).expect("write frame");
        }
        if let Some(r) = get("ref").and_then(|d| std::fs::read(format!("{d}/{v}.f32")).ok()) {
            let r: Vec<Vec3> = r.as_chunks::<4>().0.iter().map(|b| f32::from_le_bytes(*b)).collect::<Vec<_>>().chunks_exact(3).map(Vec3::from_slice).collect();
            let mean = |x: &[Vec3]| x.iter().map(|c| render::lum(*c) as f64).sum::<f64>();
            let e = rel_mse(&raw, &r);
            out += &format!("  mean {:.4}  err {e:.4}  eff {:6.2}", mean(&raw) / mean(&r), 1.0 / (e * c));
            if let Some(k) = &clean {
                let e = rel_mse(k, &r);
                out += &format!("  denoised {e:.5}  eff {:6.1}", 1.0 / (e * c));
            }
        }
        println!("{out}");
        if let Some(d) = get("png") {
            std::fs::create_dir_all(d).expect("png dir");
            let ev = num("ev", post::exposure(&raw, o.w, o.h));
            for (k, i) in [("raw", Some(&raw)), ("dn", clean.as_ref())] {
                if let Some(i) = i {
                    image::save_buffer(format!("{d}/{v}_{k}.png"), &post::simple(i, ev), o.w as u32, o.h as u32, image::ColorType::Rgb8).expect("png");
                }
            }
        }
    }
}
