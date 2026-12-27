// sheet out=x.png w= h= spp= cols= soft= -- "prop yaw=.. dist=.. height=.. fov=.. eye= at= ev="...
use std::sync::Arc;
use tracer::*;
use world::*;
fn main() {
    let a: Vec<String> = std::env::args().skip(1).collect();
    let cut = a.iter().position(|x| x == "--").unwrap();
    let g = |s: &[String], k: &str| s.iter().find_map(|s| s.strip_prefix(&format!("{k}=")).map(|s| s.to_string()));
    let head = &a[..cut];
    let hn = |k: &str, d: f32| g(head, k).and_then(|s| s.parse().ok()).unwrap_or(d);
    let (w, h, spp, cols) = (hn("w", 480.0) as usize, hn("h", 360.0) as usize, hn("spp", 6.0) as u32, hn("cols", 3.0) as usize);
    let mut tx = shade::Textures::load();
    {
        use world::noise::*;
        use world::tex::*;
        let mut put = |t: T, r: f32, f: &(dyn Fn(Vec2) -> Px + Sync)| tx.sets[t as usize] = TexSet::build(1024, r, f);
        put(T::Rust, 0.010, &|p| {
            let (a, b) = (fbm2(p * 6.0, 6, 6, 1), fbm2(p * 48.0, 48, 4, 2));
            let k = smoothstep(0.3, 0.7, a * 0.6 + b * 0.4);
            Px { c: vec3(0.055, 0.026, 0.016).lerp(vec3(0.27, 0.10, 0.032), k), r: 0.9, h: 0.5 * a + 0.5 * b }
        });
        put(T::Wood, 0.004, &|p| {
            let w = fbm2(p * vec2(5.0, 1.0), 0, 3, 3);
            let g = fbm2(vec2(p.x * 40.0 + w * 9.0, p.y * 2.0), 0, 3, 4);
            let f = fbm2(vec2(p.x * 380.0, p.y * 9.0), 0, 2, 5);
            Px { c: vec3(0.80, 0.70, 0.60) * (0.45 + 0.6 * g + 0.3 * f), r: 0.55, h: 0.5 * g + 0.5 * f }
        });
        put(T::Enamel, 0.003, &|p| {
            let (a, b) = (fbm2(p * 4.0, 4, 5, 6), fbm2(p * 40.0, 40, 3, 7));
            Px { c: Vec3::splat(0.86 + 0.14 * (a - 0.5)), r: 0.22 + 0.2 * a, h: 0.5 + 0.3 * (b - 0.5) }
        });
        put(T::Steel, 0.0012, &|p| {
            let (a, b) = (fbm2(p * 5.0, 5, 5, 8), fbm2(p * 90.0, 90, 3, 9));
            Px { c: Vec3::splat(0.75 + 0.4 * (a - 0.5)), r: 0.34 + 0.35 * a, h: 0.5 + 0.3 * (b - 0.5) }
        });
        put(T::Cloth, 0.004, &|p| {
            let q = p * 128.0 * std::f32::consts::TAU;
            let k = 0.5 + 0.25 * q.x.sin() + 0.25 * q.y.sin();
            Px { c: Vec3::splat(0.75 + 0.25 * k) * (0.8 + 0.4 * fbm2(p * 6.0, 6, 4, 10)), r: 0.95, h: k }
        });
        put(T::Brick, 0.012, &|p| Px { c: vec3(0.28, 0.12, 0.08) * (0.6 + 0.8 * fbm2(p * 20.0, 20, 4, 11)), r: 0.9, h: fbm2(p * 20.0, 20, 4, 11) });
    }
    let tx = Arc::new(tx);
    let shots = &a[cut + 1..];
    let rows = shots.len().div_ceil(cols);
    let mut img = image::RgbImage::new((w * cols.min(shots.len())) as u32, (h * rows) as u32);
    for (i, s) in shots.iter().enumerate() {
        let p: Vec<String> = s.split_whitespace().map(|s| s.to_string()).collect();
        let n = |k: &str, d: f32| g(&p, k).and_then(|s| s.parse().ok()).unwrap_or(d);
        let v = |k: &str, d: Vec3| g(&p, k).map(|s| s.split(',').map(|x| x.parse::<f32>().unwrap()).collect::<Vec<_>>()).map_or(d, |v| vec3(v[0], v[1], v[2]));
        let mut m = props::all().into_iter().find(|x| x.0 == p[0]).expect("prop").1();
        let hi = m.bounds().1;
        if hi.y < 0.05 { m = m.transformed(geom::at(0.0, 2.6, 0.0)); }
        let (lo, hi) = m.bounds();
        let (c, size) = ((lo + hi) * 0.5, (hi - lo).length());
        let mut tr = Tracer::new(sets::studio(m, n("soft", hn("soft", 1.0)) > 0.0), tx.clone());
        let (yaw, d) = (n("yaw", 25.0).to_radians(), n("dist", size * 1.1));
        let e = c + vec3(yaw.sin() * d, n("height", size * 0.2), yaw.cos() * d);
        let cam = Camera::look(v("eye", e), v("at", c), n("fov", 45.0));
        let r = cam.rot;
        let torch = Torch { pos: cam.pos + r * vec3(0.16, -0.22, -0.1), dir: (r * vec3(-0.02, 0.0, -1.0)).normalize(), level: n("torch", 1.0) };
        let f = Frame { cam, torch, moves: vec![], shows: vec![], levels: vec![], ripple: vec![], time: 0.0, fog_mul: 1.0 };
        let o = Opts { w, h, spp, ..Default::default() };
        tr.pose(&f);
        let mut b = render(&tr, &f, None, &o);
        if let Some(mut d) = denoise::Denoiser::new() { d.run(&mut b); }
        let im = post::composite(&b);
        let ev = n("ev", post::exposure(&im, w, h));
        let px = image::RgbImage::from_raw(w as u32, h as u32, post::simple(&im, ev)).unwrap();
        image::imageops::replace(&mut img, &px, ((i % cols) * w) as i64, ((i / cols) * h) as i64);
    }
    img.save(g(head, "out").unwrap()).unwrap();
}
