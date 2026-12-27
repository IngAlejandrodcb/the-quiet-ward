// Full-screen lighting of the G-buffer, then reflections.
@group(3) @binding(0) var t_depth: texture_depth_2d;
@group(3) @binding(1) var t_albedo: texture_2d<f32>;
@group(3) @binding(2) var t_norm: texture_2d<f32>;
@group(3) @binding(3) var t_emit: texture_2d<f32>;
@group(3) @binding(4) var t_ao: texture_2d<f32>;
@group(3) @binding(5) var t_lit: texture_2d<f32>;
@group(3) @binding(6) var t_mirror: texture_2d<f32>;

fn load(px: vec2i, uv: vec2f, z: f32) -> Surf {
    let a = textureLoad(t_albedo, px, 0);
    let b = textureLoad(t_norm, px, 0);
    let r = ray(uv) * z;
    var s: Surf;
    s.p = V.eye.xyz + r;
    s.v = -normalize(r);
    s.n = oct_dec(b.xy);
    s.ng = s.n;
    s.albedo = a.rgb;
    s.metal = a.a;
    s.rough = b.z;
    s.kind = u32(b.w);
    return s;
}
fn ao_at(p: vec2f, z: f32) -> f32 {
    let hi = vec2i(textureDimensions(t_ao)) - 1;
    let q = p * 0.5 - 0.5;
    let b = vec2i(floor(q));
    let f = q - floor(q);
    var s = 0.0;
    var w = 0.0;
    for (var i = 0; i < 4; i++) {
        let o = vec2i(i & 1, i >> 1u);
        let t = textureLoad(t_ao, clamp(b + o, vec2i(0), hi), 0);
        let g = mix(1.0 - f, f, vec2f(o));
        let k = g.x * g.y * exp(-abs(t.y - z) / (0.03 * z + 0.01)) + 1e-5;
        s += t.x * k;
        w += k;
    }
    return s / w;
}
@fragment fn fs_light(i: Full) -> @location(0) vec4f {
    let px = vec2i(i.pos.xy);
    let d = textureLoad(t_depth, px, 0);
    if (d <= 0.0) { return vec4f(sky(normalize(ray(i.uv))), 1.0); }
    let z = lin(d);
    var s = load(px, i.uv, z);
    let e = textureLoad(t_emit, px, 0).rgb;
    if (s.kind == 3u) { return vec4f(e, 1.0); }
    let ao = ao_at(i.pos.xy, z);
    var c = e + direct(s, ign(i.pos.xy, 1.0), i32(G.q0.x));
    if (s.kind == 2u) {
        // the glint of a lamp on the ripples
        s.rough = 0.09;
        s.albedo = vec3f(0.0);
        c = direct(s, ign(i.pos.xy, 1.0), i32(G.q0.x));
        s.albedo = textureLoad(t_albedo, px, 0).rgb;
        c += s.albedo * (sh_diffuse(probe(s.p, s.n), s.n) + G.ambient.rgb);
    } else {
        // several bounces between bright surfaces refill the corners
        let a3 = max(vec3f(ao), ((ao * (2.04 * s.albedo - 0.33) + (0.65 - 4.80 * s.albedo)) * ao + (2.76 * s.albedo + 0.69)) * ao);
        let ind = (sh_diffuse(probe(s.p, s.n), s.n) + bounce(s.p, s.n)) * a3 + G.ambient.rgb;
        c += s.albedo * (1.0 - s.metal) * (1.0 - env_fresnel(s)) * ind;
    }
    return vec4f(min(c, vec3f(60.0)), 1.0);
}

