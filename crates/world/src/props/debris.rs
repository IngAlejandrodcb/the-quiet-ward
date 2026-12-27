//! What forty years of damp leave behind: peeling paint, fallen plaster, paper, glass, and things people forgot.
//!
//! Thin things (paint, paper, cloth) are two skins a hair apart, so they read correctly from both sides and
//! survive back-face culling. Densities are relative: 1.0 is a badly neglected room.
use crate::geom::*;
use crate::material::LAYER;
use crate::noise::*;
use crate::*;
use std::f32::consts::{FRAC_PI_2, PI, TAU};
use std::sync::OnceLock;

// ---------------------------------------------------------------- shared helpers

/// Thin sheet over an `nu` x `nv` grid, `f(u, v)` giving position and uv. `front` faces du x dv; `back`, if any,
/// lies `thick` metres behind it and faces the other way.
#[allow(clippy::too_many_arguments)]
pub(crate) fn sheet(m: &mut Mesh, nu: usize, nv: usize, thick: f32, front: M, back: Option<M>, f: impl Fn(f32, f32) -> (Vec3, Vec2)) {
    let g: Vec<(Vec3, Vec2)> = (0..(nu + 1) * (nv + 1)).map(|k| f((k % (nu + 1)) as f32 / nu as f32, (k / (nu + 1)) as f32 / nv as f32)).collect();
    let mut n = vec![Vec3::ZERO; g.len()];
    let mut t: Vec<[usize; 3]> = Vec::with_capacity(nu * nv * 2);
    for j in 0..nv {
        for i in 0..nu {
            let a = j * (nu + 1) + i;
            let (b, c, d) = (a + 1, a + nu + 2, a + nu + 1);
            for q in if (i + j) & 1 == 0 { [[a, b, c], [a, c, d]] } else { [[a, b, d], [b, c, d]] } {
                let k = (g[q[1]].0 - g[q[0]].0).cross(g[q[2]].0 - g[q[0]].0);
                if k.length_squared() > 1e-16 {
                    q.iter().for_each(|&i| n[i] += k);
                    t.push(q);
                }
            }
        }
    }
    // closed tubes and discs: no seam
    for j in 0..=nv {
        let (a, b) = (j * (nu + 1), j * (nu + 1) + nu);
        if nu > 2 && g[a].0.distance_squared(g[b].0) < 1e-12 {
            let k = n[a] + n[b];
            (n[a], n[b]) = (k, k);
        }
    }
    for (off, side, mat) in [(0.0, 1.0, Some(front)), (thick, -1.0, back)] {
        let Some(mat) = mat else { continue };
        let base = m.v.len() as u32;
        for (p, n) in g.iter().zip(&n) {
            let n = n.normalize_or(Vec3::Y);
            m.vert(p.0 - n * off, n * side, p.1);
        }
        for q in &t {
            let [a, b, c] = q.map(|i| base + i as u32);
            if side > 0.0 { m.tri(a, b, c, mat) } else { m.tri(a, c, b, mat) }
        }
    }
}

/// Give every triangle a reversed twin in the same place: blades and leaves seen from either side.
pub(crate) fn two_sided(m: &mut Mesh) {
    let (nv, nt) = (m.v.len(), m.t.len());
    for i in 0..nv {
        let v = m.v[i];
        m.vert(v.p, -v.n, v.uv);
    }
    for i in 0..nt {
        let [a, b, c] = m.t[i].map(|k| k + nv as u32);
        m.tri(a, c, b, m.m[i]);
    }
}

/// Keep the part of a convex polygon where `n . p < d`.
fn clip(poly: &[Vec2], n: Vec2, d: f32) -> Vec<Vec2> {
    let mut o = Vec::with_capacity(poly.len() + 1);
    for (i, &a) in poly.iter().enumerate() {
        let b = poly[(i + 1) % poly.len()];
        let (da, db) = (n.dot(a) - d, n.dot(b) - d);
        if da < 0.0 {
            o.push(a);
        }
        if da * db < 0.0 {
            o.push(a.lerp(b, da / (da - db)));
        }
    }
    o
}

/// Cell of `site` among `others`: how brittle coatings crack.
fn cell(site: Vec2, others: &[Vec2], reach: f32) -> Vec<Vec2> {
    let r = reach;
    let mut p = vec![site + vec2(-r, -r), site + vec2(r, -r), site + vec2(r, r), site + vec2(-r, r)];
    for &o in others {
        let d = o - site;
        if d.length_squared() > 1e-10 && p.len() > 2 {
            p = clip(&p, d, d.dot((o + site) * 0.5));
        }
    }
    p
}

/// Irregular convex shard roughly `size` across, round the origin.
fn shard(r: &mut Rng, size: f32) -> Vec<Vec2> {
    let near: Vec<Vec2> = (0..7)
        .map(|k| Vec2::from_angle((k as f32 + r.range(-0.38, 0.38)) * TAU / 7.0) * size * r.range(0.62, 1.35))
        .collect();
    cell(Vec2::ZERO, &near, size)
}

/// Extent of a convex polygon across `d` at height `t` along it.
fn span(poly: &[Vec2], d: Vec2, t: f32) -> (f32, f32) {
    let e = d.perp();
    let (mut lo, mut hi) = (f32::MAX, f32::MIN);
    for (i, &a) in poly.iter().enumerate() {
        let b = poly[(i + 1) % poly.len()];
        let (ta, tb) = (a.dot(d) - t, b.dot(d) - t);
        if ta * tb <= 0.0 && ta != tb {
            let s = a.lerp(b, ta / (ta - tb)).dot(e);
            (lo, hi) = (lo.min(s), hi.max(s));
        }
    }
    if lo > hi { (0.0, 0.0) } else { (lo, hi) }
}
/// Outward normal of the edge that best faces `want`: paint tears free along its cracks.
fn edge_dir(poly: &[Vec2], want: Vec2) -> Vec2 {
    let edge = |i: usize| poly[(i + 1) % poly.len()] - poly[i];
    let score = |i: usize| -edge(i).perp().normalize_or_zero().dot(want) * edge(i).length().sqrt();
    let best = (0..poly.len()).max_by(|&a, &b| score(a).total_cmp(&score(b))).unwrap_or(0);
    -edge(best).perp().normalize_or(-want)
}
fn extent(poly: &[Vec2], d: Vec2) -> (f32, f32) {
    poly.iter().fold((f32::MAX, f32::MIN), |(a, b), p| (a.min(p.dot(d)), b.max(p.dot(d))))
}

// ---------------------------------------------------------------- paint

/// The loose-chip material that matches a wall material.
pub fn chip_of(m: M) -> M {
    match m {
        M::PaintGreen => M::FlakeGreen,
        M::PaintCream | M::Ceiling | M::WoodPainted => M::FlakeCream,
        m => m,
    }
}

/// The peeling mask exactly as the shader draws it, so that geometry can sit on the edge of the paint.
struct Peel {
    layer: Layer,
    world: Affine3A,
}
impl Peel {
    fn new(m: M, world: Affine3A) -> Self {
        Peel { layer: material::library()[m as usize].over.unwrap_or(LAYER), world }
    }
    /// Past the threshold: positive is bare plaster, negative is sound paint.
    fn at(&self, p: Vec2) -> f32 {
        static VOL: OnceLock<Volume> = OnceLock::new();
        let vol = VOL.get_or_init(|| Volume::new(77));
        let (q, l) = (self.world.transform_point3(p.extend(0.0)), &self.layer);
        let a = vol.get(q * (l.scale / 8.0));
        let b = vol.get(q * (l.scale * 5.3 / 8.0) + 0.37);
        a + 0.34 * (b - 0.5) + l.low * 0.45 * (1.0 - smoothstep(0.0, 1.2, q.y)) - (0.5 + (0.5 - l.amount) * 0.72)
    }
    /// Towards the bare plaster.
    fn slope(&self, p: Vec2) -> Vec2 {
        let e = 0.03;
        let g = |d: Vec2| self.at(p + d) - self.at(p - d);
        vec2(g(vec2(e, 0.0)), g(vec2(0.0, e))).normalize_or(Vec2::NEG_Y)
    }
}

/// One plate of paint in the plane z = 0, held at its `-dir` end and rolling out towards +Z at the other.
struct Plate<'a> {
    poly: &'a [Vec2],
    dir: Vec2,
    /// Fraction still stuck down.
    hold: f32,
    /// Total roll in radians, and the angle at which weight stops it (hanging straight).
    roll: f32,
    stop: f32,
    paint: M,
    under: M,
}
impl Plate<'_> {
    fn build(&self, m: &mut Mesh, r: &mut Rng) {
        let (t0, t1) = extent(self.poly, self.dir);
        let (len, e, s0) = (t1 - t0, self.dir.perp(), r.u());
        let rough = |t: f32, k: u32| (vnoise2(vec2(t * 5.0, k as f32), 0, s0) - 0.5) * 0.16 * len;
        let edge = |t: f32| {
            let (a, b) = span(self.poly, self.dir, lerp(t0 + len * 0.03, t1 - len * 0.005, t));
            let c = (a + b) * 0.5;
            ((a + rough(t, 1)).min(c), (b + rough(t, 9)).max(c))
        };
        let (skew, cup, wave) = (r.range(-0.5, 0.5), r.range(-0.1, 0.35), r.range(0.0, 0.05) * len);
        // rolled profile, bending harder towards the free end where it dried first
        const N: usize = 24;
        let mut prof = [(0.0f32, 0.0f32); N + 1];
        for k in 0..N {
            let x = (k as f32 + 0.5) / N as f32;
            let a = ((x - self.hold).max(0.0) / (1.0 - self.hold)).powf(1.5) * self.roll;
            let a = if a > self.stop { self.stop + (a - self.stop) * 0.12 } else { a };
            prof[k + 1] = (prof[k].0 + a.cos() * len / N as f32, prof[k].1 + a.sin() * len / N as f32);
        }
        let at = |x: f32| {
            let f = x.clamp(0.0, 1.0) * N as f32;
            let i = (f as usize).min(N - 1);
            let k = f - i as f32;
            (lerp(prof[i].0, prof[i + 1].0, k), lerp(prof[i].1, prof[i + 1].1, k))
        };
        let nv = 2 + (len * 32.0 * (0.6 + self.roll * 0.25)).min(5.0) as usize;
        let nu = if len > 0.09 { 4 } else if len > 0.04 { 3 } else { 2 };
        sheet(m, nu, nv, 0.0005, self.paint, Some(self.under), |u, t| {
            let (a, b) = edge(t);
            let s = lerp(b, a, u);
            let w = u * 2.0 - 1.0;
            let (x, z) = at(t * (1.0 - 0.22 * vnoise2(vec2(u * 3.0, 0.5), 0, s0)) + skew * (s - (a + b) * 0.5) / len * t);
            let z = z + (cup * w * w * (b - a) * 0.5 + wave * (w * 2.6 + t * 4.0).sin()) * t;
            let p = e * s + self.dir * (t0 + x);
            ((p).extend(z.max(0.0) + 0.0028), (e * s + self.dir * lerp(t0, t1, t)) * vec2(1.0, -1.0))
        });
        // the plaster it came away from
        sheet(m, 1, nv, 0.0, M::Plaster, None, |u, t| {
            let (a, b) = edge(t);
            let p = e * lerp(b, a, u) + self.dir * lerp(t0, t1, t);
            (p.extend(0.0016), p * vec2(1.0, -1.0))
        });
    }
}

/// Paint plates over the rectangle `lo..hi` of the plane z = 0, following the peeling mask.
fn plates(lo: Vec2, hi: Vec2, density: f32, m: M, seed: u32, world: Affine3A, ceiling: bool) -> Mesh {
    let mut o = Mesh::new();
    let peel = Peel::new(m, world);
    let g = if ceiling { 0.13 } else { 0.105 };
    let sites = |x: i32, y: i32| -> Vec<Vec2> {
        let mut r = Rng::new(hash3(x, y, 0, seed));
        let c = vec2(x as f32, y as f32);
        // broad plates here, shattered small there
        let n = [1, 1, 2, 5, 7][(vnoise2(c * 0.45, 0, seed ^ 5) * 5.0) as usize % 5];
        (0..n).map(|_| (c + vec2(r.range(0.05, 0.95), r.range(0.05, 0.95))) * g).collect()
    };
    let (a, b) = ((lo / g).floor().as_ivec2(), (hi / g).ceil().as_ivec2());
    for y in a.y..b.y {
        for x in a.x..b.x {
            let c = (vec2(x as f32, y as f32) + 0.5) * g;
            let e = peel.at(c);
            let band = 0.035 + 0.05 * density.min(2.0);
            // loose along the edge of the paint, a few blisters in sound paint, a few survivors on bare plaster
            let loose = 0.95 * (1.0 - smoothstep(band * 0.5, band * 1.6, (e + 0.02).abs()));
            let stray = 0.07 * smoothstep(0.55, 0.8, vnoise2(c * 3.1, 0, seed ^ 9)) + if e > 0.0 { 0.04 } else { 0.0 };
            let chance = (loose * density.min(1.0) + stray * density).min(0.97);
            let mut r = Rng::new(hash3(x, y, 1, seed));
            if r.f() > chance {
                continue;
            }
            let near: Vec<Vec2> = (-2..=2).flat_map(|j| (-2..=2).map(move |i| (i, j))).flat_map(|(i, j)| sites(x + i, y + j)).collect();
            for s in sites(x, y) {
                let poly = cell(s, &near, g * 1.6);
                if poly.len() < 3 || poly.iter().any(|p| p.cmplt(lo).any() || p.cmpgt(hi).any()) {
                    continue;
                }
                let turn = Vec2::from_angle(r.gauss() * 0.45);
                let down = if ceiling { Vec2::ZERO } else { vec2(0.0, -0.75) };
                let dir = edge_dir(&poly, (peel.slope(s) + down).normalize_or(Vec2::NEG_Y).rotate(turn));
                // plates away from the edge only lift
                let free = 1.0 - smoothstep(band, band * 2.5, e.abs());
                let (hold, roll) = (r.range(0.05, 0.45), 0.2 + lerp(1.1, 3.4, free) * r.f().powi(2));
                let stop = if ceiling { r.range(1.2, 1.7) } else { 9.0 };
                Plate { poly: &poly, dir, hold, roll, stop, paint: chip_of(m), under: M::Plaster }.build(&mut o, &mut r);
            }
        }
    }
    o
}

