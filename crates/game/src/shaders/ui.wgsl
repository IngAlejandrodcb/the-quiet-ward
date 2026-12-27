// Text and flat shapes over the finished picture, already in display colour.
@group(0) @binding(0) var atlas: texture_2d<f32>;
@group(0) @binding(1) var s: sampler;
struct U { @builtin(position) pos: vec4f, @location(0) uv: vec2f, @location(1) c: vec4f }
@vertex fn vs_ui(@location(0) p: vec2f, @location(1) uv: vec2f, @location(2) c: vec4f) -> U { return U(vec4f(p, 0.0, 1.0), uv, c); }
@fragment fn fs_ui(i: U) -> @location(0) vec4f { return vec4f(i.c.rgb, 1.0) * (i.c.a * textureSampleLevel(atlas, s, i.uv, 0.0).r); }
