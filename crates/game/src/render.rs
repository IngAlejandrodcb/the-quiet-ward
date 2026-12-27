//! The real-time renderer. Passes, in order: torch and lamp shadow maps, CRT monitor view, planar
//! mirror, G-buffer, ambient occlusion, haze, lighting, reflections, composition, glass, dust,
//! temporal filter, bloom, exposure, grade.
use crate::bake::mean_albedo;
use crate::geo::*;
use crate::gpu::*;
use crate::load::Scene;
use crate::ui::{Ui, UiVert};
use bytemuck::{Pod, Zeroable, bytes_of, cast_slice};
use std::collections::HashMap;
use wgpu::*;
use world::{Affine3A, Camera, Env, Frame, Light, LightKind, M, Mat4, Material, T, TexSet, Torch, Vec3, Vec4, noise::Volume, vec2, vec3, vec4, vis};

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Quality {
    pub name: &'static str,
    /// Internal resolution relative to the window.
    pub scale: f32,
    pub torch_map: u32,
    /// Memory for lamp shadow maps, megabytes.
    pub lamp_mb: u32,
    pub taps: u32,
    pub ssr: u32,
    pub ao: u32,
    pub fog: u32,
    /// Size of the planar mirror image; the floor uses it too when `floor` is set.
    pub mirror: f32,
    pub floor: bool,
    /// Allowed geometric error in pixels.
    pub error: f32,
    pub vpls: u32,
    pub tex: u32,
    pub dust: u32,
}
pub const QUALITY: [Quality; 4] = [
    Quality { name: "Low", scale: 0.6, torch_map: 1024, lamp_mb: 24, taps: 4, ssr: 0, ao: 1, fog: 5, mirror: 0.4, floor: false, error: 2.0, vpls: 10, tex: 512, dust: 300 },
    Quality { name: "Medium", scale: 0.75, torch_map: 1536, lamp_mb: 48, taps: 6, ssr: 16, ao: 2, fog: 8, mirror: 0.5, floor: true, error: 1.4, vpls: 16, tex: 1024, dust: 700 },
    Quality { name: "High", scale: 1.0, torch_map: 2048, lamp_mb: 96, taps: 8, ssr: 28, ao: 2, fog: 10, mirror: 0.6, floor: true, error: 1.0, vpls: 24, tex: 1024, dust: 1200 },
    Quality { name: "Ultra", scale: 1.0, torch_map: 3072, lamp_mb: 160, taps: 16, ssr: 48, ao: 3, fog: 18, mirror: 1.0, floor: true, error: 0.7, vpls: 24, tex: 1024, dust: 2000 },
];

/// What the renderer needs to know about one frame.
#[derive(Clone)]
pub struct FrameIn {
    pub frame: Frame,
    /// What the closed-circuit camera sees: its camera, moves and visibilities (lights and torch are shared).
    pub monitor: Option<Box<Frame>>,
    /// Brightness gain of the CRT and 0..1 snow.
    pub crt: (f32, f32),
    /// Light levels seen only in the planar mirror (the water that shows a lit room).
    pub mirror_levels: Vec<(String, f32)>,
    /// Exposure multiplier, fade, burn to white, tape glitch.
    pub look: [f32; 4],
    /// Automatic exposure: least, most, and the average it aims for. Equal limits fix it.
    pub exposure: (f32, f32, f32),
    pub brightness: f32,
    pub grain: f32,
    /// Leave out lens effects, for comparison with the film renderer.
    pub raw: bool,
    /// Seconds since the last frame; also resets history when `cut`.
    pub dt: f32,
    pub cut: bool,
}
impl FrameIn {
    pub fn new(frame: Frame) -> FrameIn {
        FrameIn { frame, monitor: None, crt: (10.0, 0.0), mirror_levels: vec![], look: [1.0, 1.0, 0.0, 0.0], exposure: (0.6, 4.0, 0.11), brightness: 1.0, grain: 1.0, raw: false, dt: 1.0 / 60.0, cut: false }
    }
}

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct ViewU {
    vp: Mat4,
    cur: Mat4,
    prev: Mat4,
    eye: Vec4,
    rx: Vec4,
    ry: Vec4,
    rz: Vec4,
    clip: Vec4,
    size: Vec4,
    opts: Vec4,
}
#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct Globals {
    torch_vp: Mat4,
    torch_p: Vec4,
    torch_d: Vec4,
    horizon: Vec4,
    zenith: Vec4,
    tint: Vec4,
    ambient: Vec4,
    probe_lo: Vec4,
    probe_inv: Vec4,
    probe_n: Vec4,
    mirror: Vec4,
    q0: Vec4,
    q1: Vec4,
    q2: Vec4,
    q3: Vec4,
    look: Vec4,
    out: Vec4,
    post: Vec4,
    ripple: [Vec4; 8],
    vpl: [[Vec4; 3]; 24],
}
#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct LightU([Vec4; 5]);
#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct FaceU {
    vp: Mat4,
    k: Vec4,
}
#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable, PartialEq)]
struct InstU {
    now: [Vec4; 3],
    prev: [Vec4; 3],
    rest: [Vec4; 3],
    glow: [u32; 4],
}
fn rows(a: &Affine3A) -> [Vec4; 3] {
    let (m, t) = (a.matrix3, a.translation);
    std::array::from_fn(|i| vec4(m.x_axis[i], m.y_axis[i], m.z_axis[i], t[i]))
}

const VIEW_STRIDE: u64 = 512;
/// View slots: main, mirror, monitor, torch, then one per lamp shadow face.
const FACE0: usize = 4;
const MAX_FACES: usize = 192;
const MAX_LIGHTS: usize = 32;
const NEAR: f32 = 0.05;
const MONITOR: (u32, u32) = (384, 288);

/// Perspective with reversed infinite depth. `t` = tangents of the half angles, `j` = jitter in ndc.
fn persp(t: glam::Vec2, near: f32, j: glam::Vec2) -> Mat4 {
    Mat4::from_cols(vec4(1.0 / t.x, 0.0, 0.0, 0.0), vec4(0.0, 1.0 / t.y, 0.0, 0.0), vec4(-j.x, -j.y, 0.0, -1.0), vec4(0.0, 0.0, near, 0.0))
}
/// World to camera for something at `p` looking along `d`.
fn facing(p: Vec3, d: Vec3) -> Mat4 {
    let d = d.normalize_or(Vec3::NEG_Z);
    let r = if d.y.abs() > 0.99 { Vec3::X } else { d.cross(Vec3::Y).normalize() };
    let u = r.cross(d);
    Mat4::from_cols(r.extend(0.0), u.extend(0.0), (-d).extend(0.0), p.extend(1.0)).inverse()
}

struct Planes([Vec4; 5]);
impl Planes {
    fn new(m: &Mat4) -> Planes {
        let r = |i| m.row(i);
        let n = |p: Vec4| p / p.truncate().length().max(1e-9);
        Planes([n(r(3) + r(0)), n(r(3) - r(0)), n(r(3) + r(1)), n(r(3) - r(1)), r(3)])
    }
    fn sees(&self, c: Vec3, r: f32) -> bool {
        self.0.iter().all(|p| p.truncate().dot(c) + p.w > -r)
    }
}

struct Draw {
    lod: Lod,
    first: u32,
    n: u32,
}
/// How a light casts its shadow.
#[derive(Clone, Copy)]
struct Caster {
    layer: i32,
    cube: bool,
    /// Needs rendering.
    dirty: bool,
}

/// A location on the GPU.
pub struct GpuScene {
    pub cpu: Scene,
    vbuf: Buffer,
    ibuf: Buffer,
    insts: Vec<InstU>,
    inst_buf: Buffer,
    shown: Buffer,
    glow_buf: Buffer,
    geom: BindGroup,
    light_buf: Buffer,
    face_buf: Buffer,
    /// Probe volumes for the room and for its mirror image.
    sh: [[Texture; 3]; 2],
    sh_levels: [Vec<f32>; 2],
    lit: [BindGroup; 2],
    lamp_faces: Vec<TextureView>,
    faces: Vec<FaceU>,
    casters: Vec<Caster>,
    lamp_size: u32,
    /// Current pose of the moving items, and their pose for the closed-circuit camera.
    pose: Vec<(Affine3A, u8)>,
    tape: Vec<(Affine3A, u8)>,
    bounds: Vec<(Vec3, f32)>,
    sun_at: Vec3,
    vpl: Vec<[Vec4; 3]>,
    has_screen: Option<usize>,
    has_glass: bool,
}