/// Curling paint still attached to a wall in the plane z = 0, facing +Z, x in -w/2..w/2, y in 0..h. `m` is the
/// wall's own paint. Use `wall_flakes_on` when the wall is not at the origin.
pub fn wall_flakes(w: f32, h: f32, density: f32, m: M, seed: u32) -> Mesh {
    wall_flakes_on(w, h, density, m, seed, Affine3A::IDENTITY)
}
/// As `wall_flakes`, for a piece that will be placed at `world`: the curls then follow the edges of the peeling
/// patches that the shader draws there.
pub fn wall_flakes_on(w: f32, h: f32, density: f32, m: M, seed: u32, world: Affine3A) -> Mesh {
    plates(vec2(-w * 0.5, 0.0), vec2(w * 0.5, h), density, m, seed, world, false)
}

/// Paint hanging from a ceiling at y = 0, x in -w/2..w/2, z in -d/2..d/2: curled plates and long torn strips.
pub fn ceiling_flakes(w: f32, d: f32, density: f32, m: M, seed: u32) -> Mesh {
    ceiling_flakes_on(w, d, density, m, seed, Affine3A::IDENTITY)
}
/// As `ceiling_flakes`, matching the peeling mask of the ceiling at `world`.
pub fn ceiling_flakes_on(w: f32, d: f32, density: f32, m: M, seed: u32, world: Affine3A) -> Mesh {
    let down = Affine3A::from_rotation_x(FRAC_PI_2);
    let (lo, hi) = (vec2(-w, -d) * 0.5, vec2(w, d) * 0.5);
    let mut o = plates(lo, hi, density * 0.8, m, seed, world * down, true);
    let (peel, mut r) = (Peel::new(m, world * down), Rng::new(seed ^ 0x57a1));
    for _ in 0..(w * d * density * 7.0).ceil() as usize {
        let c = vec2(r.range(lo.x, hi.x), r.range(lo.y, hi.y)) * 0.97;
        if !(-0.10..0.08).contains(&peel.at(c)) {
            continue;
        }
        let (len, wd) = (r.range(0.10, 0.34) + 0.25 * r.f().powi(4), r.range(0.03, 0.10));
        let dir = peel.slope(c).rotate(Vec2::from_angle(r.gauss() * 0.8));
        let k = dir.perp() * wd * 0.5;
        let (p, q) = (k * r.range(0.5, 1.2), k * r.range(0.1, 0.9));
        let poly = [c + dir * len - q, c - p + dir * len * 0.6, c - k, c + k, c + k * r.range(0.6, 1.2) + dir * len * 0.7, c + dir * len * r.range(0.86, 1.0) + q];
        if poly.iter().any(|p| p.cmplt(lo).any() || p.cmpgt(hi).any()) {
            continue;
        }
        Plate { poly: &poly, dir, hold: r.range(0.0, 0.12), roll: r.range(1.8, 4.5), stop: r.range(1.2, 1.75), paint: chip_of(m), under: M::Plaster }.build(&mut o, &mut r);
    }
    o.transformed(down)
}

/// Loose curled chip, centred on x and z, resting on y = 0.
fn chip(r: &mut Rng, size: f32, paint: M) -> Mesh {
    let poly = shard(r, size);
    let (d, bend, cup) = (Vec2::from_angle(r.range(0.0, TAU)), r.range(0.3, 2.4) / size, r.range(-0.1, 0.15));
    let (t0, t1) = extent(&poly, d);
    let up = r.chance(0.55);
    let (nu, nv) = if size > 0.035 { (2, 5) } else if size > 0.018 { (1, 3) } else { (1, 2) };
    let mut m = Mesh::new();
    let (front, back) = if up { (paint, M::Plaster) } else { (M::Plaster, paint) };
    let (jit, sg) = (r.u(), if r.chance(0.6) { 1.0 } else { -1.0 });
    // crumbs too small to show an underside go without
    sheet(&mut m, nu, nv, 0.0005, front, (size > 0.012).then_some(back), |u, t| {
        let x = lerp(t0, t1, 0.03 + 0.94 * t);
        let (a, b) = span(&poly, d, x);
        let j = |k: f32| (vnoise2(vec2(t * 4.0, k), 0, jit) - 0.5) * size * 0.2;
        let s = lerp(b + j(3.0), a + j(0.0), u);
        let (q, w) = (d * (x * bend).sin() / bend + d.perp() * s, u * 2.0 - 1.0);
        let y = sg * (1.0 - (x * bend).cos()) / bend + cup * w * w * (b - a);
        (vec3(q.x, y, -q.y), d * x + d.perp() * s)
    });
    let tilt = Quat::from_rotation_y(r.range(0.0, TAU)) * Quat::from_rotation_x(r.gauss() * 0.13) * Quat::from_rotation_z(r.gauss() * 0.13);
    rest(m.transformed(Affine3A::from_quat(tilt)))
}
/// Drop onto y = 0 (a hair above, to keep clear of the floor).
fn rest(m: Mesh) -> Mesh {
    let lo = m.bounds().0.y;
    m.transformed(at(0.0, 0.0006 - lo, 0.0))
}

/// Fallen curled chips on y = 0 over w x d, drifting up against x = +-w/2.
pub fn floor_flakes(w: f32, d: f32, density: f32, m: M, seed: u32) -> Mesh {
    let (mut o, mut r, paint) = (Mesh::new(), Rng::new(seed), chip_of(m));
    let bias = |x: f32| {
        let e = w * 0.5 - x.abs();
        0.05 + 0.75 * (-e / 0.09).exp() + 0.3 * (-e / 0.40).exp()
    };
    let n = (w * d * density * 5200.0) as usize;
    for k in 0..n {
        let (x, z) = (r.range(-w, w) * 0.5, r.range(-d, d) * 0.5);
        let heap = smoothstep(0.30, 0.72, fbm2(vec2(x * 1.9 + 9.0, z * 1.9), 0, 4, seed ^ 3));
        let p = bias(x);
        if r.f() > p * (0.05 + 0.95 * heap.powf(1.6)) {
            continue;
        }
        let size = if k % 11 == 0 { 0.02 + 0.06 * r.f().powi(2) } else { 0.003 + 0.017 * r.f().powi(3) };
        let c = chip(&mut r, size, paint);
        let edge = w * 0.5 - x.abs();
        // the big ones by the wall lean on it
        let lean = if edge < 0.05 && size > 0.03 { r.range(0.5, 1.2) * x.signum() } else { 0.0 };
        let q = Quat::from_rotation_z(lean);
        let c = rest(c.transformed(Affine3A::from_quat(q)));
        let x = x.signum() * (x.abs().min(w * 0.5 - size * 0.6 * lean.cos().abs()));
        let pile = r.f() * 0.012 * smoothstep(0.5, 1.2, p) * heap;
        o.add(&c, at(x, pile, z));
    }
    o
}

// ---------------------------------------------------------------- plaster, tile, glass

/// Broken slab lying on y = 0, centred: `poly` is its outline, `face` the finished side (up), then a white skim,
/// then `core`. `fine` adds bites along the broken edge.
fn slab(r: &mut Rng, poly: &[Vec2], thick: f32, fine: bool, face: M, skim: M, core: M) -> Mesh {
    let size = extent(poly, Vec2::X).1 - extent(poly, Vec2::X).0;
    let mut out: Vec<Vec2> = vec![];
    for (i, &a) in poly.iter().enumerate() {
        let b = poly[(i + 1) % poly.len()];
        out.push(a);
        if fine {
            let n = (b - a).perp();
            out.push(a.lerp(b, r.range(0.3, 0.7)) + n * r.range(-0.09, 0.09));
        }
    }
    let k = out.len() as u32;
    let mut m = Mesh::new();
    // (scale in, height, jitter)
    let rings = [(1.0f32, 1.0f32, 0.0f32), (1.02, 0.72, 0.04), (0.96, 0.3, 0.07), (0.86, 0.0, 0.09)];
    for (q, y, j) in rings {
        for p in &out {
            let p = *p * (q + r.range(-j, j) * (thick * 4.0 / size).min(1.0));
            m.vert(vec3(p.x, thick * (y + r.range(-j, j) * 1.4), -p.y), Vec3::Y, Vec2::ZERO);
        }
    }
    let top = m.vert(vec3(0.0, thick * 1.01, 0.0), Vec3::Y, Vec2::ZERO);
    let bot = m.vert(vec3(0.0, 0.0, 0.0), Vec3::Y, Vec2::ZERO);
    for i in 0..k {
        let n = (i + 1) % k;
        m.tri(top, i, n, face);
        m.tri(bot, 3 * k + n, 3 * k + i, core);
        for (l, mat) in [(0, skim), (1, core), (2, core)] {
            let (a, b, c, d) = (l * k + i, l * k + n, (l + 1) * k + n, (l + 1) * k + i);
            m.tri(a, d, c, mat);
            m.tri(a, c, b, mat);
        }
    }
    m.smooth(32.0);
    m.box_uv();
    let o = vec2(r.range(0.0, 4.0), r.range(0.0, 4.0));
    m.v.iter_mut().for_each(|v| v.uv += o);
    m
}
/// Any orientation, resting on y = 0.
fn tumble(r: &mut Rng, m: &Mesh, tilt: f32) -> Mesh {
    let q = Quat::from_rotation_y(r.range(0.0, TAU)) * Quat::from_rotation_x(r.gauss() * tilt) * Quat::from_rotation_z(r.gauss() * tilt);
    rest(m.transformed(Affine3A::from_quat(q)))
}
/// A few small lumps to scatter many times.
fn crumbs(r: &mut Rng, n: usize, mat: M) -> Vec<Mesh> {
    (0..n)
        .map(|_| {
            let mut m = Mesh::new();
            m.sphere(Vec3::ZERO, 1.0, 5, mat);
            let s = r.u();
            let k = vec3(1.0, r.range(0.5, 0.8), r.range(0.6, 1.0));
            m.v.iter_mut().for_each(|v| v.p = v.p * (0.6 + 0.8 * vnoise3(v.p * 1.3 + 7.0, s)) * k);
            m.smooth(40.0);
            m
        })
        .collect()
}
/// Slabs of floor tipped up round a hole of radius `lo`, crumbs out to `hi`: something has pushed through.
pub(crate) fn chunk_ring(o: &mut Mesh, r: &mut Rng, lo: f32, hi: f32) {
    for i in 0..9 {
        let (a, size) = ((i as f32 + r.f()) * TAU / 9.0, r.range(0.05, 0.13));
        let poly = shard(r, size);
        let s = slab(r, &poly, 0.022, true, M::Concrete, M::Concrete, M::Concrete);
        let q = Quat::from_rotation_y(-a) * Quat::from_rotation_z(r.range(0.12, 0.75));
        let d = lo + size * 0.42 + r.range(0.0, 0.03);
        o.add(&rest(s.transformed(Affine3A::from_quat(q))), at(a.cos() * d, -0.004, a.sin() * d));
    }
    let bits = crumbs(r, 5, M::Concrete);
    for _ in 0..90 {
        let (a, s) = (r.f() * TAU, 0.002 + 0.013 * r.f().powi(3));
        let d = lerp(lo, hi, r.f().powf(0.7)) * r.range(0.8, 1.6);
        o.add(&bits[r.below(5)], xf(vec3(a.cos() * d, s * 0.5, a.sin() * d), Quat::from_rotation_y(a * 7.0), s));
    }
}
/// Low irregular mound of dirt, polar grid.
fn mound(m: &mut Mesh, radius: f32, high: f32, seed: u32, mat: M) {
    sheet(m, 54, 14, 0.0, mat, None, |u, v| {
        let d = Vec2::from_angle(u.fract() * TAU);
        let t = v.powf(0.8);
        let p = d * t * radius * (0.75 + 0.5 * vnoise2(d * 1.6 + 5.0, 0, seed));
        let n = fbm2(p * 14.0 + 3.0, 0, 3, seed ^ 1);
        let grit = fbm2(p * 60.0 + 3.0, 0, 2, seed ^ 8) - 0.4;
        let y = high * (1.0 - t * t).powf(1.3) * (0.5 + n) + (0.03 * (n - 0.42) + 0.010 * grit) * ((1.0 - t) * 4.0).min(1.0) - 0.0015 * t;
        (vec3(p.x, y, p.y), p)
    });
}
/// Riven wooden lath from `a` to `b`, `side` across its width, both ends splintered.
fn lath(m: &mut Mesh, r: &mut Rng, a: Vec3, b: Vec3, side: Vec3, w: f32) {
    let d = (b - a).normalize_or(Vec3::X);
    let s = (side - d * side.dot(d)).normalize_or(d.any_orthonormal_vector());
    let (n, len, t) = (s.cross(d), a.distance(b), 0.0065);
    let (bow, tw) = (r.range(-0.02, 0.02) * len, r.range(-0.25, 0.25));
    let at = |x: f32, u: f32, v: f32| {
        let k = x.clamp(0.0, 1.0);
        let (c, q) = ((tw * k).cos(), (tw * k).sin());
        a + d * (len * x) + n * (bow * (k * PI).sin()) + (s * c + n * q) * (u * w * 0.5) + (n * c - s * q) * (v * t * 0.5)
    };
    let mut o = Mesh::new();
    let sec = [(-1.0, -1.0), (-1.0, 1.0), (1.0, 1.0), (1.0, -1.0)];
    for i in 0..4 {
        let (p, q) = (sec[i], sec[(i + 1) % 4]);
        sheet(&mut o, 1, 4, 0.0, M::Floorboards, None, |u, v| {
            let (y, z) = (lerp(p.0, q.0, u), lerp(p.1, q.1, u));
            (at(v, y, z), vec2((y * w + z * t) * 0.5 + a.y, v * len))
        });
    }
    // splinters: slivers of the section drawn out to a point
    for (x, sg) in [(0.0f32, -1.0f32), (1.0, 1.0)] {
        let mut u0 = -1.0;
        while u0 < 0.98 {
            let u1 = (u0 + r.range(0.25, 0.9)).min(1.0);
            let l = (0.004 + 0.045 * r.f().powi(2)) / len;
            let tip = at(x + sg * l, lerp(u0, u1, r.f()), r.range(-0.8, 0.8));
            let c = [at(x, u0, -1.0), at(x, u1, -1.0), at(x, u1, 1.0), at(x, u0, 1.0)];
            for i in 0..4 {
                let (p, q) = if sg < 0.0 { (c[i], c[(i + 1) % 4]) } else { (c[(i + 1) % 4], c[i]) };
                let nn = (q - p).cross(tip - p).normalize_or(d);
                let v = [p, q, tip].map(|p| o.vert(p, nn, vec2(p.dot(s), p.dot(d))));
                o.tri(v[0], v[1], v[2], M::Floorboards);
            }
            u0 = u1;
        }
    }
    m.add(&o, Affine3A::IDENTITY);
}

