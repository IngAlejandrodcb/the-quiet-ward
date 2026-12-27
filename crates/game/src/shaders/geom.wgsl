// Instanced geometry and the material model: a port of tracer/src/shade.rs.
struct Inst {
    m0: vec4f, m1: vec4f, m2: vec4f,    // rows, local to world
    p0: vec4f, p1: vec4f, p2: vec4f,    // previous frame
    r0: vec4f, r1: vec4f, r2: vec4f,    // resting place, where world-space dirt is anchored
    glow: u32, a: u32, b: u32, c: u32,
}
struct Mat {
    tint: vec4f,   // w = texture layer
    k0: vec4f,     // uv scale, rough mul, rough add, metal
    k1: vec4f,     // bump, wet, grime, kind
    emit: vec4f,   // w = has second layer
    tint2: vec4f,  // w = layer
    o0: vec4f,     // uv, amount, scale, sharp
    o1: vec4f,     // low, lip, is rust
}
@group(1) @binding(0) var<storage, read> mats: array<Mat>;
@group(1) @binding(1) var<storage, read> insts: array<Inst>;
@group(1) @binding(2) var<storage, read> shown: array<u32>;
@group(1) @binding(3) var<storage, read> glows: array<f32>;
@group(1) @binding(4) var tex_a: texture_2d_array<f32>;
@group(1) @binding(5) var tex_b: texture_2d_array<f32>;
@group(1) @binding(6) var noise: texture_3d<f32>;
@group(1) @binding(7) var rep: sampler;
@group(1) @binding(8) var screen: texture_2d<f32>;

struct VOut {
    @builtin(position) pos: vec4f,
    @location(0) p: vec3f,
    @location(1) n: vec3f,
    @location(2) uv: vec2f,
    @location(3) rest: vec3f,
    @location(4) prev: vec3f,
    @location(5) @interpolate(flat) mat: u32,
    @location(6) @interpolate(flat) glow: f32,
}
fn xform(a: vec4f, b: vec4f, c: vec4f, p: vec3f) -> vec3f {
    let q = vec4f(p, 1.0);
    return vec3f(dot(a, q), dot(b, q), dot(c, q));
}
@vertex fn vs_geom(@builtin(instance_index) i: u32, @location(0) p: vec3f, @location(1) n: vec2f, @location(2) uv: vec2f, @location(3) m: u32) -> VOut {
    let o = insts[shown[i]];
    var v: VOut;
    v.p = xform(o.m0, o.m1, o.m2, p);
    let r = transpose(mat3x3f(o.m0.xyz, o.m1.xyz, o.m2.xyz));
    let l = oct_dec(n);
    v.n = cross(r[1], r[2]) * l.x + cross(r[2], r[0]) * l.y + cross(r[0], r[1]) * l.z;
    v.uv = uv;
    v.rest = xform(o.r0, o.r1, o.r2, p);
    let q = V.prev * vec4f(xform(o.p0, o.p1, o.p2, p), 1.0);
    v.prev = q.xyw;
    v.mat = m;
    v.glow = glows[u32(V.opts.w) + o.glow];
    v.pos = V.vp * vec4f(v.p, 1.0);
    return v;
}
@vertex fn vs_depth(@builtin(instance_index) i: u32, @location(0) p: vec3f) -> @builtin(position) vec4f {
    let o = insts[shown[i]];
    return V.vp * vec4f(xform(o.m0, o.m1, o.m2, p), 1.0);
}

fn vol(p: vec3f) -> f32 { return textureSampleLevel(noise, rep, p + 0.0078125, 0.0).r; }

struct Surf {
    p: vec3f, ng: vec3f, n: vec3f, v: vec3f,
    albedo: vec3f, rough: f32, metal: f32, emit: vec3f, kind: u32,
}
struct Tx { c: vec3f, r: f32, n: vec2f, h: f32 }
fn tex(layer: f32, uv: vec2f, dx: vec2f, dy: vec2f) -> Tx {
    let l = i32(layer);
    let a = textureSampleGrad(tex_a, rep, uv, l, dx, dy);
    let b = textureSampleGrad(tex_b, rep, uv, l, dx, dy);
    return Tx(a.rgb, a.a, b.xy * 2.0 - 1.004, b.z);
}
fn peel(q: vec3f, scale: f32, low: f32) -> f32 {
    let a = vol(q * (scale / 8.0));
    let b = vol(q * (scale * 5.3 / 8.0) + 0.37);
    return a + 0.34 * (b - 0.5) + low * 0.45 * (1.0 - smoothstep(0.0, 1.2, q.y));
}

