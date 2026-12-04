//! The blur behind a window that is over everything (the map browser, the guide): the frame up to that window is drawn into a
//! texture of its own, blurred by halving it a few times and doubling it back (the "dual filter" blur), dimmed, and drawn to the
//! screen, and the window on top of it. It fades in with the window (`amount`, from `ui::blur_behind`): the sharp frame is mixed
//! with the blurred one.
//! The halved copies are kept in 16-bit float, and the last step (the only one rounded to the screen's 8 bits) adds a little
//! triangular noise before rounding, so the soft gradients of the blur show no bands.

const SHADER: &str = r#"
@group(0) @binding(0) var src: texture_2d<f32>;
@group(0) @binding(1) var smp: sampler;
@group(0) @binding(2) var<uniform> amount: vec4<f32>;
@group(0) @binding(3) var sharp: texture_2d<f32>;

struct V {
    @builtin(position) pos: vec4<f32>,
    @location(0) uv: vec2<f32>,
};

// how far apart the samples are, in texels of the picture read: with the number of levels, how strong the blur is
const SPREAD: f32 = 1.15;
// what shows of the frame behind the window (the rest is dimmed to black)
const SHOW: f32 = 0.61;

// one triangle over the whole target
@vertex
fn vs(@builtin(vertex_index) i: u32) -> V {
    let p = vec2<f32>(f32((i << 1u) & 2u), f32(i & 2u));
    var o: V;
    o.pos = vec4<f32>(p * 2.0 - 1.0, 0.0, 1.0);
    o.uv = vec2<f32>(p.x, 1.0 - p.y);
    return o;
}

// to half the size: the middle and four diagonal neighbours
@fragment
fn down(v: V) -> @location(0) vec4<f32> {
    let h = SPREAD / vec2<f32>(textureDimensions(src));
    var c = textureSample(src, smp, v.uv) * 4.0;
    c += textureSample(src, smp, v.uv - h);
    c += textureSample(src, smp, v.uv + h);
    c += textureSample(src, smp, v.uv + vec2<f32>(h.x, -h.y));
    c += textureSample(src, smp, v.uv - vec2<f32>(h.x, -h.y));
    return vec4<f32>((c / 8.0).rgb, 1.0);
}

// to twice the size: a ring of eight around the point
fn ring(uv: vec2<f32>) -> vec3<f32> {
    let h = SPREAD / vec2<f32>(textureDimensions(src));
    var c = textureSample(src, smp, uv + vec2<f32>(-h.x * 2.0, 0.0));
    c += textureSample(src, smp, uv + vec2<f32>(-h.x, h.y)) * 2.0;
    c += textureSample(src, smp, uv + vec2<f32>(0.0, h.y * 2.0));
    c += textureSample(src, smp, uv + vec2<f32>(h.x, h.y)) * 2.0;
    c += textureSample(src, smp, uv + vec2<f32>(h.x * 2.0, 0.0));
    c += textureSample(src, smp, uv + vec2<f32>(h.x, -h.y)) * 2.0;
    c += textureSample(src, smp, uv + vec2<f32>(0.0, -h.y * 2.0));
    c += textureSample(src, smp, uv + vec2<f32>(-h.x, -h.y)) * 2.0;
    return (c / 12.0).rgb;
}

@fragment
fn up(v: V) -> @location(0) vec4<f32> {
    return vec4<f32>(ring(v.uv), 1.0);
}

// a number in 0..1 that looks random, from a pixel and a seed
fn hash(p: vec2<u32>, seed: u32) -> f32 {
    var x = p.x * 1973u + p.y * 9277u + seed * 26699u;
    x = (x ^ (x >> 15u)) * 0x2c1b3c6du;
    x = (x ^ (x >> 12u)) * 0x297a2d39u;
    x = x ^ (x >> 15u);
    return f32(x >> 8u) / 16777216.0;
}

// the last step, onto the screen: dimmed, and dithered with triangular noise of one 8-bit level either way (the window is
// opaque: what shows through is the frame, never what is behind the window)
@fragment
fn present(v: V) -> @location(0) vec4<f32> {
    let p = vec2<u32>(v.pos.xy);
    let n = (hash(p, 1u) + hash(p, 2u) - 1.0) / 255.0;
    let blurred = ring(v.uv) * SHOW;
    let frame = textureSample(sharp, smp, v.uv).rgb;
    return vec4<f32>(mix(frame, blurred, amount.x) + vec3<f32>(n), 1.0);
}
"#;

/// How many times the frame is halved: each one doubles how far the blur reaches.
const LEVELS: usize = 2;
/// The halved copies: float, so that nothing is rounded to 8 bits between the steps.
const LEVEL_FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Rgba16Float;

pub struct Blur {
    format: wgpu::TextureFormat,
    layout: wgpu::BindGroupLayout,
    down: wgpu::RenderPipeline,
    up: wgpu::RenderPipeline,
    out: wgpu::RenderPipeline,
    sampler: wgpu::Sampler,
    /// How far the blur has faded in (a vec4, of which x is used).
    amount: wgpu::Buffer,
    size: (u32, u32),
    /// The frame up to the window, then the halved copies of it.
    frame: Option<wgpu::Texture>,
    levels: Vec<wgpu::Texture>,
}