/// Heap of fallen ceiling: plaster slabs, laths and dust, `radius` metres across the foot, about a third as high.
pub fn plaster_rubble(radius: f32, seed: u32) -> Mesh {
    let (mut o, mut r) = (Mesh::new(), Rng::new(seed));
    let high = radius * 0.26;
    mound(&mut o, radius * 0.8, high * 0.8, seed, M::Plaster);
    let top = |p: Vec2| high * (1.0 - (p.length() / radius).powi(2)).max(0.0).powf(1.3);
    let place = |r: &mut Rng, spread: f32| Vec2::from_angle(r.range(0.0, TAU)) * radius * spread * r.f().powf(0.52);
    let area = radius * radius;
    for k in 0..(area * 430.0) as usize + 14 {
        let big = k % 6 == 0;
        let size = if big { r.range(0.09, 0.24) } else { 0.025 + 0.07 * r.f().powi(2) };
        let (poly, thick) = (shard(&mut r, size), r.range(0.011, 0.020));
        let face = if r.chance(0.65) { M::FlakeCream } else { M::Plaster };
        let s = slab(&mut r, &poly, thick, size > 0.05, face, M::Plaster, M::Concrete);
        let c = place(&mut r, if big { 0.8 } else { 1.12 });
        let q = Quat::from_rotation_y(r.range(0.0, TAU)) * Quat::from_rotation_x(if r.chance(0.3) { PI } else { 0.0 } + r.gauss() * 0.30) * Quat::from_rotation_z(r.gauss() * 0.30);
        let s = rest(s.transformed(Affine3A::from_quat(q)));
        o.add(&s, at(c.x, top(c) * 0.93 - 0.004 * r.f(), c.y));
    }
    for _ in 0..(area * 26.0) as usize + 3 {
        let (c, l) = (place(&mut r, 0.85), r.range(0.10, 0.34) * radius.max(0.6));
        let (dir, tilt) = (Vec2::from_angle(r.range(0.0, TAU)), r.range(-0.15, 0.5));
        let d = vec3(dir.x * tilt.cos(), tilt.sin(), dir.y * tilt.cos()) * l;
        let y = top(c) + 0.02 + (-d.y).max(0.0);
        let side = vec3(-dir.y, r.range(-0.5, 0.5), dir.x);
        lath(&mut o, &mut r, vec3(c.x, y, c.y) - d * 0.35, vec3(c.x, y, c.y) + d, side, 0.028);
    }
    let bits = crumbs(&mut r, 6, M::Plaster);
    for _ in 0..(area * 2600.0) as usize + 60 {
        let c = Vec2::from_angle(r.range(0.0, TAU)) * radius * (0.35 + 0.4 * r.f() + 0.35 * r.gauss().abs());
        let s = 0.002 + 0.012 * r.f().powi(3);
        o.add(&bits[r.below(6)], xf(vec3(c.x, top(c) + s * 0.4, c.y), Quat::from_rotation_y(r.f() * TAU), s));
    }
    o
}

/// Low drift of grit and crumbled paint against a wall in the plane z = 0, x in -len/2..len/2, reaching to z = 0.25.
pub fn dust_drift(len: f32, seed: u32) -> Mesh {
    let (mut o, mut r) = (Mesh::new(), Rng::new(seed));
    let deep = |x: f32| {
        let k = fbm2(vec2(x * 1.9 + 4.0, 0.5), 0, 3, seed);
        let ends = smoothstep(0.0, 0.25, len * 0.5 - x.abs());
        (0.06 + 0.22 * smoothstep(0.35, 0.75, k)) * lerp(0.3, 1.0, ends)
    };
    let high = |x: f32, z: f32| {
        let d = deep(x);
        let t = (z / d).clamp(0.0, 1.0);
        let n = fbm2(vec2(x, z) * 30.0 + 40.0, 0, 3, seed ^ 2);
        d * 0.30 * (1.0 - t).powf(1.6) + 0.007 * (n - 0.4) * (1.0 - t).sqrt() * (t * 9.0 + 0.3).min(1.0)
    };
    let nx = (len * 40.0).ceil().max(4.0) as usize;
    sheet(&mut o, nx, 7, 0.0, M::Plaster, None, |u, v| {
        let x = (0.5 - u) * len;
        let z = deep(x) * v * v.sqrt() * (0.85 + 0.3 * vnoise2(vec2(x * 40.0, v * 3.0), 0, seed ^ 4));
        (vec3(x, high(x, z) - 0.0012 * v, z), vec2(x, z))
    });
    let bits = crumbs(&mut r, 5, M::Plaster);
    for k in 0..(len * 170.0) as usize {
        let x = r.range(-len, len) * 0.49;
        let z = (deep(x) * r.f() * 1.35).max(0.004);
        let at = at(x, high(x, z), z);
        if k % 4 == 0 {
            let paint = [M::FlakeCream, M::FlakeGreen, M::FlakeCream][r.below(3)];
            let size = 0.006 + 0.030 * r.f().powi(3);
            o.add(&chip(&mut r, size, paint), at);
        } else {
            let s = 0.0015 + 0.006 * r.f().powi(4);
            o.add(&bits[r.below(5)], at * Affine3A::from_scale(Vec3::splat(s)));
        }
    }
    o
}

/// Splinters of window glass on y = 0 over w x d, thrown out from one side. All `M::Glass`: place it with
/// `vis::NO_SHADOW`.
pub fn broken_glass(w: f32, d: f32, n: usize, seed: u32) -> Mesh {
    let (mut o, mut r) = (Mesh::new(), Rng::new(seed));
    let hub = vec2(r.range(-0.25, 0.25) * w, r.range(-0.25, 0.25) * d);
    for k in 0..n {
        let big = k % 7 == 0;
        let size = if big { r.range(0.05, 0.13) } else { 0.004 + 0.035 * r.f().powi(3) };
        // long daggers: cells squeezed one way
        let mut poly = shard(&mut r, size);
        let (dir, k) = (Vec2::from_angle(r.f() * TAU), r.range(0.25, 0.8));
        poly.iter_mut().for_each(|p| *p -= dir * p.dot(dir) * (1.0 - k));
        let c = if r.chance(0.7) { hub + vec2(r.gauss() * w, r.gauss() * d) * 0.17 } else { vec2(r.range(-w, w), r.range(-d, d)) * 0.5 };
        let c = c.clamp(vec2(-w, -d) * 0.5, vec2(w, d) * 0.5);
        let mut g = Mesh::new();
        pane(&mut g, &poly, 0.003);
        let tilt = if big { 0.05 } else { 0.14 };
        o.add(&tumble(&mut r, &g, tilt), at(c.x, 0.0, c.y));
    }
    o
}
/// Flat convex pane lying at y = 0..t: one face for the glass and a bright edge all round.
fn pane(m: &mut Mesh, poly: &[Vec2], t: f32) {
    let c = poly.iter().copied().sum::<Vec2>() / poly.len().max(1) as f32;
    let up = |p: Vec2, y: f32| vec3(p.x, y, -p.y);
    for (i, &a) in poly.iter().enumerate() {
        let b = poly[(i + 1) % poly.len()];
        let v = [c, a, b].map(|p| m.vert(up(p, t), Vec3::Y, p));
        m.tri(v[0], v[1], v[2], M::Glass);
        // fractured edges scatter pale green; the flat ones flash like metal
        let edge = if hash(a.x.to_bits() ^ b.y.to_bits()) % 4 == 0 { M::Chrome } else { M::CleanWall };
        let n = up(-(b - a).perp(), 0.0).normalize_or(Vec3::X);
        let e = [(a, 0.0), (b, 0.0), (b, t), (a, t)].map(|(p, y)| m.vert(up(p, y), n, vec2(p.x, y)));
        m.tri(e[0], e[1], e[2], edge);
        m.tri(e[0], e[2], e[3], edge);
    }
}

/// Glazed wall tiles (15 cm) fallen on y = 0 over w x d: a few whole, most in pieces, with mortar crumbs.
pub fn broken_tiles(w: f32, d: f32, n: usize, seed: u32) -> Mesh {
    let (mut o, mut r) = (Mesh::new(), Rng::new(seed));
    let sq = 0.075;
    for _ in 0..n {
        let c = vec2(r.range(-w, w), r.range(-d, d)) * 0.47;
        // one tile breaks where it lands: its pieces stay near each other
        let hits: Vec<Vec2> = (0..if r.chance(0.12) { 1 } else { 2 + r.below(5) }).map(|_| vec2(r.range(-sq, sq), r.range(-sq, sq))).collect();
        let (yaw, fly, flip) = (r.f() * TAU, r.range(1.05, 2.4), r.chance(0.3));
        for &h in &hits {
            let mut p = cell(h, &hits, 0.4);
            for e in [Vec2::X, Vec2::Y, Vec2::NEG_X, Vec2::NEG_Y] {
                p = clip(&p, e, sq);
            }
            if p.len() < 3 || r.chance(0.15) {
                continue;
            }
            let mid = p.iter().copied().sum::<Vec2>() / p.len() as f32;
            p.iter_mut().for_each(|q| *q -= mid);
            let mut s = Mesh::new();
            tile(&mut s, &p, mid, sq);
            let q = Quat::from_rotation_y(r.gauss() * 0.25) * Quat::from_rotation_x(if flip { PI } else { 0.0 } + r.gauss() * 0.05) * Quat::from_rotation_z(r.gauss() * 0.05);
            let s = rest(s.transformed(Affine3A::from_quat(q)));
            let g = Quat::from_rotation_y(yaw) * vec3(mid.x, 0.0, -mid.y) * fly;
            o.add(&s, at_yaw(c.x + g.x, 0.0, c.y + g.z, yaw));
        }
    }
    let bits = crumbs(&mut r, 5, M::Plaster);
    for _ in 0..n * 5 {
        let c = vec2(r.range(-w, w), r.range(-d, d)) * 0.5;
        let s = 0.0015 + 0.009 * r.f().powi(3);
        o.add(&bits[r.below(5)], xf(vec3(c.x, s * 0.5, c.y), Quat::from_rotation_y(r.f() * TAU), s));
    }
    o
}
/// Piece `poly` of a tile whose middle is `-mid` away: glaze rolls over only at the tile's own edges.
fn tile(m: &mut Mesh, poly: &[Vec2], mid: Vec2, half: f32) {
    let (t, glaze) = (0.0065, M::CleanWall);
    let k = poly.len();
    let own = |p: Vec2| (p + mid).abs().max_element() > half - 1e-4;
    let ring = |m: &mut Mesh, y: f32, inset: f32, n: Vec3| -> Vec<u32> {
        poly.iter().map(|&p| { let q = if own(p) { p - p.normalize_or_zero() * inset } else { p }; m.vert(vec3(q.x, y, -q.y), n, (p + mid) * 0.8) }).collect()
    };
    let (a, b, c) = (ring(m, t, 0.002, Vec3::Y), ring(m, t, 0.002, Vec3::Y), ring(m, t - 0.0015, 0.0, Vec3::Y));
    let (d, e) = (ring(m, 0.0, 0.0, Vec3::Y), ring(m, 0.0, 0.0, Vec3::NEG_Y));
    for i in 1..k - 1 {
        m.tri(a[0], a[i], a[i + 1], glaze);
        m.tri(e[0], e[i + 1], e[i], M::Plaster);
    }
    let mut s = Mesh { v: std::mem::take(&mut m.v), ..Default::default() };
    for i in 0..k {
        let j = (i + 1) % k;
        let g = if own((poly[i] + poly[j]) * 0.5) { glaze } else { M::Plaster };
        for (p, q, mat) in [(&b, &c, g), (&c, &d, M::Plaster)] {
            s.tri(p[i], q[i], q[j], mat);
            s.tri(p[i], q[j], p[j], mat);
        }
    }
    s.t.append(&mut m.t);
    s.m.append(&mut m.m);
    s.smooth(35.0);
    *m = s;
}

