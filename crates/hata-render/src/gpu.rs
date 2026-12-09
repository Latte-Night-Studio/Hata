use std::fmt;
use std::sync::mpsc;

use glam::Vec3;

use crate::scene::{INSTANCE_BYTES, Instance, linear, rgba};
use crate::{Camera, Scene};

/// The texture format of a frame: what GPUI's images hold (BGRA), stored as sRGB.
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
const GLOBALS_BYTES: usize = 16 * 4 + 4 * 16;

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
        }
    }
}

impl std::error::Error for RenderError {}

/// Textures of one frame size.
struct Targets {
    width: u32,
    height: u32,
    msaa: Option<wgpu::TextureView>,
    depth: wgpu::TextureView,
    resolve: wgpu::Texture,
    readback: wgpu::Buffer,
    padded_row: u32,
}

/// A growable vertex buffer of instances.
struct Instances {
    buffer: Option<wgpu::Buffer>,
    capacity: usize,
    count: u32,
}

/// Draws scenes offscreen and hands back the pixels.
pub struct Renderer {
    device: wgpu::Device,
    queue: wgpu::Queue,
    adapter: String,
    samples: u32,
    globals: wgpu::Buffer,
    bind_group: wgpu::BindGroup,
    ground: wgpu::RenderPipeline,
    opaque: wgpu::RenderPipeline,
    translucent: wgpu::RenderPipeline,
    opaque_parts: Instances,
    translucent_parts: Instances,
    /// The see-through parts of the current scene, sorted again for every camera.
    see_through: Vec<Instance>,
    targets: Option<Targets>,
}

