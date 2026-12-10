use std::fmt;
use std::sync::mpsc;

use glam::Vec3;

use crate::atlas::{Atlas, TEXTURE_SIZE};
use crate::scene::{INSTANCE_BYTES, Instance, linear, rgba};
use crate::{Camera, Scene};

/// The texture format of a frame read back to the CPU: what GPUI's images hold (BGRA), sRGB.
const FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Bgra8UnormSrgb;
const DEPTH: wgpu::TextureFormat = wgpu::TextureFormat::Depth32Float;
/// Samples per pixel when the adapter allows it.
const MSAA: u32 = 4;
/// The background, which distant ground fades into (sRGB).
const SKY: u32 = 0x9fb8cf;
/// Direction towards the sun, before normalizing.
const SUN: Vec3 = Vec3::new(0.45, 0.8, 0.35);
/// The ground reaches at least this far from the camera's target, in blocks.
const GROUND_MIN: f32 = 160.0;
/// …and this many times the camera's distance.
const GROUND_PER_DISTANCE: f32 = 4.0;
/// The backend sets to try, in order. `WGPU_BACKEND` overrides them.
///
/// The native APIs (Vulkan, Direct3D 12, Metal) come first. OpenGL is only a fallback, and never
/// on Windows: there, merely enumerating wgpu's GL backend corrupted the heap and killed the
/// process (0xC0000374, measured 2026-12-10 on Windows 11 with an AMD Vega 8, mingw build),
/// while DX12 and Vulkan alone passed every render test.
fn backend_order() -> Vec<wgpu::Backends> {
    if let Some(chosen) = wgpu::Backends::from_env() {
        return vec![chosen];
    }
    let mut order = vec![wgpu::Backends::PRIMARY];
    if !cfg!(windows) {
        order.push(wgpu::Backends::GL);
    }
    order
}

/// Bytes of the uniform block `Globals` in `scene.wgsl`.
const GLOBALS_BYTES: usize = 16 * 4 + 5 * 16;

/// A rendered frame: BGRA bytes, rows top to bottom, sRGB.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Image {
    pub width: u32,
    pub height: u32,
    pub bgra: Vec<u8>,
}

impl Image {
    /// The pixel at (`x`, `y`) as RGBA.
    pub fn rgba_at(&self, x: u32, y: u32) -> [u8; 4] {
        let i = ((y * self.width + x) * 4) as usize;
        let p = &self.bgra[i..i + 4];
        [p[2], p[1], p[0], p[3]]
    }

    /// The same pixels in RGBA order, for PNG.
    pub fn to_rgba(&self) -> Vec<u8> {
        let (pixels, _) = self.bgra.as_chunks::<4>();
        pixels
            .iter()
            .flat_map(|&[b, g, r, a]| [r, g, b, a])
            .collect()
    }
}

#[derive(Debug)]
pub enum RenderError {
    /// No GPU adapter (and no software one) is available.
    NoAdapter(String),
    Device(String),
    /// The frame could not be read back.
    Readback(String),
    /// A size of zero, or larger than the device allows.
    Size {
        width: u32,
        height: u32,
        max: u32,
    },
    /// The renderer draws into a host's texture and has no frame of its own to read back.
    NoReadback,
}

impl fmt::Display for RenderError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            RenderError::NoAdapter(e) => write!(f, "no GPU adapter: {e}"),
            RenderError::Device(e) => write!(f, "GPU device: {e}"),
            RenderError::Readback(e) => write!(f, "reading the frame back: {e}"),
            RenderError::Size { width, height, max } => {
                write!(f, "frame size {width}×{height} is outside 1..={max}")
            }
            RenderError::NoReadback => {
                write!(
                    f,
                    "this renderer draws into a host's texture, not a frame of its own"
                )
            }
        }
    }
}

impl std::error::Error for RenderError {}

/// The multisampled colour and the depth of one frame size.
struct Targets {
    width: u32,
    height: u32,
    msaa: Option<wgpu::TextureView>,
    depth: wgpu::TextureView,
}

/// A frame of the renderer's own and the buffer it is read back through.
struct Readback {
    width: u32,
    height: u32,
    frame: wgpu::Texture,
    buffer: wgpu::Buffer,
    padded_row: u32,
}

/// A growable vertex buffer of instances.
struct Instances {
    buffer: Option<wgpu::Buffer>,
    capacity: usize,
    count: u32,
}

