// Direct and indirect light. Units and falloffs follow tracer/src/render.rs.
struct Light {
    p: vec4f,   // w = kind: 0 point, 1 rect, 2 spot, 3 sun
    d: vec4f,   // w = radius or spread
    c: vec4f,   // w = first shadow layer, -1 none
    u: vec4f,   // rect half axis, or (cos in, cos out); w = 1 if the shadow is a cube
    v: vec4f,   // rect half axis; w = area
}
struct Face { vp: mat4x4f, k: vec4f } // near, tan half fov, 1 if orthographic, depth range
@group(2) @binding(0) var<storage, read> lights: array<Light>;
@group(2) @binding(1) var<storage, read> faces: array<Face>;
@group(2) @binding(2) var sh_r: texture_3d<f32>;
@group(2) @binding(3) var sh_g: texture_3d<f32>;
@group(2) @binding(4) var sh_b: texture_3d<f32>;
@group(2) @binding(5) var smap_t: texture_depth_2d;
@group(2) @binding(6) var smap_l: texture_depth_2d_array;
@group(2) @binding(7) var cmp: sampler_comparison;
@group(2) @binding(8) var clampy: sampler;

fn cookie(c: f32) -> f32 {
    if (c < 0.5) { return 0.0; }
    let a = sqrt(max(1.0 - c * c, 0.0)) / c;
    let core = exp(-(a / 0.17) * (a / 0.17));
    let ring = 0.10 * exp(-((a - 0.33) / 0.05) * ((a - 0.33) / 0.05));
    return min(core * 0.87 + ring + 0.13 * (1.0 - smoothstep(0.42, 0.95, a)), 1.0);
}
const TORCH = vec3f(15.0, 14.2, 12.6);

// Percentage-closer soft shadow of the torch. `q` slides the kernel.
fn torch_shadow(p: vec3f, n: vec3f, rot: f32, taps: i32) -> f32 {
    let o = p + n * 0.004;
    let c = G.torch_vp * vec4f(o, 1.0);
    if (c.w <= 0.02) { return 1.0; }
    let uv = vec2f(c.x / c.w * 0.5 + 0.5, 0.5 - c.y / c.w * 0.5);
    if (any(uv < vec2f(0.0)) || any(uv > vec2f(1.0))) { return 1.0; }
    let size = G.torch_d.w;
    let near = 0.02;
    let z = c.w;
    let lamp = 0.022;
    // blockers
    let reach = lamp * 0.5 * max(z - 0.1, 0.0) / z / 0.35 * 0.35;
    let sr = clamp(reach, 1.5 / size, 0.03);
    var sum = 0.0;
    var cnt = 0.0;
    let bias = 0.006 + 0.004 * z;
    for (var i = 0; i < 6; i++) {
        let q = uv + vogel(f32(i), 6.0, rot) * sr;
        let d = textureLoad(smap_t, vec2i(clamp(q, vec2f(0.0), vec2f(0.9999)) * size), 0);
        let zb = near / max(d, 1e-6);
        if (zb < z - bias) { sum += zb; cnt += 1.0; }
    }
    if (cnt == 0.0) { return 1.0; }
    let zb = sum / cnt;
    let pr = clamp(lamp * 0.5 * (z - zb) / (zb * z), 0.8 / size, 0.05);
    let r = near / (z - bias);
    var s = 0.0;
    for (var i = 0; i < taps; i++) {
        s += textureSampleCompareLevel(smap_t, cmp, uv + vogel(f32(i), f32(taps), rot) * pr, r);
    }
    return s / f32(taps);
}
fn torch_shadow_hard(p: vec3f) -> f32 {
    let c = G.torch_vp * vec4f(p, 1.0);
    if (c.w <= 0.02) { return 1.0; }
    let uv = vec2f(c.x / c.w * 0.5 + 0.5, 0.5 - c.y / c.w * 0.5);
    if (any(uv < vec2f(0.0)) || any(uv > vec2f(1.0))) { return 1.0; }
    return textureSampleCompareLevel(smap_t, cmp, uv, 0.02 / max(c.w - 0.02, 0.02));
}
fn cube_face(d: vec3f) -> i32 {
    let a = abs(d);
    if (a.x >= a.y && a.x >= a.z) { return select(1, 0, d.x > 0.0); }
    if (a.y >= a.z) { return select(3, 2, d.y > 0.0); }
    return select(5, 4, d.z > 0.0);
}
// Soft shadow of a set light; `soft` is its radius as seen from p.
fn light_shadow(l: Light, p: vec3f, n: vec3f, rot: f32, taps: i32) -> f32 {
    if (l.c.w < 0.0) { return 1.0; }
    var layer = i32(l.c.w);
    var d = p - l.p.xyz;
    let size = G.q1.x;
    if (l.u.w > 0.5) { layer += cube_face(d); }
    var f = faces[layer];
    let ortho = f.k.z > 0.5;
    let texel = select(length(d), 0.5, ortho) * f.k.y * 2.0 / size;
    let o = p + n * (0.003 + texel * 1.5);
    if (l.u.w > 0.5) { layer = i32(l.c.w) + cube_face(o - l.p.xyz); f = faces[layer]; }
    let c = f.vp * vec4f(o, 1.0);
    if (c.w <= 0.0) { return 1.0; }
    let uv = vec2f(c.x / c.w * 0.5 + 0.5, 0.5 - c.y / c.w * 0.5);
    if (any(uv < vec2f(0.0)) || any(uv > vec2f(1.0))) { return 1.0; }
    var radius = l.d.w;
    if (l.p.w == 1.0) { radius = sqrt(l.v.w) * 0.5; }
    var s = 0.0;
    if (ortho) {
        let r = c.z + 0.01 / f.k.w;
        let pr = max(l.d.w * 4.0 / (2.0 * f.k.y), 1.0 / size);
        for (var i = 0; i < taps; i++) { s += textureSampleCompareLevel(smap_l, cmp, uv + vogel(f32(i), f32(taps), rot) * pr, layer, r); }
        return s / f32(taps);
    }
    let z = c.w;
    let near = f.k.x;
    let bias = 0.01 + 0.004 * z;
    let sr = clamp(radius * 0.5 / f.k.y / z * 0.8, 1.5 / size, 0.08);
    var sum = 0.0;
    var cnt = 0.0;
    for (var i = 0; i < 5; i++) {
        let q = clamp(uv + vogel(f32(i), 5.0, rot) * sr, vec2f(0.0), vec2f(0.9999));
        let zb = near / max(textureLoad(smap_l, vec2i(q * size), layer, 0), 1e-6);
        if (zb < z - bias) { sum += zb; cnt += 1.0; }
    }
    if (cnt == 0.0) { return 1.0; }
    let zb = sum / cnt;
    let pr = clamp(radius * 0.5 / f.k.y * (z - zb) / (zb * z), 1.0 / size, 0.10);
    let r = near / (z - bias);
    for (var i = 0; i < taps; i++) { s += textureSampleCompareLevel(smap_l, cmp, uv + vogel(f32(i), f32(taps), rot) * pr, layer, r); }
    return s / f32(taps);
}

