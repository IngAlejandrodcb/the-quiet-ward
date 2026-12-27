// Temporal filter, bloom, exposure and the final grade.
@group(3) @binding(0) var a: texture_2d<f32>;
@group(3) @binding(1) var b: texture_2d<f32>;
@group(3) @binding(2) var c_vel: texture_2d<f32>;
@group(3) @binding(3) var s: sampler;
@group(3) @binding(4) var t_ev: texture_2d<f32>;

fn ycc(c: vec3f) -> vec3f { return vec3f(dot(c, vec3f(0.25, 0.5, 0.25)), dot(c, vec3f(0.5, 0.0, -0.5)), dot(c, vec3f(-0.25, 0.5, -0.25))); }
fn rgb(c: vec3f) -> vec3f { return vec3f(c.x + c.y - c.z, c.x + c.z, c.x - c.y - c.z); }
fn squash(c: vec3f) -> vec3f { return c / (1.0 + lum(c)); }
fn unsquash(c: vec3f) -> vec3f { return c / max(1.0 - lum(c), 1e-3); }

// a = current, b = history, c_vel = motion
@fragment fn fs_taa(i: Full) -> @location(0) vec4f {
    let px = vec2i(i.pos.xy);
    let hi = vec2i(V.size.xy) - 1;
    var m1 = vec3f(0.0);
    var m2 = vec3f(0.0);
    var vel = vec2f(0.0);
    var best = -1.0;
    var cur = vec3f(0.0);
    var wsum = 0.0;
    let jit = vec2f(V.rx.w, -V.ry.w) * 0.5 * V.size.xy;
    for (var y = -1; y <= 1; y++) {
        for (var x = -1; x <= 1; x++) {
            let q = clamp(px + vec2i(x, y), vec2i(0), hi);
            let c = ycc(squash(textureLoad(a, q, 0).rgb));
            m1 += c;
            m2 += c * c;
            let o = vec2f(f32(x), f32(y)) - jit;
            let w = exp(-2.3 * dot(o, o));
            cur += c * w;
            wsum += w;
            let v = textureLoad(c_vel, q, 0).xy;
            let l = dot(v, v);
            if (l > best) { best = l; vel = v; }
        }
    }
    cur /= wsum;
    m1 /= 9.0;
    let dev = sqrt(max(m2 / 9.0 - m1 * m1, vec3f(0.0))) * 1.25 + 0.0005;
    let uv = i.uv - vel;
    if (G.probe_inv.w < 0.0 || any(uv < vec2f(0.0)) || any(uv > vec2f(1.0))) { return vec4f(unsquash(rgb(cur)), 1.0); }
    // Catmull-Rom history in five taps
    let sp = uv * V.size.xy;
    let t1 = floor(sp - 0.5) + 0.5;
    let f = sp - t1;
    let w0 = f * (-0.5 + f * (1.0 - 0.5 * f));
    let w1 = 1.0 + f * f * (-2.5 + 1.5 * f);
    let w2 = f * (0.5 + f * (2.0 - 1.5 * f));
    let w3 = f * f * (-0.5 + 0.5 * f);
    let w12 = w1 + w2;
    let p0 = (t1 - 1.0) * V.size.zw;
    let p3 = (t1 + 2.0) * V.size.zw;
    let p12 = (t1 + w2 / w12) * V.size.zw;
    var h = textureSampleLevel(b, s, vec2f(p12.x, p0.y), 0.0) * (w12.x * w0.y);
    h += textureSampleLevel(b, s, vec2f(p0.x, p12.y), 0.0) * (w0.x * w12.y);
    h += textureSampleLevel(b, s, vec2f(p12.x, p12.y), 0.0) * (w12.x * w12.y);
    h += textureSampleLevel(b, s, vec2f(p3.x, p12.y), 0.0) * (w3.x * w12.y);
    h += textureSampleLevel(b, s, vec2f(p12.x, p3.y), 0.0) * (w12.x * w3.y);
    let ws = w12.x * w0.y + w0.x * w12.y + w12.x * w12.y + w3.x * w12.y + w12.x * w3.y;
    var old = ycc(squash(max(h.rgb / ws, vec3f(0.0))));
    // pull history towards the neighbourhood's box
    let d = old - m1;
    let k = max(abs(d.x) / dev.x, max(abs(d.y) / dev.y, abs(d.z) / dev.z));
    if (k > 1.0) { old = m1 + d / k; }
    let speed = length(vel * V.size.xy);
    let w = mix(0.06, 0.16, sat(speed / 12.0));
    return vec4f(max(unsquash(rgb(mix(old, cur, w))), vec3f(0.0)), 1.0);
}

