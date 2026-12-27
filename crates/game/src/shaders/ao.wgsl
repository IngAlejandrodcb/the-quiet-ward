// Ground-truth style ambient occlusion at half resolution, then a small depth-aware blur.
@group(3) @binding(0) var t_depth: texture_depth_2d;
@group(3) @binding(1) var t_norm: texture_2d<f32>;
@group(3) @binding(2) var t_ao: texture_2d<f32>;

fn place(px: vec2i) -> vec3f {
    let q = clamp(px, vec2i(0), vec2i(V.size.xy) - 1);
    return ray((vec2f(q) + 0.5) * V.size.zw) * lin(textureLoad(t_depth, q, 0));
}
@fragment fn fs_ao(i: Full) -> @location(0) vec4f {
    let px = vec2i(i.pos.xy) * 2;
    let d = textureLoad(t_depth, px, 0);
    if (d <= 0.0) { return vec4f(1.0, 1e4, 0.0, 0.0); }
    let z = lin(d);
    let p = place(px);
    let v = -normalize(p);
    let n = oct_dec(textureLoad(t_norm, px, 0).xy);
    let radius = 0.55;
    let rpx = clamp(radius / z / V.rz.w, 6.0, V.size.y * 0.25);
    let slices = i32(G.q0.z);
    let steps = 5;
    let j0 = ign(i.pos.xy, 0.0);
    let j1 = ign(i.pos.xy, 5.0);
    let right = normalize(V.rx.xyz);
    let up = normalize(V.ry.xyz);
    var vis = 0.0;
    for (var s = 0; s < slices; s++) {
        let phi = (f32(s) + j0) * PI / f32(slices);
        let dir = vec2f(cos(phi), sin(phi));
        let w = right * dir.x + up * dir.y;
        let sn = normalize(cross(w, v));
        let t = cross(v, sn);
        let pn = n - sn * dot(n, sn);
        let pl = max(length(pn), 1e-4);
        let gamma = sign(dot(pn, t)) * acos(clamp(dot(pn, v) / pl, -1.0, 1.0));
        var hc = vec2f(-1.0);
        for (var side = 0; side < 2; side++) {
            let sg = select(1.0, -1.0, side == 1);
            var h = -1.0;
            for (var k = 0; k < steps; k++) {
                let u = (f32(k) + j1) / f32(steps);
                let o = dir * sg * (1.0 + rpx * u * u);
                let q = place(px + vec2i(round(vec2f(o.x, -o.y)))) - p;
                let l2 = dot(q, q);
                let c = dot(q, v) / sqrt(l2 + 1e-9);
                let fall = sat(1.6 - l2 / (radius * radius) * 1.6);
                h = max(h, mix(-1.0, c, fall));
            }
            if (side == 0) { hc.x = h; } else { hc.y = h; }
        }
        var h1 = acos(clamp(hc.x, -1.0, 1.0));
        var h0 = -acos(clamp(hc.y, -1.0, 1.0));
        // t points along +w away from v, so the positive side is hc.x
        h1 = gamma + min(h1 - gamma, PI * 0.5);
        h0 = gamma + max(h0 - gamma, -PI * 0.5);
        let sg = sin(gamma);
        let cg = cos(gamma);
        vis += pl * 0.25 * ((-cos(2.0 * h0 - gamma) + cg + 2.0 * h0 * sg) + (-cos(2.0 * h1 - gamma) + cg + 2.0 * h1 * sg));
    }
    return vec4f(sat(vis / f32(slices)), z, 0.0, 0.0);
}
@fragment fn fs_ao_blur(i: Full) -> @location(0) vec4f {
    let px = vec2i(i.pos.xy);
    let hi = vec2i(textureDimensions(t_ao)) - 1;
    let c = textureLoad(t_ao, px, 0);
    var s = 0.0;
    var w = 0.0;
    for (var y = -2; y <= 1; y++) {
        for (var x = -2; x <= 1; x++) {
            let q = textureLoad(t_ao, clamp(px + vec2i(x, y), vec2i(0), hi), 0);
            let k = exp(-abs(q.y - c.y) / (0.03 * c.y + 0.01));
            s += q.x * k;
            w += k;
        }
    }
    return vec4f(select(c.x, s / w, w > 0.0), c.y, 0.0, 0.0);
}
