//! Thin helpers over wgpu.
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use wgpu::*;

/// Validation and out-of-memory errors seen so far (the bot fails if there are any).
pub static ERRORS: AtomicUsize = AtomicUsize::new(0);

pub struct Gpu {
    pub dev: Device,
    pub queue: Queue,
    pub name: String,
    /// Running on a CPU rasteriser.
    pub software: bool,
    /// The device is gone; everything has to be made again.
    pub lost: Arc<AtomicBool>,
}

pub const HDR: TextureFormat = TextureFormat::Rgba16Float;
pub const DEPTH: TextureFormat = TextureFormat::Depth32Float;

impl Gpu {
    pub async fn new(inst: &Instance, surface: Option<&Surface<'_>>) -> Result<(Gpu, Adapter), String> {
        let o = RequestAdapterOptions { power_preference: PowerPreference::HighPerformance, compatible_surface: surface, ..Default::default() };
        let ad = inst.request_adapter(&o).await.map_err(|e| format!("no graphics adapter: {e}"))?;
        let info = ad.get_info();
        let (dev, queue) = ad
            .request_device(&DeviceDescriptor { label: Some("ward"), required_limits: Limits::default().using_resolution(ad.limits()), memory_hints: MemoryHints::Performance, ..Default::default() })
            .await
            .map_err(|e| format!("no graphics device: {e}"))?;
        dev.on_uncaptured_error(Arc::new(|e: Error| {
            if ERRORS.fetch_add(1, Ordering::Relaxed) < 12 {
                crate::log(&format!("GPU error: {e}"));
            }
        }));
        let lost = Arc::new(AtomicBool::new(false));
        let l = lost.clone();
        dev.set_device_lost_callback(move |why, m| {
            if !matches!(why, DeviceLostReason::Destroyed) {
                crate::log(&format!("graphics device lost: {m}"));
                l.store(true, Ordering::Relaxed);
                #[cfg(target_arch = "wasm32")]
                crate::web_state("The graphics device was lost. Reload the page to go on.");
            }
        });
        let software = info.device_type == DeviceType::Cpu;
        Ok((Gpu { dev, queue, name: format!("{} ({:?})", info.name, info.backend), software, lost }, ad))
    }
    pub fn buffer(&self, label: &str, bytes: &[u8], usage: BufferUsages) -> Buffer {
        let size = (bytes.len().max(16) as u64).next_multiple_of(16);
        let b = self.dev.create_buffer(&BufferDescriptor { label: Some(label), size, usage: usage | BufferUsages::COPY_DST, mapped_at_creation: false });
        if !bytes.is_empty() {
            self.queue.write_buffer(&b, 0, bytes);
        }
        b
    }
    pub fn empty(&self, label: &str, size: u64, usage: BufferUsages) -> Buffer {
        self.dev.create_buffer(&BufferDescriptor { label: Some(label), size: size.max(16).next_multiple_of(16), usage: usage | BufferUsages::COPY_DST, mapped_at_creation: false })
    }
    /// 2D target or texture; `layers` > 1 gives an array.
    pub fn tex(&self, label: &str, w: u32, h: u32, layers: u32, mips: u32, format: TextureFormat, usage: TextureUsages) -> Texture {
        self.dev.create_texture(&TextureDescriptor {
            label: Some(label),
            size: Extent3d { width: w.max(1), height: h.max(1), depth_or_array_layers: layers },
            mip_level_count: mips,
            sample_count: 1,
            dimension: TextureDimension::D2,
            format,
            usage,
            view_formats: &[],
            texture_binding_view_dimension: None,
        })
    }
    pub fn target(&self, label: &str, w: u32, h: u32, format: TextureFormat) -> TextureView {
        self.tex(label, w, h, 1, 1, format, TextureUsages::RENDER_ATTACHMENT | TextureUsages::TEXTURE_BINDING | TextureUsages::COPY_SRC).create_view(&Default::default())
    }
    pub fn volume(&self, label: &str, n: [u32; 3], format: TextureFormat) -> Texture {
        self.dev.create_texture(&TextureDescriptor {
            label: Some(label),
            size: Extent3d { width: n[0], height: n[1], depth_or_array_layers: n[2] },
            mip_level_count: 1,
            sample_count: 1,
            dimension: TextureDimension::D3,
            format,
            usage: TextureUsages::TEXTURE_BINDING | TextureUsages::COPY_DST,
            view_formats: &[],
            texture_binding_view_dimension: None,
        })
    }
    pub fn write(&self, t: &Texture, mip: u32, layer: u32, size: [u32; 3], texel: u32, bytes: &[u8]) {
        self.queue.write_texture(
            TexelCopyTextureInfo { texture: t, mip_level: mip, origin: Origin3d { x: 0, y: 0, z: layer }, aspect: TextureAspect::All },
            bytes,
            TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(size[0] * texel), rows_per_image: Some(size[1]) },
            Extent3d { width: size[0], height: size[1], depth_or_array_layers: size[2] },
        );
    }
    /// Bind group layout from a compact spec, one character per binding:
    /// d depth, D depth array, u texture read by texel, f filtered texture, a texture array, 3 volume,
    /// s sampler, c comparison sampler, U uniform, V uniform with dynamic offset, r read-only storage, - unused.
    pub fn layout(&self, spec: &str) -> BindGroupLayout {
        use TextureViewDimension as D;
        let all = ShaderStages::VERTEX_FRAGMENT;
        let tex = |t, d| BindingType::Texture { sample_type: t, view_dimension: d, multisampled: false };
        let float = |f| TextureSampleType::Float { filterable: f };
        let buf = |ty, dynamic| BindingType::Buffer { ty, has_dynamic_offset: dynamic, min_binding_size: None };
        let entries: Vec<_> = spec
            .chars()
            .enumerate()
            .filter(|c| c.1 != '-')
            .map(|(i, c)| BindGroupLayoutEntry {
                binding: i as u32,
                visibility: all,
                ty: match c {
                    'd' => tex(TextureSampleType::Depth, D::D2),
                    'D' => tex(TextureSampleType::Depth, D::D2Array),
                    'u' => tex(float(false), D::D2),
                    'f' => tex(float(true), D::D2),
                    'a' => tex(float(true), D::D2Array),
                    '3' => tex(float(true), D::D3),
                    's' => BindingType::Sampler(SamplerBindingType::Filtering),
                    'c' => BindingType::Sampler(SamplerBindingType::Comparison),
                    'U' => buf(BufferBindingType::Uniform, false),
                    'V' => buf(BufferBindingType::Uniform, true),
                    'r' => buf(BufferBindingType::Storage { read_only: true }, false),
                    _ => unreachable!("layout spec {spec}"),
                },
                count: None,
            })
            .collect();
        self.dev.create_bind_group_layout(&BindGroupLayoutDescriptor { label: Some(spec), entries: &entries })
    }
    /// Resources in the order of the spec, skipping its dashes.
    pub fn group(&self, layout: &BindGroupLayout, spec: &str, res: Vec<BindingResource>) -> BindGroup {
        let entries: Vec<_> = spec.chars().enumerate().filter(|c| c.1 != '-').zip(res).map(|((i, _), resource)| BindGroupEntry { binding: i as u32, resource }).collect();
        self.dev.create_bind_group(&BindGroupDescriptor { label: Some(spec), layout, entries: &entries })
    }
    pub fn module(&self, label: &str, parts: &[&str]) -> ShaderModule {
        self.dev.create_shader_module(ShaderModuleDescriptor { label: Some(label), source: ShaderSource::Wgsl(parts.concat().into()) })
    }
}

