// Fragment shaders that draw geometry: G-buffer, one-pass forward for secondary views, glass.
struct GOut {
    @location(0) albedo: vec4f,  // a = metal
    @location(1) norm: vec4f,    // octahedral normal, roughness, kind
    @location(2) emit: vec4f,
    @location(3) vel: vec2f,
}
@fragment fn fs_gbuf(i: VOut) -> GOut {
    var s = surface(i);
    if (s.kind == 2u) { s.n = water_normal(s.p, s.n); }
    let cur = i.pos.xy * V.size.zw - vec2f(V.rx.w, -V.ry.w) * 0.5;
    let prev = vec2f(i.prev.x / i.prev.z * 0.5 + 0.5, 0.5 - i.prev.y / i.prev.z * 0.5);
    return GOut(vec4f(s.albedo, s.metal), vec4f(oct_enc(s.n), s.rough, f32(s.kind)), vec4f(s.emit, 1.0), cur - prev);
}
@fragment fn fs_forward(i: VOut) -> @location(0) vec4f {
    var s = surface(i);
    if (dot(i.p, V.clip.xyz) + V.clip.w < 0.0) { discard; }
    let d = distance(i.p, V.eye.xyz);
    let t = exp(-G.horizon.w * min(d, 40.0));
    var c = s.emit;
    if (s.kind != 3u) {
        if (s.kind == 2u) { s.n = water_normal(s.p, s.n); }
        c += direct(s, ign(i.pos.xy, 0.0), 4) + indirect(s, 1.0);
        c += spec_gain(s) * far_reflection(s.p, s.n, reflect(-s.v, s.n), s.rough);
    }
    // cheap haze: light that reaches the middle of the ray
    c = c * t + G.tint.rgb * (G.ambient.rgb + 0.25 * sh_diffuse(probe(mix(i.p, V.eye.xyz, 0.5), vec3f(0.0)), vec3f(0.0))) * (1.0 - t);
    return vec4f(min(c, vec3f(40.0)), d);
}
@fragment fn fs_glass(i: VOut) -> @location(0) vec4f {
    let s = surface(i);
    let f = 0.04 + 0.96 * pow(sat(1.0 - abs(dot(s.n, s.v))), 5.0);
    var g = s;
    g.albedo = vec3f(0.0);
    let dirt = smoothstep(0.35, 0.9, vol(i.rest * 0.7)) * 0.10;
    let r = reflect(-s.v, s.n);
    var c = f * far_reflection(s.p, s.n, r, 0.1) + direct(g, ign(i.pos.xy, 3.0), 4);
    g.albedo = vec3f(0.5);
    c += dirt * indirect(g, 1.0);
    return vec4f(c, (1.0 - f) * lum(s.albedo) * (1.0 - dirt));
}