struct Targets {
    w: u32,
    h: u32,
    depth: TextureView,
    albedo: TextureView,
    norm: TextureView,
    emit: TextureView,
    vel: TextureView,
    lit: TextureView,
    refl: TextureView,
    hdr: TextureView,
    hist: [TextureView; 2],
    ao: [TextureView; 2],
    fog: [TextureView; 2],
    mirror: Texture,
    mirror_all: TextureView,
    mirror_mips: Vec<TextureView>,
    mirror_depth: TextureView,
    bloom: Vec<TextureView>,
}

struct Full {
    pipe: RenderPipeline,
    layout: BindGroupLayout,
    spec: &'static str,
}

pub struct Renderer {
    pub gpu: Gpu,
    pub q: Quality,
    pub scale: f32,
    mats: Buffer,
    lib: Vec<Material>,
    means: Vec<Vec3>,
    tex: [Texture; 2],
    tex_n: u32,
    noise: Texture,
    rep: Sampler,
    clamp: Sampler,
    cmp: Sampler,
    views: Buffer,
    globals: Buffer,
    g0: BindGroup,
    l_geom: BindGroupLayout,
    l_light: BindGroupLayout,
    p_depth: RenderPipeline,
    p_gbuf: RenderPipeline,
    p_fwd: RenderPipeline,
    p_glass: RenderPipeline,
    p_dust: RenderPipeline,
    p_rain: RenderPipeline,
    l_dust: BindGroupLayout,
    p_ui: RenderPipeline,
    l_ui: BindGroupLayout,
    ui_buf: Buffer,
    atlas: Texture,
    full: HashMap<&'static str, Full>,
    torch_map: TextureView,
    screen: TextureView,
    monitor: [TextureView; 2],
    ev: [TextureView; 2],
    meter: TextureView,
    t: Option<Targets>,
    frame: u32,
    prev_vp: Mat4,
    prev_mirror: Mat4,
    /// Draw calls and triangles of the last frame.
    pub stats: std::cell::Cell<(u32, u32)>,
}

/// Shader source, from `$WARD_SHADERS` when set (so shaders can be tuned without building).
macro_rules! wgsl {
    ($n:literal) => {
        std::env::var("WARD_SHADERS").ok().and_then(|d| std::fs::read_to_string(format!("{d}/{}.wgsl", $n)).ok()).unwrap_or_else(|| include_str!(concat!("shaders/", $n, ".wgsl")).to_string())
    };
}
const GEOM: &str = "rrrraa3sf";
const LIT: &str = "rr333dDcs";

impl Renderer {
    pub fn new(gpu: Gpu, q: Quality, out: TextureFormat, atlas: (u32, u32, &[u8])) -> Renderer {
        let lib = world::material::library();
        let mats: Vec<Vec4> = lib.iter().flat_map(|m| {
            let o = m.over.unwrap_or(world::material::LAYER);
            [
                m.tint.extend(m.tex as u16 as f32),
                vec4(m.uv, m.rough_mul, m.rough_add, m.metal),
                vec4(m.bump, m.wet, m.grime, m.kind as u32 as f32),
                m.emit.extend(m.over.is_some() as u32 as f32),
                o.tint.extend(o.tex as u16 as f32),
                vec4(o.uv, o.amount, o.scale, o.sharp),
                vec4(o.low, o.lip, (o.tex == T::Rust) as u32 as f32, 0.0),
            ]
        }).collect();
        let layers = T::ALL.len() as u32;
        let tex = [TextureFormat::Rgba8UnormSrgb, TextureFormat::Rgba8Unorm].map(|f| gpu.tex("materials", q.tex, q.tex, layers, q.tex.ilog2() + 1, f, TextureUsages::TEXTURE_BINDING | TextureUsages::COPY_DST));
        // until the real ones arrive
        let grey = vec![128u8; (q.tex * q.tex * 4) as usize];
        for l in 0..layers {
            for m in 0..=q.tex.ilog2() {
                let n = q.tex >> m;
                tex.iter().for_each(|t| gpu.write(t, m, l, [n, n, 1], 4, &grey[..(n * n * 4) as usize]));
            }
        }
        let vol = Volume::new(77);
        let n = vol.n as u32;
        let noise = gpu.volume("noise", [n; 3], TextureFormat::R8Unorm);
        gpu.write(&noise, 0, 0, [n; 3], 1, &vol.data);
        let sampler = |mode, aniso, compare| {
            let f = FilterMode::Linear;
            gpu.dev.create_sampler(&SamplerDescriptor { address_mode_u: mode, address_mode_v: mode, address_mode_w: mode, mag_filter: f, min_filter: f, mipmap_filter: MipmapFilterMode::Linear, anisotropy_clamp: aniso, compare, ..Default::default() })
        };
        let rep = sampler(AddressMode::Repeat, 8, None);
        let clamp = sampler(AddressMode::ClampToEdge, 1, None);
        let cmp = sampler(AddressMode::ClampToEdge, 1, Some(CompareFunction::GreaterEqual));

        let views = gpu.empty("views", VIEW_STRIDE * (FACE0 + MAX_FACES) as u64, BufferUsages::UNIFORM);
        let globals = gpu.empty("globals", size_of::<Globals>() as u64, BufferUsages::UNIFORM);
        let l_view = gpu.layout("VU");
        let g0 = gpu.group(&l_view, "VU", vec![
            BindingResource::Buffer(BufferBinding { buffer: &views, offset: 0, size: BufferSize::new(size_of::<ViewU>() as u64) }),
            globals.as_entire_binding(),
        ]);
        let (l_geom, l_light) = (gpu.layout(GEOM), gpu.layout(LIT));

        let common = wgsl!("common");
        let geom = wgsl!("geom");
        let light = wgsl!("light");
        let scene = gpu.module("scene", &[&common, &geom, &light, &wgsl!("scene")]);
        let vb = [Some(VertexBufferLayout {
            array_stride: size_of::<GVert>() as u64,
            step_mode: VertexStepMode::Vertex,
            attributes: &vertex_attr_array![0 => Float32x3, 1 => Snorm16x2, 2 => Float32x2, 3 => Uint32],
        })];
        let geo = [Some(&l_view), Some(&l_geom), Some(&l_light)];
        let base = Pipe { module: &scene, vs: "vs_geom", fs: None, groups: &geo, targets: &[], depth: Some(true), buffers: &vb, strip: false };
        let p_depth = Pipe { vs: "vs_depth", groups: &geo[..2], ..base }.build(&gpu);
        let gb = [(TextureFormat::Rgba8UnormSrgb, None), (HDR, None), (HDR, None), (TextureFormat::Rg16Float, None)];
        let p_gbuf = Pipe { fs: Some("fs_gbuf"), targets: &gb, ..base }.build(&gpu);
        let p_fwd = Pipe { fs: Some("fs_forward"), targets: &[(HDR, None)], ..base }.build(&gpu);
        let over = |src, dst| {
            let c = BlendComponent { src_factor: src, dst_factor: dst, operation: BlendOperation::Add };
            Some(BlendState { color: c, alpha: BlendComponent { src_factor: BlendFactor::Zero, dst_factor: BlendFactor::One, operation: BlendOperation::Add } })
        };
        let p_glass = Pipe { fs: Some("fs_glass"), targets: &[(HDR, over(BlendFactor::One, BlendFactor::SrcAlpha))], depth: Some(false), ..base }.build(&gpu);
        let l_dust = gpu.layout("d");
        let dust = gpu.module("dust", &[&common, &light, STUB, &wgsl!("dust")]);
        let add = [(HDR, over(BlendFactor::One, BlendFactor::One))];
        let dg = [Some(&l_view), None, Some(&l_light), Some(&l_dust)];
        let speck = |vs| Pipe { module: &dust, vs, fs: Some("fs_speck"), groups: &dg, targets: &add, depth: None, buffers: &[], strip: true }.build(&gpu);
        let (p_dust, p_rain) = (speck("vs_dust"), speck("vs_rain"));

        // full-screen passes
        let shade = gpu.module("shade", &[&common, &light, STUB, &wgsl!("shade")]);
        let ao = gpu.module("ao", &[&common, &wgsl!("ao")]);
        let fog = gpu.module("fog", &[&common, &light, STUB, &wgsl!("fog")]);
        let compose = gpu.module("compose", &[&common, &wgsl!("compose")]);
        let post = gpu.module("post", &[&common, &wgsl!("post")]);
        let r16 = TextureFormat::Rg16Float;
        let mut full = HashMap::new();
        for (fs, m, spec, lit, format, blend) in [
            ("fs_ao", &ao, "du", false, r16, None),
            ("fs_ao_blur", &ao, "--u", false, r16, None),
            ("fs_light", &shade, "duuuu", true, HDR, None),
            ("fs_reflect", &shade, "duu-uff", true, HDR, None),
            ("fs_fog", &fog, "d-3s", true, HDR, None),
            ("fs_fog_x", &fog, "-u", true, HDR, None),
            ("fs_fog_y", &fog, "-u", true, HDR, None),
            ("fs_compose", &compose, "duuu", false, HDR, None),
            ("fs_taa", &post, "ffus", false, HDR, None),
            ("fs_down", &post, "f--s", false, HDR, None),
            ("fs_up", &post, "f--s", false, HDR, over(BlendFactor::One, BlendFactor::One)),
            ("fs_shrink", &post, "f--s", false, HDR, None),
            ("fs_meter", &post, "f--s", false, HDR, None),
            ("fs_adapt", &post, "uu", false, HDR, None),
            ("fs_crt", &post, "f--s", false, HDR, None),
            ("fs_final", &post, "fffsu", false, out, None),
        ] {
            let layout = gpu.layout(spec);
            let groups = [Some(&l_view), None, lit.then_some(&l_light), Some(&layout)];
            let pipe = Pipe { module: m, vs: "vs_full", fs: Some(fs), groups: &groups, targets: &[(format, blend)], depth: None, buffers: &[], strip: false }.build(&gpu);
            full.insert(fs, Full { pipe, layout, spec });
        }

        let ui = gpu.module("ui", &[&wgsl!("ui")]);
        let l_ui = gpu.layout("fs");
        let ub = [Some(VertexBufferLayout { array_stride: size_of::<UiVert>() as u64, step_mode: VertexStepMode::Vertex, attributes: &vertex_attr_array![0 => Float32x2, 1 => Float32x2, 2 => Float32x4] })];
        let p_ui = Pipe { module: &ui, vs: "vs_ui", fs: Some("fs_ui"), groups: &[Some(&l_ui)], targets: &[(out, Some(BlendState::PREMULTIPLIED_ALPHA_BLENDING))], depth: None, buffers: &ub, strip: false }.build(&gpu);
        let (aw, ah, ab) = atlas;
        let atlas = gpu.tex("glyphs", aw, ah, 1, 1, TextureFormat::R8Unorm, TextureUsages::TEXTURE_BINDING | TextureUsages::COPY_DST);
        gpu.write(&atlas, 0, 0, [aw, ah, 1], 1, ab);

        Renderer {
            mats: gpu.buffer("mats", cast_slice(&mats), BufferUsages::STORAGE),
            means: vec![Vec3::splat(0.5); T::ALL.len()],
            tex_n: q.tex,
            tex,
            noise,
            rep,
            clamp,
            cmp,
            views,
            globals,
            g0,
            l_geom,
            l_light,
            p_depth,
            p_gbuf,
            p_fwd,
            p_glass,
            p_dust,
            p_rain,
            l_dust,
            p_ui,
            l_ui,
            ui_buf: gpu.empty("ui", 48 * 60_000, BufferUsages::VERTEX),
            atlas,
            full,
            torch_map: gpu.target("torch shadow", q.torch_map, q.torch_map, DEPTH),
            screen: gpu.target("crt", MONITOR.0, MONITOR.1, HDR),
            monitor: [gpu.target("monitor", MONITOR.0, MONITOR.1, HDR), gpu.target("monitor depth", MONITOR.0, MONITOR.1, DEPTH)],
            ev: [0, 1].map(|_| gpu.target("exposure", 1, 1, HDR)),
            meter: gpu.target("meter", 32, 32, HDR),
            t: None,
            frame: 0,
            prev_vp: Mat4::IDENTITY,
            prev_mirror: Mat4::IDENTITY,
            stats: Default::default(),
            scale: q.scale,
            lib,
            q,
            gpu,
        }
    }

