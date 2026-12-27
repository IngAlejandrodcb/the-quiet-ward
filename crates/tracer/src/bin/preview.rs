//! Quick look at a set, prop or texture. See DESIGN.md for options.
use std::{sync::Arc, time::Instant};
use tracer::*;
use world::*;

fn main() {
    let a: Vec<String> = std::env::args().skip(1).collect();
    let get = |k: &str| a.iter().find_map(|s| s.strip_prefix(&format!("{k}=")));
    let num = |k: &str, d: f32| get(k).and_then(|s| s.parse().ok()).unwrap_or(d);
    let v3 = |k: &str, d: Vec3| get(k).map(|s| s.split(',').map(|x| x.parse::<f32>().unwrap()).collect::<Vec<_>>()).map_or(d, |v| vec3(v[0], v[1], v[2]));
    let t0 = Instant::now();
    let mut tx = Arc::new(shade::Textures::load());
    let t1 = Instant::now();
    let soft = num("soft", 0.0) > 0.0;
    let mut around = None;
    let set = if let Some(p) = get("prop") {
        let f = props::all().into_iter().find(|x| x.0 == p).unwrap_or_else(|| panic!("no prop {p}; have {:?}", props::all().iter().map(|x| x.0).collect::<Vec<_>>())).1;
        let mut m = f();
        eprintln!("{p}: {} tris, bounds {:?}", m.t.len(), m.bounds());
        let (lo, hi) = m.bounds();
        if hi.y < 0.05 {
            m = m.transformed(world::geom::at(0.0, 0.3 - lo.y, 0.0)); // hangs from a ceiling
        }
        let (lo, hi) = m.bounds();
        around = Some(((lo + hi) * 0.5, (hi - lo).length()));
        sets::studio(m, soft)
    } else if let Some(t) = get("tex") {
        let id = *T::ALL.iter().find(|x| x.name() == t).expect("texture name");
        let k = Arc::get_mut(&mut tx).unwrap();
        k.mats[M::Grey as usize] = Material { tex: id, uv: num("uv", 0.5), grime: 0.0, metal: if id == T::Steel { 1.0 } else { 0.0 }, ..material::BASE };
        let mut m = Mesh::new();
        m.quad(vec3(-2.0, 0.0, 0.0), vec3(4.0, 0.0, 0.0), vec3(0.0, 2.25, 0.0), 1.0, M::Grey);
        around = Some((vec3(0.0, 1.1, 0.0), 2.0));
        sets::studio(m, soft)
    } else {
        sets::by_name(get("set").unwrap_or("test"))
    };
    let mut tr = Tracer::new(set, tx);
    let t2 = Instant::now();
    let mut cam = Camera::look(v3("eye", vec3(0.0, 1.62, -0.6)), v3("at", vec3(0.0, 1.3, -6.0)), num("fov", 62.0));
    if let Some((c, size)) = around {
        let (yaw, d) = (num("yaw", 30.0).to_radians(), num("dist", size * 1.25));
        let e = c + vec3(yaw.sin() * d, num("height", size * 0.35), yaw.cos() * d);
        cam = Camera::look(v3("eye", e), v3("at", c), num("fov", 45.0));
    }
    let r = cam.rot;
    let torch = Torch { pos: cam.pos + r * vec3(0.16, -0.22, -0.1), dir: (r * vec3(-0.02, 0.0, -1.0)).normalize(), level: num("torch", 1.0) };
    let levels = a.iter().filter_map(|s| s.strip_prefix("level=")).filter_map(|s| s.split_once(':')).map(|(n, v)| (n.to_string(), v.parse().unwrap())).collect();
    let f = Frame { cam, torch, moves: vec![], shows: vec![], levels, ripple: vec![], time: 0.0, fog_mul: num("fog", 1.0) };
    let o = Opts { w: num("w", 960.0) as usize, h: num("h", 540.0) as usize, spp: num("spp", 8.0) as u32, ..Default::default() };
    tr.pose(&f);
    let mut b = render(&tr, &f, None, &o);
    let t3 = Instant::now();
    if num("dn", 1.0) > 0.0 {
        if let Some(mut d) = denoise::Denoiser::new() {
            d.run(&mut b);
            let t = Instant::now();
            d.run(&mut b);
            eprintln!("denoise {:.2?}", t.elapsed());
        }
    }
    let img = post::composite(&b);
    let ev = num("ev", post::exposure(&img, o.w, o.h));
    let out = get("out").unwrap_or("out/preview.png");
    std::fs::create_dir_all(std::path::Path::new(out).parent().unwrap()).unwrap();
    image::save_buffer(out, &post::simple(&img, ev), o.w as u32, o.h as u32, image::ColorType::Rgb8).unwrap();
    eprintln!("{} tris; textures {:.2?}, bvh {:.2?}, render {:.2?}, ev {ev:.2}", tr.triangles(), t1 - t0, t2 - t1, t3 - t2);
}