/// Hole torn in a lath and plaster ceiling at y = 0, about `r` in radius, laid over an unbroken ceiling: a black
/// void, broken laths, sagging lips and strips hanging down to half a metre. For a hole with real depth
/// use `ceiling_breach`.
pub fn ceiling_hole(r: f32, seed: u32) -> Mesh {
    hole(r, seed, false)
}
/// As `ceiling_hole`, but with joists and floorboards above, for a ceiling that leaves a square opening of side
/// 3 `r` round the origin. The piece brings its own ceiling out to that square.
pub fn ceiling_breach(r: f32, seed: u32) -> Mesh {
    hole(r, seed, true)
}
fn hole(rad: f32, seed: u32, deep: bool) -> Mesh {
    let (mut o, mut r) = (Mesh::new(), Rng::new(seed));
    let rim = |a: f32| {
        let d = Vec2::from_angle(a);
        rad * (0.62 + 0.55 * vnoise2(d * 1.4 + 3.0, 0, seed) + 0.22 * vnoise2(d * 5.0 + 9.0, 0, seed) + 0.05 * vnoise2(d * 17.0 + 30.0, 0, seed))
    };
    let sag = |a: f32| {
        let k = smoothstep(0.3, 0.8, vnoise2(Vec2::from_angle(a) * 2.1 + 20.0, 0, seed));
        if deep { 0.035 * k } else { 0.020 + 0.030 * k }
    };
    let thick = 0.016;
    let n = (rad * 130.0).clamp(40.0, 110.0) as usize;
    let plan = |a: f32, q: f32| Vec2::from_angle(a) * q;
    // plaster: from sound ceiling to the drooping broken lip, then up its broken thickness
    let outer = |a: f32| if deep { 1.5 * rad / a.cos().abs().max(a.sin().abs()) } else { rim(a) + 0.09 + 0.10 * vnoise2(Vec2::from_angle(a) * 2.7, 0, seed ^ 3) };
    sheet(&mut o, n, 5, 0.0, M::Ceiling, None, |u, v| {
        let a = -u.fract() * TAU;
        let t = v * v;
        let p = plan(a, lerp(rim(a), outer(a), t));
        (vec3(p.x, -sag(a) * (1.0 - v).powi(2) - if deep { 0.0 } else { 0.0008 * (1.0 - v) }, p.y), p)
    });
    sheet(&mut o, n, 3, 0.0, M::Plaster, None, |u, v| {
        let a = u.fract() * TAU;
        let bite = 0.022 * (vnoise2(vec2(a * 14.0, v * 2.0), 0, seed ^ 7) - 0.3) * (v * PI).sin() + 0.012 * v;
        let p = plan(a, rim(a) + bite);
        let y = if deep { lerp(-sag(a), thick, v) } else { -sag(a) + v * (sag(a) - 0.001).min(thick) };
        (vec3(p.x, y, p.y), vec2(a * rad, v * thick))
    });
    let y = if deep { thick + 0.005 } else { -0.0065 };
    if deep {
        let s = rad * 1.6;
        for k in -3..=3 {
            let x = k as f32 * 0.40 + r.range(-0.02, 0.02) + 0.13;
            if x.abs() < s {
                o.bevel_box(vec3(x - 0.024, y + 0.004, -s), vec3(x + 0.024, y + 0.16, s), 0.004, M::Floorboards);
            }
        }
        let mut z = -s;
        while z < s {
            let b = r.range(0.14, 0.17);
            if !r.chance(0.12) {
                o.cuboid(vec3(-s, y + 0.161, z), vec3(s, y + 0.18, z + b - 0.004), M::Floorboards);
            }
            z += b;
        }
        o.quad(vec3(-s, y + 0.4, -s), vec3(2.0 * s, 0.0, 0.0), vec3(0.0, 0.0, 2.0 * s), 9.0, M::Void);
    } else {
        sheet(&mut o, n, 1, 0.0, M::Void, None, |u, v| {
            let p = plan(-u.fract() * TAU, v * (rim(-u.fract() * TAU) + 0.02));
            (vec3(p.x, -0.0015, p.y), p)
        });
    }
    // laths along x: whole, snapped in the middle, or gone
    let mut z = -rad * 1.2;
    while z < rad * 1.2 {
        let inside: Vec<f32> = (0..=60).map(|k| (k as f32 / 30.0 - 1.0) * rad * 1.4).filter(|&x| vec2(x, z).length() < rim(z.atan2(x)) + 0.015).collect();
        if let (Some(&a), Some(&b)) = (inside.first(), inside.last()) && b - a > 0.05 {
            let (ends, side) = (if deep { 0.12 } else { 0.0 }, Vec3::Z);
            let p = |x: f32| vec3(x, y, z);
            let pick = r.f();
            if pick < 0.16 {
                lath(&mut o, &mut r, p(a - ends), p(b + ends), side, 0.028);
            } else if pick < 0.86 {
                // stubs either side, some knocked downwards
                let (l1, l2) = (r.range(0.02, 0.38) * (b - a), r.range(0.02, 0.38) * (b - a));
                for (x, l, sg) in [(a - ends, l1 + ends, 1.0), (b + ends, l2 + ends, -1.0)] {
                    let dip = if r.chance(0.3) { r.range(0.1, 0.9) } else { r.range(0.0, 0.06) };
                    let skew = r.range(-0.05, 0.05);
                    lath(&mut o, &mut r, p(x), p(x) + vec3(sg * dip.cos(), -dip.sin(), skew) * l, side, 0.028);
                }
            }
        }
        z += 0.037;
    }
    // paint and scrim hanging off the lip, and lumps still held by horsehair
    for _ in 0..(rad * 30.0) as usize + 5 {
        let a = r.f() * TAU;
        let (len, wd, d) = (r.range(0.05, 0.26), r.range(0.025, 0.11), Vec2::from_angle(a + PI + r.gauss() * 0.2));
        let k = d.perp() * wd * 0.5;
        let poly = [-k, k, k * 0.9 + d * len * 0.6, k * r.range(0.2, 0.9) + d * len, -k * r.range(0.2, 0.9) + d * len * r.range(0.8, 1.0), -k * 1.1 + d * len * 0.5];
        let mut s = Mesh::new();
        Plate { poly: &poly, dir: d, hold: 0.0, roll: r.range(2.0, 4.0), stop: r.range(1.1, 1.8), paint: M::FlakeCream, under: M::Plaster }.build(&mut s, &mut r);
        s.m.iter_mut().zip(&s.t).filter(|(_, t)| t.iter().all(|&i| s.v[i as usize].p.z < 0.0017)).for_each(|(m, _)| *m = M::FlakeCream);
        let c = plan(a, rim(a) + 0.02);
        o.add(&s.transformed(Affine3A::from_rotation_x(FRAC_PI_2)), at(c.x, -sag(a) + 0.002, c.y));
    }
    for _ in 0..(rad * 12.0) as usize + 2 {
        let (a, size) = (r.f() * TAU, r.range(0.03, 0.10));
        let poly = shard(&mut r, size);
        let s = slab(&mut r, &poly, 0.015, true, M::Plaster, M::Plaster, M::Plaster);
        let c = plan(a, rim(a) - size * 0.25);
        o.add(&s, xf(vec3(c.x, -sag(a) - 0.012, c.y), Quat::from_rotation_y(-a) * Quat::from_rotation_z(-r.range(0.4, 1.3)), 1.0));
    }
    // an old rubber-covered lamp flex
    let a = r.f() * TAU;
    let (c, d) = (plan(a, rim(a) * 0.55), r.range(0.25, 0.55) * rad.max(0.5));
    let swing = r.range(-0.04, 0.04);
    let sway = |k: f32| vec3(swing * k, 0.0, 0.03 * k);
    let flex = curve(&[vec3(c.x, -0.001 + if deep { 0.1 } else { 0.0 }, c.y), vec3(c.x, -d * 0.4, c.y) + sway(1.0), vec3(c.x, -d * 0.8, c.y) - sway(0.6), vec3(c.x, -d, c.y) + sway(1.4)], 6);
    o.tube(&flex, 0.0035, 6, M::Rubber);
    o
}

// ---------------------------------------------------------------- paper

/// A4-ish sheet, face up on y = 0, head towards -Z, uv 0..1 across it. `curl` lifts corners, `wear` creases it.
fn page(r: &mut Rng, curl: f32, wear: f32) -> Mesh {
    let (w, l) = (0.21, 0.297);
    let s = r.u();
    // up to three lifted corners or edges
    let lifts: Vec<(Vec2, f32, f32)> = (0..3)
        .map(|_| {
            let d = vec2(if r.chance(0.5) { 1.0 } else { -1.0 } * r.range(0.3, 1.0), if r.chance(0.5) { 1.0 } else { -1.0 } * r.range(0.3, 1.0)).normalize();
            (d, r.range(0.02, 0.09), curl * r.range(4.0, 15.0) * r.f())
        })
        .collect();
    let folds: Vec<(Vec2, f32, f32)> = (0..2).map(|_| (Vec2::from_angle(r.f() * PI), r.range(-0.05, 0.05), wear * r.range(-0.12, 0.12))).collect();
    let letter = r.chance(0.35);
    let mut m = Mesh::new();
    sheet(&mut m, 7, 10, 0.0003, M::Paper, None, |u, v| {
        let q = vec2(u, 1.0 - v);
        let mut p = (q - 0.5) * vec2(w, l);
        let mut y = 0.0015 * vnoise2(p * 30.0, 0, s) + wear * 0.006 * ridge2(p * 9.0, 0, 2, s ^ 1);
        for &(d, c, k) in &folds {
            y += (p.dot(d) - c).abs() * k;
        }
        if letter {
            // folded in three for an envelope once
            y += 0.10 * ((p.y.abs() - 0.0495).abs() - 0.02).abs();
        }
        for &(d, c, k) in &lifts {
            let x = p.dot(d) - c;
            if x > 0.0 && k > 0.1 {
                // roll up on a cylinder of curvature k
                let a = (x * k).min(4.0);
                p += d * (a.sin() / k - x);
                y += (1.0 - a.cos()) / k;
            }
        }
        (vec3(p.x, y, p.y), q)
    });
    // blank reverse, from the margin of the page
    let n = m.v.len() as u32;
    for i in 0..n {
        let v = m.v[i as usize];
        m.vert(v.p - v.n * 0.0003, -v.n, vec2(0.012 + 0.04 * v.uv.x, 0.1 + 0.8 * v.uv.y));
    }
    for i in 0..m.t.len() {
        let [a, b, c] = m.t[i].map(|k| k + n);
        m.tri(a, c, b, M::Paper);
    }
    m
}
/// Sheet screwed up and thrown away, 7-9 cm.
fn wad(r: &mut Rng) -> Mesh {
    let mut m = Mesh::new();
    m.sphere(Vec3::ZERO, 1.0, 22, M::Paper);
    let (s, rad) = (r.u(), r.range(0.046, 0.060));
    let cut: Vec<(Vec3, f32)> = (0..46).map(|_| (vec3(r.gauss(), r.gauss(), r.gauss()).normalize_or(Vec3::Y), r.range(0.62, 1.05))).collect();
    m.v.iter_mut().for_each(|v| {
        // facets: the nearest of many random planes, with a few deep creases
        let q = cut.iter().fold(1.15f32, |a, (n, d)| { let c = n.dot(v.p); if c > 0.05 { a.min(d / c) } else { a } });
        let crease = ridge2(vec2(v.p.x + v.p.z * 0.6, v.p.y - v.p.z * 0.4) * 1.6 + 4.0, 0, 2, s);
        v.p *= rad * (q - 0.45 * smoothstep(0.75, 1.0, crease));
    });
    m.smooth(12.0);
    let k = r.f();
    m.v.iter_mut().for_each(|v| v.uv = vec2(0.02 + 0.9 * (v.uv.x * 0.15 + k).fract(), 0.1 + v.uv.y * 0.25));
    tumble(r, &m, 1.0)
}
/// Loose case notes on y = 0 over w x d: flat, curled, folded and screwed up, gathering in slides.
pub fn papers(w: f32, d: f32, n: usize, seed: u32) -> Mesh {
    let (mut o, mut r) = (Mesh::new(), Rng::new(seed));
    let hubs: Vec<(Vec2, f32)> = (0..1 + n / 9).map(|_| (vec2(r.range(-w, w), r.range(-d, d)) * 0.36, r.f() * TAU)).collect();
    let mut done: Vec<Vec2> = vec![];
    for _ in 0..n {
        let (h, dir) = hubs[r.below(hubs.len())];
        let slid = r.chance(0.6);
        let c = if slid { h + Vec2::from_angle(dir) * r.range(-0.1, 0.45) + vec2(r.gauss(), r.gauss()) * 0.09 } else { vec2(r.range(-w, w), r.range(-d, d)) * 0.5 };
        let c = c.clamp(vec2(0.13 - w * 0.5, 0.13 - d * 0.5).min(Vec2::ZERO), vec2(w * 0.5 - 0.13, d * 0.5 - 0.13).max(Vec2::ZERO));
        let yaw = if slid { dir + r.gauss() * 0.45 } else { r.f() * TAU };
        let kind = r.f();
        let m = if kind < 0.09 {
            wad(&mut r)
        } else {
            let (curl, wear) = (if r.chance(0.55) { r.f() } else { 0.15 }, r.f().powi(2));
            let mut m = page(&mut r, curl, wear);
            if kind < 0.20 {
                // folded over, springing open
                let (open, f, d) = (r.range(0.05, 0.7), r.range(-0.04, 0.04), Vec2::from_angle(FRAC_PI_2 + r.gauss() * 0.08));
                m.deform(|p| {
                    let x = p.x * d.x + p.z * d.y - f;
                    if x < 0.0 { return p; }
                    let k = 0.004;
                    let a = (x / k).min(PI - open);
                    let past = x - a * k;
                    let (along, y) = (a.sin() * k + a.cos() * past, k - a.cos() * k + a.sin() * past + p.y * 0.2);
                    vec3(p.x + d.x * (along - x), y + 0.001, p.z + d.y * (along - x))
                });
            }
            if r.chance(0.3) {
                m = m.transformed(Affine3A::from_rotation_z(PI));
            }
            rest(m)
        };
        let under = done.iter().filter(|p| p.distance(c) < 0.21).count();
        done.push(c);
        o.add(&m, at_yaw(c.x, under as f32 * 0.0011, c.y, yaw));
    }
    o
}
/// One sheet drifting in the air, centred on the origin, head towards -Z and face up before you turn it.
pub fn paper_sheet(seed: u32) -> Mesh {
    let mut r = Rng::new(seed);
    let mut m = page(&mut r, 0.35, 0.5);
    let (d, k, j) = (Vec2::from_angle(r.f() * TAU), r.range(2.5, 6.0), r.range(-9.0, 9.0));
    m.deform(|p| {
        let x = p.x * d.x + p.z * d.y;
        let y = p.z * d.x - p.x * d.y;
        let k = k + j * y;
        let k = if k.abs() < 0.3 { 0.3 } else { k };
        let a = x * k;
        let s = a.sin() / k - x;
        vec3(p.x + d.x * s, p.y + (1.0 - a.cos()) / k, p.z + d.y * s)
    });
    let (lo, hi) = m.bounds();
    m.transformed(Affine3A::from_translation(-(lo + hi) * 0.5))
}

