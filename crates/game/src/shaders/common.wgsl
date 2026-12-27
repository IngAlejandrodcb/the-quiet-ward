// Shared by every pass: per-view and per-frame uniforms, small helpers.
const PI = 3.14159265;
struct View {
    vp: mat4x4f,      // jittered
    cur: mat4x4f,     // without jitter
    prev: mat4x4f,    // previous frame, without jitter
    eye: vec4f,       // w = near plane
    rx: vec4f,        // right * tan(half fov x), w = jitter x (ndc)
    ry: vec4f,        // up * tan(half fov y), w = jitter y
    rz: vec4f,        // forward, w = pixel spread
    clip: vec4f,      // keep dot(p, xyz) + w > 0
    size: vec4f,      // w, h, 1/w, 1/h
    opts: vec4f,      // first light, light count, texture lod bias, first glow
}
struct Vpl { p: vec4f, n: vec4f, c: vec4f }
struct Globals {
    torch_vp: mat4x4f,
    torch_p: vec4f,   // w = level
    torch_d: vec4f,   // w = shadow map size
    horizon: vec4f,   // w = fog extinction
    zenith: vec4f,    // w = time
    tint: vec4f,      // fog tint, w = rain
    ambient: vec4f,   // w = dust
    probe_lo: vec4f,  // w = frame counter
    probe_inv: vec4f, // 1 / extent, w = dt
    probe_n: vec4f,   // grid size, w = ripple count
    mirror: vec4f,    // plane height, 1 if the planar image is valid, max lod, floor uses it
    q0: vec4f,        // shadow taps, reflection steps, ao slices, fog steps
    q1: vec4f,        // light shadow map size, vpl count, longest reflection ray, fog blur
    q2: vec4f,        // crt gain, crt static, exposure min, exposure max
    q3: vec4f,        // meter key, 1 for the plain curve of the preview tool, half fov
    look: vec4f,      // exposure, fade, white, glitch
    out: vec4f,       // output w, h, brightness, shutter / dt
    post: vec4f,      // grain, aberration, vignette, bloom
    ripple: array<vec4f, 8>, // x, z, age, strength
    vpl: array<Vpl, 24>,
}
@group(0) @binding(0) var<uniform> V: View;
@group(0) @binding(1) var<uniform> G: Globals;

fn sat(x: f32) -> f32 { return clamp(x, 0.0, 1.0); }
fn lum(c: vec3f) -> f32 { return dot(c, vec3f(0.2126, 0.7152, 0.0722)); }
fn oct_enc(n0: vec3f) -> vec2f {
    let n = n0 / (abs(n0.x) + abs(n0.y) + abs(n0.z));
    if (n.z >= 0.0) { return n.xy; }
    return (1.0 - abs(n.yx)) * select(vec2f(-1.0), vec2f(1.0), n.xy >= vec2f(0.0));
}
fn oct_dec(e: vec2f) -> vec3f {
    var n = vec3f(e, 1.0 - abs(e.x) - abs(e.y));
    let t = max(-n.z, 0.0);
    n = vec3f(n.xy + select(vec2f(t), vec2f(-t), n.xy >= vec2f(0.0)), n.z);
    return normalize(n);
}
// Interleaved gradient noise, shifted every frame so the temporal filter can average it.
fn ign(p: vec2f, k: f32) -> f32 {
    let f = G.probe_lo.w % 64.0;
    let q = p + 5.588238 * f + k * 17.13;
    return fract(52.9829189 * fract(dot(q, vec2f(0.06711056, 0.00583715))));
}
fn basis(n: vec3f) -> mat3x3f {
    let s = select(-1.0, 1.0, n.z >= 0.0);
    let a = -1.0 / (s + n.z);
    let b = n.x * n.y * a;
    return mat3x3f(vec3f(1.0 + s * n.x * n.x * a, s * b, -s * n.x), vec3f(b, s + n.y * n.y * a, -n.y), n);
}
fn vogel(i: f32, n: f32, rot: f32) -> vec2f {
    let r = sqrt((i + 0.5) / n);
    let a = i * 2.399963 + rot * 6.2831853;
    return vec2f(cos(a), sin(a)) * r;
}
fn sky(d: vec3f) -> vec3f { return mix(G.horizon.rgb, G.zenith.rgb, pow(max(d.y, 0.0), 0.45)); }
// Reversed infinite depth to view distance along the axis.
fn lin(d: f32) -> f32 { return V.eye.w / max(d, 1e-6); }
fn ray(uv: vec2f) -> vec3f {
    let n = vec2f(uv.x * 2.0 - 1.0 - V.rx.w, 1.0 - uv.y * 2.0 - V.ry.w);
    return V.rx.xyz * n.x + V.ry.xyz * n.y + V.rz.xyz;
}
fn project(p: vec3f) -> vec3f {
    let c = V.cur * vec4f(p, 1.0);
    return vec3f(c.x / c.w * 0.5 + 0.5, 0.5 - c.y / c.w * 0.5, c.w);
}
struct Full { @builtin(position) pos: vec4f, @location(0) uv: vec2f }
@vertex fn vs_full(@builtin(vertex_index) i: u32) -> Full {
    let uv = vec2f(f32((i << 1u) & 2u), f32(i & 2u));
    return Full(vec4f(uv.x * 2.0 - 1.0, 1.0 - uv.y * 2.0, 0.0, 1.0), uv);
}
