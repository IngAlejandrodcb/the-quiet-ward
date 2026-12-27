//! What grows on a dead hospital: wet grass, ivy, bare winter trees, leaf litter, bracken through the floor.
use super::debris::{chunk_ring, two_sided};
use crate::geom::*;
use crate::noise::*;
use crate::*;
use std::f32::consts::{FRAC_PI_2, PI, TAU};

/// Bleached dry stems.
const STRAW: M = M::Floorboards;

fn flat(a: f32) -> Vec3 {
    vec3(a.cos(), 0.0, a.sin())
}

// ---------------------------------------------------------------- grass

/// How one blade stands: heading, angle from the vertical at the root, extra bend by the tip, and where it is broken.
struct Pose {
    az: f32,
    lean: f32,
    bend: f32,
    kink: Option<(f32, f32)>,
}
impl Pose {
    /// Points along a stem of length `len` from `p`, `n` segments, never sinking below `floor`.
    fn path(&self, p: Vec3, len: f32, n: usize, floor: f32) -> Vec<Vec3> {
        let (h, mut q) = (flat(self.az), p);
        let mut o = vec![p];
        for i in 0..n {
            let t = (i as f32 + 0.5) / n as f32;
            let mut a = self.lean + self.bend * t.powf(1.6);
            if let Some((at, by)) = self.kink && t > at {
                a += by;
            }
            let a = a.clamp(-2.6, 2.6);
            q += (h * a.sin() + Vec3::Y * a.cos()) * (len / n as f32);
            q.y = q.y.max(floor);
            o.push(q);
        }
        o
    }
}
/// Tapered ribbon along `pts`, one side only; edge normals are splayed so it shades like a folded blade.
fn ribbon(m: &mut Mesh, pts: &[Vec3], w: f32, twist: f32, mat: M) {
    let n = pts.len() - 1;
    let base = m.v.len() as u32;
    let mut side = (pts[n] - pts[0]).cross(Vec3::Y).normalize_or(Vec3::X);
    let uv0 = pts[0].x * 3.7 + pts[0].z;
    let mut len = 0.0;
    for (i, &p) in pts.iter().enumerate() {
        let d = (pts[(i + 1).min(n)] - pts[i.saturating_sub(1)]).normalize_or(Vec3::Y);
        side = (side - d * side.dot(d)).normalize_or(d.any_orthonormal_vector());
        let t = i as f32 / n as f32;
        let s = Quat::from_axis_angle(d, twist * t) * side;
        let up = s.cross(d);
        len += if i > 0 { p.distance(pts[i - 1]) } else { 0.0 };
        if i == n {
            m.vert(p, up, vec2(uv0, len));
        } else {
            // widest a third of the way up
            let k = w * 0.5 * (0.65 + 1.05 * t).min(1.25 * (1.0 - t) + 0.12);
            m.vert(p - s * k, (up - s * 0.55).normalize(), vec2(uv0 - k, len));
            m.vert(p + s * k, (up + s * 0.55).normalize(), vec2(uv0 + k, len));
        }
    }
    for i in 0..n as u32 {
        let a = base + i * 2;
        m.tri(a, a + 1, a + 2, mat);
        if (i as usize) < n - 1 {
            m.tri(a + 1, a + 3, a + 2, mat);
        }
    }
}
/// Round tapered shoot along `pts` with a radius at each point, open at the root, pointed or capped at the tip.
fn limb(m: &mut Mesh, pts: &[Vec3], rad: impl Fn(usize) -> f32, seg: u32, flute: f32, mat: M) {
    let n = pts.len() - 1;
    let base = m.v.len() as u32;
    let mut side = (pts[1] - pts[0]).normalize_or(Vec3::Y).any_orthonormal_vector();
    let r0 = rad(0).max(0.004);
    let mut len = 0.0;
    for (i, &p) in pts.iter().enumerate() {
        let d = (pts[(i + 1).min(n)] - pts[i.saturating_sub(1)]).normalize_or(Vec3::Y);
        side = (side - d * side.dot(d)).normalize_or(d.any_orthonormal_vector());
        let (up, r) = (d.cross(side), rad(i));
        len += if i > 0 { p.distance(pts[i - 1]) } else { 0.0 };
        for k in 0..=seg {
            let a = k as f32 / seg as f32 * TAU;
            let dir = side * a.cos() + up * a.sin();
            let q = if flute > 0.0 { 1.0 + flute * (fbm3((p + dir * r) * vec3(7.0, 1.6, 7.0) + 3.0, 3, 17) - 0.5) } else { 1.0 };
            m.vert(p + dir * (r * q), dir, vec2(a * r0, len));
        }
    }
    let row = seg + 1;
    for i in 0..n as u32 {
        for k in 0..seg {
            let a = base + i * row + k;
            m.tri(a, a + 1, a + row + 1, mat);
            m.tri(a, a + row + 1, a + row, mat);
        }
    }
    if rad(n) > 0.0015 {
        let d = (pts[n] - pts[n - 1]).normalize_or(Vec3::Y);
        let c = m.vert(pts[n] + d * rad(n) * 0.3, d, Vec2::ZERO);
        for k in 0..seg {
            let a = base + n as u32 * row + k;
            m.tri(c, a, a + 1, mat);
        }
    }
}

