//! scratch: contact sheet of one texture
use std::time::Instant;
use world::*;
use tracer::*;
use std::sync::Arc;
fn main() {
    let a: Vec<String> = std::env::args().skip(1).collect();
    let name = &a[0];
    if name == "time" {
        let mut tot = 0.0;
        for t in T::ALL { let t0 = Instant::now(); let s = TexSet::load(*t); let d = t0.elapsed().as_secs_f32(); tot += d; 
          let m=&s.mips[0]; let mut r=[255u8,0,255,0,255,0]; let mut av=[0f32;4];
          for (x,b) in m.a.iter().zip(&m.b){ let l=(x[0].max(x[1])).max(x[2]); r[0]=r[0].min(l); r[1]=r[1].max(l); r[2]=r[2].min(x[3]); r[3]=r[3].max(x[3]); r[4]=r[4].min(b[2]); r[5]=r[5].max(b[2]); for i in 0..4 {av[i]+=if i<3 {world::tex::to_linear(x[i] as f32/255.0)} else {x[3] as f32/255.0};} }
          let k=1.0/m.a.len() as f32;
          println!("{:10} {:5} {:.3}s  lin max-chan {:.3}..{:.3} rough {:.2}..{:.2} h {:.2}..{:.2} mean {:.3} {:.3} {:.3} r {:.2}", t.name(), s.size, d, world::tex::to_linear(r[0] as f32/255.0), world::tex::to_linear(r[1] as f32/255.0), r[2] as f32/255.0, r[3] as f32/255.0, r[4] as f32/255.0, r[5] as f32/255.0, av[0]*k,av[1]*k,av[2]*k,av[3]*k); }
        println!("sum {tot:.2}"); return;
    }
    let mats = material::library();
    let id = *T::ALL.iter().find(|x| x.name() == name).unwrap();
    let t0 = Instant::now();
    let set = TexSet::load(id);
    eprintln!("{} {:?}", name, t0.elapsed());
    if a.len() > 1 && a[1] == "flat" {
        // albedo | roughness | height, side by side at half size
        let n = set.mips[0].n; let l = if n > 1024 { 1 } else { 0 }; let m = &set.mips[l]; let n = m.n;
        let mut o = vec![0u8; n * 2 * n * 3];
        for y in 0..n { for x in 0..n { let i = (n - 1 - y) * n + x; let p = (y * n * 2 + x) * 3;
            o[p..p + 3].copy_from_slice(&m.a[i][..3]);
            let q = (y * n * 2 + x + n) * 3; let v = if y < n/2 { m.a[i][3] } else { m.b[i][2] }; o[q..q + 3].copy_from_slice(&[v, v, v]); } }
        image::save_buffer(format!("out/flat_{name}.png"), &o, n as u32 * 2, n as u32, image::ColorType::Rgb8).unwrap();
        return;
    }
    let flat = TexSet::build(4, 0.0, |_| world::tex::Px { c: Vec3::ONE, r: 0.6, h: 0.5 });
    let base = a.iter().find_map(|s| s.strip_prefix("mat=")).and_then(|m| material::ALL.iter().find(|x| format!("{x:?}") == m)).map(|m| mats[*m as usize]);
    let mut mats2 = mats.clone();
    let dfl = mats.iter().find(|m| m.tex == id).copied().unwrap_or(material::BASE);
    let uv = a.iter().find_map(|s| s.strip_prefix("uv=")).map(|s| s.parse().unwrap()).unwrap_or(dfl.uv);
    mats2[M::Grey as usize] = base.map(|b| Material { over: None, uv, ..b }).unwrap_or(Material { tex: id, uv, tint: dfl.tint, metal: dfl.metal, bump: dfl.bump, rough_mul: dfl.rough_mul, kind: dfl.kind, grime: 0.0, ..material::BASE });
    let sets: Vec<TexSet> = T::ALL.iter().map(|t| if *t == id { set.clone() } else { flat.clone() }).collect();
    let tx = Arc::new(shade::Textures { sets, lin: std::array::from_fn(|i| world::tex::to_linear(i as f32 / 255.0)), vol: noise::Volume::new(77), mats: mats2 });
    let mut m = Mesh::new();
    m.quad(vec3(-3.0, 0.0, 0.0), vec3(6.0, 0.0, 0.0), vec3(0.0, 3.0, 0.0), 1.0, M::Grey);
    let mut tr = Tracer::new(sets::studio(m, a.iter().any(|s| s == "soft")), tx);
    let spp = a.iter().find_map(|s| s.strip_prefix("spp=")).map(|s| s.parse().unwrap()).unwrap_or(6);
    // wide, raking, close
    let views = [(vec3(0.4, 1.5, 2.4), vec3(0.0, 1.35, 0.0)), (vec3(-1.5, 1.5, 0.45), vec3(0.2, 1.3, 0.0)), (vec3(0.25, 1.35, 0.55), vec3(0.1, 1.28, 0.0)), (vec3(0.08, 1.30, 0.20), vec3(0.0, 1.28, 0.0))];
    let (w, h) = (640usize, 360usize);
    let mut sheet = vec![0u8; w * 2 * h * 2 * 3];
    for (i, (e, at)) in views.iter().enumerate() {
        let cam = Camera::look(*e, *at, 50.0);
        let r = cam.rot;
        let torch = Torch { pos: cam.pos + r * vec3(0.16, -0.22, -0.1), dir: (*at + r * vec3(0.05,0.0,0.0) - (cam.pos + r * vec3(0.16, -0.22, -0.1))).normalize(), level: 1.0 };
        let f = Frame { cam, torch, moves: vec![], shows: vec![], levels: vec![], ripple: vec![], time: 0.0, fog_mul: 0.0 };
        let o = Opts { w, h, spp, ..Default::default() };
        tr.pose(&f);
        let mut b = render(&tr, &f, None, &o);
        if let Some(mut d) = denoise::Denoiser::new() { d.run(&mut b); }
        let img = post::composite(&b);
        let px = post::simple(&img, post::exposure(&img, w, h) * 1.5);
        for y in 0..h { let q = ((y + (i / 2) * h) * w * 2 + (i % 2) * w) * 3; sheet[q..q + w * 3].copy_from_slice(&px[y * w * 3..][..w * 3]); }
    }
    image::save_buffer(format!("out/sheet_{name}.png"), &sheet, w as u32 * 2, h as u32 * 2, image::ColorType::Rgb8).unwrap();
}