struct March { c: vec3f, k: f32 }
// Screen-space ray march with a jittered start and a short bisection.
fn march(p: vec3f, r: vec3f, jit: f32) -> March {
    let miss = March(vec3f(0.0), 0.0);
    var len = G.q1.z;
    let toward = dot(r, V.rz.xyz);
    let z0 = dot(p - V.eye.xyz, V.rz.xyz);
    if (toward < 0.0) { len = min(len, (z0 - V.eye.w * 1.5) / -toward); }
    let a = project(p);
    let b = project(p + r * len);
    let k0 = 1.0 / a.z;
    let k1 = 1.0 / b.z;
    let n = i32(G.q0.y);
    var last = 0.0;
    let px = length((b.xy - a.xy) * V.size.xy);
    if (px < 1.0) { return miss; }
    for (var i = 0; i < n; i++) {
        let u = (f32(i) + jit) / f32(n);
        let t = max(u * u, min(f32(i + 1) * 1.5 / px, 1.0));
        let uv = mix(a.xy, b.xy, t);
        if (any(uv < vec2f(0.0)) || any(uv >= vec2f(1.0))) { return miss; }
        let z = 1.0 / mix(k0, k1, t);
        let s = lin(textureLoad(t_depth, vec2i(uv * V.size.xy), 0));
        let zl = 1.0 / mix(k0, k1, last);
        let thick = 0.08 + 0.02 * z + abs(z - zl);
        if (z > s + 0.004 * z && z - s < thick) {
            var lo = last;
            var hi = t;
            for (var j = 0; j < 5; j++) {
                let m = (lo + hi) * 0.5;
                let q = mix(a.xy, b.xy, m);
                if (1.0 / mix(k0, k1, m) > lin(textureLoad(t_depth, vec2i(q * V.size.xy), 0))) { hi = m; } else { lo = m; }
            }
            let q = mix(a.xy, b.xy, hi);
            let hz = 1.0 / mix(k0, k1, hi);
            if (abs(hz - lin(textureLoad(t_depth, vec2i(q * V.size.xy), 0))) > 0.10 + 0.03 * hz) { last = t; continue; }
            let hn = oct_dec(textureLoad(t_norm, vec2i(q * V.size.xy), 0).xy);
            let e = min(min(q.x, 1.0 - q.x), min(q.y, 1.0 - q.y));
            let fade = smoothstep(0.0, 0.06, e) * smoothstep(0.1, -0.05, dot(hn, r));
            return March(textureSampleLevel(t_lit, clampy, q, 0.0).rgb, fade);
        }
        last = t;
    }
    return miss;
}
@fragment fn fs_reflect(i: Full) -> @location(0) vec4f {
    let px = vec2i(i.pos.xy);
    let d = textureLoad(t_depth, px, 0);
    if (d <= 0.0) { return vec4f(0.0); }
    var s = load(px, i.uv, lin(d));
    if (s.kind == 3u) { s.rough = 0.12; s.albedo = vec3f(0.02); }
    let water = s.kind == 2u;
    if (water) { s.rough = 0.03; }
    var gain = spec_gain(s);
    if (water) { gain = vec3f(0.02 + 0.98 * pow(1.0 - max(dot(s.n, s.v), 0.0), 5.0)); }
    let j = ign(i.pos.xy, 2.0);
    // pick a facet; trimmed tail keeps the noise down
    let a = s.rough * s.rough;
    let u = vec2f(ign(i.pos.xy, 7.0) * 0.75, ign(i.pos.xy, 11.0));
    let ct = sqrt((1.0 - u.x) / (1.0 + (a * a - 1.0) * u.x));
    let st = sqrt(max(1.0 - ct * ct, 0.0));
    var h = basis(s.n) * vec3f(st * cos(u.y * 6.2832), st * sin(u.y * 6.2832), ct);
    var r = reflect(-s.v, normalize(h));
    if (dot(r, s.n) < 0.02) { r = reflect(-s.v, s.n); }
    var c = far_reflection(s.p, s.n, reflect(-s.v, s.n), s.rough) * ao_at(i.pos.xy, lin(d));
    let on_plane = G.mirror.y > 0.5 && abs(s.p.y - G.mirror.x) < 0.04 && s.n.y > 0.8 && (water || G.mirror.w > 0.5);
    if (on_plane && s.rough < 0.75) {
        // the mirrored view, first for the distance of what is seen, then along the bent ray
        let c0 = textureSampleLevel(t_mirror, clampy, i.uv, 0.0);
        let dist = max(c0.a - distance(s.p, V.eye.xyz), 0.02);
        let rr = reflect(-s.v, s.n);
        let q = s.p + rr * min(dist, 12.0);
        let m = project(vec3f(q.x, 2.0 * G.mirror.x - q.y, q.z));
        let cone = a * 1.6 * dist / (dist + distance(s.p, V.eye.xyz)) / V.rz.w * 0.5;
        let lod = clamp(log2(max(cone, 1.0)), 0.0, G.mirror.z);
        let e = min(min(m.x, 1.0 - m.x), min(m.y, 1.0 - m.y));
        c = mix(c, textureSampleLevel(t_mirror, clampy, m.xy, lod).rgb, smoothstep(-0.02, 0.01, e));
    } else if (s.rough < 0.55 && G.q0.y > 0.0 && lum(gain) > 0.004) {
        let m = march(s.p + s.n * 0.01, r, j);
        c = mix(c, m.c, m.k * smoothstep(0.55, 0.4, s.rough));
    }
    return vec4f(min(gain * c, vec3f(40.0)), 1.0);
}