fn surface(i: VOut) -> Surf {
    let m = mats[i.mat];
    let kind = u32(m.k1.w);
    let dpx = dpdx(i.p);
    let dpy = dpdy(i.p);
    let dux = dpdx(i.uv) * V.opts.z;
    let duy = dpdy(i.uv) * V.opts.z;
    var s: Surf;
    s.p = i.p;
    s.v = normalize(V.eye.xyz - i.p);
    var ng = normalize(cross(dpx, dpy) + vec3f(0.0, 1e-20, 0.0));
    if (dot(ng, s.v) < 0.0) { ng = -ng; }
    var ns = normalize(i.n);
    if (dot(ns, ng) < 0.0) { ns = -ns; }
    if (dot(ns, ng) < 0.05) { ns = ng; }
    s.ng = ng;
    s.n = ns;
    s.albedo = m.tint.rgb;
    s.rough = m.k0.y;
    s.metal = m.k0.w;
    s.emit = m.emit.rgb * i.glow;
    s.kind = kind;
    if (kind >= 1u && kind <= 3u) {
        if (kind == 3u) {
            // the CRT: curved glass over a small second render
            let c = textureSampleLevel(screen, rep, clamp(i.uv, vec2f(0.002), vec2f(0.998)), 0.0).rgb;
            s.emit = c * i.glow;
        }
        return s;
    }
    let det = dux.x * duy.y - dux.y * duy.x;
    var t = vec3f(0.0);
    var b = vec3f(0.0);
    if (abs(det) > 1e-20) {
        t = (dpx * duy.y - dpy * dux.y) / det;
        b = (dpy * dux.x - dpx * duy.x) / det;
    }
    t = t - ns * dot(ns, t);
    if (dot(t, t) < 1e-12) { t = basis(ns)[0]; }
    t = normalize(t);
    var bt = cross(ns, t);
    if (dot(b, bt) < 0.0) { bt = -bt; }
    let foot = max(length(dpx), length(dpy));

    let q = i.rest;
    let a = tex(m.tint.w, i.uv * m.k0.x, dux * m.k0.x, duy * m.k0.x);
    s.albedo = m.tint.rgb * a.c;
    s.rough = a.r * m.k0.y + m.k0.z;
    var nt = a.n * m.k1.x;
    if (m.emit.w > 0.0) {
        let sharp = m.o0.w;
        let v0 = peel(q, m.o0.z, m.o1.x);
        let d = (v0 + 0.10 * (a.h - 0.5) - (0.5 + (0.5 - m.o0.y) * 0.72)) * sharp;
        if (d > -3.0) {
            let k = sat(d + 0.5);
            if (k > 0.0) {
                let u = tex(m.tint2.w, i.uv * m.o0.x, dux * m.o0.x, duy * m.o0.x);
                let under = m.tint2.rgb * u.c * (0.72 + 0.28 * smoothstep(0.2, 2.5, d)) * (0.85 + 0.3 * u.h);
                s.albedo = mix(s.albedo, under, k);
                s.rough = mix(s.rough, u.r, k);
                nt = mix(nt, u.n, k);
                s.metal *= 1.0 - k * m.o1.z;
            }
            // raised, lit lip where the coat ends
            if (d < 3.0 && foot < 0.02) {
                let e = max(0.010, foot);
                let g = vec2f(peel(q + t * e, m.o0.z, m.o1.x) - v0, peel(q + bt * e, m.o0.z, m.o1.x) - v0) * (sharp * m.o1.y / e);
                nt += g * max(1.0 - abs(d - 0.2) / 2.2, 0.0) * 14.0;
                s.albedo *= 1.0 - 0.35 * max(1.0 - abs(d - 1.0), 0.0);
            }
        }
    }
    let grime = m.k1.z;
    if (grime > 0.0) {
        var k = 0.75 * smoothstep(0.42, 0.85, vol(q * 0.09 + 0.21));
        if (abs(ng.y) < 0.5) {
            k += 0.6 * exp(-max(q.y, 0.0) / 0.22);
            k += 0.55 * smoothstep(0.58, 0.85, vol(q * vec3f(0.55, 0.035, 0.55)));
        }
        s.albedo *= mix(vec3f(1.0), vec3f(0.34, 0.27, 0.19), min(k * grime, 1.0));
        s.rough += 0.12 * k * grime;
    }
    // detail finer than a pixel turns into roughness, not sparkle
    let nl2 = min(dot(nt, nt), 0.9);
    var n = normalize(t * nt.x + bt * nt.y + ns * sqrt(1.0 - nl2));
    if (m.k1.y > 0.0 && ng.y > 0.7) {
        let f = q * vec3f(1.0, 0.0, 1.0);
        let v = vol(f * 0.055 + 0.63) + 0.22 * (vol(f * 0.31) - 0.5) - 0.22 * (a.h - 0.5);
        let d = v - (0.5 + (0.5 - m.k1.y) * 0.72);
        let damp = smoothstep(-0.14, 0.02, d);
        let pool = smoothstep(0.0, 0.035, d);
        s.albedo *= 1.0 - 0.55 * damp;
        s.rough = mix(s.rough * (1.0 - 0.45 * damp), 0.035, pool);
        n = normalize(mix(n, ns, pool * 0.985));
    }
    s.rough = clamp(s.rough, 0.03, 1.0);
    let c = dot(n, ng);
    if (c < 0.02) { n = normalize(n + ng * (0.04 - c)); }
    s.n = n;
    return s;
}
// Ripples and slow drift on still water.
fn water_normal(p: vec3f, n: vec3f) -> vec3f {
    let t = G.zenith.w;
    var g = vec2f(0.0);
    for (var i = 0; i < i32(G.probe_n.w); i++) {
        let r0 = G.ripple[i];
        let d = p.xz - r0.xy;
        let r = max(length(d), 1e-3);
        let front = r0.z * 0.55;
        let w = (r - front * 0.7) / (0.10 + 0.25 * front);
        g += d / r * cos((r - front) * 42.0) * exp(-w * w) * exp(-r0.z * 0.7) * r0.w * 0.35;
    }
    let q = p * 0.35 + vec3f(t * 0.010, 0.0, t * 0.007);
    let a = vol(q);
    g += vec2f(a - vol(q + vec3f(0.012, 0.0, 0.0)), a - vol(q + vec3f(0.0, 0.0, 0.012))) * 0.05;
    return normalize(n + vec3f(g.x, 0.0, g.y));
}