impl Renderer {
    /// Open the GPU without any window.
    pub fn new() -> Result<Self, RenderError> {
        pollster::block_on(Self::open())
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
        let info = adapter.get_info();
        let name = format!("{} ({:?})", info.name, info.backend);
        let samples = if adapter
            .get_texture_format_features(FORMAT)
            .flags
            .sample_count_supported(MSAA)
        {
            MSAA
        } else {
            1
        };
        let (device, queue) = adapter
            .request_device(&wgpu::DeviceDescriptor {
                label: Some("hata"),
                required_limits: wgpu::Limits::downlevel_defaults()
                    .using_resolution(adapter.limits()),
                ..Default::default()
            })
            .await
            .map_err(|e| RenderError::Device(e.to_string()))?;

        let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("scene"),
            source: wgpu::ShaderSource::Wgsl(include_str!("scene.wgsl").into()),
        });
        let layout_globals = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("globals"),
            entries: &[wgpu::BindGroupLayoutEntry {
                binding: 0,
                visibility: wgpu::ShaderStages::VERTEX_FRAGMENT,
                ty: wgpu::BindingType::Buffer {
                    ty: wgpu::BufferBindingType::Uniform,
                    has_dynamic_offset: false,
                    min_binding_size: None,
                },
                count: None,
            }],
        });
        let globals = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("globals"),
            size: GLOBALS_BYTES as u64,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let bind_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("globals"),
            layout: &layout_globals,
            entries: &[wgpu::BindGroupEntry {
                binding: 0,
                resource: globals.as_entire_binding(),
            }],
        });
        let layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("scene"),
            bind_group_layouts: &[Some(&layout_globals)],
            immediate_size: 0,
        });

        let part_attributes = wgpu::vertex_attr_array![
            0 => Float32x3, 1 => Float32x3, 2 => Float32x3, 3 => Float32x3, 4 => Float32x4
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
                        format: FORMAT,
                        blend,
                        write_mask: wgpu::ColorWrites::ALL,
                    })],
                }),
                multiview_mask: None,
                cache: None,
            })
        };
        let ground = pipeline("ground", "ground_vs", "ground_fs", &[], None, None, true);
        let opaque = pipeline(
            "opaque",
            "part_vs",
            "part_fs",
            &part_buffers,
            Some(wgpu::Face::Back),
            None,
            true,
        );
        let translucent = pipeline(
            "translucent",
            "part_vs",
            "part_fs",
            &part_buffers,
            Some(wgpu::Face::Back),
            Some(wgpu::BlendState::ALPHA_BLENDING),
            false,
        );
        let empty = || Instances {
            buffer: None,
            capacity: 0,
            count: 0,
        };
        Ok(Renderer {
            device,
            queue,
            adapter: name,
            samples,
            globals,
            bind_group,
            ground,
            opaque,
            translucent,
            opaque_parts: empty(),
            translucent_parts: empty(),
            see_through: Vec::new(),
            targets: None,
        })
    }

    /// The adapter in use, for the status line and for reports.
    pub fn adapter(&self) -> &str {
        &self.adapter
    }

    /// Samples per pixel (1 when the adapter has no multisampling for the format).
    pub fn samples(&self) -> u32 {
        self.samples
    }

    fn targets(&mut self, width: u32, height: u32) -> Result<&Targets, RenderError> {
        let max = self.device.limits().max_texture_dimension_2d;
        if width == 0 || height == 0 || width > max || height > max {
            return Err(RenderError::Size { width, height, max });
        }
        let fits = self
            .targets
            .as_ref()
            .is_some_and(|t| t.width == width && t.height == height);
        if !fits {
            let size = wgpu::Extent3d {
                width,
                height,
                depth_or_array_layers: 1,
            };
            let texture = |label: &str, format, samples, usage| {
                self.device.create_texture(&wgpu::TextureDescriptor {
                    label: Some(label),
                    size,
                    mip_level_count: 1,
                    sample_count: samples,
                    dimension: wgpu::TextureDimension::D2,
                    format,
                    usage,
                    view_formats: &[],
                    texture_binding_view_dimension: None,
                })
            };
            let attachment = wgpu::TextureUsages::RENDER_ATTACHMENT;
            let msaa = (self.samples > 1).then(|| {
                texture("msaa", FORMAT, self.samples, attachment).create_view(&Default::default())
            });
            let depth =
                texture("depth", DEPTH, self.samples, attachment).create_view(&Default::default());
            let resolve = texture(
                "frame",
                FORMAT,
                1,
                attachment | wgpu::TextureUsages::COPY_SRC,
            );
            let align = wgpu::COPY_BYTES_PER_ROW_ALIGNMENT;
            let padded_row = (width * 4).div_ceil(align) * align;
            let readback = self.device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("readback"),
                size: padded_row as u64 * height as u64,
                usage: wgpu::BufferUsages::MAP_READ | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            });
            self.targets = Some(Targets {
                width,
                height,
                msaa,
                depth,
                resolve,
                readback,
                padded_row,
            });
        }
        Ok(self.targets.as_ref().expect("made above"))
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
            .chain(sky);
        floats.for_each(|f| bytes.extend_from_slice(&f.to_le_bytes()));
        debug_assert_eq!(bytes.len(), GLOBALS_BYTES);
        self.queue.write_buffer(&self.globals, 0, &bytes);
    }

    /// Make `scene` the one drawn by [`Renderer::draw`]. The solid parts go to the GPU here,
    /// once, so a frame that only moves the camera sends nothing but the camera.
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

    /// Draw the current scene through `camera` into a `width`×`height` frame and read it back.
    /// `module_width` spaces the ground's module grid.
    pub fn draw(
        &mut self,
        camera: &Camera,
        module_width: f32,
        width: u32,
        height: u32,
    ) -> Result<Image, RenderError> {
        self.targets(width, height)?;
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
        let frame_view = targets.resolve.create_view(&Default::default());
        let sky = linear(rgba(SKY, 1.0));
        let clear = wgpu::Color {
            r: sky[0] as f64,
            g: sky[1] as f64,
            b: sky[2] as f64,
            a: 1.0,
        };
        let (view, resolve_target) = match &targets.msaa {
            Some(msaa) => (msaa, Some(&frame_view)),
            None => (&frame_view, None),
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
        encoder.copy_texture_to_buffer(
            wgpu::TexelCopyTextureInfo {
                texture: &targets.resolve,
                mip_level: 0,
                origin: wgpu::Origin3d::ZERO,
                aspect: wgpu::TextureAspect::All,
            },
            wgpu::TexelCopyBufferInfo {
                buffer: &targets.readback,
                layout: wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(targets.padded_row),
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
        targets
            .readback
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
            let mapped = targets
                .readback
                .get_mapped_range(..)
                .map_err(|e| RenderError::Readback(e.to_string()))?;
            for line in mapped.chunks_exact(targets.padded_row as usize) {
                bgra.extend_from_slice(&line[..row]);
            }
        }
        targets.readback.unmap();
        Ok(Image {
            width,
            height,
            bgra,
        })
    }
}