    pub fn upload_tex(&mut self, t: T, s: &TexSet) {
        self.means[t as usize] = {
            let c = s.mips.last().unwrap().a[0];
            vec3(c[0] as f32, c[1] as f32, c[2] as f32).map(|v| world::tex::to_linear(v / 255.0))
        };
        for lvl in 0..=self.tex_n.ilog2() {
            let n = (self.tex_n >> lvl) as usize;
            let m = s.mips.iter().find(|m| m.n == n);
            // smaller originals are repeated up to the array's size
            let grow = |v: &[[u8; 4]], k: usize| -> Vec<[u8; 4]> { (0..n * n).map(|i| v[(i / n * k / n) * k + (i % n) * k / n]).collect() };
            for (i, tex) in self.tex.iter().enumerate() {
                let data = match m {
                    Some(m) => if i == 0 { m.a.clone() } else { m.b.clone() },
                    None => {
                        let m = &s.mips[0];
                        grow(if i == 0 { &m.a } else { &m.b }, m.n)
                    }
                };
                self.gpu.write(tex, lvl, t as u32, [n as u32, n as u32, 1], 4, cast_slice(&data));
            }
        }
    }

    /// Send a loaded location to the GPU.
    pub fn scene(&mut self, cpu: Scene) -> GpuScene {
        let g = &self.gpu;
        let geo = &cpu.geo;
        let insts: Vec<InstU> = geo.items.iter().map(|i| { let r = rows(&i.xf); InstU { now: r, prev: r, rest: r, glow: [i.glow as u32, 0, 0, 0] } }).collect();
        let sto = BufferUsages::STORAGE;
        // moving things have a second slot at the end for the closed-circuit camera
        let twins: Vec<InstU> = insts.iter().chain(&insts[..geo.dynamics]).copied().collect();
        let inst_buf = g.buffer("instances", cast_slice(&twins), sto);
        let shown = g.empty("visible", (geo.items.len() as u64 * 4 * 64).max(4096), sto);
        let glow_buf = g.empty("glows", geo.glows.len() as u64 * 8, sto);
        let v = |t: &Texture| t.create_view(&Default::default());
        let geom = g.group(&self.l_geom, GEOM, vec![
            self.mats.as_entire_binding(),
            inst_buf.as_entire_binding(),
            shown.as_entire_binding(),
            glow_buf.as_entire_binding(),
            BindingResource::TextureView(&v(&self.tex[0])),
            BindingResource::TextureView(&v(&self.tex[1])),
            BindingResource::TextureView(&v(&self.noise)),
            BindingResource::Sampler(&self.rep),
            BindingResource::TextureView(&self.screen),
        ]);
        // lamp shadow maps: six faces for lamps, one for narrow spots and the moon
        let mut layer = 0;
        let casters: Vec<Caster> = cpu.set.lights.iter().map(|l| {
            let cube = match l.kind {
                LightKind::Sun { .. } => false,
                LightKind::Spot { cos_out, .. } => cos_out < 0.6,
                _ => true,
            };
            let n = if cube { 6 } else { 1 };
            let c = if layer + n > MAX_FACES { -1 } else { layer as i32 };
            if c >= 0 {
                layer += n;
            }
            Caster { layer: c, cube, dirty: true }
        }).collect();
        let lamp_size = ((self.q.lamp_mb as f32 * 262144.0 / layer.max(1) as f32).sqrt() as u32 / 64 * 64).clamp(128, 1024);
        let lamps = g.tex("lamp shadows", lamp_size, lamp_size, layer.max(2) as u32, 1, DEPTH, TextureUsages::RENDER_ATTACHMENT | TextureUsages::TEXTURE_BINDING);
        let lamp_faces = (0..layer.max(2)).map(|i| lamps.create_view(&TextureViewDescriptor { dimension: Some(TextureViewDimension::D2), base_array_layer: i as u32, array_layer_count: Some(1), ..Default::default() })).collect();
        let light_buf = g.empty("lights", (MAX_LIGHTS * 2 * size_of::<LightU>()) as u64, sto);
        let face_buf = g.empty("faces", (MAX_FACES * size_of::<FaceU>()) as u64, sto);
        let n = cpu.bake.grid.n.map(|n| n as u32);
        let sh = [0, 1].map(|_| [0, 1, 2].map(|_| g.volume("probes", n, HDR)));
        let lamps_all = lamps.create_view(&TextureViewDescriptor { dimension: Some(TextureViewDimension::D2Array), ..Default::default() });
        let lit = [0, 1].map(|i: usize| g.group(&self.l_light, LIT, vec![
            light_buf.as_entire_binding(),
            face_buf.as_entire_binding(),
            BindingResource::TextureView(&v(&sh[i][0])),
            BindingResource::TextureView(&v(&sh[i][1])),
            BindingResource::TextureView(&v(&sh[i][2])),
            BindingResource::TextureView(&self.torch_map),
            BindingResource::TextureView(&lamps_all),
            BindingResource::Sampler(&self.cmp),
            BindingResource::Sampler(&self.clamp),
        ]));
        let bounds = geo.items.iter().map(|i| Self::bound(&geo.meshes[i.mesh], &i.xf)).collect();
        let has_screen = geo.items.iter().position(|i| {
            let m = &geo.meshes[i.mesh].solid[0];
            geo.index[m.first as usize..(m.first + m.count) as usize].iter().any(|v| geo.verts[*v as usize].m == M::Screen as u32)
        });
        GpuScene {
            vbuf: g.buffer("vertices", cast_slice(&geo.verts), BufferUsages::VERTEX),
            ibuf: g.buffer("indices", cast_slice(&geo.index), BufferUsages::INDEX),
            pose: geo.items[..geo.dynamics].iter().map(|i| (i.xf, i.vis)).collect(),
            tape: vec![],
            has_glass: geo.meshes.iter().any(|m| m.glass.is_some()),
            insts,
            inst_buf,
            shown,
            glow_buf,
            geom,
            light_buf,
            face_buf,
            sh,
            sh_levels: [vec![], vec![]],
            lit,
            lamp_faces,
            faces: vec![FaceU::zeroed(); layer.max(1)],
            casters,
            lamp_size,
            bounds,
            sun_at: Vec3::INFINITY,
            vpl: vec![],
            has_screen,
            cpu,
        }
    }

