// Surface light plus reflections, seen through the haze.
@group(3) @binding(0) var t_depth: texture_depth_2d;
@group(3) @binding(1) var t_lit: texture_2d<f32>;
@group(3) @binding(2) var t_refl: texture_2d<f32>;
@group(3) @binding(3) var t_fog: texture_2d<f32>;

@fragment fn fs_compose(i: Full) -> @location(0) vec4f {
    let px = vec2i(i.pos.xy);
    let d = textureLoad(t_depth, px, 0);
    let dist = min(lin(d) * length(ray(i.uv)), 40.0);
    var c = textureLoad(t_lit, px, 0).rgb + textureLoad(t_refl, px, 0).rgb;
    let hi = vec2i(textureDimensions(t_fog)) - 1;
    let q = i.pos.xy * 0.5 - 0.5;
    let b = vec2i(floor(q));
    let f = q - floor(q);
    var s = vec3f(0.0);
    var w = 0.0;
    for (var k = 0; k < 4; k++) {
        let o = vec2i(k & 1, k >> 1u);
        let t = textureLoad(t_fog, clamp(b + o, vec2i(0), hi), 0);
        let g = mix(1.0 - f, f, vec2f(o));
        let e = g.x * g.y * exp(-abs(min(t.a, 40.0) - dist) / (0.1 * dist + 0.05)) + 1e-4;
        s += t.rgb * e;
        w += e;
    }
    c = c * exp(-G.horizon.w * dist) + s / w;
    return vec4f(max(c, vec3f(0.0)), 1.0);
}