/// How to build a render pipeline.
pub struct Pipe<'a> {
    pub module: &'a ShaderModule,
    pub vs: &'a str,
    pub fs: Option<&'a str>,
    pub groups: &'a [Option<&'a BindGroupLayout>],
    pub targets: &'a [(TextureFormat, Option<BlendState>)],
    /// Test against (and maybe write) reversed depth.
    pub depth: Option<bool>,
    pub buffers: &'a [Option<VertexBufferLayout<'a>>],
    pub strip: bool,
}
impl Pipe<'_> {
    pub fn build(&self, g: &Gpu) -> RenderPipeline {
        let layout = g.dev.create_pipeline_layout(&PipelineLayoutDescriptor { label: None, bind_group_layouts: self.groups, immediate_size: 0 });
        let targets: Vec<_> = self.targets.iter().map(|(format, blend)| Some(ColorTargetState { format: *format, blend: *blend, write_mask: ColorWrites::ALL })).collect();
        g.dev.create_render_pipeline(&RenderPipelineDescriptor {
            label: self.fs.or(Some(self.vs)),
            layout: Some(&layout),
            vertex: VertexState { module: self.module, entry_point: Some(self.vs), compilation_options: Default::default(), buffers: self.buffers },
            primitive: PrimitiveState { topology: if self.strip { PrimitiveTopology::TriangleStrip } else { PrimitiveTopology::TriangleList }, ..Default::default() },
            depth_stencil: self.depth.map(|w| DepthStencilState { format: DEPTH, depth_write_enabled: Some(w), depth_compare: Some(CompareFunction::Greater), stencil: Default::default(), bias: Default::default() }),
            multisample: Default::default(),
            fragment: self.fs.map(|fs| FragmentState { module: self.module, entry_point: Some(fs), compilation_options: Default::default(), targets: &targets }),
            multiview_mask: None,
            cache: None,
        })
    }
}
/// Begin a render pass. A clear colour of `None` keeps what is there.
pub fn begin<'e>(enc: &'e mut CommandEncoder, label: &str, color: &[(&TextureView, Option<Color>)], depth: Option<(&TextureView, bool)>) -> RenderPass<'e> {
    let c: Vec<_> = color
        .iter()
        .map(|(view, clear)| Some(RenderPassColorAttachment { view, depth_slice: None, resolve_target: None, ops: Operations { load: clear.map_or(LoadOp::Load, LoadOp::Clear), store: StoreOp::Store } }))
        .collect();
    enc.begin_render_pass(&RenderPassDescriptor {
        label: Some(label),
        color_attachments: &c,
        depth_stencil_attachment: depth.map(|(view, clear)| RenderPassDepthStencilAttachment { view, depth_ops: Some(Operations { load: if clear { LoadOp::Clear(0.0) } else { LoadOp::Load }, store: StoreOp::Store }), stencil_ops: None }),
        ..Default::default()
    })
}

pub fn half(x: f32) -> u16 {
    // enough of a half-float encoder for light values
    let b = x.to_bits();
    let (s, e, m) = ((b >> 16 & 0x8000) as u16, (b >> 23 & 255) as i32 - 112, b & 0x7fffff);
    if e <= 0 {
        s
    } else if e >= 31 {
        s | 0x7bff
    } else {
        s | (e as u16) << 10 | (m >> 13) as u16
    }
}