/// Knee-high wet dead grass on y = 0 over w x d: tussocks, broken stalks, seed heads, flattened thatch and the odd
/// skeleton of cow parsley.
pub fn grass_patch(w: f32, d: f32, density: f32, seed: u32) -> Mesh {
    let (mut o, mut r) = (Mesh::new(), Rng::new(seed));
    let area = w * d * density;
    let spot = |r: &mut Rng| vec3(r.range(-w, w), 0.0, r.range(-d, d)) * 0.5;
    // the whole patch has been pushed over one way by weather
    let wind = r.f() * TAU;
    let hue = |r: &mut Rng, dry: f32| if r.chance(dry) { STRAW } else if r.chance(0.3) { M::Leaf } else { M::Grass };
    for _ in 0..(area * 8.0).ceil() as usize {
        let c = spot(&mut r);
        let (tall, dry) = (r.range(0.30, 0.72), r.range(0.05, 0.6));
        let foot = r.range(0.02, 0.07);
        for _ in 0..18 + r.below(34) {
            let a = r.f() * TAU;
            let p = c + flat(a) * foot * r.f().sqrt();
            let len = tall * r.range(0.5, 1.25);
            let pose = Pose {
                az: a + r.gauss() * 0.35 + 0.5 * (wind - a).sin(),
                lean: r.range(0.02, 0.45),
                bend: r.range(0.5, 2.6),
                kink: r.chance(0.22).then(|| (r.range(0.25, 0.7), r.range(0.6, 1.9))),
            };
            let n = if len > 0.35 { 5 } else { 4 };
            ribbon(&mut o, &pose.path(p, len, n, 0.004), r.range(0.0032, 0.0085), r.range(-1.5, 1.5), hue(&mut r, dry));
        }
        if r.chance(0.55) {
            for _ in 0..1 + r.below(3) {
                let (p, l) = (c + flat(r.f() * TAU) * foot, (tall * r.range(1.1, 1.6)).max(0.5));
                stalk(&mut o, &mut r, p, l, wind);
            }
        }
    }
    // loose blades between the tussocks, and last year's growth lying flat
    for k in 0..(area * 240.0) as usize {
        let p = spot(&mut r);
        let thatch = k % 2 == 0;
        let (len, lean) = if thatch { (r.range(0.12, 0.42), r.range(1.30, 1.6)) } else { (r.range(0.06, 0.26), r.range(0.0, 0.7)) };
        let pose = Pose { az: if thatch { wind + r.gauss() } else { r.f() * TAU }, lean, bend: if thatch { r.range(-0.2, 0.2) } else { r.range(0.2, 1.4) }, kink: None };
        let mat = hue(&mut r, if thatch { 0.6 } else { 0.15 });
        ribbon(&mut o, &pose.path(p + Vec3::Y * if thatch { r.range(0.003, 0.03) } else { 0.0 }, len, 3, 0.003), r.range(0.002, 0.006), r.range(-1.0, 1.0), mat);
    }
    two_sided(&mut o);
    for _ in 0..(area * 0.35 + r.f() * 0.9) as usize {
        let p = spot(&mut r);
        let tall = r.range(0.55, 1.05);
        umbel(&mut o, &mut r, p, tall);
    }
    o
}
/// Flowering stem with a drooping one-sided plume of spikelets.
fn stalk(m: &mut Mesh, r: &mut Rng, p: Vec3, len: f32, wind: f32) {
    let pose = Pose { az: wind + r.gauss() * 0.7, lean: r.range(0.0, 0.25), bend: r.range(0.1, 0.9), kink: r.chance(0.25).then(|| (r.range(0.3, 0.7), r.range(0.8, 1.8))) };
    let pts = pose.path(p, len, 7, 0.004);
    ribbon(m, &pts, 0.0026, 0.6, STRAW);
    let (n, h) = (pts.len() - 1, flat(pose.az));
    for i in 0..13 {
        let t = 0.70 + 0.30 * i as f32 / 12.0;
        let f = t * n as f32;
        let k = (f as usize).min(n - 1);
        let q = pts[k].lerp(pts[k + 1], f - k as f32);
        let out = (h * r.range(0.1, 1.0) + flat(r.f() * TAU) * 0.6 + Vec3::Y * r.range(-0.5, 0.5)).normalize_or(h);
        let l = 0.026 * (1.25 - t) * r.range(1.4, 3.2);
        let s = out.cross(Vec3::Y).normalize_or(Vec3::X) * 0.0018;
        let up = s.cross(out).normalize_or(Vec3::Y);
        let v = [q, q + out * l * 0.55 - s, q + out * l * 0.55 + s, q + out * l - Vec3::Y * l * 0.25].map(|p| m.vert(p, up, vec2(p.x, p.y)));
        m.tri(v[0], v[2], v[1], STRAW);
        m.tri(v[1], v[2], v[3], STRAW);
    }
}
/// Dead cow parsley: ribbed hollow stem, a branch or two, flat-topped spokes of seed.
fn umbel(m: &mut Mesh, r: &mut Rng, p: Vec3, tall: f32) {
    let pose = Pose { az: r.f() * TAU, lean: r.range(0.0, 0.18), bend: r.range(0.0, 0.35), kink: None };
    let pts = pose.path(p, tall, 6, 0.0);
    limb(m, &pts, |i| 0.0042 - 0.0004 * i as f32, 6, 0.0, STRAW);
    let mut heads = vec![(pts[6], pts[6] - pts[5], r.range(0.045, 0.075))];
    for i in 3..5 {
        let d = (flat(r.f() * TAU) + Vec3::Y * 1.3).normalize();
        let l = tall * r.range(0.18, 0.34);
        let q = pts[i] + d * l * 0.6 + Vec3::Y * l * 0.08;
        limb(m, &[pts[i], q, q + (d + Vec3::Y * 0.4).normalize() * l * 0.45], |i| 0.0024 - 0.0004 * i as f32, 4, 0.0, STRAW);
        heads.push((q + (d + Vec3::Y * 0.4).normalize() * l * 0.45, d + Vec3::Y, r.range(0.03, 0.055)));
    }
    for (c, up, size) in heads {
        let up = up.normalize_or(Vec3::Y);
        let (a, b) = up.any_orthonormal_pair();
        for i in 0..11 {
            if r.chance(0.18) {
                continue;
            }
            let t = i as f32 * 2.4;
            let k = (i as f32 / 11.0).sqrt() * r.range(0.8, 1.1);
            let out = (a * t.cos() + b * t.sin()) * k;
            let q = c + (out * 1.0 + up * (0.95 - 0.35 * k)) * size;
            limb(m, &[c, c + (out * 0.35 + up * 0.55) * size, q], |_| 0.0007, 3, 0.0, STRAW);
            for j in 0..7 {
                let s = j as f32 * 2.4 + t;
                let e = q + ((a * s.cos() + b * s.sin()) * (0.10 + 0.03 * j as f32) + up * 0.22) * size;
                limb(m, &[q, e], |i| 0.0005 + 0.0010 * i as f32, 3, 0.0, if j % 3 == 0 { M::Leaf } else { STRAW });
            }
        }
    }
}