/// Draws scenes, either offscreen with the pixels handed back ([`Renderer::new`],
/// [`Renderer::draw`]) or into a texture of a host that shares its GPU device
/// ([`Renderer::with_device`], [`Renderer::draw_into`]).
pub struct Renderer {
    device: wgpu::Device,
    queue: wgpu::Queue,
    adapter: String,
    format: wgpu::TextureFormat,
    samples: u32,
    /// Whether frames can be read back: only for a renderer with a device of its own.
    owns_device: bool,
    globals: wgpu::Buffer,
    bind_layout: wgpu::BindGroupLayout,
    bind_group: wgpu::BindGroup,
    sampler: wgpu::Sampler,
    /// Layers in the atlas on the GPU.
    atlas_layers: usize,
    ground: wgpu::RenderPipeline,
    opaque: wgpu::RenderPipeline,
    translucent: wgpu::RenderPipeline,
    opaque_parts: Instances,
    translucent_parts: Instances,
    /// The see-through parts of the current scene, sorted again for every camera.
    see_through: Vec<Instance>,
    targets: Option<Targets>,
    readback: Option<Readback>,
}

fn adapter_name(adapter: &wgpu::Adapter) -> String {
    let info = adapter.get_info();
    format!("{} ({:?})", info.name, info.backend)
}

fn samples_for(adapter: &wgpu::Adapter, format: wgpu::TextureFormat) -> u32 {
    let flags = adapter.get_texture_format_features(format).flags;
    if flags.sample_count_supported(MSAA) {
        MSAA
    } else {
        1
    }
}

impl Renderer {
    /// Open a GPU device of its own, without any window; frames are read back with
    /// [`Renderer::draw`].
    pub fn new() -> Result<Self, RenderError> {
        pollster::block_on(Self::open())
    }

    /// Draw on a host's device into the host's textures of `format`, with
    /// [`Renderer::draw_into`]. `adapter` is the one the device came from.
    pub fn with_device(
        adapter: &wgpu::Adapter,
        device: wgpu::Device,
        queue: wgpu::Queue,
        format: wgpu::TextureFormat,
    ) -> Self {
        let samples = samples_for(adapter, format);
        Self::build(device, queue, adapter_name(adapter), format, samples, false)
    }

    /// The first adapter of the first backend set that has one.
    async fn find_adapter() -> Result<wgpu::Adapter, RenderError> {
        let mut last = String::from("no backend tried");
        for backends in backend_order() {
            let mut descriptor = wgpu::InstanceDescriptor::new_without_display_handle_from_env();
            descriptor.backends = backends;
            let instance = wgpu::Instance::new(descriptor);
            match instance
                .request_adapter(&wgpu::RequestAdapterOptions {
                    power_preference: wgpu::PowerPreference::HighPerformance,
                    ..Default::default()
                })
                .await
            {
                Ok(adapter) => return Ok(adapter),
                Err(e) => last = format!("{backends:?}: {e}"),
            }
        }
        Err(RenderError::NoAdapter(last))
    }

    async fn open() -> Result<Self, RenderError> {
        let adapter = Self::find_adapter().await?;
        let (device, queue) = adapter
            .request_device(&wgpu::DeviceDescriptor {
                label: Some("hata"),
                required_limits: wgpu::Limits::downlevel_defaults()
                    .using_resolution(adapter.limits()),
                ..Default::default()
            })
            .await
            .map_err(|e| RenderError::Device(e.to_string()))?;
        let samples = samples_for(&adapter, FORMAT);
        Ok(Self::build(
            device,
            queue,
            adapter_name(&adapter),
            FORMAT,
            samples,
            true,
        ))
    }