// ---------------------------------------------------------------- cloth, leather, belongings

fn flat2(a: f32) -> Vec3 {
    vec3(a.cos(), 0.0, a.sin())
}
/// Brown vulcanised-fibre suitcase board and raw leather.
const CARD: M = M::Leaf;

/// Cloth bundled up and let fall: positions of an `nx` x `ny` grid of threads `gap` apart, settled on y = 0 and over
/// a few hidden wads of itself. Position-based dynamics with friction and self-collision, so it crumples and
/// drapes like the real thing.
fn drop_cloth(r: &mut Rng, nx: usize, ny: usize, gap: f32) -> Vec<Vec3> {
    let id = |i: usize, j: usize| j * nx + i;
    let (seed, tight) = (r.u(), r.range(0.46, 0.60));
    let wads: Vec<(Vec3, f32)> = (0..4).map(|k| (flat2(r.f() * TAU) * (0.035 + 0.045 * k as f32) * r.range(0.6, 1.2), r.range(0.022, 0.050))).map(|(c, q)| (c + Vec3::Y * q * 0.7, q)).collect();
    let mut p: Vec<Vec3> = (0..nx * ny)
        .map(|k| {
            let q = vec2((k % nx) as f32 - nx as f32 * 0.5, (k / nx) as f32 - ny as f32 * 0.5) * gap;
            let warp = vec2(fbm2(q * 4.0 + 9.0, 0, 2, seed), fbm2(q * 4.0 + 40.0, 0, 2, seed ^ 1)) - 0.5;
            // looser towards the hem
            let k = lerp(tight, 0.85, smoothstep(0.18, 0.55, (q + warp * 0.3).length()));
            let y = 0.12 + 0.34 * (1.0 - k) * (2.6 * fbm2(q * 4.6 + 3.0, 0, 1, seed ^ 2) + 0.6 * fbm2(q * 9.0, 0, 1, seed ^ 3));
            vec3(q.x * k + warp.x * 0.16, y, q.y * k + warp.y * 0.16)
        })
        .collect();
    let mut old = p.clone();
    let mut link: Vec<(usize, usize, f32, f32)> = vec![];
    for j in 0..ny {
        for i in 0..nx {
            for (di, dj, stiff) in [(1, 0, 1.0), (0, 1, 1.0), (1, 1, 0.4), (2, 0, 0.45), (0, 2, 0.45), (3, 0, 0.12), (0, 3, 0.12)] {
                if i + di < nx && j + dj < ny {
                    link.push((id(i, j), id(i + di, j + dj), gap * ((di * di + dj * dj) as f32).sqrt(), stiff * 0.5));
                    if di == 1 && dj == 1 {
                        link.push((id(i + 1, j), id(i, j + 1), gap * 1.4142, stiff * 0.5));
                    }
                }
            }
        }
    }
    const B: usize = 4096;
    let cell = |q: Vec3| (q / gap).floor().as_ivec3();
    let (mut head, mut next) = (vec![u32::MAX; B], vec![0u32; p.len()]);
    for _ in 0..90 {
        for (q, o) in p.iter_mut().zip(&mut old) {
            let v = (*q - *o) * 0.96;
            *o = *q;
            *q += v + vec3(0.0, -0.0027, 0.0);
        }
        for pass in 0..8 {
            for &(a, b, l, k) in &link {
                let d = p[b] - p[a];
                let c = d * ((1.0 - l / d.length().max(1e-6)) * k);
                p[a] += c;
                p[b] -= c;
            }
            // threads keep their distance: this is what gives the heap its body
            if pass % 4 == 3 {
                head.fill(u32::MAX);
                for (i, &q) in p.iter().enumerate() {
                    let c = cell(q);
                    let h = hash3(c.x, c.y, c.z, 1) as usize % B;
                    next[i] = head[h];
                    head[h] = i as u32;
                }
                for i in 0..p.len() {
                    let c = cell(p[i]);
                    for k in 0..27 {
                        let mut j = head[hash3(c.x + k % 3 - 1, c.y + k / 3 % 3 - 1, c.z + k / 9 - 1, 1) as usize % B];
                        while j != u32::MAX {
                            let d = p[j as usize] - p[i];
                            let l = d.length();
                            if j as usize > i && l < gap * 0.6 && l > 1e-6 {
                                let c = d * ((gap * 0.6 / l - 1.0) * 0.4);
                                p[i] -= c;
                                p[j as usize] += c;
                            }
                            j = next[j as usize];
                        }
                    }
                }
            }
            for (q, o) in p.iter_mut().zip(&old) {
                for &(c, w) in &wads {
                    let d = *q - c;
                    if d.length_squared() < w * w {
                        *q = (c + d.normalize_or(Vec3::Y) * w).lerp(*o, 0.25);
                    }
                }
                if q.y < 0.002 {
                    *q = vec3(lerp(q.x, o.x, 0.6), 0.002, lerp(q.z, o.z, 0.6));
                }
            }
        }
    }
    p
}
/// Heap of torn sheet or ward gown dropped on the floor, 0.5 m across; odd seeds add a dark rag beside it. Each call
/// runs a cloth simulation (a few tenths of a second), so build once and reuse the mesh.
pub fn rags(seed: u32) -> Mesh {
    let (mut o, mut r) = (Mesh::new(), Rng::new(seed));
    for k in 0..1 + seed % 2 {
        let (nx, ny, gap) = if k == 0 { (56, 74, 0.0125) } else { (34, 44, 0.0125) };
        let (p, s) = (drop_cloth(&mut r, nx, ny, gap), r.u());
        let mat = if k == 0 { M::Sheet } else { M::ClothDark };
        let a = r.f() * TAU;
        let off = if k == 0 { Vec3::ZERO } else { vec3(a.cos(), 0.0, a.sin()) * 0.42 };
        let mid = p.iter().copied().sum::<Vec3>() / p.len() as f32 * vec3(1.0, 0.0, 1.0);
        sheet(&mut o, nx - 1, ny - 1, 0.0009, mat, Some(mat), |u, v| {
            // u runs backwards so that the front faces up
            let (i, j) = (nx - 1 - (u * (nx - 1) as f32).round() as usize, (v * (ny - 1) as f32).round() as usize);
            let q = p[j * nx + i];
            // torn, not cut
            let hem = if i == 0 || j == 0 || i == nx - 1 || j == ny - 1 { vec3(vnoise2(vec2(i as f32, j as f32) * 0.3, 0, s) - 0.5, 0.0, vnoise2(vec2(i as f32, j as f32) * 0.3, 0, s ^ 1) - 0.5) * 0.02 } else { Vec3::ZERO };
            (q - mid + hem + off, vec2(i as f32, j as f32) * gap)
        });
        // loose threads along the tear
        for _ in 0..26 {
            let i = r.below(nx);
            let (a, b) = if r.chance(0.5) { (i, nx + i) } else { ((ny - 1) * nx + i, (ny - 2) * nx + i) };
            let (q, d) = (p[a] - mid + off, (p[a] - p[b]).normalize_or(Vec3::X));
            let l = r.range(0.01, 0.05);
            let side = flat2(r.f() * TAU);
            let path = [q, q + d * l * 0.5 + side * l * 0.15, q + d * l * 0.8 + side * l * 0.5].map(|p| p.max(vec3(-9.0, 0.002, -9.0)));
            o.tube(&curve(&path, 3), 0.0004, 3, mat);
        }
    }
    rest(o)
}

/// Flat strap along `pts`, `side` across its width, thickness growing towards `side x direction`. Rounded edges.
fn strap(m: &mut Mesh, pts: &[Vec3], side: Vec3, w: f32, t: f32, mat: M) {
    let (h, n) = (w * 0.5, pts.len());
    let sec = [(-h, 0.0), (-h, t * 0.6), (-h + t * 0.5, t), (h - t * 0.5, t), (h, t * 0.6), (h, 0.0)];
    let k = sec.len() as u32;
    let mut o = Mesh::new();
    let mut len = 0.0;
    for (i, &p) in pts.iter().enumerate() {
        let d = (pts[(i + 1).min(n - 1)] - pts[i.saturating_sub(1)]).normalize_or(Vec3::X);
        let up = side.cross(d).normalize_or(Vec3::Y);
        let s = d.cross(up);
        len += if i > 0 { p.distance(pts[i - 1]) } else { 0.0 };
        for (a, b) in sec {
            o.vert(p + s * a + up * b, up, vec2(a + b, len));
        }
    }
    for i in 0..n as u32 - 1 {
        for j in 0..k {
            let (a, b) = (i * k + j, i * k + (j + 1) % k);
            o.tri(a, a + k, b + k, mat);
            o.tri(a, b + k, b, mat);
        }
    }
    let last = (n as u32 - 1) * k;
    for j in 1..k - 1 {
        o.tri(0, j, j + 1, mat);
        o.tri(last, last + j + 1, last + j, mat);
    }
    o.smooth(50.0);
    m.add(&o, Affine3A::IDENTITY);
}
/// Roller buckle, flat in the XY plane, `w` wide inside, with its prong lying across.
fn buckle(w: f32, mat: M) -> Mesh {
    let (a, b, t) = (w * 0.5 + 0.0025, w * 0.42, (w * 0.055).max(0.0011));
    let mut m = Mesh::new();
    let ring = [vec3(0.0, b, 0.0), vec3(a, b, 0.0), vec3(a, -b, 0.0), vec3(-a, -b, 0.0), vec3(-a, b, 0.0), vec3(0.0, b, 0.0)];
    m.tube(&bend(&ring, w * 0.14, 3), t, 6, mat);
    m.tube(&[vec3(0.0, -b, 0.0), vec3(0.0, -b * 0.2, t * 1.4), vec3(0.0, b * 1.08, t * 1.1)], t * 0.7, 5, mat);
    m
}
/// Triangles of `m` where `n . p > d`, cut cleanly.
fn cut(m: &Mesh, n: Vec3, d: f32) -> Mesh {
    let mut o = Mesh::new();
    for (t, &mat) in m.t.iter().zip(&m.m) {
        let v = t.map(|i| m.v[i as usize]);
        let mut out: Vec<Vertex> = vec![];
        for i in 0..3 {
            let (a, b) = (v[i], v[(i + 1) % 3]);
            let (da, db) = (n.dot(a.p) - d, n.dot(b.p) - d);
            if da > 0.0 {
                out.push(a);
            }
            if da * db < 0.0 {
                let k = da / (da - db);
                out.push(Vertex { p: a.p.lerp(b.p, k), n: a.n.lerp(b.n, k).normalize_or(a.n), uv: a.uv.lerp(b.uv, k) });
            }
        }
        let base = o.v.len() as u32;
        o.v.extend(&out);
        for i in 2..out.len() as u32 {
            o.tri(base, base + i - 1, base + i, mat);
        }
    }
    o
}