// ---------------------------------------------------------------- leaves

/// Half outline of a leaf from stalk to tip, for a leaf one unit long: (across, along, where it joins the midrib).
type Shape = &'static [(f32, f32, f32)];
const IVY: Shape = &[(0.0, 0.10, 0.10), (0.30, -0.06, 0.10), (0.36, 0.17, 0.10), (0.60, 0.36, 0.42), (0.30, 0.50, 0.42), (0.17, 0.72, 1.0), (0.0, 1.0, 1.0)];
const MAPLE: Shape = &[(0.0, 0.06, 0.06), (0.24, -0.07, 0.06), (0.45, 0.07, 0.06), (0.27, 0.22, 0.06), (0.61, 0.50, 0.06), (0.24, 0.54, 0.06), (0.21, 0.78, 0.55), (0.0, 1.0, 1.0)];
const BEECH: Shape = &[(0.0, 0.0, 0.0), (0.17, 0.09, 0.0), (0.29, 0.30, 0.33), (0.29, 0.56, 0.33), (0.15, 0.85, 0.72), (0.0, 1.0, 1.0)];

/// Leaf `size` long from the origin along +Y, face to +Z, folded along its midrib, curling by `curl` radians and
/// cupped by `cup`. One-sided.
fn leaf(m: &mut Mesh, shape: Shape, size: f32, curl: f32, cup: f32, twist: f32, mat: M) {
    let base = m.v.len() as u32;
    let k = if curl.abs() < 0.05 { 0.05 } else { curl };
    // back rolls about the x axis, sides lift with distance from the rib
    let at = |x: f32, y: f32| {
        let z = cup * x.abs() - 0.35 * cup * x * x + twist * x * y;
        let (s, c) = (k * y).sin_cos();
        vec3(x, s / k - z * s, (1.0 - c) / k + z * c) * size
    };
    let n = shape.len() as u32;
    // rib vertex and both margins for every outline point
    for &(x, y, rib) in shape {
        for (px, py) in [(0.0, rib), (-x, y), (x, y)] {
            m.vert(at(px, py), Vec3::Z, vec2(px, py) * size);
        }
    }
    for i in 0..n - 1 {
        let (a, b) = (base + i * 3, base + i * 3 + 3);
        for t in [[a, b, b + 1], [a, b + 1, a + 1], [a, b + 2, b], [a, a + 2, b + 2]] {
            let [p, q, s] = t.map(|i| m.v[i as usize].p);
            let f = (q - p).cross(s - p);
            if f.length_squared() > 1e-14 {
                m.tri(t[0], t[1], t[2], mat);
                t.iter().for_each(|&i| m.v[i as usize].n += f.normalize() * 0.8);
            }
        }
    }
    m.v[base as usize..].iter_mut().for_each(|v| v.n = v.n.normalize_or(Vec3::Z));
}

