// Single scattering along the view ray at half resolution: the torch beam and the lamps' haze.
@group(3) @binding(0) var t_depth: texture_depth_2d;
@group(3) @binding(1) var t_fog: texture_2d<f32>;
@group(3) @binding(2) var noise: texture_3d<f32>;
@group(3) @binding(3) var rep: sampler;

fn dens(p: vec3f) -> f32 {
    let t = G.zenith.w;
    let w = p * 0.06 + vec3f(t * 0.004, -t * 0.002, t * 0.003);
    return 0.35 + 2.6 * textureSampleLevel(noise, rep, w, 0.0).r * textureSampleLevel(noise, rep, w * 3.1 + 0.4, 0.0).r;
}
fn phase(c: f32) -> f32 {
    let g = 0.35;
    return 0.5 / (4.0 * PI) + 0.5 * (1.0 - g * g) / (4.0 * PI * pow(1.0 + g * g - 2.0 * g * c, 1.5));
}
@fragment fn fs_fog(i: Full) -> @location(0) vec4f {
    let px = vec2i(i.pos.xy) * 2;
    let d = textureLoad(t_depth, px, 0);
    let rr = ray((vec2f(px) + 1.0) * V.size.zw);
    let rl = length(rr);
    let rd = rr / rl;
    let ro = V.eye.xyz;
    let depth = min(lin(d) * rl, 1e4);
    let tmax = min(depth, 40.0);
    let sig = G.horizon.w;
    if (sig <= 0.0) { return vec4f(0.0, 0.0, 0.0, depth); }
    let n = i32(G.q0.w);
    let j = ign(i.pos.xy, 4.0);
    var l = vec3f(0.0);
    let tp = G.torch_p.xyz;
    let delta = dot(tp - ro, rd);
    let dd = sqrt(max(dot(ro - tp, ro - tp) - delta * delta, 0.01));
    let ta = atan2(-delta, dd);
    let tb = atan2(tmax - delta, dd);
    let nl = i32(V.opts.y);
    for (var k = 0; k < n; k++) {
        let u = (f32(k) + j) / f32(n);
        if (G.torch_p.w > 0.0) {
            let t = delta + dd * tan(ta + (tb - ta) * u);
            if (t > 0.0 && t < tmax) {
                let p = ro + rd * t;
                let q = tp - p;
                let r2 = dot(q, q);
                let ld = q / sqrt(r2);
                let c = cookie(-dot(ld, G.torch_d.xyz));
                if (c > 1e-3) {
                    let pdf = dd / ((tb - ta) * (dd * dd + (t - delta) * (t - delta)));
                    let w = G.torch_p.w * c / (r2 + 0.25) * phase(dot(ld, rd)) * dens(p) * sig * exp(-sig * t) * smoothstep(0.3, 1.6, t) / (pdf * f32(n));
                    l += TORCH * w * torch_shadow_hard(p);
                }
            }
        }
        if (nl > 0) {
            let t = tmax * u;
            let p = ro + rd * t;
            let li = lights[u32(V.opts.x) + u32((f32(k) + ign(i.pos.xy, 9.0) * f32(nl))) % u32(nl)];
            var q = li.p.xyz - p;
            var e = li.c.rgb;
            if (li.p.w == 3.0) { q = -li.d.xyz; }
            let ld = normalize(q);
            let r2 = dot(q, q);
            if (li.p.w == 0.0) { e /= max(r2, li.d.w * li.d.w * 2.0 + 1e-3); }
            if (li.p.w == 1.0) { e *= max(-dot(ld, li.d.xyz), 0.0) * li.v.w / max(r2, li.v.w * 0.05); }
            if (li.p.w == 2.0) { e *= smoothstep(li.u.y, li.u.x, -dot(ld, li.d.xyz)) / max(r2, 1e-2); }
            var c = e * (phase(dot(ld, rd)) * dens(p) * sig * exp(-sig * t) * tmax * f32(nl) / f32(n));
            c *= 0.4 / max(lum(c), 0.4);
            if (lum(c) > 1e-6) { l += c * light_shadow(li, p, vec3f(0.0), j, 1); }
        }
    }
    let tr = exp(-sig * tmax);
    return vec4f(l * G.tint.rgb + G.tint.rgb * G.ambient.rgb * (1.0 - tr), depth);
}
fn blur(i: Full, dir: vec2i) -> vec4f {
    let px = vec2i(i.pos.xy);
    let hi = vec2i(textureDimensions(t_fog)) - 1;
    let c = textureLoad(t_fog, px, 0);
    let d0 = min(c.a, 40.0);
    var s = vec3f(0.0);
    var w = 0.0;
    let r = i32(G.q1.w);
    for (var k = -r; k <= r; k++) {
        let q = textureLoad(t_fog, clamp(px + dir * k, vec2i(0), hi), 0);
        let g = exp(-f32(k * k) / (f32(r * r) * 0.5)) * exp(-abs(min(q.a, 40.0) - d0) / (0.12 * d0 + 0.1));
        s += q.rgb * g;
        w += g;
    }
    return vec4f(s / w, c.a);
}
@fragment fn fs_fog_x(i: Full) -> @location(0) vec4f { return blur(i, vec2i(1, 0)); }
@fragment fn fs_fog_y(i: Full) -> @location(0) vec4f { return blur(i, vec2i(0, 1)); }