/// Rounded-rectangle shell in rings of (inset, height, material of the band that follows), closed at both ends.
fn loft_rect(w: f32, d: f32, rad: f32, prof: &[(f32, f32, M)]) -> Mesh {
    const S: usize = 6;
    let mut m = Mesh::new();
    let k = 4 * (S as u32 + 1);
    for &(q, y, _) in prof {
        let rr = (rad - q).max(0.003);
        for c in 0..4 {
            let (sx, sz) = [(1.0, 1.0), (-1.0, 1.0), (-1.0, -1.0), (1.0, -1.0)][c];
            for i in 0..=S {
                let a = (c as f32 + i as f32 / S as f32) * FRAC_PI_2;
                m.vert(vec3(sx * (w * 0.5 - q - rr) + a.cos() * rr, y, sz * (d * 0.5 - q - rr) + a.sin() * rr), Vec3::Y, Vec2::ZERO);
            }
        }
    }
    for (l, p) in prof.windows(2).enumerate() {
        for i in 0..k {
            let (a, b) = (l as u32 * k + i, l as u32 * k + (i + 1) % k);
            m.tri(a, a + k, b + k, p[0].2);
            m.tri(a, b + k, b, p[0].2);
        }
    }
    let last = prof.len() - 1;
    for (l, flip) in [(0, false), (last, true)] {
        let c = m.vert(vec3(0.0, prof[l].1, 0.0), Vec3::Y, Vec2::ZERO);
        let o = l as u32 * k;
        for i in 0..k {
            let (a, b) = (o + i, o + (i + 1) % k);
            if flip { m.tri(c, b, a, prof[last].2) } else { m.tri(c, a, b, prof[0].2) }
        }
    }
    m
}
/// Half a suitcase, open side up, standing on y = 0: skin, metal lip, lining, riveted corner caps.
fn tray(r: &mut Rng, w: f32, d: f32, h: f32, skin: M, lining: M) -> Mesh {
    let s = r.u();
    let rad = 0.028;
    let mut m = loft_rect(w, d, rad, &[
        (0.13, 0.0, skin), (0.06, 0.0, skin), (0.013, 0.0, skin), (0.006, 0.0015, skin), (0.0015, 0.006, skin), (0.0, 0.013, skin),
        (0.0, h * 0.5, skin), (0.0, h - 0.009, M::Brass), (-0.0016, h - 0.0085, M::Brass), (-0.0016, h - 0.001, M::Brass), (0.0004, h, M::Brass),
        (0.004, h, lining), (0.004, 0.010, lining), (0.010, 0.005, lining), (0.08, 0.0048, lining),
    ]);
    // knocks, and board that has gone soft
    m.v.iter_mut().for_each(|v| {
        let n = fbm3(v.p * 9.0 + 5.0, 3, s) - 0.5;
        let mid = (1.0 - (v.p.x / w * 2.0).abs()).min(1.0 - (v.p.z / d * 2.0).abs()).clamp(0.0, 1.0);
        v.p.y += (0.004 * mid + 0.003 * n * mid.sqrt()) * if v.p.y < 0.008 { 1.0 } else { 0.0 };
        v.p.x += 0.004 * n;
        v.p.z += 0.004 * (fbm3(v.p * 7.0 + 25.0, 2, s) - 0.5);
    });
    m.smooth(55.0);
    m.box_uv();
    let mut puffed = m.clone();
    puffed.v.iter_mut().for_each(|v| v.p += v.n * 0.0014);
    for (sx, sz) in [(1.0, 1.0), (-1.0, 1.0), (-1.0, -1.0), (1.0, -1.0)] {
        let n = vec3(sx, -1.15, sz);
        let mut c = cut(&cut(&puffed, n, (w + d) * 0.5 - 0.062), Vec3::NEG_Y, -h * 0.85);
        outside(&mut c, w, d);
        m.add(&c.painted(CARD), Affine3A::IDENTITY);
        for (x, y, z, nn) in [(0.034, 0.0135, 0.0, vec3(0.0, 0.0, sz)), (0.0, 0.0135, 0.034, vec3(sx, 0.0, 0.0))] {
            let p = vec3(sx * (w * 0.5 - x), y, sz * (d * 0.5 - z));
            m.sphere(p + nn * 0.0004, 0.0028, 6, M::Brass);
        }
    }
    m
}
/// Drop triangles that belong to the inside of a shell `w` x `d`.
fn outside(m: &mut Mesh, w: f32, d: f32) {
    let keep: Vec<bool> = m.t.iter().map(|t| t.iter().any(|&i| { let v = m.v[i as usize]; v.n.dot(vec3(v.p.x / w, if v.p.y < 0.03 { -0.4 } else { 0.0 }, v.p.z / d)) > 0.0 })).collect();
    let mut k = keep.iter();
    m.t.retain(|_| *k.next().unwrap_or(&true));
    let mut k = keep.iter();
    m.m.retain(|_| *k.next().unwrap_or(&true));
}
/// Folded garment, `n` thicknesses, centred, on y = 0.
fn folded(r: &mut Rng, w: f32, d: f32, h: f32, mat: M) -> Mesh {
    let mut m = Mesh::new();
    let n = 2 + r.below(2);
    let t = h / n as f32;
    for i in 0..n {
        let (s, q) = (r.u(), 1.0 - 0.06 * r.f());
        let mut l = Mesh::new();
        // each layer is a long flat loop: a rounded fold in front, loose edges behind
        sheet(&mut l, 14, 12, 0.0, mat, None, |u, v| {
            let a = v * TAU;
            let (cx, cy) = (a.cos(), a.sin());
            let z = cx.signum() * cx.abs().powf(0.30) * d * 0.5 * q;
            let y = cy.signum() * cy.abs().powf(0.55) * t * 0.5;
            let x = (0.5 - u) * w * q;
            let k = fbm2(vec2(x * 16.0, z * 16.0 + v), 0, 3, s) - 0.5;
            let ends = 1.0 - 0.8 * smoothstep(0.43, 0.5, (u - 0.5).abs());
            (vec3(x + 0.02 * k, y * ends * (1.0 + 0.6 * k) + t * (i as f32 + 0.5) + 0.012 * k, z + 0.02 * k), vec2(x, z + y))
        });
        m.add(&l, Affine3A::IDENTITY);
    }
    m
}

/// Suitcase left behind by a patient. 0: strapped shut, lying flat (0.62 x 0.19 x 0.42). 1: open, half unpacked.
/// 2: smaller, shut, standing on its long edge with a tag on the handle. 3: open wide and empty, straps trailing.
/// Handle and catches face +Z.
pub fn suitcase(variant: u32) -> Mesh {
    let v = variant % 4;
    let mut r = Rng::new(variant.wrapping_mul(977) ^ 0x5c);
    let (w, d, h) = [(0.62, 0.42, 0.115), (0.60, 0.40, 0.12), (0.52, 0.34, 0.10), (0.66, 0.43, 0.115)][v as usize];
    let (skin, lining) = [(CARD, M::Mattress), (M::Leather, M::Mattress), (M::Leather, M::Sheet), (CARD, M::Sheet)][v as usize];
    let lid_h = 0.07;
    let mut m = tray(&mut r, w, d, h, skin, lining);
    let mut lid = tray(&mut r, w, d, lid_h, skin, lining);
    // catches: spring plate on the body, hasp on the lid
    for sx in [-1.0, 1.0] {
        let x = sx * w * 0.32;
        m.bevel_box(vec3(x - 0.020, h - 0.040, d * 0.5), vec3(x + 0.020, h - 0.006, d * 0.5 + 0.0055), 0.002, M::Brass);
        m.bevel_box(vec3(x - 0.008, h - 0.034, d * 0.5 + 0.004), vec3(x + 0.008, h - 0.012, d * 0.5 + 0.0085), 0.0015, M::Steel);
        lid.bevel_box(vec3(x - 0.011, lid_h - 0.020, -d * 0.5 - 0.0045), vec3(x + 0.011, lid_h + if v % 2 == 0 { 0.012 } else { 0.004 }, -d * 0.5), 0.0015, M::Brass);
    }
    // handle: stitched leather grip between two loops
    let (hy, hz) = (h * 0.52, d * 0.5);
    let grip = curve(&[vec3(-0.068, hy, hz + 0.004), vec3(-0.058, hy - 0.012, hz + 0.022), vec3(0.0, hy - 0.019, hz + 0.033), vec3(0.058, hy - 0.013, hz + 0.022), vec3(0.068, hy, hz + 0.004)], 5);
    m.tube(&grip, 0.0075, 10, M::Leather);
    for sx in [-1.0, 1.0] {
        m.bevel_box(vec3(sx * 0.069 - 0.011, hy - 0.012, hz), vec3(sx * 0.069 + 0.011, hy + 0.012, hz + 0.004), 0.0015, M::Brass);
        let c = vec3(sx * 0.068, hy, hz + 0.006);
        let ring: Vec<Vec3> = (0..=12).map(|i| { let a = i as f32 / 12.0 * TAU; c + vec3(0.0, a.sin() * 0.010, a.cos() * 0.008) }).collect();
        m.tube(&ring, 0.0016, 5, M::Brass);
    }
    // lid: hinged along the back. Built open side up, so shut means turned right over.
    let open = [0.0f32, 1.85, 0.0, PI - 0.06][v as usize];
    let hinge = vec3(0.0, h + 0.0015, -d * 0.5);
    let shut = Affine3A::from_translation(vec3(0.0, lid_h, d * 0.5)) * Affine3A::from_rotation_x(PI);
    m.add(&lid, Affine3A::from_translation(hinge) * Affine3A::from_rotation_x(-open) * shut);
    let total = h + lid_h + 0.0015;
    if v % 2 == 0 {
        // a ward label and scabs of lifting skin on the lid
        let mut f = Mesh::new();
        let q = Vec2::from_angle(-0.05 + 0.1 * r.f());
        sheet(&mut f, 8, 6, 0.0003, M::Paper, Some(M::Paper), |u, t| {
            let p = vec2(0.5 - u, 0.5 - t);
            let lift = 0.05 * ((-p.x - p.y * 0.8 - 0.62).max(0.0) + 0.5 * (p.x - p.y - 0.85).max(0.0));
            (((p * vec2(0.105, 0.068)).rotate(q) + vec2(0.01, 0.03)).extend(0.002 + lift), vec2(0.1 + 0.6 * p.x + 0.3, 0.12 - 0.25 * p.y))
        });
        for _ in 0..9 {
            let c = vec2(r.range(-0.44, 0.44) * w, if r.chance(0.5) { 1.0 } else { -1.0 } * r.range(0.28, 0.42) * d);
            if v == 0 && [0.27, -0.25].iter().any(|b| (c.x - b * w).abs() < 0.04) {
                continue;
            }
            let size = r.range(0.008, 0.032);
            let poly: Vec<Vec2> = shard(&mut r, size).iter().map(|p| *p + c).collect();
            let dir = edge_dir(&poly, -c);
            Plate { poly: &poly, dir, hold: 0.1, roll: r.range(0.3, 1.5), stop: 9.0, paint: skin, under: M::Floorboards }.build(&mut f, &mut r);
        }
        f.m.iter_mut().for_each(|m| if *m == M::Plaster { *m = M::Floorboards });
        // the board sags in the middle
        f.v.iter_mut().for_each(|a| a.p.z -= 0.0035 * (1.0 - (a.p.x / w * 2.0).abs()).min(1.0 - (a.p.y / d * 2.0).abs()).max(0.0) + 0.001);
        m.add(&f, at(0.0, total, 0.0) * Affine3A::from_rotation_x(-FRAC_PI_2));
    }
    let belts = [w * 0.27, -w * 0.25];
    match v {
        0 => {
            for x in belts {
                let x = x + r.range(-0.01, 0.01);
                let (y0, y1, z) = (-0.0032, total + 0.001, d * 0.5 + 0.002);
                let path = [vec3(x, y1, 0.05), vec3(x, y1, z), vec3(x, y0, z), vec3(x, y0, -z), vec3(x, y1, -z), vec3(x, y1, 0.0), vec3(x + 0.004, y1 + 0.004, 0.10), vec3(x + 0.006, y1 + 0.006, 0.15)];
                strap(&mut m, &bend(&path, 0.030, 4), Vec3::X, 0.027, 0.003, M::Leather);
                m.add(&buckle(0.027, M::Brass), Affine3A::from_translation(vec3(x + 0.001, y1 + 0.0055, 0.045)) * Affine3A::from_rotation_x(-FRAC_PI_2));
                m.cuboid(vec3(x - 0.016, y1 + 0.0025, 0.082), vec3(x + 0.019, y1 + 0.0088, 0.094), M::Leather);
            }
            m = m.transformed(at(0.0, 0.0034, 0.0));
        }
        1 => {
            m.add(&folded(&mut r, 0.27, 0.30, 0.055, M::Sheet), at_yaw(-0.13, 0.010, 0.01, 0.06));
            m.add(&folded(&mut r, 0.25, 0.27, 0.040, M::ClothDark), at_yaw(0.145, 0.010, -0.02, -0.10));
            m.add(&folded(&mut r, 0.20, 0.22, 0.034, M::Mattress), at_yaw(0.15, 0.052, 0.0, 0.25));
            m.add(&book(&mut r, 0.115, 0.17, 0.022, M::ClothDark), at_yaw(-0.17, 0.076, 0.03, 0.5));
            m.add(&page(&mut r, 0.5, 0.8), at_yaw(-0.02, 0.087, 0.03, -0.7) * Affine3A::from_scale(vec3(0.62, 0.62, 0.62)));
            // a sleeve hanging over the front
            sheet(&mut m, 8, 22, 0.0016, M::Sheet, Some(M::Sheet), |u, q| {
                let s = q * 0.34;
                let x = -0.20 + (0.5 - u) * (0.13 - 0.03 * q) + 0.02 * q;
                let (z, y) = if s < 0.10 { (0.10 + s, 0.070 + 0.065 * smoothstep(0.0, 0.09, s)) } else { (d * 0.5 + 0.007 + 0.016 * smoothstep(0.10, 0.16, s), 0.135 - 0.006 - (s - 0.10) * 0.62) };
                let f = (u * 11.0 + q * 2.0).sin() * 0.005 * (0.3 + q);
                (vec3(x, y.max(0.004), z + f.abs()), vec2(x, s))
            });
        }
        2 => {
            // on its edge: handle up
            m = m.transformed(Affine3A::from_translation(vec3(0.0, d * 0.5 + 0.003, -total * 0.5)) * Affine3A::from_rotation_x(-FRAC_PI_2));
            let c = vec3(0.045, d + 0.004, -total * 0.5 + hy);
            let string = curve(&[c + vec3(0.0, 0.028, 0.0), c + vec3(0.012, 0.02, 0.03), c + vec3(0.016, -0.004, total * 0.5 + 0.013), c + vec3(0.018, -0.03, total * 0.5 + 0.016)], 4);
            m.tube(&string, 0.0009, 4, M::Sheet);
            let k = c + vec3(0.018, -0.03, total * 0.5 + 0.0165);
            sheet(&mut m, 3, 5, 0.0006, M::Paper, Some(M::Paper), |u, q| {
                let x = (u - 0.5) * 0.046 * if q > 0.88 { 0.55 } else { 1.0 };
                (k + Quat::from_rotation_z(0.16) * vec3(x, -0.088 * (1.0 - q), 0.002 + 0.006 * (q * 2.4 + u).sin().abs()), vec2(0.15 + 0.5 * u, 0.35 - 0.3 * q))
            });
        }
        _ => {
            for (x, s) in belts.into_iter().zip([1.0, -1.0]) {
                let path = [vec3(x, 0.0008, -0.10), vec3(x, 0.0008, d * 0.5 + 0.01), vec3(x + 0.03 * s, 0.0008, d * 0.5 + 0.10), vec3(x + 0.10 * s, 0.012, d * 0.5 + 0.17), vec3(x + 0.12 * s, 0.0008, d * 0.5 + 0.27)];
                let path: Vec<Vec3> = curve(&path, 7).into_iter().map(|p| p.max(vec3(-9.0, 0.0006, -9.0))).collect();
                strap(&mut m, &path, Vec3::X, 0.027, 0.003, M::Leather);
            }
            m.add(&page(&mut r, 0.9, 0.6), at_yaw(0.12, 0.012, 0.04, 0.6));
        }
    }
    m
}