/// Dead leaves on y = 0 over w x d, curled as they dried, caught in loose drifts.
pub fn fallen_leaves(w: f32, d: f32, n: usize, seed: u32) -> Mesh {
    let (mut o, mut r) = (Mesh::new(), Rng::new(seed));
    let mut left = n;
    for _ in 0..n * 12 {
        let c = vec2(r.range(-w, w), r.range(-d, d)) * 0.5;
        let k = smoothstep(0.32, 0.70, fbm2(c * 1.6 + 7.0, 0, 3, seed ^ 0x33));
        if left == 0 {
            break;
        }
        if r.f() > 0.06 + k {
            continue;
        }
        left -= 1;
        let mut l = Mesh::new();
        let (shape, size) = if r.chance(0.35) { (MAPLE, r.range(0.055, 0.11)) } else { (BEECH, r.range(0.04, 0.075)) };
        let mat = if r.chance(0.10) { STRAW } else if r.chance(0.15) { M::Grass } else { M::Leaf };
        leaf(&mut l, shape, size, r.gauss() * 0.9, r.range(-0.2, 0.7), r.gauss() * 0.6, mat);
        limb(&mut l, &[vec3(0.0, 0.05, 0.0) * size, vec3(0.02, -0.25, 0.05) * size, vec3(0.06, -0.5, 0.02) * size], |_| 0.0006, 3, 0.0, mat);
        two_sided(&mut l);
        let q = Quat::from_rotation_y(r.f() * TAU) * Quat::from_rotation_x(-FRAC_PI_2 + r.gauss() * 0.16 + if r.chance(0.4) { PI } else { 0.0 }) * Quat::from_rotation_y(r.gauss() * 0.16);
        let l = l.transformed(Affine3A::from_quat(q));
        o.add(&l, at(c.x, 0.0008 - l.bounds().0.y + 0.018 * k * r.f(), c.y));
    }
    o
}