// Diffuse + GGX times cosine. `wide` softens the highlight for lights with size.
fn brdf(s: Surf, l: vec3f, wide: f32) -> vec3f {
    let nl = dot(s.n, l);
    if (nl <= 0.0 || dot(s.ng, l) <= 0.0) { return vec3f(0.0); }
    let nv = max(dot(s.n, s.v), 0.02);
    let h = normalize(s.v + l);
    let nh = max(dot(s.n, h), 0.0);
    let vh = max(dot(s.v, h), 0.0);
    let f0 = mix(vec3f(0.04), s.albedo, s.metal);
    let f = f0 + (1.0 - f0) * pow(1.0 - vh, 5.0);
    let a0 = max(s.rough * s.rough, 0.002);
    let a = min(a0 + wide, 1.0);
    let a2 = a * a;
    let q = nh * nh * (a2 - 1.0) + 1.0;
    let d = a2 / (PI * q * q) * (a0 * a0) / a2;
    let g = 0.5 / (nl * sqrt(nv * nv * (1.0 - a2) + a2) + nv * sqrt(nl * nl * (1.0 - a2) + a2));
    var c = s.albedo * (1.0 - s.metal) * (1.0 - f) / PI + f * (d * g);
    if (s.kind == 4u) { c += s.albedo * (0.35 * pow(max(1.0 - nh * nh, 0.0), 1.5) * (1.0 - nv) * (1.0 - nv)) / PI; }
    return c * nl;
}
fn torch_light(s: Surf, rot: f32, taps: i32) -> vec3f {
    if (G.torch_p.w <= 0.0) { return vec3f(0.0); }
    let d = G.torch_p.xyz - s.p;
    let r2 = dot(d, d);
    let l = d / sqrt(r2);
    let k = cookie(-dot(l, G.torch_d.xyz));
    if (k < 1e-4) { return vec3f(0.0); }
    let c = brdf(s, l, 0.011 / sqrt(r2)) * TORCH * (G.torch_p.w * k / (r2 + 0.25));
    if (lum(c) < 2e-5) { return vec3f(0.0); }
    return c * torch_shadow(s.p, s.ng, rot, taps);
}
fn set_light(l: Light, s: Surf, rot: f32, taps: i32) -> vec3f {
    var out = vec3f(0.0);
    let kind = l.p.w;
    if (kind == 1.0) {
        for (var k = 0; k < 4; k++) {
            let q = l.p.xyz + l.u.xyz * (f32(k & 1) - 0.5) * 1.1547 + l.v.xyz * (f32(k >> 1u) - 0.5) * 1.1547;
            let d = q - s.p;
            let r2 = dot(d, d);
            let dn = d / sqrt(r2);
            let c = -dot(dn, l.d.xyz);
            if (c > 0.0) { out += brdf(s, dn, sqrt(l.v.w / r2) * 0.12) * c / max(r2, l.v.w * 0.05); }
        }
        out *= l.c.rgb * l.v.w * 0.25;
    } else if (kind == 3.0) {
        out = brdf(s, -l.d.xyz, l.d.w * 0.5) * l.c.rgb;
    } else {
        let d = l.p.xyz - s.p;
        let r2 = max(dot(d, d), l.d.w * l.d.w * 2.0 + 1e-3);
        let dn = normalize(d);
        var k = 1.0;
        if (kind == 2.0) { k = smoothstep(l.u.y, l.u.x, -dot(dn, l.d.xyz)); }
        out = brdf(s, dn, l.d.w * 0.5 / sqrt(r2)) * l.c.rgb * k / r2;
    }
    if (lum(out) < 4e-5) { return vec3f(0.0); }
    return out * light_shadow(l, s.p, s.ng, rot, taps);
}
fn direct(s: Surf, rot: f32, taps: i32) -> vec3f {
    var c = torch_light(s, rot, taps);
    let a = u32(V.opts.x);
    for (var i = a; i < a + u32(V.opts.y); i++) { c += set_light(lights[i], s, fract(rot + f32(i) * 0.618), taps); }
    return c;
}