/// Closed hardback lying on y = 0, spine to -X, `w` x `t` x `l`: boards, rounded back, damp-swollen page block.
fn book(r: &mut Rng, w: f32, l: f32, t: f32, cover: M) -> Mesh {
    let (mut m, s, b) = (Mesh::new(), r.u(), 0.0026);
    let (hx, hz) = (w * 0.5, l * 0.5);
    let gape = r.range(0.0, 0.10) * t / 0.03;
    for (y, a) in [(0.0, 0.0), (t - b, gape)] {
        let mut c = Mesh::new();
        c.bevel_box(vec3(0.006, 0.0, -hz), vec3(w, b, hz), 0.0011, cover);
        let warp = r.range(0.0, 0.05);
        c.deform(|p| vec3(p.x, p.y + warp * p.x * p.x / w * if y > 0.0 { 1.0 } else { 0.0 }, p.z));
        m.add(&c, at(-hx, y, 0.0) * Affine3A::from_rotation_z(a));
    }
    // spine
    let bulge = 0.18 * t;
    sheet(&mut m, 8, 1, 0.0018, cover, Some(cover), |u, v| {
        let a = (u - 0.5) * PI;
        let y = t * 0.5 - a.sin() * (t * 0.5 - 0.0004);
        (vec3(-hx - a.cos() * bulge + 0.006 * (u * 2.0 - 1.0).abs().powi(6), y, lerp(hz, -hz, v)), vec2(y, v * l))
    });
    // pages, in gatherings that no longer line up
    let n = (t / 0.0016) as usize + 3;
    let side = |q: Vec2, y: f32, i: usize| {
        let j = 0.0011 * (vnoise2(vec2(i as f32 * 0.9, q.x * 40.0 + q.y * 40.0), 0, s) - 0.5) + 0.0005 * (i % 2) as f32;
        let swell = gape * (q.x + hx) * (y / t);
        (vec3(q.x + if q.x > 0.0 { j - 0.0045 + 0.003 * ((y / t - 0.5) * 2.0).powi(2) } else { 0.004 }, y + swell, q.y.signum() * (q.y.abs() - 0.004 + j)), vec2(0.015 + (q.x + q.y).abs() * 0.1, 0.05 + 0.9 * y / t))
    };
    let path = [vec2(-hx, hz), vec2(hx, hz), vec2(hx, -hz), vec2(-hx, -hz)];
    for k in 0..3 {
        sheet(&mut m, 6, n, 0.0, M::Paper, None, |u, v| side(path[k].lerp(path[k + 1], u), lerp(b, t - b, v), (v * n as f32).round() as usize));
    }
    m
}
/// Book lying open, face up: two swelling page blocks on their boards and a leaf or two standing.
fn open_book(r: &mut Rng, w: f32, l: f32, cover: M) -> Mesh {
    let mut m = Mesh::new();
    let k = r.range(0.25, 0.75);
    for (sg, t) in [(1.0f32, 0.026 * k), (-1.0, 0.026 * (1.0 - k))] {
        m.bevel_box(vec3(if sg > 0.0 { 0.0 } else { -w - 0.004 }, 0.0, -l * 0.5 - 0.004), vec3(if sg > 0.0 { w + 0.004 } else { 0.0 }, 0.0026, l * 0.5 + 0.004), 0.0011, cover);
        let top = |x: f32, k: f32| 0.003 + (t + 0.007 * (1.0 - x).powi(3) * (1.0 - (-x * 22.0).exp())) * (1.0 - (-x * 14.0).exp()) * k;
        let j = r.u();
        sheet(&mut m, 12, 4, 0.0, M::Paper, None, |u, v| {
            let x = if sg > 0.0 { u } else { 1.0 - u };
            let y = top(x, 1.0) + 0.0016 * (vnoise2(vec2(x * 5.0, v * 4.0), 0, j) - 0.3);
            (vec3(sg * x * w * 0.985, y, lerp(l, -l, v) * 0.5), vec2(u, 1.0 - v))
        });
        // cut edges, one line per few leaves
        for z in [1.0f32, -1.0] {
            sheet(&mut m, 12, 4, 0.0, M::Paper, None, |u, v| {
                let x = if (z > 0.0) == (sg > 0.0) { u } else { 1.0 - u };
                (vec3(sg * x * w * 0.985, top(x, v), z * (l * 0.5 - 0.0005 * (v * 4.0 % 2.0))), vec2(0.02 + 0.03 * u, 0.2 + v * 0.1))
            });
        }
        sheet(&mut m, 4, 4, 0.0, M::Paper, None, |u, v| (vec3(sg * w * (0.985 - 0.004 * (v * 4.0 % 2.0)), top(1.0, v), lerp(l, -l, u) * 0.5 * sg), vec2(0.02 + 0.03 * v, u)));
    }
    for i in 0..2 {
        let (lift, sg) = (r.range(0.4, 1.3), if r.chance(0.5) { 1.0 } else { -1.0 });
        sheet(&mut m, 10, 4, 0.0003, M::Paper, Some(M::Paper), |u, v| {
            let x = if sg > 0.0 { u } else { 1.0 - u };
            let a = lift * (1.0 - 0.75 * x) + 0.1 * i as f32;
            (vec3(sg * x * w * a.cos() * 0.97, 0.006 + 0.026 * k.max(1.0 - k) * (1.0 - (-x * 14.0).exp()) + x * w * a.sin() * (1.0 + 0.12 * (v * 5.0).sin()), lerp(l, -l, v) * 0.497), vec2(u, 1.0 - v))
        });
    }
    m
}
/// Slumped stack of old hardbacks with one fallen open beside it, about 0.6 x 0.4 m.
pub fn books(seed: u32) -> Mesh {
    let (mut o, mut r) = (Mesh::new(), Rng::new(seed));
    let covers = [M::ClothDark, M::Leather, M::FlakeGreen, CARD, M::Leather, M::Bakelite];
    let mut y = 0.0;
    for _ in 0..4 + r.below(3) {
        let (l, k, t) = (r.range(0.17, 0.25), r.range(0.64, 0.74), r.range(0.016, 0.042));
        let c = covers[r.below(covers.len())];
        let b = book(&mut r, l * k, l, t, c);
        o.add(&b, at_yaw(-0.12 + r.gauss() * 0.012, y, r.gauss() * 0.012, r.gauss() * 0.16 + if r.chance(0.3) { PI } else { 0.0 }));
        y += t + 0.0005;
    }
    // one leans on the stack
    let b = book(&mut r, 0.14, 0.205, 0.028, M::Leather);
    let a = (0.55 * y / 0.14).clamp(0.4, 1.15);
    o.add(&b, at_yaw(-0.12, 0.0, 0.0, 0.12) * Affine3A::from_translation(vec3(0.115 + 0.07 * a.cos(), 0.07 * a.sin() + 0.001, 0.0)) * Affine3A::from_rotation_z(PI - a) * Affine3A::from_rotation_x(PI));
    let b = open_book(&mut r, 0.135, 0.20, M::ClothDark);
    o.add(&b, at_yaw(0.16, 0.0, 0.17, 0.5 + r.gauss() * 0.3));
    o
}

/// Dispensary leavings: brown bottles standing and rolled over, an enamel mug, a spoon, spilt tablets. 0.4 m across.
pub fn pill_bottles(seed: u32) -> Mesh {
    let (mut o, mut r) = (Mesh::new(), Rng::new(seed));
    let brown = M::Bakelite;
    for k in 0..5 + r.below(3) {
        let (h, rad) = (r.range(0.060, 0.130), r.range(0.017, 0.029));
        let (neck, sh) = (rad * r.range(0.42, 0.62), h * r.range(0.68, 0.78));
        let mut b = Mesh::new();
        let g = if k == 2 { M::Glass } else { brown };
        b.lathe(&[(0.0, 0.003), (rad * 0.7, 0.002), (rad * 0.86, 0.0), (rad * 0.97, 0.0015), (rad, 0.005), (rad, sh * 0.5), (rad, sh - 0.004), (rad * 0.97, sh), (rad * 0.86, sh + rad * 0.22), (neck * 1.12, sh + rad * 0.52), (neck, sh + rad * 0.66), (neck, h - 0.008), (neck * 1.18, h - 0.007), (neck * 1.2, h - 0.002), (neck * 1.08, h), (neck * 0.8, h), (neck * 0.75, h - 0.012), (0.0, h - 0.013)], 28, g);
        // label, one corner lifting
        let (lo, hi, wrap, lift) = (h * 0.10, sh * 0.86, r.range(2.0, 4.4), r.range(0.0, 0.012));
        let v0 = r.range(0.0, 0.6);
        sheet(&mut b, 16, 3, 0.0002, M::Paper, Some(M::Paper), |u, v| {
            let a = (u - 0.5) * -wrap;
            let q = rad + 0.0004 + lift * smoothstep(0.75, 1.0, u) * smoothstep(0.2, 1.0, v);
            (vec3(a.cos() * q, lerp(lo, hi, v), a.sin() * q), vec2(0.1 + 0.55 * u, v0 + 0.25 * (1.0 - v)))
        });
        if r.chance(0.65) {
            let c = if r.chance(0.5) { M::Rubber } else { M::Floorboards };
            let q = neck * if c == M::Rubber { 1.34 } else { 0.86 };
            b.lathe(&[(q, h - 0.007), (q * 1.02, h - 0.006), (q, h + 0.008), (q * 0.9, h + 0.0095), (0.0, h + 0.0098)], 22, c);
        }
        let (a, q) = (k as f32 * 2.4 + r.f(), 0.035 + 0.045 * (k as f32).sqrt() + 0.02 * r.f());
        let x = if r.chance(0.35) {
            at_yaw(a.cos() * q, rad, a.sin() * q, r.f() * TAU) * Affine3A::from_rotation_z(FRAC_PI_2) * Affine3A::from_rotation_y(r.f() * TAU)
        } else {
            at_yaw(a.cos() * q, 0.0, a.sin() * q, r.f() * TAU)
        };
        o.add(&b, x);
    }
    // enamel mug on its side
    let mut c = Mesh::new();
    c.lathe(&[(0.0, 0.002), (0.034, 0.002), (0.037, 0.0), (0.040, 0.003), (0.0415, 0.040), (0.042, 0.078), (0.0435, 0.080), (0.0435, 0.082), (0.0412, 0.0815), (0.0403, 0.040), (0.0385, 0.005), (0.0, 0.0035)], 36, M::Enamel);
    let rim: Vec<Vec3> = (0..=36).map(|i| { let a = i as f32 / 36.0 * TAU; vec3(a.cos() * 0.0425, 0.0812, a.sin() * 0.0425) }).collect();
    c.tube(&rim, 0.0014, 6, M::Rubber);
    let loop_ = bend(&[vec3(0.041, 0.066, 0.0), vec3(0.070, 0.064, 0.0), vec3(0.066, 0.022, 0.0), vec3(0.041, 0.020, 0.0)], 0.016, 5);
    c.tube(&loop_, 0.0036, 8, M::Enamel);
    let yaw = r.range(0.8, 2.6);
    o.add(&c, at_yaw(0.225, 0.0425, -0.06, yaw) * Affine3A::from_rotation_z(FRAC_PI_2) * Affine3A::from_rotation_y(1.95));
    let mut s = spoon();
    s = s.transformed(at_yaw(-0.03, 0.0, 0.205, 1.2 + r.gauss() * 0.4));
    o.add(&s, Affine3A::IDENTITY);
    let mut p = Mesh::new();
    p.lathe(&[(0.0, 0.0), (0.0038, 0.0002), (0.0045, 0.0009), (0.0045, 0.0026), (0.0038, 0.0033), (0.0, 0.0036)], 12, M::CleanWall);
    for _ in 0..16 {
        let c = vec2(0.07, 0.10) + vec2(r.gauss(), r.gauss()) * 0.045;
        let q = if r.chance(0.15) { Quat::from_rotation_z(1.35) } else { Quat::from_rotation_z(r.gauss() * 0.04) };
        o.add(&rest(p.transformed(Affine3A::from_quat(q))), at(c.x, 0.0, c.y));
    }
    o
}
/// Dessert spoon, 17 cm along Z, bowl up, on y = 0.
fn spoon() -> Mesh {
    let mut m = Mesh::new();
    sheet(&mut m, 8, 30, 0.0013, M::Steel, Some(M::Steel), |u, t| {
        let z = t * 0.17;
        let x = 0.5 - u;
        let (w, y) = if t < 0.31 {
            let k = (t / 0.31 * 2.0 - 1.0).clamp(-0.999, 0.999);
            let half = 0.0175 * (1.0 - k * k).powf(0.55) * (1.0 + 0.12 * k);
            let bowl = 0.0075 * (1.0 - (x * 2.0).powi(2)) * (1.0 - k.powi(4));
            (half.max(0.0036 * smoothstep(-1.0, 1.0, k)), 0.0092 - bowl)
        } else {
            let k = (t - 0.31) / 0.69;
            (0.0032 + 0.0052 * smoothstep(0.35, 1.0, k) - 0.004 * smoothstep(0.96, 1.0, k), 0.0092 + 0.014 * (k * 2.4).sin().max(0.0) * (1.0 - k * 0.7) - 0.002 * k + 0.0008 * (1.0 - (x * 2.0).powi(2)))
        };
        (vec3(x * 2.0 * w, y, z - 0.085), vec2(x * w, z))
    });
    rest(m)
}