/// Climbing ivy on a wall in the plane z = 0 facing +Z, x in -w/2..w/2, from the ground to a ragged top near `h`.
pub fn ivy(w: f32, h: f32, seed: u32) -> Mesh {
    let (mut o, mut r) = (Mesh::new(), Rng::new(seed));
    let top = |x: f32| h * (0.35 + 0.65 * smoothstep(0.15, 0.75, fbm2(vec2(x * 0.9 + 5.0, 1.0), 0, 3, seed))) * (0.35 + 0.65 * smoothstep(0.0, 0.18, 0.5 - (x / w).abs()));
    // runners: position, heading from the vertical, radius, length so far
    let mut tips: Vec<(Vec2, f32, f32)> = (0..(w * 6.0).ceil() as usize).map(|_| (vec2(r.range(-0.42, 0.42) * w, 0.0), r.gauss() * 0.3, r.range(0.003, 0.009))).collect();
    let mut budget = (w * h * 38.0) as usize;
    while let Some((mut p, mut a, mut rad)) = tips.pop() {
        let mut path = vec![vec3(p.x, p.y - 0.02, rad)];
        let limit = top(p.x) * r.range(0.8, 1.1);
        let mut side = 1.0;
        for _ in 0..200 {
            a = a * 0.93 + r.gauss() * 0.24;
            p += vec2(a.sin(), a.cos()) * 0.055;
            if p.y > limit || p.y < 0.0 || p.x.abs() > w * 0.5 || rad < 0.0009 {
                break;
            }
            rad *= 0.985;
            path.push(vec3(p.x, p.y, rad + 0.006 * vnoise2(p * 9.0, 0, seed)));
            if budget > 0 && r.chance(0.14) {
                budget -= 1;
                side = -side;
                tips.push((p, a + side * r.range(0.5, 1.2), rad * r.range(0.5, 0.8)));
            }
            // old wood near the ground is nearly bare
            let lush = lerp(0.35, 1.0, smoothstep(0.1, 0.9, p.y));
            for _ in 0..2 {
                if !r.chance(0.80 * lush) {
                    continue;
                }
                side = -side;
                let q = p + vec2(side * r.range(0.01, 0.06), r.range(-0.03, 0.04));
                let size = r.range(0.028, 0.072) * lerp(1.0, 0.65, smoothstep(0.7, 1.0, p.y / limit));
                let z = 0.014 + 0.045 * r.f() * lush;
                let mut l = Mesh::new();
                let live = vnoise2(q * 2.2 + 4.0, 0, seed ^ 6) + r.range(-0.2, 0.2);
                leaf(&mut l, IVY, size, r.range(-0.2, 0.9), r.range(-0.35, 0.10), r.gauss() * 0.2, if live > 0.52 { M::Grass } else { M::Leaf });
                // blades hang tip-down like shingles, facing out and a little up
                let rot = Quat::from_rotation_z(PI + r.gauss() * 0.5 + side * 0.35) * Quat::from_rotation_y(r.gauss() * 0.35) * Quat::from_rotation_x(r.range(-0.75, 0.05));
                o.add(&l, Affine3A::from_rotation_translation(rot, vec3(q.x, q.y, z + size * 0.35)));
                let stem = [vec3(p.x, p.y, 0.006), vec3(lerp(p.x, q.x, 0.6), lerp(p.y, q.y, 0.5) + 0.006, z), vec3(q.x, q.y, z + size * 0.33)];
                ribbon(&mut o, &stem, 0.0022, 0.0, M::Leaf);
            }
        }
        if path.len() > 2 {
            let n = path.len();
            let r0 = path[0].z.min(0.009);
            limb(&mut o, &path, |i| (r0 * (1.0 - 0.8 * i as f32 / n as f32)).max(0.0009), if r0 > 0.004 { 6 } else { 4 }, 0.0, M::Bark);
        }
    }
    o
}