// a = source; quarter by quarter
@fragment fn fs_down(i: Full) -> @location(0) vec4f {
    let t = 1.0 / vec2f(textureDimensions(a));
    var c = vec3f(0.0);
    var w = 0.0;
    for (var y = -1; y <= 1; y++) {
        for (var x = -1; x <= 1; x++) {
            let q = textureSampleLevel(a, s, i.uv + vec2f(f32(x), f32(y)) * t * 1.33, 0.0).rgb;
            let k = (2.0 - abs(f32(x))) * (2.0 - abs(f32(y))) / (1.0 + lum(q) * 0.25);
            c += q * k;
            w += k;
        }
    }
    return vec4f(c / w, 1.0);
}
// a = the smaller level, added onto the target
@fragment fn fs_up(i: Full) -> @location(0) vec4f {
    let t = 1.0 / vec2f(textureDimensions(a));
    var c = vec3f(0.0);
    for (var y = -1; y <= 1; y++) {
        for (var x = -1; x <= 1; x++) { c += textureSampleLevel(a, s, i.uv + vec2f(f32(x), f32(y)) * t, 0.0).rgb * (2.0 - abs(f32(x))) * (2.0 - abs(f32(y))); }
    }
    return vec4f(c / 16.0, 1.0);
}
// blur of the planar reflection's next level; alpha is distance
@fragment fn fs_shrink(i: Full) -> @location(0) vec4f {
    let t = 1.0 / vec2f(textureDimensions(a));
    var c = vec4f(0.0);
    for (var k = 0; k < 9; k++) { c += textureSampleLevel(a, s, i.uv + vogel(f32(k), 9.0, 0.1) * t * 2.2, 0.0); }
    return c / 9.0;
}
// log luminance, coarse
@fragment fn fs_meter(i: Full) -> @location(0) vec4f {
    var l = 0.0;
    for (var y = 0; y < 3; y++) {
        for (var x = 0; x < 3; x++) { l += log(min(lum(textureSampleLevel(a, s, i.uv + (vec2f(f32(x), f32(y)) - 1.0) / 96.0, 0.0).rgb), 2.0) + 1e-3); }
    }
    return vec4f(l / 9.0, 0.0, 0.0, 1.0);
}
// a = meter image, b = last exposure
@fragment fn fs_adapt(i: Full) -> @location(0) vec4f {
    var l = 0.0;
    var n = 0.0;
    for (var y = 0; y < 32; y++) {
        for (var x = 0; x < 32; x++) {
            let q = vec2f(f32(x), f32(y)) / 31.0 - 0.5;
            let k = exp(-dot(q, q) * 5.0);
            l += textureLoad(a, vec2i(x, y), 0).r * k;
            n += k;
        }
    }
    let want = clamp(G.q3.x / exp(l / n), G.q2.z, G.q2.w);
    let old = textureLoad(b, vec2i(0), 0).r;
    let dt = G.probe_inv.w;
    if (dt < 0.0 || old <= 0.0) { return vec4f(want); }
    // eyes close quickly and open slowly
    return vec4f(old * pow(want / old, 1.0 - exp(-dt * select(0.91, 4.5, want < old))));
}
// a = monitor camera; what the tube makes of it
@fragment fn fs_crt(i: Full) -> @location(0) vec4f {
    let t = G.zenith.w;
    let h = textureDimensions(a).y;
    let line = floor(i.uv.y * 240.0);
    let n1 = fract(sin(dot(vec2f(line, floor(t * 24.0)), vec2f(12.9898, 78.233))) * 43758.5453);
    let roll = smoothstep(0.02, 0.0, abs(fract(i.uv.y - t * 0.13) - 0.5) - 0.03);
    let x = i.uv.x + (n1 - 0.5) * 0.004 + roll * 0.012 * sin(line * 0.9);
    let c = vec2f(x, i.uv.y);
    var g = vec3f(0.0);
    for (var k = -2; k <= 2; k++) { g += textureSampleLevel(a, s, c + vec2f(f32(k) * 0.0035, 0.0), 0.0).rgb * (0.4 - 0.12 * abs(f32(k))); }
    var v = lum(g) / 1.28 * G.q2.x;
    v = v / (1.0 + v * 0.45);
    let grain = fract(sin(dot(vec2f(floor(i.uv.x * 320.0), line + floor(t * 24.0) * 7.0), vec2f(12.9898, 78.233))) * 43758.5453);
    v = mix(v + (grain - 0.5) * 0.06 + 0.02, grain * grain * 0.9, G.q2.y);
    let q = i.uv - 0.5;
    v *= (0.72 + 0.28 * sin(i.uv.y * f32(h) * 3.14159 * 2.0 * 0.5)) * (1.0 - dot(q, q) * 1.5);
    return vec4f(max(v, 0.0) * vec3f(0.62, 0.86, 1.0), 1.0);
}