/// One small worn bar shoe, 16 cm, toe to +Z, buckled loosely as if it had only just been taken off.
pub fn child_shoe() -> Mesh {
    let mut o = Mesh::new();
    // footprint of the last: a runs once round, 0 at the toe
    let print = |a: f32, grow: f32| {
        let (s, c) = a.sin_cos();
        let z = 0.0755 * c;
        let ball = 0.0295 * (1.0 - 0.30 * smoothstep(0.02, -0.04, z) + 0.06 * smoothstep(-0.03, -0.07, z));
        let x = s.signum() * s.abs().powf(0.72) * ball - 0.0050 * smoothstep(-0.02, 0.07, z) + 0.002 * (z * 40.0).sin();
        vec3(x + s * grow, 0.0, z + c * grow)
    };
    // toe spring and the lift of the heel
    let lift = |z: f32| 0.0095 * smoothstep(-0.018, -0.040, z) + 0.0085 * smoothstep(0.022, 0.082, z).powi(2) + 0.0002;
    let base = 0.0042;
    // foot opening: high at the back, dipping at the sides, low and round over the instep
    let mouth = |a: f32| {
        let (s, c) = a.sin_cos();
        let z = lerp(-0.0665, 0.018, c * 0.5 + 0.5);
        vec3(s * (0.0205 + 0.0020 * c) + 0.0012 * (a * 3.0).sin() - 0.001, 0.0355 + 0.0165 * smoothstep(-0.03, -0.072, z) + 0.002 * smoothstep(-0.02, 0.02, z), z)
    };
    let (na, nt) = (112, 26);
    let skin = |a: f32, t: f32| {
        let (p0, p3) = (print(a, 0.0) + Vec3::Y * (lift(print(a, 0.0).z) + base - 0.001), mouth(a));
        let toe = smoothstep(-0.1, 0.9, a.cos());
        let p1 = p0 + vec3(p0.x * 0.10, lerp(0.022, 0.030, toe), p0.z * 0.05 * toe);
        let p2 = p3 + vec3(p3.x * 0.16, lerp(-0.012, 0.002, toe), lerp(0.0, 0.034, toe));
        let u = 1.0 - t;
        let mut p = p0 * (u * u * u) + p1 * (3.0 * u * u * t) + p2 * (3.0 * u * t * t) + p3 * (t * t * t);
        // creases across the vamp where it bent, sagging quarters
        let vamp = smoothstep(0.006, 0.020, p.z) * (1.0 - smoothstep(0.038, 0.056, p.z)) * smoothstep(0.25, 0.7, t);
        p.y -= vamp * 0.0022 * ridge2(vec2(p.x * 14.0, p.z * 120.0), 0, 2, 5).powi(2);
        let sag = (fbm3(p * 28.0 + 7.0, 3, 4) - 0.5) * 0.0055 * smoothstep(0.1, 0.7, t);
        p.x += sag * p.x.signum();
        p.y += sag * 0.6;
        p
    };
    let mut up = Mesh::new();
    sheet(&mut up, na, nt, 0.0016, CARD, Some(M::Sheet), |u, v| {
        let a = u.fract() * TAU;
        (skin(a, v), vec2(a * 0.045, v * 0.05))
    });
    // toe scuffed through to raw leather
    for (t, m) in up.t.iter().zip(up.m.iter_mut()) {
        let c = t.iter().map(|&i| up.v[i as usize].p).sum::<Vec3>() / 3.0;
        if *m == CARD && c.z > 0.055 && fbm3(c * 260.0, 3, 9) > 0.66 - 5.0 * (c.z - 0.066) - 0.10 * smoothstep(0.024, 0.008, c.y) {
            *m = M::Floorboards;
        }
    }
    o.add(&up, Affine3A::IDENTITY);
    let ring: Vec<Vec3> = (0..=na).map(|i| skin(i as f32 / na as f32 * TAU, 1.0)).collect();
    o.tube(&ring, 0.0013, 6, M::Leather);
    // stitching: one row under the binding
    for i in 0..84 {
        let q = |k: f32| { let a = (i as f32 + k) / 84.0 * TAU; let p = skin(a, 0.94); p + (vec3(p.x, 0.012, p.z * 0.3)).normalize_or(Vec3::Y) * 0.0006 };
        o.tube(&[q(0.0), q(0.55)], 0.00042, 3, M::Sheet);
    }
    // sole with its welt, insole, and a stacked heel worn down at the back outer corner
    let mut s = Mesh::new();
    let n = 60;
    let rings = [(0.0008f32, 0.0f32, M::Leather), (0.0030, 0.0004, M::Leather), (0.0036, 0.0018, M::Leather), (0.0033, 0.0036, CARD), (0.0024, base, CARD), (-0.004, base, CARD)];
    for (k, w) in rings.windows(2).enumerate() {
        sheet(&mut s, n, 1, 0.0, w[0].2, None, |u, v| {
            let a = -u.fract() * TAU;
            let g = lerp(rings[k].0, rings[k + 1].0, v);
            let p = print(a, g);
            (vec3(p.x, lift(p.z) + lerp(rings[k].1, rings[k + 1].1, v), p.z), vec2(a * 0.045, v * 0.004))
        });
    }
    for (y, sg) in [(base, 1.0f32), (0.0, -1.0)] {
        sheet(&mut s, n, 4, 0.0, CARD, None, |u, v| {
            let p = print(sg * u.fract() * TAU, 0.0008) * vec3(v, 1.0, v);
            (vec3(p.x, lift(p.z) + y, p.z), vec2(p.x, p.z))
        });
    }
    let breast = (-0.030f32 / 0.0777).acos();
    let heel = |a: f32| {
        let p = print(a, 0.0022);
        let (l, r) = (print(-breast, 0.0022).x, print(breast, 0.0022).x);
        if p.z > -0.030 { vec3(p.x.clamp(l + 0.0006, r - 0.0006), 0.0, -0.030) } else { p }
    };
    sheet(&mut s, n, 4, 0.0, M::Leather, None, |u, v| {
        let p = heel(-u.fract() * TAU);
        let worn = 0.0028 * smoothstep(-0.055, -0.078, p.z) * smoothstep(-0.03, 0.03, p.x);
        (vec3(p.x, lerp(worn, lift(p.z.min(-0.042)) + 0.0004, v) , p.z) , vec2(u * 0.2, v * 0.01))
    });
    sheet(&mut s, n, 1, 0.0, M::Rubber, None, |u, v| {
        let p = heel(-u.fract() * TAU);
        let c = vec3(0.0, 0.0, -0.050);
        let q = c.lerp(p, v);
        (vec3(q.x, 0.0028 * smoothstep(-0.055, -0.078, q.z) * smoothstep(-0.03, 0.03, q.x), q.z), vec2(q.x, q.z))
    });
    s.smooth(48.0);
    o.add(&s, Affine3A::IDENTITY);
    // bar and buckle
    let bar = curve(&[vec3(-0.0262, 0.0215, 0.002), vec3(-0.0238, 0.0350, 0.001), vec3(-0.0130, 0.0455, 0.000), vec3(0.0010, 0.0492, -0.001), vec3(0.0140, 0.0462, -0.001), vec3(0.0245, 0.0360, 0.000), vec3(0.0278, 0.0235, 0.002), vec3(0.0300, 0.0150, 0.004)], 5);
    strap(&mut o, &bar, Vec3::NEG_Z, 0.0115, 0.0018, CARD);
    for (x, y, z) in [(0.0070, 0.0497, -0.0010), (0.0135, 0.0482, -0.0010), (0.0188, 0.0442, -0.0005)] {
        o.sphere(vec3(x, y, z), 0.0011, 6, M::Void);
    }
    let q = Quat::from_rotation_z(-1.22) * Quat::from_rotation_x(-FRAC_PI_2) * Quat::from_rotation_z(FRAC_PI_2);
    o.add(&buckle(0.0118, M::Steel), Affine3A::from_rotation_translation(q, vec3(0.0282, 0.0300, 0.0008)));
    let mut keep = Mesh::new();
    strap(&mut keep, &[vec3(0.0296, 0.0205, -0.0055), vec3(0.0304, 0.0205, 0.001), vec3(0.0300, 0.0202, 0.0085)], Vec3::Y, 0.004, 0.0012, CARD);
    o.add(&keep, Affine3A::IDENTITY);
    o
}

// ---------------------------------------------------------------- previews

/// A 2.2 m high wall panel to see the wall pieces against.
fn on_wall(f: impl Fn(&mut Mesh)) -> Mesh {
    let mut m = Mesh::new();
    m.quad(vec3(-1.0, 0.0, 0.0), vec3(2.0, 0.0, 0.0), vec3(0.0, 1.3, 0.0), 1.0, M::PaintGreen);
    m.quad(vec3(-1.0, 1.3, 0.0), vec3(2.0, 0.0, 0.0), vec3(0.0, 1.0, 0.0), 1.0, M::PaintCream);
    f(&mut m);
    m
}
/// A ceiling panel 2.4 m up.
fn on_ceiling(f: fn() -> Mesh) -> Mesh {
    let mut m = Mesh::new();
    m.quad(vec3(-1.5, 0.0, -1.5), vec3(3.0, 0.0, 0.0), vec3(0.0, 0.0, 3.0), 1.0, M::Ceiling);
    m.add(&f(), Affine3A::IDENTITY);
    m.transformed(at(0.0, 2.4, 0.0))
}

/// Everything at once in the corner of a wrecked corridor, 2.8 m wide: how the pieces are meant to be layered.
fn corner() -> Mesh {
    let mut m = Mesh::new();
    m.quad(vec3(-1.4, 0.001, 2.0), vec3(2.8, 0.0, 0.0), vec3(0.0, 0.0, -4.0), 1.0, M::Lino);
    m.quad(vec3(-1.4, 2.6, -2.0), vec3(2.8, 0.0, 0.0), vec3(0.0, 0.0, 4.0), 1.0, M::Ceiling);
    let wall = Affine3A::from_rotation_translation(Quat::from_rotation_y(FRAC_PI_2), vec3(-1.4, 0.0, 0.0));
    let back = at(0.0, 0.0, -2.0);
    for (x, w, s) in [(wall, 4.0, 1), (back, 2.8, 5)] {
        for (y0, y1, p) in [(0.0, 1.3, M::PaintGreen), (1.3, 2.6, M::PaintCream)] {
            let x = x * at(0.0, y0, 0.0);
            let mut q = Mesh::new();
            q.quad(vec3(-w * 0.5, 0.0, 0.0), vec3(w, 0.0, 0.0), vec3(0.0, y1 - y0, 0.0), 1.0, p);
            q.add(&wall_flakes_on(w, y1 - y0, 0.8, p, s, x), Affine3A::IDENTITY);
            m.add(&q, x);
        }
        m.add(&dust_drift(w, s), x);
    }
    m.add(&ceiling_flakes_on(2.8, 4.0, 0.7, M::Ceiling, 3, at(0.0, 2.6, 0.0)), at(0.0, 2.6, 0.0));
    m.add(&ceiling_hole(0.45, 4), at(0.3, 2.6, -0.5));
    m.add(&floor_flakes(2.8, 4.0, 0.8, M::PaintGreen, 2), Affine3A::IDENTITY);
    m.add(&floor_flakes(2.8, 4.0, 0.4, M::PaintCream, 6), Affine3A::IDENTITY);
    m.add(&plaster_rubble(0.55, 3), at(0.35, 0.0, -0.7));
    m.add(&papers(1.8, 2.0, 16, 4), at(-0.1, 0.002, 0.7));
    m.add(&suitcase(2), at_yaw(-1.05, 0.0, -1.2, 0.9));
    m.add(&child_shoe(), at_yaw(-0.55, 0.002, 0.25, 0.7));
    m.add(&rags(3), at_yaw(-0.95, 0.0, -0.3, 1.0));
    m
}

/// Name -> builder, for the preview tool.
pub const LIST: &[(&str, fn() -> Mesh)] = &[
    ("debris_corner", corner),
    ("wall_flakes", || {
        on_wall(|m| {
            m.add(&wall_flakes(2.0, 1.3, 1.0, M::PaintGreen, 1), Affine3A::IDENTITY);
            m.add(&wall_flakes_on(2.0, 1.0, 1.0, M::PaintCream, 2, at(0.0, 1.3, 0.0)), at(0.0, 1.3, 0.0));
        })
    }),
    ("ceiling_flakes", || on_ceiling(|| ceiling_flakes_on(3.0, 3.0, 1.0, M::Ceiling, 1, at(0.0, 2.4, 0.0)))),
    ("floor_flakes", || floor_flakes(2.0, 2.0, 1.0, M::PaintGreen, 1)),
    ("plaster_rubble", || plaster_rubble(0.7, 1)),
    ("dust_drift", || {
        on_wall(|m| {
            m.add(&dust_drift(2.0, 1), Affine3A::IDENTITY);
        })
    }),
    ("broken_glass", || broken_glass(1.4, 1.0, 160, 1)),
    ("broken_tiles", || broken_tiles(1.4, 1.0, 14, 1)),
    ("ceiling_hole", || on_ceiling(|| ceiling_hole(0.6, 1))),
    ("ceiling_breach", || {
        let mut m = ceiling_breach(0.6, 2);
        for (a, b) in [(vec3(-1.5, 0.0, -1.5), vec3(3.0, 0.0, 0.6)), (vec3(-1.5, 0.0, 0.9), vec3(3.0, 0.0, 0.6)), (vec3(-1.5, 0.0, -0.9), vec3(0.6, 0.0, 1.8)), (vec3(0.9, 0.0, -0.9), vec3(0.6, 0.0, 1.8))] {
            m.quad(a, vec3(b.x, 0.0, 0.0), vec3(0.0, 0.0, b.z), 1.0, M::Ceiling);
        }
        m.transformed(at(0.0, 2.4, 0.0))
    }),
    ("papers", || papers(1.6, 1.2, 22, 1)),
    ("rags", || rags(1)),
    ("pill_bottles", || pill_bottles(1)),
    ("child_shoe", child_shoe),
    ("suitcase", || suitcase(0)),
    ("suitcase_open", || suitcase(1)),
    ("suitcase_upright", || suitcase(2)),
    ("suitcase_empty", || suitcase(3)),
    ("books", || books(1)),
    ("paper_sheet", || paper_sheet(1).transformed(at(0.0, 0.4, 0.0))),
];