// ---------------------------------------------------------------- wood

/// Habit of a woody plant.
struct Habit {
    /// Shortest shoot worth drawing, metres.
    twig: f32,
    /// Radius of a shoot one metre long, and how it grows with length.
    girth: f32,
    power: f32,
    /// Wander per step, and pull towards the light.
    gnarl: f32,
    light: f32,
    /// Side shoots per metre at length one, first fraction of an axis that bears them.
    side: f32,
    bare: f32,
}
/// Grow one axis and everything it bears. `rad` is its girth at the base.
fn axis(m: &mut Mesh, r: &mut Rng, h: &Habit, p: Vec3, d: Vec3, len: f32, rad: f32, depth: u32) {
    let snapped = depth > 0 && len > 0.35 && r.chance(0.07);
    let n = ((len / 0.09).sqrt() * 2.2).clamp(2.0, 26.0) as usize;
    let step = len / n as f32 * if snapped { 0.35 } else { 1.0 };
    let tip = if snapped { rad * 0.7 } else { (rad * 0.16).max(0.0007) };
    let girth = |t: f32| lerp(rad, tip, t.powf(0.85));
    let (mut q, mut v, mut path) = (p, d, vec![p]);
    let kids = if len < h.twig * 1.6 || snapped { 0 } else { ((h.side * len.powf(0.62)).round() as usize).clamp(2, 17) };
    let (mut spin, mut next) = (r.f() * TAU, 0);
    for i in 1..=n {
        let t = i as f32 / n as f32;
        let j = vec3(r.gauss(), r.gauss(), r.gauss()) * h.gnarl * if depth == 0 { 0.45 } else { 1.0 } * (step / 0.12).sqrt().min(1.4);
        // heavy limbs sag outward, tips turn up to the light
        let pull = h.light * if depth == 0 { 1.0 } else { lerp(-0.25, 1.0, t) };
        v = (v + j + Vec3::Y * pull * step * 2.0).normalize_or(d);
        q += v * step;
        path.push(q);
        while next < kids && t >= h.bare.min(0.9) * if depth == 0 { 1.0 } else { 0.45 } + (1.0 - h.bare) * (next as f32 + 0.4) / kids as f32 * if depth == 0 { 1.0 } else { 1.15 } {
            next += 1;
            spin += 2.4 + r.gauss() * 0.4;
            let (a, b) = v.any_orthonormal_pair();
            let out = a * spin.cos() + b * spin.sin();
            // horizontal and rising shoots win, those underneath starve
            let luck = 0.72 + 0.35 * out.y;
            let open = r.range(0.55, 1.15);
            let l = len * if depth == 0 { lerp(0.90, 0.55, t) } else { lerp(0.95, 0.42, t) } * r.range(0.45, 1.05) * luck;
            if l > h.twig {
                let g = (h.girth * l.powf(h.power)).min(girth(t) * 0.82);
                axis(m, r, h, q - v * girth(t) * 0.4, (v * open.cos() + out * open.sin()).normalize(), l, g, depth + 1);
                // the parent leans away from what it bears
                v = (v - out * 0.16 * (g / girth(t))).normalize();
            }
        }
    }
    let seg = if rad > 0.09 { 14 } else if rad > 0.035 { 9 } else if rad > 0.012 { 6 } else if rad > 0.004 { 4 } else { 3 };
    if depth == 0 {
        // buttressed foot
        let foot = |y: f32| 1.0 + 0.75 * (-(y - p.y).max(0.0) / (rad * 1.3)).exp();
        let fine: Vec<Vec3> = curve(&path, 3);
        let k = fine.len() - 1;
        limb(m, &fine, |i| girth(i as f32 / k as f32) * foot(fine[i].y), seg, 0.55, M::Bark);
    } else {
        limb(m, &path, |i| girth(i as f32 / n as f32), seg, if rad > 0.03 { 0.4 } else { 0.0 }, M::Bark);
    }
}