struct Sh { a: vec3f, r: vec3f, g: vec3f, b: vec3f }
fn probe(p: vec3f, n: vec3f) -> Sh {
    let cell = 1.0 / (G.probe_inv.xyz * (G.probe_n.xyz - 1.0));
    let q = clamp((p + n * cell * 0.4 - G.probe_lo.xyz) * G.probe_inv.xyz, vec3f(0.0), vec3f(1.0));
    let uvw = (q * (G.probe_n.xyz - 1.0) + 0.5) / G.probe_n.xyz;
    let r = textureSampleLevel(sh_r, clampy, uvw, 0.0);
    let g = textureSampleLevel(sh_g, clampy, uvw, 0.0);
    let b = textureSampleLevel(sh_b, clampy, uvw, 0.0);
    return Sh(vec3f(r.x, g.x, b.x), r.yzw, g.yzw, b.yzw);
}
// Outgoing radiance of a white diffuse surface facing n.
fn sh_diffuse(s: Sh, n: vec3f) -> vec3f { return max(s.a + vec3f(dot(s.r, n), dot(s.g, n), dot(s.b, n)), vec3f(0.0)); }
fn sh_radiance(s: Sh, d: vec3f) -> vec3f { return max(s.a + 1.5 * vec3f(dot(s.r, d), dot(s.g, d), dot(s.b, d)), vec3f(0.0)); }

// Light the torch throws back from whatever it hits: a cloud of small one-sided lamps.
fn bounce(p: vec3f, n: vec3f) -> vec3f {
    var e = vec3f(0.0);
    for (var i = 0; i < i32(G.q1.y); i++) {
        let q = G.vpl[i];
        let d = q.p.xyz - p;
        let r2 = dot(d, d);
        let l = d / sqrt(r2 + 1e-6);
        let cs = max(-dot(l, q.n.xyz), 0.0);
        let cr = sat(dot(l, n) * 0.9 + 0.1);
        // one bounce, plus a faint second one that has forgotten where it came from
        e += q.c.rgb * (cs * cr / (r2 + q.p.w * q.p.w) + 0.10 / (r2 + 5.0));
    }
    return e / PI;
}
// Radiance the bounce lights show to a glossy reflection.
fn bounce_spec(p: vec3f, r: vec3f, a: f32) -> vec3f {
    var e = vec3f(0.0);
    for (var i = 0; i < i32(G.q1.y); i++) {
        let q = G.vpl[i];
        let d = q.p.xyz - p;
        let r2 = dot(d, d);
        let l = d / sqrt(r2 + 1e-6);
        let w = min(a + q.p.w / sqrt(r2 + 0.04), 1.0);
        let w2 = w * w;
        let c = max(dot(l, r), 0.0);
        let k = c * c * (w2 - 1.0) + 1.0;
        e += q.c.rgb * max(-dot(l, q.n.xyz), 0.0) / (r2 + q.p.w * q.p.w) * w2 / (PI * k * k) ;
    }
    return e;
}
fn env_fresnel(s: Surf) -> vec3f {
    let nv = max(dot(s.n, s.v), 0.0);
    let f0 = mix(vec3f(0.04), s.albedo, s.metal);
    return f0 + (1.0 - f0) * pow(1.0 - nv, 5.0) * (1.0 - s.rough * 0.8);
}
fn indirect(s: Surf, ao: f32) -> vec3f {
    let e = (sh_diffuse(probe(s.p, s.n), s.n) + bounce(s.p, s.n)) * ao + G.ambient.rgb;
    return s.albedo * (1.0 - s.metal) * (1.0 - env_fresnel(s)) * e;
}
// Reflection when nothing better is known.
fn far_reflection(p: vec3f, n: vec3f, r: vec3f, rough: f32) -> vec3f {
    return sh_radiance(probe(p, n), r) + bounce_spec(p, r, max(rough * rough, 0.02)) + G.ambient.rgb;
}
fn spec_gain(s: Surf) -> vec3f {
    let nl = max(dot(s.n, s.v), 0.0);
    let k = s.rough * s.rough * 0.5 + 0.03;
    return env_fresnel(s) * (nl / (nl * (1.0 - k) + k));
}