fn aces(c: vec3f) -> vec3f {
    let q = vec3f(dot(c, vec3f(0.59719, 0.35458, 0.04823)), dot(c, vec3f(0.076, 0.90834, 0.01566)), dot(c, vec3f(0.0284, 0.13383, 0.83777)));
    let r = (q * (q + 0.0245786) - 0.000090537) / (q * (0.983729 * q + 0.432951) + 0.238081);
    return clamp(vec3f(dot(r, vec3f(1.60475, -0.53108, -0.07367)), dot(r, vec3f(-0.10208, 1.10813, -0.00605)), dot(r, vec3f(-0.00327, -0.07276, 1.07602))), vec3f(0.0), vec3f(1.0));
}
fn srgb(c: vec3f) -> vec3f { return select(1.055 * pow(max(c, vec3f(0.0)), vec3f(1.0 / 2.4)) - 0.055, c * 12.92, c <= vec3f(0.0031308)); }
fn rnd(p: vec2f) -> f32 {
    let q = fract(p * vec2f(0.1031, 0.1030));
    let r = q + dot(q, q.yx + 33.33);
    return fract((r.x + r.y) * r.x);
}
// Film response and colour grade, from tracer/src/post.rs: linear exposed light in, display code out.
fn develop(c0: vec3f) -> vec3f {
    let c = mix(max(c0, vec3f(0.0)), vec3f(lum(c0)), 0.1);
    let x = pow(c + 0.25 * c * c, vec3f(0.91));
    var d = x / (x + 0.345);
    let y = dot(d, vec3f(0.2627, 0.678, 0.0593));
    d = mix(vec3f(y), d, 0.90);
    // cool shadows, warm highlights
    d *= mix(vec3f(0.90, 1.01, 1.02), vec3f(1.045, 1.0, 0.925), smoothstep(0.03, 0.62, y));
    let base = vec3f(0.0085, 0.0125, 0.0135);
    return base + d * (1.0 - base);
}
// a = picture, b = bloom
@fragment fn fs_final(i: Full) -> @location(0) vec4f {
    var uv = i.uv;
    let t = G.zenith.w;
    let gl = G.look.w;
    let tick = floor(t * 24.0);
    if (gl > 0.0) {
        // tape trouble: torn lines and a rolling bar
        let row = floor(uv.y * 270.0);
        let n = rnd(vec2f(row * 0.37, tick));
        let band = step(1.0 - gl * 0.5, rnd(vec2f(floor(uv.y * 14.0), tick * 1.7)));
        uv.x += ((n - 0.5) * 0.02 + band * (rnd(vec2f(tick, floor(uv.y * 14.0))) - 0.5) * 0.12) * gl;
    }
    let q = uv - 0.5;
    let r2 = dot(q, q);
    let ca = q * r2 * G.post.y * 0.012 + vec2f(gl * 0.004, 0.0);
    let v = textureSampleLevel(c_vel, s, uv, 0.0).xy * G.out.w;
    let px = length(v * V.size.xy);
    var c = vec3f(0.0);
    if (px > 1.2) {
        let n = 9;
        let lim = v * min(1.0, 40.0 / px);
        let j = rnd(i.pos.xy + tick) - 0.5;
        for (var k = 0; k < n; k++) {
            let o = lim * ((f32(k) + 0.5 + j) / f32(n) - 0.5);
            c += textureSampleLevel(a, s, uv + o, 0.0).rgb;
        }
        c /= f32(n);
    } else {
        c = vec3f(textureSampleLevel(a, s, uv + ca, 0.0).r, textureSampleLevel(a, s, uv, 0.0).g, textureSampleLevel(a, s, uv - ca, 0.0).b);
        // undo some of the softness of the temporal filter
        let e = V.size.zw;
        let m = textureSampleLevel(a, s, uv + vec2f(e.x, 0.0), 0.0).rgb + textureSampleLevel(a, s, uv - vec2f(e.x, 0.0), 0.0).rgb + textureSampleLevel(a, s, uv + vec2f(0.0, e.y), 0.0).rgb + textureSampleLevel(a, s, uv - vec2f(0.0, e.y), 0.0).rgb;
        let l0 = lum(c);
        let k = clamp((l0 - lum(m) * 0.25) * 0.55, -0.25 * l0, 0.25 * l0 + 0.002);
        c = max(c + c / max(l0, 1e-4) * k, vec3f(0.0));
    }
    let halo = textureSampleLevel(b, s, uv, 0.0).rgb / 6.0;
    let white = sat(G.look.z);
    c = mix(c, halo, G.post.w) + max(halo - 0.6, vec3f(0.0)) * vec3f(1.0, 0.30, 0.10) * 0.03 * G.post.w;
    c *= textureLoad(t_ev, vec2i(0), 0).r * G.look.x * G.out.z * G.look.y * (1.0 + 12.0 * white * white);
    // lens falloff
    let lens = vec2f(G.out.x / G.out.y, 1.0) * q * 2.0 * tan(G.q3.z);
    let f = 1.0 / (1.0 + dot(lens, lens));
    c *= mix(1.0, f * f, G.post.z);
    var o: vec3f;
    if (G.q3.y > 0.0) {
        o = srgb(aces(c));
    } else {
        o = mix(develop(c), vec3f(1.0), white * white) * smoothstep(0.0, 0.35, G.look.y);
        o = mix(o, vec3f(dot(o, vec3f(0.2627, 0.678, 0.0593))), 0.5 * gl);
    }
    // grain, strongest in the lower mid-tones, plus half a step of dither
    let g = rnd(i.pos.xy + fract(t * 7.31) * 613.0) + rnd(i.pos.yx + fract(t * 3.17) * 917.0) - 1.0;
    let y = sat(lum(o));
    o += g * (G.post.x * (0.0032 + 0.0145 * sqrt(y) * (1.0 - y * 0.85)) * 2.4 + 0.5 / 255.0);
    return vec4f(clamp(o, vec3f(0.0), vec3f(1.0)), 1.0);
}