/// Leafless winter tree, trunk at the origin, `height` metres to the top of the crown.
pub fn bare_tree(seed: u32, height: f32) -> Mesh {
    let (mut m, mut r) = (Mesh::new(), Rng::new(seed));
    // grown at seven metres, then scaled, so that every height costs the same
    let h = Habit { twig: 0.135, girth: 0.0090, power: 1.35, gnarl: 0.135, light: 0.11, side: 6.5, bare: 0.27 };
    let lean = flat(r.f() * TAU) * r.range(0.02, 0.10);
    axis(&mut m, &mut r, &h, vec3(0.0, -0.05, 0.0), (Vec3::Y + lean).normalize(), 6.0, 0.147, 0);
    let k = height / m.bounds().1.y.max(0.1);
    m.v.iter_mut().for_each(|v| {
        v.p *= k;
        v.uv *= k;
    });
    m
}

/// Bare thicket about 1.2 m high and as wide, a few dead leaves still holding.
pub fn bush(seed: u32) -> Mesh {
    let (mut m, mut r) = (Mesh::new(), Rng::new(seed));
    let h = Habit { twig: 0.075, girth: 0.0062, power: 1.1, gnarl: 0.17, light: 0.30, side: 9.5, bare: 0.18 };
    for _ in 0..15 + r.below(6) {
        let a = r.f() * TAU;
        let d = (flat(a) * r.range(0.1, 0.95) + Vec3::Y).normalize();
        let l = r.range(0.65, 1.25);
        let p = flat(a) * r.range(0.0, 0.13) - Vec3::Y * 0.02;
        axis(&mut m, &mut r, &h, p, d, l, 0.0062 * l.powf(1.1), 1);
    }
    let n = m.v.len();
    let mut o = Mesh::new();
    for _ in 0..70 {
        let v = m.v[r.below(n)];
        if v.p.y < 0.2 {
            continue;
        }
        let mut l = Mesh::new();
        leaf(&mut l, BEECH, r.range(0.03, 0.055), r.range(0.3, 1.8), r.range(0.1, 0.9), r.gauss() * 0.4, M::Leaf);
        o.add(&l, Affine3A::from_rotation_translation(Quat::from_rotation_y(r.f() * TAU) * Quat::from_rotation_x(PI + r.gauss() * 0.6), v.p));
    }
    two_sided(&mut o);
    m.add(&o, Affine3A::IDENTITY);
    m
}