    fn targets(&mut self, w: u32, h: u32) {
        if self.t.as_ref().is_some_and(|t| t.w == w && t.h == h) {
            return;
        }
        let g = &self.gpu;
        let t = |n: &str, f| g.target(n, w, h, f);
        let (hw, hh) = (w.div_ceil(2), h.div_ceil(2));
        let (mw, mh) = ((w as f32 * self.q.mirror) as u32, (h as f32 * self.q.mirror) as u32);
        let mips = 5;
        let mirror = g.tex("mirror", mw, mh, 1, mips, HDR, TextureUsages::RENDER_ATTACHMENT | TextureUsages::TEXTURE_BINDING);
        let mut bloom = vec![];
        let (mut bw, mut bh) = (hw, hh);
        for _ in 0..6 {
            bloom.push(g.target("bloom", bw, bh, HDR));
            (bw, bh) = ((bw / 2).max(1), (bh / 2).max(1));
        }
        self.t = Some(Targets {
            w,
            h,
            depth: t("depth", DEPTH),
            albedo: t("albedo", TextureFormat::Rgba8UnormSrgb),
            norm: t("normal", HDR),
            emit: t("emission", HDR),
            vel: t("velocity", TextureFormat::Rg16Float),
            lit: t("lit", HDR),
            refl: t("reflections", HDR),
            hdr: t("hdr", HDR),
            hist: [t("history a", HDR), t("history b", HDR)],
            ao: [0, 1].map(|_| g.target("ao", hw, hh, TextureFormat::Rg16Float)),
            fog: [0, 1].map(|_| g.target("fog", hw, hh, HDR)),
            mirror_all: mirror.create_view(&Default::default()),
            mirror_mips: (0..mips).map(|i| mirror.create_view(&TextureViewDescriptor { base_mip_level: i, mip_level_count: Some(1), ..Default::default() })).collect(),
            mirror_depth: g.target("mirror depth", mw, mh, DEPTH),
            mirror,
            bloom,
        });
        self.prev_vp = Mat4::IDENTITY;
    }

    /// Change settings; textures of another size have to be sent again by the caller.
    pub fn set_quality(&mut self, q: Quality) {
        self.scale = q.scale;
        self.q = Quality { tex: self.tex_n, torch_map: self.q.torch_map, lamp_mb: self.q.lamp_mb, ..q };
        self.t = None;
    }

    /// Which items a view sees, grouped for instancing, nearest first. `tape` uses the second set of poses.
    #[allow(clippy::too_many_arguments)]
    fn cull(gs: &GpuScene, vp: &Mat4, eye: Vec3, mask: u8, err: f32, shown: &mut Vec<u32>, glass: bool, tape: bool) -> Vec<Draw> {
        let pl = Planes::new(vp);
        let geo = &gs.cpu.geo;
        let mut v: Vec<(usize, usize, f32, u32)> = vec![];
        for (i, it) in geo.items.iter().enumerate() {
            let moves = i < geo.dynamics;
            let vis = if !moves { it.vis } else if tape { gs.tape[i].1 } else { gs.pose[i].1 };
            let (c, r) = if tape && moves { Self::bound(&geo.meshes[it.mesh], &gs.tape[i].0) } else { gs.bounds[i] };
            let id = if tape && moves { geo.items.len() + i } else { i } as u32;
            if vis & mask == 0 || !pl.sees(c, r) {
                continue;
            }
            let m = &geo.meshes[it.mesh];
            let d = (c.distance(eye) - r).max(0.0);
            if glass {
                if m.glass.is_some() {
                    v.push((it.mesh, usize::MAX, d, id));
                }
                continue;
            }
            if r < d * err * 0.4 {
                continue;
            }
            let lod = m.solid.iter().rposition(|l| l.cell <= d * err).unwrap_or(0);
            v.push((it.mesh, lod, if d == 0.0 { 1e3 } else { d }, id));
        }
        v.sort_unstable_by_key(|a| (a.0, a.1));
        let mut out: Vec<(f32, Draw)> = vec![];
        for g in v.chunk_by(|a, b| a.0 == b.0 && a.1 == b.1) {
            let m = &geo.meshes[g[0].0];
            let lod = if g[0].1 == usize::MAX { m.glass.unwrap() } else { m.solid[g[0].1] };
            if lod.count > 0 {
                out.push((g.iter().map(|a| a.2).fold(f32::MAX, f32::min), Draw { lod, first: shown.len() as u32, n: g.len() as u32 }));
                shown.extend(g.iter().map(|a| a.3));
            }
        }
        out.sort_by(|a, b| a.0.total_cmp(&b.0));
        out.into_iter().map(|d| d.1).collect()
    }