    fn build(
        device: wgpu::Device,
        queue: wgpu::Queue,
        adapter: String,
        format: wgpu::TextureFormat,
        samples: u32,
        owns_device: bool,
    ) -> Self {
        let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("scene"),
            source: wgpu::ShaderSource::Wgsl(include_str!("scene.wgsl").into()),
        });
        let layout_globals = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("globals"),
            entries: &[
                wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: wgpu::ShaderStages::VERTEX_FRAGMENT,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Uniform,
                        has_dynamic_offset: false,
                        min_binding_size: None,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 1,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Float { filterable: true },
                        view_dimension: wgpu::TextureViewDimension::D2Array,
                        multisampled: false,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 2,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                    count: None,
                },
            ],
        });
        // Block textures stay crisp up close and calm in the distance, as in the game.
        let sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("atlas"),
            address_mode_u: wgpu::AddressMode::Repeat,
            address_mode_v: wgpu::AddressMode::Repeat,
            mag_filter: wgpu::FilterMode::Nearest,
            min_filter: wgpu::FilterMode::Nearest,
            mipmap_filter: wgpu::MipmapFilterMode::Linear,
            ..Default::default()
        });
        let globals = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("globals"),
            size: GLOBALS_BYTES as u64,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        // Until a jar's textures come, one white layer: every part shows its colour.
        let mut blank = Atlas::default();
        blank.push(vec![255; (TEXTURE_SIZE * TEXTURE_SIZE * 4) as usize]);
        let bind_group =
            Self::bind_atlas(&device, &queue, &layout_globals, &globals, &sampler, &blank);
        let layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("scene"),
            bind_group_layouts: &[Some(&layout_globals)],
            immediate_size: 0,
        });
        let part_attributes = wgpu::vertex_attr_array![
            0 => Float32x3, 1 => Float32x3, 2 => Float32x3, 3 => Float32x3, 4 => Float32x4,
            5 => Uint32x4
        ];
        let part_buffers = [Some(wgpu::VertexBufferLayout {
            array_stride: INSTANCE_BYTES as u64,
            step_mode: wgpu::VertexStepMode::Instance,
            attributes: &part_attributes,
        })];
        let multisample = wgpu::MultisampleState {
            count: samples,
            mask: !0,
            alpha_to_coverage_enabled: false,
        };
        let pipeline = |label: &str,
                        vs: &str,
                        fs: &str,
                        buffers: &[Option<wgpu::VertexBufferLayout>],
                        cull: Option<wgpu::Face>,
                        blend: Option<wgpu::BlendState>,
                        depth_write: bool| {
            device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some(label),
                layout: Some(&layout),
                vertex: wgpu::VertexState {
                    module: &shader,
                    entry_point: Some(vs),
                    compilation_options: Default::default(),
                    buffers,
                },
                primitive: wgpu::PrimitiveState {
                    cull_mode: cull,
                    ..Default::default()
                },
                depth_stencil: Some(wgpu::DepthStencilState {
                    format: DEPTH,
                    depth_write_enabled: Some(depth_write),
                    depth_compare: Some(wgpu::CompareFunction::LessEqual),
                    stencil: Default::default(),
                    bias: Default::default(),
                }),
                multisample,
                fragment: Some(wgpu::FragmentState {
                    module: &shader,
                    entry_point: Some(fs),
                    compilation_options: Default::default(),
                    targets: &[Some(wgpu::ColorTargetState {
                        format,
                        blend,
                        write_mask: wgpu::ColorWrites::ALL,
                    })],
                }),
                multiview_mask: None,
                cache: None,
            })
        };
        let ground = pipeline("ground", "ground_vs", "ground_fs", &[], None, None, true);
        let back = Some(wgpu::Face::Back);
        let opaque = pipeline(
            "opaque",
            "part_vs",
            "part_fs",
            &part_buffers,
            back,
            None,
            true,
        );
        let blend = Some(wgpu::BlendState::ALPHA_BLENDING);
        let translucent = pipeline(
            "translucent",
            "part_vs",
            "part_fs",
            &part_buffers,
            back,
            blend,
            false,
        );
        let empty = || Instances {
            buffer: None,
            capacity: 0,
            count: 0,
        };
        Renderer {
            device,
            queue,
            adapter,
            format,
            samples,
            owns_device,
            globals,
            bind_layout: layout_globals,
            bind_group,
            sampler,
            atlas_layers: 0,
            ground,
            opaque,
            translucent,
            opaque_parts: empty(),
            translucent_parts: empty(),
            see_through: Vec::new(),
            targets: None,
            readback: None,
        }
    }

    /// The adapter in use, for the status line and for reports.
    pub fn adapter(&self) -> &str {
        &self.adapter
    }

    /// Samples per pixel (1 when the adapter has no multisampling for the format).
    pub fn samples(&self) -> u32 {
        self.samples
    }

    fn check_size(&self, width: u32, height: u32) -> Result<(), RenderError> {
        let max = self.device.limits().max_texture_dimension_2d;
        if width == 0 || height == 0 || width > max || height > max {
            return Err(RenderError::Size { width, height, max });
        }
        Ok(())
    }

    fn texture(
        &self,
        label: &str,
        (width, height): (u32, u32),
        format: wgpu::TextureFormat,
        samples: u32,
        usage: wgpu::TextureUsages,
    ) -> wgpu::Texture {
        self.device.create_texture(&wgpu::TextureDescriptor {
            label: Some(label),
            size: wgpu::Extent3d {
                width,
                height,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: samples,
            dimension: wgpu::TextureDimension::D2,
            format,
            usage,
            view_formats: &[],
            texture_binding_view_dimension: None,
        })
    }

    fn ensure_targets(&mut self, width: u32, height: u32) {
        if self
            .targets
            .as_ref()
            .is_some_and(|t| (t.width, t.height) == (width, height))
        {
            return;
        }
        let attachment = wgpu::TextureUsages::RENDER_ATTACHMENT;
        let size = (width, height);
        let msaa = (self.samples > 1).then(|| {
            self.texture("msaa", size, self.format, self.samples, attachment)
                .create_view(&Default::default())
        });
        let depth = self
            .texture("depth", size, DEPTH, self.samples, attachment)
            .create_view(&Default::default());
        self.targets = Some(Targets {
            width,
            height,
            msaa,
            depth,
        });
    }

    fn ensure_readback(&mut self, width: u32, height: u32) {
        if self
            .readback
            .as_ref()
            .is_some_and(|r| (r.width, r.height) == (width, height))
        {
            return;
        }
        let usage = wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC;
        let frame = self.texture("frame", (width, height), self.format, 1, usage);
        let align = wgpu::COPY_BYTES_PER_ROW_ALIGNMENT;
        let padded_row = (width * 4).div_ceil(align) * align;
        let buffer = self.device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("readback"),
            size: padded_row as u64 * height as u64,
            usage: wgpu::BufferUsages::MAP_READ | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        self.readback = Some(Readback {
            width,
            height,
            frame,
            buffer,
            padded_row,
        });
    }

    fn upload(
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        into: &mut Instances,
        parts: &[Instance],
    ) {
        into.count = parts.len() as u32;
        if parts.is_empty() {
            return;
        }
        if into.capacity < parts.len() {
            into.capacity = parts.len().next_power_of_two();
            into.buffer = Some(device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("parts"),
                size: (into.capacity * INSTANCE_BYTES) as u64,
                usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            }));
        }
        let mut bytes = Vec::with_capacity(parts.len() * INSTANCE_BYTES);
        parts.iter().for_each(|p| p.write(&mut bytes));
        queue.write_buffer(into.buffer.as_ref().expect("allocated above"), 0, &bytes);
    }

    fn write_globals(&self, camera: &Camera, aspect: f32, module_width: f32) {
        let ground = (camera.distance * GROUND_PER_DISTANCE).max(GROUND_MIN);
        let sun = SUN.normalize();
        let sky = linear(rgba(SKY, 1.0));
        let eye = camera.eye();
        let mut bytes = Vec::with_capacity(GLOBALS_BYTES);
        let floats = camera
            .view_proj(aspect)
            .to_cols_array()
            .into_iter()
            .chain([eye.x, eye.y, eye.z, 1.0])
            .chain([sun.x, sun.y, sun.z, 0.0])
            .chain([camera.target.x, camera.target.z, ground, module_width])
            .chain(sky)
            .chain([
                if self.encodes_in_shader() { 1.0 } else { 0.0 },
                0.0,
                0.0,
                0.0,
            ]);
        floats.for_each(|f| bytes.extend_from_slice(&f.to_le_bytes()));
        debug_assert_eq!(bytes.len(), GLOBALS_BYTES);
        self.queue.write_buffer(&self.globals, 0, &bytes);
    }

    /// Whether the target stores colours as given (not an sRGB format), so the shader applies
    /// the sRGB curve itself. A host such as WGPUI composites its textures as stored bytes
    /// into a non-sRGB swapchain; an sRGB texture there is decoded on sampling and comes out
    /// too dark (seen in the WGPUI spike, 2026-12-10).
    fn encodes_in_shader(&self) -> bool {
        self.format == self.format.remove_srgb_suffix()
    }

    /// The clear colour, in the space the target stores.
    fn clear_color(&self) -> wgpu::Color {
        let sky = if self.encodes_in_shader() {
            rgba(SKY, 1.0)
        } else {
            linear(rgba(SKY, 1.0))
        };
        wgpu::Color {
            r: sky[0] as f64,
            g: sky[1] as f64,
            b: sky[2] as f64,
            a: 1.0,
        }
    }

    /// The bind group of the globals and an atlas uploaded with all its mip levels.
    fn bind_atlas(
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        layout: &wgpu::BindGroupLayout,
        globals: &wgpu::Buffer,
        sampler: &wgpu::Sampler,
        atlas: &Atlas,
    ) -> wgpu::BindGroup {
        let layers = atlas.len().max(1) as u32;
        let levels = TEXTURE_SIZE.ilog2() + 1;
        let texture = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("atlas"),
            size: wgpu::Extent3d {
                width: TEXTURE_SIZE,
                height: TEXTURE_SIZE,
                depth_or_array_layers: layers,
            },
            mip_level_count: levels,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            // The game's PNGs are sRGB; sampling gives linear light, as the shader works in.
            format: wgpu::TextureFormat::Rgba8UnormSrgb,
            usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
            view_formats: &[],
            texture_binding_view_dimension: Some(wgpu::TextureViewDimension::D2Array),
        });
        for layer in 0..atlas.len() {
            for (level, pixels) in atlas.mips(layer).iter().enumerate() {
                let side = TEXTURE_SIZE >> level;
                queue.write_texture(
                    wgpu::TexelCopyTextureInfo {
                        texture: &texture,
                        mip_level: level as u32,
                        origin: wgpu::Origin3d {
                            x: 0,
                            y: 0,
                            z: layer as u32,
                        },
                        aspect: wgpu::TextureAspect::All,
                    },
                    pixels,
                    wgpu::TexelCopyBufferLayout {
                        offset: 0,
                        bytes_per_row: Some(side * 4),
                        rows_per_image: Some(side),
                    },
                    wgpu::Extent3d {
                        width: side,
                        height: side,
                        depth_or_array_layers: 1,
                    },
                );
            }
        }
        let view = texture.create_view(&wgpu::TextureViewDescriptor {
            dimension: Some(wgpu::TextureViewDimension::D2Array),
            ..Default::default()
        });
        device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("globals"),
            layout,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: globals.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::TextureView(&view),
                },
                wgpu::BindGroupEntry {
                    binding: 2,
                    resource: wgpu::BindingResource::Sampler(sampler),
                },
            ],
        })
    }

    /// Use these block textures from now on. Parts name their layers in their [`crate::Skin`].
    pub fn set_atlas(&mut self, atlas: &Atlas) {
        self.bind_group = Self::bind_atlas(
            &self.device,
            &self.queue,
            &self.bind_layout,
            &self.globals,
            &self.sampler,
            atlas,
        );
        self.atlas_layers = atlas.len();
    }

    /// Layers of the atlas in use (0 before [`Renderer::set_atlas`]).
    pub fn atlas_layers(&self) -> usize {
        self.atlas_layers
    }

    /// Make `scene` the one drawn from now on. The solid parts go to the GPU here, once, so a
    /// frame that only moves the camera sends nothing but the camera.
    pub fn set_scene(&mut self, scene: &Scene) {
        Self::upload(
            &self.device,
            &self.queue,
            &mut self.opaque_parts,
            &scene.opaque,
        );
        self.see_through = scene.translucent.clone();
    }

    /// [`Renderer::set_scene`], then [`Renderer::draw`].
    pub fn render(
        &mut self,
        scene: &Scene,
        camera: &Camera,
        module_width: f32,
        width: u32,
        height: u32,
    ) -> Result<Image, RenderError> {
        self.set_scene(scene);
        self.draw(camera, module_width, width, height)
    }

    /// Record the scene through `camera` into `target`, a single-sample texture view of the
    /// renderer's format and `width`×`height`. `module_width` spaces the ground's grid.
    fn encode(
        &mut self,
        target: &wgpu::TextureView,
        camera: &Camera,
        module_width: f32,
        (width, height): (u32, u32),
    ) -> wgpu::CommandEncoder {
        self.ensure_targets(width, height);
        self.write_globals(camera, width as f32 / height as f32, module_width);
        // See-through parts are drawn far to near, so the nearer ones blend over the farther.
        let eye = camera.eye();
        let mut translucent = std::mem::take(&mut self.see_through);
        translucent.sort_by(|a, b| {
            b.centre()
                .distance_squared(eye)
                .total_cmp(&a.centre().distance_squared(eye))
        });
        Self::upload(
            &self.device,
            &self.queue,
            &mut self.translucent_parts,
            &translucent,
        );
        self.see_through = translucent;

        let targets = self.targets.as_ref().expect("made above");
        let clear = self.clear_color();
        let (view, resolve_target) = match &targets.msaa {
            Some(msaa) => (msaa, Some(target)),
            None => (target, None),
        };
        let mut encoder = self.device.create_command_encoder(&Default::default());
        {
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("scene"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view,
                    depth_slice: None,
                    resolve_target,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(clear),
                        store: wgpu::StoreOp::Store,
                    },
                })],
                depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                    view: &targets.depth,
                    depth_ops: Some(wgpu::Operations {
                        load: wgpu::LoadOp::Clear(1.0),
                        store: wgpu::StoreOp::Discard,
                    }),
                    stencil_ops: None,
                }),
                timestamp_writes: None,
                occlusion_query_set: None,
                multiview_mask: None,
            });
            pass.set_bind_group(0, &self.bind_group, &[]);
            pass.set_pipeline(&self.ground);
            pass.draw(0..6, 0..1);
            for (pipeline, parts) in [
                (&self.opaque, &self.opaque_parts),
                (&self.translucent, &self.translucent_parts),
            ] {
                if let (Some(buffer), true) = (&parts.buffer, parts.count > 0) {
                    pass.set_pipeline(pipeline);
                    pass.set_vertex_buffer(0, buffer.slice(..));
                    pass.draw(0..36, 0..parts.count);
                }
            }
        }
        encoder
    }

    /// Draw the current scene into a host's texture view (`width`×`height`, single-sample, of
    /// the format given to [`Renderer::with_device`]) and submit. Nothing leaves the GPU.
    pub fn draw_into(
        &mut self,
        target: &wgpu::TextureView,
        camera: &Camera,
        module_width: f32,
        width: u32,
        height: u32,
    ) -> Result<(), RenderError> {
        self.check_size(width, height)?;
        let encoder = self.encode(target, camera, module_width, (width, height));
        self.queue.submit([encoder.finish()]);
        Ok(())
    }

    /// Draw the current scene through `camera` into a `width`×`height` frame of the renderer's
    /// own and read it back. `module_width` spaces the ground's module grid.
    pub fn draw(
        &mut self,
        camera: &Camera,
        module_width: f32,
        width: u32,
        height: u32,
    ) -> Result<Image, RenderError> {
        if !self.owns_device {
            return Err(RenderError::NoReadback);
        }
        self.check_size(width, height)?;
        self.ensure_readback(width, height);
        let frame_view = {
            let readback = self.readback.as_ref().expect("made above");
            readback.frame.create_view(&Default::default())
        };
        let mut encoder = self.encode(&frame_view, camera, module_width, (width, height));
        let readback = self.readback.as_ref().expect("made above");
        encoder.copy_texture_to_buffer(
            wgpu::TexelCopyTextureInfo {
                texture: &readback.frame,
                mip_level: 0,
                origin: wgpu::Origin3d::ZERO,
                aspect: wgpu::TextureAspect::All,
            },
            wgpu::TexelCopyBufferInfo {
                buffer: &readback.buffer,
                layout: wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(readback.padded_row),
                    rows_per_image: Some(height),
                },
            },
            wgpu::Extent3d {
                width,
                height,
                depth_or_array_layers: 1,
            },
        );
        self.queue.submit([encoder.finish()]);

        let (done, ready) = mpsc::channel();
        readback
            .buffer
            .map_async(wgpu::MapMode::Read, .., move |result| {
                let _ = done.send(result);
            });
        self.device
            .poll(wgpu::PollType::wait_indefinitely())
            .map_err(|e| RenderError::Readback(e.to_string()))?;
        ready
            .recv()
            .map_err(|e| RenderError::Readback(e.to_string()))?
            .map_err(|e| RenderError::Readback(e.to_string()))?;
        let row = (width * 4) as usize;
        let mut bgra = Vec::with_capacity(row * height as usize);
        {
            let mapped = readback
                .buffer
                .get_mapped_range(..)
                .map_err(|e| RenderError::Readback(e.to_string()))?;
            for line in mapped.chunks_exact(readback.padded_row as usize) {
                bgra.extend_from_slice(&line[..row]);
            }
        }
        readback.buffer.unmap();
        Ok(Image {
            width,
            height,
            bgra,
        })
    }
}
