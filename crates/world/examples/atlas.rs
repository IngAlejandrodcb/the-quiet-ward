fn main() {
    let t = std::time::Instant::now();
    let s = world::signs::build();
    eprintln!("atlas {:.2?}", t.elapsed());
    let m = &s.mips[0];
    let d: Vec<u8> = m.a.iter().flat_map(|p| [p[0], p[1], p[2]]).collect();
    let i = image::RgbImage::from_raw(m.n as u32, m.n as u32, d).unwrap();
    let d = std::env::args().nth(1).unwrap();
    i.save(format!("{d}/atlas.png")).unwrap();
    image::imageops::crop_imm(&i, 0, 0, 2048, 896).to_image().save(format!("{d}/a1.png")).unwrap();
    image::imageops::crop_imm(&i, 0, 896, 1152, 936).to_image().save(format!("{d}/a2.png")).unwrap();
    image::imageops::crop_imm(&i, 0, 1832, 1152, 216).to_image().save(format!("{d}/a4.png")).unwrap();
    image::imageops::crop_imm(&i, 1152, 896, 896, 1152).to_image().save(format!("{d}/a3.png")).unwrap();
}
