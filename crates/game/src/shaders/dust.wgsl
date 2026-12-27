// Dust in the beam and rain outside: camera-facing specks that wrap round the viewer.
@group(3) @binding(0) var t_depth: texture_depth_2d;
struct P { @builtin(position) pos: vec4f, @location(0) q: vec2f, @location(1) @interpolate(flat) c: vec3f, @location(2) z: f32 }
fn h3(i: f32) -> vec3f { return fract(sin(vec3f(i * 12.9898, i * 78.233 + 1.7, i * 37.719 + 4.1)) * 43758.5453); }

fn lit(p: vec3f, soft: f32) -> vec3f {
    var l = vec3f(0.0);
    let d = G.torch_p.xyz - p;
    let r2 = dot(d, d);
    let k = cookie(-dot(d / sqrt(r2), G.torch_d.xyz)) * G.torch_p.w;
    if (k > 0.004) { l += TORCH * k / (r2 + 0.25) * torch_shadow_hard(p); }
    for (var i = u32(V.opts.x); i < u32(V.opts.x + V.opts.y); i++) {
        let q = lights[i];
        let e = q.p.xyz - p;
        if (q.p.w == 3.0) { l += q.c.rgb * soft; } else if (q.p.w != 1.0) { l += q.c.rgb / (dot(e, e) + 0.05) * soft; }
    }
    return l;
}
@vertex fn vs_dust(@builtin(vertex_index) v: u32, @builtin(instance_index) n: u32) -> P {
    let i = f32(n);
    let h = h3(i);
    let t = G.zenith.w;
    let q = vec2f(f32(v & 1u), f32(v >> 1u)) * 2.0 - 1.0;
    let box = vec3f(3.2, 2.4, 3.2);
    let drift = vec3f(sin(t * 0.13 + h.x * 40.0), sin(t * 0.17 + h.y * 40.0) - t * 0.02, cos(t * 0.11 + h.z * 40.0)) * 0.12;
    let eye = V.eye.xyz + V.rz.xyz * 1.2;
    let p = eye + (fract(h + (drift - eye) / box) - 0.5) * box;
    let size0 = 0.0004 + 0.0011 * h.x * h.x * h.y;
    var c = V.vp * vec4f(p, 1.0);
    var o: P;
    if (c.w < 0.12) { o.pos = vec4f(2.0, 2.0, 2.0, 1.0); return o; }
    // never smaller than a pixel; dim instead
    let r = max(size0 / c.w / (V.rz.w * V.size.y * 0.5), 1.1 * V.size.w);
    let dim = pow(size0 / c.w / (V.rz.w * V.size.y * 0.5) / r, 2.0);
    c = vec4f(c.xy + q * vec2f(r * V.size.y * V.size.z, r) * c.w, c.zw);
    o.pos = c;
    o.q = q;
    o.z = c.w;
    o.c = lit(p, 0.15) * (0.55 * dim * smoothstep(0.12, 0.5, c.w) * smoothstep(1.9, 1.3, distance(p, eye)));
    return o;
}
@vertex fn vs_rain(@builtin(vertex_index) v: u32, @builtin(instance_index) n: u32) -> P {
    let i = f32(n) + 9000.0;
    let h = h3(i);
    let t = G.zenith.w;
    let box = vec3f(9.0, 7.0, 9.0);
    let fall = vec3f(0.5, -7.5 - h.x, 0.2);
    let eye = V.eye.xyz + V.rz.xyz * 3.0;
    let p = eye + (fract(h3(i + 0.5) + (fall * t - eye) / box) - 0.5) * box;
    let k = f32(v >> 1u);
    let a = V.vp * vec4f(p + fall * 0.016 * (k * 2.0 - 1.0), 1.0);
    var o: P;
    if (a.w < 0.25) { o.pos = vec4f(2.0, 2.0, 2.0, 1.0); return o; }
    let w0 = 0.0011 / a.w / (V.rz.w * V.size.y * 0.5);
    let w = max(w0, 0.9 * V.size.w);
    let x = f32(v & 1u) * 2.0 - 1.0;
    o.pos = vec4f(a.x + x * w * V.size.y * V.size.z * a.w, a.yzw);
    o.q = vec2f(x, k * 2.0 - 1.0);
    o.z = a.w;
    o.c = (lit(p, 0.05) * 0.05 + G.horizon.rgb * 0.5) * (w0 / w) * G.tint.w * smoothstep(4.5, 3.0, distance(p, eye));
    return o;
}
@fragment fn fs_speck(i: P) -> @location(0) vec4f {
    let d = lin(textureLoad(t_depth, vec2i(i.pos.xy), 0));
    let k = sat((d - i.z) * 12.0) * max(1.0 - dot(i.q, i.q) * 0.8, 0.0);
    return vec4f(i.c * k, 0.0);
}