    fn bound(m: &GMesh, x: &Affine3A) -> (Vec3, f32) {
        let k = x.matrix3.x_axis.length().max(x.matrix3.y_axis.length()).max(x.matrix3.z_axis.length());
        (x.transform_point3(m.mid), m.radius * k)
    }
    fn light_u(l: &Light, level: f32, c: &Caster) -> LightU {
        let color = (l.color * level).extend(c.layer as f32);
        let cube = c.cube as u32 as f32;
        LightU(match l.kind {
            LightKind::Point { radius } => [l.pos.extend(0.0), l.dir.extend(radius), color, vec4(0.0, 0.0, 0.0, cube), Vec4::ZERO],
            LightKind::Rect { u, v } => [l.pos.extend(1.0), l.dir.extend(0.0), color, u.extend(cube), v.extend(4.0 * u.cross(v).length())],
            LightKind::Spot { radius, cos_in, cos_out } => [l.pos.extend(2.0), l.dir.extend(radius), color, vec4(cos_in, cos_out, 0.0, cube), Vec4::ZERO],
            LightKind::Sun { spread } => [l.pos.extend(3.0), l.dir.extend(spread), color, vec4(0.0, 0.0, 0.0, 0.0), Vec4::ZERO],
        })
    }
    fn reach(l: &Light, level: f32) -> f32 {
        let c = crate::lum(l.color) * level;
        match l.kind {
            LightKind::Sun { .. } => 1e4,
            LightKind::Rect { u, v } => (c * 4.0 * u.cross(v).length() / 0.004).sqrt().clamp(1.0, 40.0),
            _ => (c / 0.004).sqrt().clamp(1.0, 40.0),
        }
    }

    /// Mix the baked channels for the present light levels.
    fn blend_probes(&self, gs: &mut GpuScene, k: usize, level: &dyn Fn(&str, f32) -> f32) {
        let b = &gs.cpu.bake;
        let mut w = vec![1.0];
        w.extend(gs.cpu.set.lights.iter().map(|l| level(&l.name, l.level)));
        w.resize(b.chan.len(), 0.0);
        for (c, g) in b.glow_channels() {
            w[c] = level(&gs.cpu.geo.glows[g], 1.0);
        }
        let old = &gs.sh_levels[k];
        if old.len() == w.len() && old.iter().zip(&w).all(|(a, b)| (a - b).abs() < 0.004 * (1.0 + b.abs())) {
            return;
        }
        let n = b.grid.len();
        let mut out = [0, 1, 2].map(|_| vec![0u16; n * 4]);
        let mut acc = vec![[Vec3::ZERO; 4]; n];
        for (c, w) in b.chan.iter().zip(&w).filter(|c| *c.1 > 0.0) {
            for (a, s) in acc.iter_mut().zip(c) {
                (0..4).for_each(|i| a[i] += s[i] * *w);
            }
        }
        for (i, a) in acc.iter().enumerate() {
            for (ch, o) in out.iter_mut().enumerate() {
                (0..4).for_each(|j| o[i * 4 + j] = half(a[j][ch]));
            }
        }
        for (t, o) in gs.sh[k].iter().zip(&out) {
            self.gpu.write(t, 0, 0, b.grid.n.map(|n| n as u32), 8, cast_slice(o));
        }
        gs.sh_levels[k] = w;
    }

    /// Where the torch beam lands, as a cloud of small lamps. Smoothed over time.
    fn torch_bounce(&self, gs: &mut GpuScene, t: &Torch, cut: bool) {
        const N: usize = 24;
        // solid angle carried by each ring of samples: core, ring, spill
        let rings: [(usize, f32, f32); 4] = [(4, 0.0, 0.16), (6, 0.16, 0.34), (7, 0.34, 0.58), (7, 0.58, 0.85)];
        let (a, b) = t.dir.any_orthonormal_pair();
        let mut out = Vec::with_capacity(N);
        for (n, lo, hi) in rings {
            for k in 0..n {
                let r = ((lo * lo + hi * hi) * 0.5f32).sqrt();
                let ph = (k as f32 + 0.5 * (n % 2) as f32) / n as f32 * std::f32::consts::TAU;
                let d = (t.dir + a * (r * ph.cos()) + b * (r * ph.sin())).normalize();
                let c = d.dot(t.dir);
                // tangent-plane area to solid angle
                let sr = std::f32::consts::PI * (hi * hi - lo * lo) / n as f32 * c * c * c;
                let v = match gs.cpu.geo.bvh.hit(t.pos, d, 40.0) {
                    Some(h) if t.level > 0.0 => {
                        let r2 = h.t * h.t;
                        let rho = mean_albedo(&self.lib[h.m as usize], &self.means);
                        let mean = (0..5).map(|i| Torch::cookie(1.0 / (1.0 + (lo + (hi - lo) * (i as f32 + 0.5) / 5.0).powi(2)).sqrt())).sum::<f32>() / 5.0;
                        let p = Torch::COLOR * (t.level * mean * sr * r2 / (r2 + 0.25) / std::f32::consts::PI) * rho;
                        [(h.p + h.n * 0.02).extend((r2 * sr / 3.14 / h.n.dot(-d).max(0.2)).sqrt().max(0.05)), h.n.extend(0.0), p.extend(0.0)]
                    }
                    _ => [(t.pos + d * 40.0).extend(1.0), (-d).extend(0.0), Vec4::ZERO],
                };
                out.push(v);
            }
        }
        if gs.vpl.len() == N && !cut {
            for (o, v) in gs.vpl.iter_mut().zip(out) {
                let far = o[0].truncate().distance(v[0].truncate()) > 1.5;
                let k = if far { 1.0 } else { 0.45 };
                (0..3).for_each(|i| o[i] = o[i].lerp(v[i], k));
            }
        } else {
            gs.vpl = out;
        }
    }

    /// Run a full-screen pass.
    fn full(&self, enc: &mut CommandEncoder, name: &str, view: u32, gs: &GpuScene, out: &TextureView, keep: bool, res: Vec<BindingResource>) {
        let f = &self.full[name];
        let g3 = self.gpu.group(&f.layout, f.spec, res);
        let mut p = begin(enc, name, &[(out, if keep { None } else { Some(Color::BLACK) })], None);
        p.set_pipeline(&f.pipe);
        p.set_bind_group(0, &self.g0, &[view * VIEW_STRIDE as u32]);
        p.set_bind_group(2, &gs.lit[0], &[]);
        p.set_bind_group(3, &g3, &[]);
        p.draw(0..3, 0..1);
    }
    fn geometry(&self, p: &mut RenderPass, pipe: usize, view: usize, gs: &GpuScene, lit: Option<usize>, draws: &[Draw]) {
        p.set_pipeline([&self.p_depth, &self.p_gbuf, &self.p_fwd, &self.p_glass][pipe]);
        p.set_bind_group(0, &self.g0, &[view as u32 * VIEW_STRIDE as u32]);
        p.set_bind_group(1, &gs.geom, &[]);
        if let Some(l) = lit {
            p.set_bind_group(2, &gs.lit[l], &[]);
        }
        p.set_vertex_buffer(0, gs.vbuf.slice(..));
        p.set_index_buffer(gs.ibuf.slice(..), IndexFormat::Uint32);
        for d in draws {
            p.draw_indexed(d.lod.first..d.lod.first + d.lod.count, 0, d.first..d.first + d.n);
            let (a, b) = self.stats.get();
            self.stats.set((a + 1, b + d.lod.count / 3 * d.n));
        }
    }

    /// Draw one frame of a location (or black, without one) and the interface on top.
    pub fn draw(&mut self, scene: Option<&mut GpuScene>, inp: &FrameIn, out: &TextureView, size: (u32, u32), ui: &Ui) {
        let mut enc = self.gpu.dev.create_command_encoder(&Default::default());
        match scene {
            Some(gs) => self.draw_scene(&mut enc, gs, inp, out, size),
            None => drop(begin(&mut enc, "black", &[(out, Some(Color::BLACK))], None)),
        }
        let n = ui.verts.len().min(60_000);
        if n > 0 {
            self.gpu.queue.write_buffer(&self.ui_buf, 0, cast_slice(&ui.verts[..n]));
            let g = self.gpu.group(&self.l_ui, "fs", vec![BindingResource::TextureView(&self.atlas.create_view(&Default::default())), BindingResource::Sampler(&self.clamp)]);
            let mut p = begin(&mut enc, "ui", &[(out, None)], None);
            p.set_pipeline(&self.p_ui);
            p.set_bind_group(0, &g, &[]);
            p.set_vertex_buffer(0, self.ui_buf.slice(..));
            p.draw(0..n as u32, 0..1);
        }
        self.gpu.queue.submit([enc.finish()]);
    }