impl Blur {
    pub fn new(device: &wgpu::Device, format: wgpu::TextureFormat) -> Blur {
        let entry = |binding, ty| wgpu::BindGroupLayoutEntry { binding, visibility: wgpu::ShaderStages::FRAGMENT, ty, count: None };
        let layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("blur"),
            entries: &[
                entry(0, wgpu::BindingType::Texture { sample_type: wgpu::TextureSampleType::Float { filterable: true }, view_dimension: wgpu::TextureViewDimension::D2, multisampled: false }),
                entry(1, wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering)),
                entry(2, wgpu::BindingType::Buffer { ty: wgpu::BufferBindingType::Uniform, has_dynamic_offset: false, min_binding_size: None }),
                entry(3, wgpu::BindingType::Texture { sample_type: wgpu::TextureSampleType::Float { filterable: true }, view_dimension: wgpu::TextureViewDimension::D2, multisampled: false }),
            ],
        });
        let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor { label: Some("blur"), source: wgpu::ShaderSource::Wgsl(SHADER.into()) });
        let pl = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor { label: Some("blur"), bind_group_layouts: &[Some(&layout)], immediate_size: 0 });
        let pipe = |entry: &str, format: wgpu::TextureFormat| {
            device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some("blur"),
                layout: Some(&pl),
                vertex: wgpu::VertexState { module: &shader, entry_point: Some("vs"), compilation_options: Default::default(), buffers: &[] },
                fragment: Some(wgpu::FragmentState { module: &shader, entry_point: Some(entry), compilation_options: Default::default(), targets: &[Some(wgpu::ColorTargetState { format, blend: None, write_mask: wgpu::ColorWrites::ALL })] }),
                primitive: Default::default(),
                depth_stencil: None,
                multisample: Default::default(),
                multiview_mask: None,
                cache: None,
            })
        };
        let sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            address_mode_u: wgpu::AddressMode::ClampToEdge,
            address_mode_v: wgpu::AddressMode::ClampToEdge,
            ..Default::default()
        });
        let amount = device.create_buffer(&wgpu::BufferDescriptor { label: Some("blur amount"), size: 16, usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST, mapped_at_creation: false });
        Blur { format, layout, down: pipe("down", LEVEL_FORMAT), up: pipe("up", LEVEL_FORMAT), out: pipe("present", format), sampler, amount, size: (0, 0), frame: None, levels: Vec::new() }
    }

    /// Where to draw the frame that is to be blurred (made again when the window's size changed).
    pub fn target(&mut self, device: &wgpu::Device, size: (u32, u32)) -> wgpu::TextureView {
        if self.size != size || self.frame.is_none() {
            let tex = |label, (w, h): (u32, u32), format| {
                device.create_texture(&wgpu::TextureDescriptor {
                    label: Some(label),
                    size: wgpu::Extent3d { width: w.max(1), height: h.max(1), depth_or_array_layers: 1 },
                    mip_level_count: 1,
                    sample_count: 1,
                    dimension: wgpu::TextureDimension::D2,
                    format,
                    usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING,
                    view_formats: &[],
                })
            };
            self.frame = Some(tex("blur frame", size, self.format));
            self.levels = (1..=LEVELS).map(|k| tex("blur level", (size.0 >> k, size.1 >> k), LEVEL_FORMAT)).collect();
            self.size = size;
        }
        self.frame.as_ref().unwrap().create_view(&Default::default())
    }

    /// Draws the frame given to `target`, blurred as far as `amount` (0 = sharp, 1 = fully blurred and dimmed), into `out`.
    pub fn draw(&self, device: &wgpu::Device, queue: &wgpu::Queue, out: &wgpu::TextureView, amount: f32) {
        let Some(frame) = &self.frame else { return };
        queue.write_buffer(&self.amount, 0, &[amount.clamp(0.0, 1.0), 0.0, 0.0, 0.0].map(f32::to_le_bytes).concat());
        let views: Vec<wgpu::TextureView> = std::iter::once(frame).chain(&self.levels).map(|t| t.create_view(&Default::default())).collect();
        let mut enc = device.create_command_encoder(&Default::default());
        let mut pass = |src: &wgpu::TextureView, dst: &wgpu::TextureView, pipe: &wgpu::RenderPipeline| {
            let bg = device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: None,
                layout: &self.layout,
                entries: &[
                    wgpu::BindGroupEntry { binding: 0, resource: wgpu::BindingResource::TextureView(src) },
                    wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::Sampler(&self.sampler) },
                    wgpu::BindGroupEntry { binding: 2, resource: self.amount.as_entire_binding() },
                    wgpu::BindGroupEntry { binding: 3, resource: wgpu::BindingResource::TextureView(&views[0]) },
                ],
            });
            let mut p = enc.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("blur"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment { view: dst, depth_slice: None, resolve_target: None, ops: wgpu::Operations { load: wgpu::LoadOp::Clear(wgpu::Color::BLACK), store: wgpu::StoreOp::Store } })],
                depth_stencil_attachment: None,
                timestamp_writes: None,
                occlusion_query_set: None,
                multiview_mask: None,
            });
            p.set_pipeline(pipe);
            p.set_bind_group(0, &bg, &[]);
            p.draw(0..3, 0..1);
        };
        for k in 0..LEVELS {
            pass(&views[k], &views[k + 1], &self.down);
        }
        for k in (1..LEVELS).rev() {
            pass(&views[k + 1], &views[k], &self.up);
        }
        pass(&views[1], out, &self.out);
        queue.submit(Some(enc.finish()));
    }
}