/// Bracken and a spindly sapling forcing up through a heaved floor, about 0.9 m high, 1 m across.
pub fn weeds_indoor(seed: u32) -> Mesh {
    let (mut o, mut r) = (Mesh::new(), Rng::new(seed));
    let start = r.f() * TAU;
    for k in 0..5 + r.below(3) {
        let a = start + k as f32 * 2.4;
        let len = r.range(0.45, 0.95);
        let p = flat(a) * r.range(0.0, 0.05);
        frond(&mut o, &mut r, p, a, len, if k % 4 == 3 { M::Grass } else { M::Leaf });
    }
    for _ in 0..26 {
        let a = r.f() * TAU;
        let pose = Pose { az: a, lean: r.range(0.1, 0.8), bend: r.range(0.3, 1.6), kink: None };
        ribbon(&mut o, &pose.path(flat(a) * r.range(0.03, 0.20), r.range(0.08, 0.30), 4, 0.003), 0.0045, r.range(-1.0, 1.0), M::Grass);
    }
    // the sapling's few leaves
    let h = Habit { twig: 0.09, girth: 0.0052, power: 1.1, gnarl: 0.09, light: 0.35, side: 6.0, bare: 0.35 };
    let mut s = Mesh::new();
    let root = flat(start + 1.0) * 0.07;
    axis(&mut s, &mut r, &h, root - Vec3::Y * 0.01, (Vec3::Y + flat(start) * 0.12).normalize(), 0.85, 0.0062, 1);
    let n = s.v.len();
    for _ in 0..46 {
        let v = s.v[r.below(n)];
        if v.p.y < 0.28 {
            continue;
        }
        let out = Quat::from_rotation_y(r.f() * TAU) * Quat::from_rotation_x(r.range(1.0, 2.5));
        let mat = if r.chance(0.5) { M::Grass } else { M::Leaf };
        let mut l = Mesh::new();
        leaf(&mut l, BEECH, r.range(0.03, 0.065), r.range(0.0, 1.1), r.range(-0.1, 0.4), r.gauss() * 0.2, mat);
        o.add(&l, Affine3A::from_rotation_translation(out, v.p));
    }
    two_sided(&mut o);
    o.add(&s, Affine3A::IDENTITY);
    chunk_ring(&mut o, &mut r, 0.05, 0.17);
    o
}
/// One arching bracken frond: paired leaflets shrinking to the tip, each cut into teeth.
fn frond(m: &mut Mesh, r: &mut Rng, p: Vec3, az: f32, len: f32, mat: M) {
    let pose = Pose { az, lean: r.range(0.05, 0.4), bend: r.range(0.7, 1.7), kink: r.chance(0.2).then(|| (r.range(0.4, 0.7), r.range(0.4, 1.0))) };
    let pts = curve(&pose.path(p, len, 9, 0.012), 3);
    let n = pts.len() - 1;
    limb(m, &pts, |i| 0.0028 * (1.0 - 0.85 * i as f32 / n as f32), 4, 0.0, mat);
    let pairs = (len * 30.0) as usize;
    for i in 0..pairs {
        let t = 0.26 + 0.74 * i as f32 / pairs as f32;
        let f = t * n as f32;
        let k = (f as usize).min(n - 1);
        let (q, d) = (pts[k].lerp(pts[k + 1], f - k as f32), (pts[k + 1] - pts[k]).normalize_or(Vec3::Y));
        let side = d.cross(Vec3::Y).normalize_or(flat(az + FRAC_PI_2));
        let up = side.cross(d);
        let reach = len * 0.36 * (1.03 - t).powf(0.75) * r.range(0.8, 1.1);
        for s in [-1.0f32, 1.0] {
            if r.chance(0.07) {
                continue; // lost
            }
            let (droop, sweep) = (r.range(0.1, 1.1), r.range(0.25, 0.6));
            let teeth = ((reach / 0.011) as usize).clamp(3, 13);
            let at = |x: f32, w: f32| {
                let out = side * s * x * reach * (1.0 - 0.15 * droop * x) + d * (x * reach * sweep + w) - Vec3::Y * droop * 0.45 * x * x * reach + up * w.abs() * 0.35;
                q + out
            };
            for j in 0..teeth {
                let (x0, x1) = (j as f32 / teeth as f32, (j as f32 + 0.86) / teeth as f32);
                let w = 0.30 * reach * (1.02 - x0) * 0.62;
                for e in [-1.0f32, 1.0] {
                    let v = [at(x0, 0.0), at(x1, 0.0), at(lerp(x0, x1, 0.95), e * w)];
                    let nn = (v[1] - v[0]).cross(v[2] - v[0]).normalize_or(up);
                    let nn = if nn.dot(up) < 0.0 { -nn } else { nn };
                    let [a, b, c] = v.map(|p| m.vert(p, (nn + up * 0.5).normalize_or(up), vec2(p.x, p.z)));
                    if s * e > 0.0 { m.tri(a, b, c, mat) } else { m.tri(a, c, b, mat) }
                }
            }
        }
    }
}

/// Name -> builder, for the preview tool.
pub const LIST: &[(&str, fn() -> Mesh)] = &[
    ("grass_patch", || grass_patch(2.0, 1.6, 1.0, 1)),
    ("ivy", || {
        let mut m = Mesh::new();
        m.quad(vec3(-1.3, 0.0, 0.0), vec3(2.6, 0.0, 0.0), vec3(0.0, 2.8, 0.0), 1.0, M::Brick);
        m.add(&ivy(2.0, 2.4, 1), Affine3A::IDENTITY);
        m
    }),
    ("bare_tree", || bare_tree(1, 7.0)),
    ("bush", || bush(1)),
    ("fallen_leaves", || fallen_leaves(1.4, 1.0, 160, 1)),
    ("weeds_indoor", || weeds_indoor(1)),
];