    fn draw_scene(&mut self, enc: &mut CommandEncoder, gs: &mut GpuScene, inp: &FrameIn, out: &TextureView, size: (u32, u32)) {
        self.stats.set((0, 0));
        let f = &inp.frame;
        let env: Env = gs.cpu.set.env;
        let (w, h) = (((size.0 as f32 * self.scale) as u32).max(16), ((size.1 as f32 * self.scale) as u32).max(16));
        let fresh = self.t.as_ref().is_none_or(|t| t.w != w || t.h != h);
        self.targets(w, h);
        let cut = inp.cut || fresh;
        self.frame = self.frame.wrapping_add(1);

        // ---- pose
        let moves: HashMap<&str, Affine3A> = f.moves.iter().map(|m| (m.0.as_str(), m.1)).collect();
        let shows: HashMap<&str, u8> = f.shows.iter().map(|m| (m.0.as_str(), m.1)).collect();
        let mut moved: Vec<(Vec3, f32)> = vec![];
        let nd = gs.cpu.geo.dynamics;
        for i in 0..nd {
            let it = &gs.cpu.geo.items[i];
            let x = *moves.get(it.name.as_str()).unwrap_or(&it.xf);
            let v = *shows.get(it.name.as_str()).unwrap_or(&it.vis);
            let r = rows(&x);
            gs.insts[i].prev = if cut { r } else { gs.insts[i].now };
            gs.insts[i].now = r;
            if (x, v) != gs.pose[i] {
                let b = Self::bound(&gs.cpu.geo.meshes[it.mesh], &x);
                if (v | gs.pose[i].1) & vis::SHADOW != 0 {
                    moved.extend([gs.bounds[i], b]);
                }
                gs.bounds[i] = b;
                gs.pose[i] = (x, v);
            }
        }
        if nd > 0 {
            self.gpu.queue.write_buffer(&gs.inst_buf, 0, cast_slice(&gs.insts[..nd]));
        }

        // ---- lights
        let levels: HashMap<&str, f32> = f.levels.iter().map(|m| (m.0.as_str(), m.1)).collect();
        let mirrored: HashMap<&str, f32> = inp.mirror_levels.iter().map(|m| (m.0.as_str(), m.1)).collect();
        // lights called mirror_* only exist in reflections
        let given = |n: &str, d: f32| *levels.get(n).unwrap_or(&d);
        let level = |n: &str, d: f32| if n.starts_with("mirror_") { 0.0 } else { given(n, d) };
        let mlevel = |n: &str, d: f32| mirrored.get(n).copied().unwrap_or_else(|| given(n, d));
        let lights = gs.cpu.set.lights.clone();
        let eye = f.cam.pos;
        let mut lu = [LightU::zeroed(); MAX_LIGHTS * 2];
        let mut counts = [0usize; 2];
        let mut wanted: Vec<usize> = vec![];
        for k in 0..2 {
            let mut on: Vec<(f32, usize, f32)> = lights.iter().enumerate().filter_map(|(i, l)| {
                let v = if k == 0 { level(&l.name, l.level) } else { mlevel(&l.name, l.level) };
                let d = (l.pos.distance(eye) - Self::reach(l, v)).max(0.0);
                (v > 1e-4).then_some((d, i, v))
            }).collect();
            on.sort_by(|a, b| a.0.total_cmp(&b.0).then(b.2.total_cmp(&a.2)));
            on.truncate(MAX_LIGHTS);
            counts[k] = on.len();
            for (j, (_, i, v)) in on.iter().enumerate() {
                lu[k * MAX_LIGHTS + j] = Self::light_u(&lights[*i], *v, &gs.casters[*i]);
                if !wanted.contains(i) {
                    wanted.push(*i);
                }
            }
        }
        self.gpu.queue.write_buffer(&gs.light_buf, 0, cast_slice(&lu));
        let ng = gs.cpu.geo.glows.len();
        let glow = |lv: &dyn Fn(&str, f32) -> f32| -> Vec<f32> {
            gs.cpu.geo.glows.iter().map(|g| if g.is_empty() { 1.0 } else { lv(g, lights.iter().find(|l| l.name == *g).map_or(1.0, |l| l.level)) }).collect()
        };
        let mut gl = glow(&level);
        gl.extend(glow(&mlevel));
        self.gpu.queue.write_buffer(&gs.glow_buf, 0, cast_slice(&gl));
        self.blend_probes(gs, 0, &level);
        self.blend_probes(gs, 1, &mlevel);
        self.torch_bounce(gs, &f.torch, cut);

        // ---- views
        let t = f.cam.fov * 0.5;
        let tan = vec2(t.tan() * size.0 as f32 / size.1 as f32, t.tan());
        let halton = |mut i: u32, b: u32| {
            let (mut r, mut k) = (0.0, 1.0);
            while i > 0 {
                k /= b as f32;
                r += k * (i % b) as f32;
                i /= b;
            }
            r
        };
        let n = self.frame % 16 + 1;
        let jit = vec2((halton(n, 2) - 0.5) * 2.0 / w as f32, (halton(n, 3) - 0.5) * 2.0 / h as f32);
        let view_u = |cam: &Camera, tan: glam::Vec2, jit: glam::Vec2, w: u32, h: u32, prev: Mat4, flip: Option<f32>, opts: Vec4| {
            let mut world = Affine3A::from_rotation_translation(cam.rot, cam.pos);
            if let Some(y) = flip {
                // look out of the mirror: reflect the camera
                world = Affine3A::from_scale_rotation_translation(vec3(1.0, -1.0, 1.0), glam::Quat::IDENTITY, vec3(0.0, 2.0 * y, 0.0)) * world;
            }
            let v = Mat4::from(world.inverse());
            let cur = persp(tan, NEAR, glam::Vec2::ZERO) * v;
            let ax = |a: Vec3| world.transform_vector3(a);
            ViewU {
                vp: persp(tan, NEAR, jit) * v,
                cur,
                prev: if cut { cur } else { prev },
                eye: world.transform_point3(Vec3::ZERO).extend(NEAR),
                rx: (ax(Vec3::X) * tan.x).extend(jit.x),
                ry: (ax(Vec3::Y) * tan.y).extend(jit.y),
                rz: ax(Vec3::NEG_Z).extend(2.0 * tan.y / h as f32),
                clip: flip.map_or(vec4(0.0, 0.0, 0.0, 1.0), |y| vec4(0.0, 1.0, 0.0, -y - 0.004)),
                size: vec4(w as f32, h as f32, 1.0 / w as f32, 1.0 / h as f32),
                opts,
            }
        };
        let bias = (self.scale.log2() - 0.6).exp2();
        let main = view_u(&f.cam, tan, jit, w, h, self.prev_vp, None, vec4(0.0, counts[0] as f32, bias, 0.0));
        let mut views = vec![(0usize, main)];
        let mut shown: Vec<u32> = vec![];
        let k = main.rz.w;
        let d_main = Self::cull(gs, &main.vp, eye, vis::CAMERA, k * self.q.error, &mut shown, false, false);
        let d_glass = if gs.has_glass { Self::cull(gs, &main.vp, eye, vis::CAMERA, k, &mut shown, true, false) } else { vec![] };

        // the plane that mirrors: water in view first, else the floor
        let pl = Planes::new(&main.vp);
        let water = gs.cpu.geo.water.iter()
            .filter(|p| p.y < eye.y && pl.sees((p.lo + p.hi) * 0.5, p.lo.distance(p.hi) * 0.5))
            .map(|p| (eye.distance(eye.clamp(p.lo, p.hi)), p.y))
            .filter(|p| p.0 < 14.0)
            .min_by(|a, b| a.0.total_cmp(&b.0));
        let floor = gs.cpu.geo.floor.filter(|y| self.q.floor && *y < eye.y - 0.1);
        let plane = water.map(|p| p.1).or(floor);
        let (mw, mh) = { let t = self.t.as_ref().unwrap(); (t.mirror.width(), t.mirror.height()) };
        let mut d_mirror = vec![];
        if let Some(y) = plane {
            let u = view_u(&f.cam, tan, glam::Vec2::ZERO, mw, mh, self.prev_mirror, Some(y), vec4(MAX_LIGHTS as f32, counts[1] as f32, 1.0, ng as f32));
            d_mirror = Self::cull(gs, &u.vp, u.eye.truncate(), vis::REFLECT, u.rz.w * self.q.error * 2.0, &mut shown, false, false);
            self.prev_mirror = u.cur;
            views.push((1, u));
        }
        // the CRT's camera, only when somebody can see the tube
        let tube = gs.has_screen.filter(|i| { let (c, r) = gs.bounds[*i]; pl.sees(c, r) });
        let mut d_mon = vec![];
        if let (Some(_), Some(m)) = (tube, &inp.monitor) {
            let c = &m.cam;
            // same room, other poses: whatever the monitor frame does not mention is as we see it
            let moves: HashMap<&str, Affine3A> = m.moves.iter().map(|m| (m.0.as_str(), m.1)).collect();
            let shows: HashMap<&str, u8> = m.shows.iter().map(|m| (m.0.as_str(), m.1)).collect();
            gs.tape = gs.cpu.geo.items[..nd].iter().zip(&gs.pose).map(|(it, p)| (*moves.get(it.name.as_str()).unwrap_or(&p.0), *shows.get(it.name.as_str()).unwrap_or(&p.1))).collect();
            let twins: Vec<InstU> = gs.tape.iter().zip(&gs.insts).map(|(p, i)| InstU { now: rows(&p.0), prev: rows(&p.0), ..*i }).collect();
            self.gpu.queue.write_buffer(&gs.inst_buf, (gs.insts.len() * size_of::<InstU>()) as u64, cast_slice(&twins));
            let th = (c.fov * 0.5).tan();
            let u = view_u(c, vec2(th * 4.0 / 3.0, th), glam::Vec2::ZERO, MONITOR.0, MONITOR.1, Mat4::IDENTITY, None, vec4(0.0, counts[0] as f32, 1.0, 0.0));
            d_mon = Self::cull(gs, &u.vp, c.pos, vis::CAMERA, u.rz.w * 2.0, &mut shown, false, true);
            views.push((2, u));
        }
        // torch
        let torch_on = f.torch.level > 0.0;
        let shadow_view = |vp: Mat4, p: Vec3, near: f32| ViewU { vp, cur: vp, prev: vp, eye: p.extend(near), ..Zeroable::zeroed() };
        let torch_vp = persp(vec2(1.0, 1.0), 0.02, glam::Vec2::ZERO) * facing(f.torch.pos, f.torch.dir);
        let mut d_torch = vec![];
        if torch_on {
            d_torch = Self::cull(gs, &torch_vp, f.torch.pos, vis::SHADOW, 2.0 / self.q.torch_map as f32 * self.q.error * 1.5, &mut shown, false, false);
            views.push((3, shadow_view(torch_vp, f.torch.pos, 0.02)));
        }
        // lamps whose surroundings changed, a few per frame
        for (c, l) in gs.casters.iter_mut().zip(&lights) {
            let r = Self::reach(l, level(&l.name, l.level).max(1.0));
            c.dirty |= moved.iter().any(|m| m.0.distance(l.pos) < m.1 + r);
        }
        let radius = gs.cpu.geo.lo.distance(gs.cpu.geo.hi) * 0.5;
        let sun_r = radius.min(28.0);
        let centre = if radius <= 28.0 { (gs.cpu.geo.lo + gs.cpu.geo.hi) * 0.5 } else { eye };
        if centre.distance(gs.sun_at) > sun_r * 0.3 {
            gs.sun_at = centre;
            gs.casters.iter_mut().zip(&lights).filter(|c| matches!(c.1.kind, LightKind::Sun { .. })).for_each(|c| c.0.dirty = true);
        }
        let mut jobs: Vec<(usize, Vec<Draw>)> = vec![];
        let mut done = 0;
        // one lamp in turn; all of them when the picture jumps anyway
        let n = wanted.len().max(1);
        wanted.rotate_left(self.frame as usize % n);
        for i in wanted {
            let c = gs.casters[i];
            if !c.dirty || c.layer < 0 || done >= if cut { 1000 } else { 1 } {
                continue;
            }
            gs.casters[i].dirty = false;
            done += 1;
            let l = &lights[i];
            let faces = if c.cube { 6 } else { 1 };
            for k in 0..faces {
                let layer = c.layer as usize + k;
                let near = 0.04;
                let face = match l.kind {
                    LightKind::Sun { .. } => {
                        let v = facing(gs.sun_at - l.dir * radius * 1.5, l.dir);
                        let range = radius * 3.0;
                        let o = Mat4::from_cols(vec4(1.0 / sun_r, 0.0, 0.0, 0.0), vec4(0.0, 1.0 / sun_r, 0.0, 0.0), vec4(0.0, 0.0, 1.0 / range, 0.0), vec4(0.0, 0.0, 1.0, 1.0));
                        FaceU { vp: o * v, k: vec4(near, sun_r, 1.0, range) }
                    }
                    LightKind::Spot { cos_out, .. } if !c.cube => {
                        let t = (1.0 / (cos_out * cos_out) - 1.0).sqrt() * 1.05;
                        FaceU { vp: persp(vec2(t, t), near, glam::Vec2::ZERO) * facing(l.pos, l.dir), k: vec4(near, t, 0.0, 0.0) }
                    }
                    _ => {
                        let d = [Vec3::X, Vec3::NEG_X, Vec3::Y, Vec3::NEG_Y, Vec3::Z, Vec3::NEG_Z][k];
                        FaceU { vp: persp(vec2(1.06, 1.06), near, glam::Vec2::ZERO) * facing(l.pos, d), k: vec4(near, 1.06, 0.0, 0.0) }
                    }
                };
                gs.faces[layer] = face;
                let sun = face.k.z > 0.5;
                let err = if sun { 0.0 } else { 2.0 * face.k.y / gs.lamp_size as f32 * self.q.error * 1.5 };
                jobs.push((layer, Self::cull(gs, &face.vp, l.pos, vis::SHADOW, err, &mut shown, false, false)));
                views.push((FACE0 + layer, shadow_view(face.vp, l.pos, near)));
            }
        }
        if done > 0 {
            self.gpu.queue.write_buffer(&gs.face_buf, 0, cast_slice(&gs.faces));
        }
        if shown.len() as u64 * 4 > gs.shown.size() {
            crate::log("visible list overflow");
            shown.truncate(gs.shown.size() as usize / 4);
        }
        self.gpu.queue.write_buffer(&gs.shown, 0, cast_slice(&shown));
        for (i, v) in &views {
            self.gpu.queue.write_buffer(&self.views, *i as u64 * VIEW_STRIDE, bytes_of(v));
        }

        // ---- frame constants
        let b = &gs.cpu.bake.grid;
        let ext = b.step * vec3(b.n[0] as f32 - 1.0, b.n[1] as f32 - 1.0, b.n[2] as f32 - 1.0);
        let mut g = Globals {
            torch_vp,
            torch_p: f.torch.pos.extend(f.torch.level),
            torch_d: f.torch.dir.normalize_or(Vec3::NEG_Z).extend(self.q.torch_map as f32),
            horizon: env.horizon.extend(env.fog * f.fog_mul),
            zenith: env.zenith.extend(f.time),
            tint: env.fog_tint.extend(env.rain),
            ambient: env.ambient.extend(env.dust),
            probe_lo: b.lo.extend((self.frame % 4096) as f32),
            probe_inv: ext.recip().extend(if cut { -1.0 } else { inp.dt }),
            probe_n: vec4(b.n[0] as f32, b.n[1] as f32, b.n[2] as f32, f.ripple.len().min(8) as f32),
            mirror: vec4(plane.unwrap_or(0.0), plane.is_some() as u32 as f32, 4.0, (water.is_none() || water.map(|w| w.1) == floor) as u32 as f32),
            q0: vec4(self.q.taps as f32, self.q.ssr as f32, self.q.ao as f32, self.q.fog as f32),
            q1: vec4(gs.lamp_size as f32, self.q.vpls.min(24) as f32, 9.0, 3.0),
            q2: vec4(inp.crt.0, if inp.monitor.is_some() { inp.crt.1 } else { 1.0 }, inp.exposure.0, inp.exposure.1),
            q3: vec4(inp.exposure.2, if inp.raw { 1.0 } else { 0.0 }, f.cam.fov * 0.5, 0.0),
            look: Vec4::from_array(inp.look),
            out: vec4(size.0 as f32, size.1 as f32, inp.brightness, (0.5 / 24.0 / inp.dt.max(1e-3)).min(1.0)),
            post: if inp.raw { Vec4::ZERO } else { vec4(inp.grain, 1.0, 0.42, 0.07) },
            ripple: [Vec4::ZERO; 8],
            vpl: [[Vec4::ZERO; 3]; 24],
        };
        for (o, r) in g.ripple.iter_mut().zip(&f.ripple) {
            *o = vec4(r.0.x, r.0.z, r.1, r.2);
        }
        // fewer lamps on low settings, same total
        let nv = self.q.vpls.min(24) as usize;
        let stride = gs.vpl.len() as f32 / nv as f32;
        for i in 0..nv {
            let mut v = gs.vpl[(i as f32 * stride) as usize];
            v[2] *= stride;
            g.vpl[i] = v;
        }
        self.gpu.queue.write_buffer(&self.globals, 0, bytes_of(&g));

        // ---- passes
        for (layer, draws) in &jobs {
            let mut p = begin(enc, "lamp shadow", &[], Some((&gs.lamp_faces[*layer], true)));
            self.geometry(&mut p, 0, FACE0 + layer, gs, None, draws);
        }
        if torch_on {
            let map = self.torch_map.clone();
            let mut p = begin(enc, "torch shadow", &[], Some((&map, true)));
            self.geometry(&mut p, 0, 3, gs, None, &d_torch);
        }
        let tv = BindingResource::TextureView;
        let smp = BindingResource::Sampler;
        if tube.is_some() {
            if inp.monitor.is_some() {
                let m = self.monitor.clone();
                let mut p = begin(enc, "monitor", &[(&m[0], Some(Color::BLACK))], Some((&m[1], true)));
                self.geometry(&mut p, 2, 2, gs, Some(0), &d_mon);
            }
            self.full(enc, "fs_crt", 0, gs, &self.screen, false, vec![tv(&self.monitor[0]), smp(&self.clamp)]);
        }
        let ts = self.t.take().unwrap();
        if plane.is_some() {
            {
                let s = env.horizon;
                let sky = Color { r: s.x as f64, g: s.y as f64, b: s.z as f64, a: 40.0 };
                let mut p = begin(enc, "mirror", &[(&ts.mirror_mips[0], Some(sky))], Some((&ts.mirror_depth, true)));
                self.geometry(&mut p, 2, 1, gs, Some(1), &d_mirror);
            }
            for m in ts.mirror_mips.windows(2) {
                self.full(enc, "fs_shrink", 0, gs, &m[1], false, vec![tv(&m[0]), smp(&self.clamp)]);
            }
        }
        {
            let z = Some(Color::TRANSPARENT);
            let mut p = begin(enc, "g-buffer", &[(&ts.albedo, z), (&ts.norm, z), (&ts.emit, z), (&ts.vel, z)], Some((&ts.depth, true)));
            self.geometry(&mut p, 1, 0, gs, Some(0), &d_main);
        }
        self.full(enc, "fs_ao", 0, gs, &ts.ao[0], false, vec![tv(&ts.depth), tv(&ts.norm)]);
        self.full(enc, "fs_ao_blur", 0, gs, &ts.ao[1], false, vec![tv(&ts.ao[0])]);
        let nv = self.noise.create_view(&Default::default());
        self.full(enc, "fs_fog", 0, gs, &ts.fog[0], false, vec![tv(&ts.depth), tv(&nv), smp(&self.rep)]);
        self.full(enc, "fs_fog_x", 0, gs, &ts.fog[1], false, vec![tv(&ts.fog[0])]);
        self.full(enc, "fs_fog_y", 0, gs, &ts.fog[0], false, vec![tv(&ts.fog[1])]);
        self.full(enc, "fs_light", 0, gs, &ts.lit, false, vec![tv(&ts.depth), tv(&ts.albedo), tv(&ts.norm), tv(&ts.emit), tv(&ts.ao[1])]);
        self.full(enc, "fs_reflect", 0, gs, &ts.refl, false, vec![tv(&ts.depth), tv(&ts.albedo), tv(&ts.norm), tv(&ts.ao[1]), tv(&ts.lit), tv(&ts.mirror_all)]);
        self.full(enc, "fs_compose", 0, gs, &ts.hdr, false, vec![tv(&ts.depth), tv(&ts.lit), tv(&ts.refl), tv(&ts.fog[0])]);
        if !d_glass.is_empty() {
            let mut p = begin(enc, "glass", &[(&ts.hdr, None)], Some((&ts.depth, false)));
            self.geometry(&mut p, 3, 0, gs, Some(0), &d_glass);
        }
        let dust = (env.dust * self.q.dust as f32) as u32;
        let rain = (env.rain * self.q.dust as f32 * 3.0) as u32;
        if dust + rain > 0 {
            let g3 = self.gpu.group(&self.l_dust, "d", vec![tv(&ts.depth)]);
            let mut p = begin(enc, "dust", &[(&ts.hdr, None)], None);
            for (pipe, n) in [(&self.p_dust, dust), (&self.p_rain, rain)] {
                p.set_pipeline(pipe);
                p.set_bind_group(0, &self.g0, &[0]);
                p.set_bind_group(2, &gs.lit[0], &[]);
                p.set_bind_group(3, &g3, &[]);
                p.draw(0..4, 0..n);
            }
        }
        let (old, new) = ((self.frame & 1) as usize, 1 - (self.frame & 1) as usize);
        self.full(enc, "fs_taa", 0, gs, &ts.hist[new], false, vec![tv(&ts.hdr), tv(&ts.hist[old]), tv(&ts.vel), smp(&self.clamp)]);
        let mut src = &ts.hist[new];
        for b in &ts.bloom {
            self.full(enc, "fs_down", 0, gs, b, false, vec![tv(src), smp(&self.clamp)]);
            src = b;
        }
        for i in (1..ts.bloom.len()).rev() {
            self.full(enc, "fs_up", 0, gs, &ts.bloom[i - 1], true, vec![tv(&ts.bloom[i]), smp(&self.clamp)]);
        }
        self.full(enc, "fs_meter", 0, gs, &self.meter, false, vec![tv(&ts.hist[new]), smp(&self.clamp)]);
        self.full(enc, "fs_adapt", 0, gs, &self.ev[new], false, vec![tv(&self.meter), tv(&self.ev[old])]);
        self.full(enc, "fs_final", 0, gs, out, false, vec![tv(&ts.hist[new]), tv(&ts.bloom[0]), tv(&ts.vel), smp(&self.clamp), tv(&self.ev[new])]);
        self.t = Some(ts);
        self.prev_vp = main.cur;
    }
}

/// `light.wgsl` needs the surface struct that normally comes with the geometry shaders.
const STUB: &str = "struct Surf { p: vec3f, ng: vec3f, n: vec3f, v: vec3f, albedo: vec3f, rough: f32, metal: f32, emit: vec3f, kind: u32 }\n";
