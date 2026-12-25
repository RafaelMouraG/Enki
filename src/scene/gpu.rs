//! Draws the scene with wgpu. One frame is:
//!
//! 1. `soften`: light shafts (`beams`) out of the caustics and a `blur` of the
//!    scene, for glow and calm pages. Both use what the previous frame left
//! 2. `caustics`: a grid of light rays lands on the wall (additive)
//! 3. `tank`: wall, digits, water and surface, in HDR, then `particles` and beads
//! 4. `present`: tone, grain and encoding, to whatever the caller provides
//!
//! Everything in `soften` fits in one compute pass. That matters: on Metal, wgpu
//! spends two command buffers on every pass, and those cost more CPU time than
//! everything else here put together. For the same reason data travels in the
//! frame's own commands, through buffers that are used over and over.

use std::{
    cell::Cell,
    sync::{Arc, OnceLock},
};

use bytemuck::{Pod, Zeroable};
use half::f16;
use wgpu::util::{DeviceExt as _, StagingBelt};

use super::{
    beads::MAX_BEADS,
    glass::{Pane, MAX_PANES},
    glyphs, nav,
    sim::{Kind, Simulation, COLUMNS, MAX_PARTICLES, SLOTS},
    Quality,
};

/// Columns and rows of light rays: full detail, less of it, and the same
/// density for a small window.
const GRIDS: [[u32; 2]; 3] = [[208, 150], [140, 100], [84, 40]];
const HDR: wgpu::TextureFormat = wgpu::TextureFormat::Rgba16Float;
const BACKDROP: wgpu::TextureFormat = wgpu::TextureFormat::Bgra8UnormSrgb;
const BLUR_LEVELS: usize = 5;
/// Smaller levels of the background that a reflection in the water needs. Only a
/// background on its way in or out gets softer than that.
const REFLECTED_LEVELS: usize = 3;
/// Rays bunch up into slivers thinner than a pixel.
const LIGHT_SAMPLES: u32 = 4;
/// Comes after the kinds of particles in the shader.
const BEAD: f32 = 4.0;
/// The water in front of the wall, as a share of the distance to it.
const PERSPECTIVE: f32 = 0.055;

pub struct Gpu {
    /// Makes surfaces for windows, which only macOS uses.
    #[cfg_attr(not(target_os = "macos"), allow(dead_code))]
    pub instance: wgpu::Instance,
    pub device: wgpu::Device,
    pub queue: wgpu::Queue,
}

impl Gpu {
    /// The shared device, or `None` when this machine has no usable GPU.
    pub fn get() -> Option<Arc<Gpu>> {
        static GPU: OnceLock<Option<Arc<Gpu>>> = OnceLock::new();
        GPU.get_or_init(|| match Self::open() {
            Ok(gpu) => Some(Arc::new(gpu)),
            Err(err) => {
                log::warn!("no GPU for the water scene: {err:#}");
                None
            }
        })
        .clone()
    }

    fn open() -> anyhow::Result<Gpu> {
        let instance = wgpu::Instance::new(wgpu::InstanceDescriptor::new_without_display_handle());
        let adapter = pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions {
            power_preference: wgpu::PowerPreference::LowPower,
            ..Default::default()
        }))?;
        let info = adapter.get_info();
        log::info!("water drawn by {} ({:?})", info.name, info.backend);
        // Emulated on the processor, the water would keep every core busy.
        let emulated = info.device_type == wgpu::DeviceType::Cpu;
        let wanted = std::env::var_os("ENKI_DEBUG_SCENE_SOFTWARE").is_some();
        if emulated && !(cfg!(debug_assertions) && wanted) {
            anyhow::bail!("{} isn't a real one", info.name);
        }
        let limits = wgpu::Limits::downlevel_defaults().using_resolution(adapter.limits());
        let (device, queue) =
            pollster::block_on(adapter.request_device(&wgpu::DeviceDescriptor {
                label: Some("enki scene"),
                required_limits: limits,
                ..Default::default()
            }))?;
        // The default handler aborts the app; a glitch in the scene shouldn't.
        device.on_uncaptured_error(Arc::new(|err| log::error!("scene: {err}")));
        Ok(Gpu {
            instance,
            device,
            queue,
        })
    }
}

#[repr(C)]
#[derive(Clone, Copy, Default, Pod, Zeroable)]
struct FrameData {
    view: [f32; 4],
    water: [f32; 4],
    state: [f32; 4],
    backdrop: [f32; 4],
    backdrop_info: [f32; 4],
    backdrop_was: [f32; 4],
    fade: [f32; 4],
    drift: [f32; 4],
    phases: [f32; 8],
    air_top: [f32; 4],
    air_low: [f32; 4],
    shallow: [f32; 4],
    mid: [f32; 4],
    deep: [f32; 4],
    glow: [f32; 4],
    ink: [f32; 4],
    ink_wet: [f32; 4],
    scrim: [f32; 4],
    digits: [f32; 4],
    gauge: [f32; 4],
    pointer: [f32; 4],
    misc: [f32; 4],
    nav_bar: [f32; 4],
    nav_look: [f32; 4],
    nav_lens: [f32; 4],
    nav_state: [f32; 4],
    nav_light: [f32; 4],
    nav_items: [[f32; 4]; nav::ITEMS],
    song: [f32; 4],
    song_flow: [f32; 4],
    song_lit: [f32; 4],
    song_shallow: [f32; 4],
    song_mid: [f32; 4],
    song_deep: [f32; 4],
    song_veins: [f32; 4],
    slots: [[f32; 4]; SLOTS],
    slot_extra: [[f32; 4]; SLOTS],
}

#[repr(C)]
#[derive(Clone, Copy, Default, Pod, Zeroable)]
struct Sprite {
    place: [f32; 4],
    shape: [f32; 4],
}

/// Shader sources. Debug builds read them from disk when they start, so a look
/// can be tuned without recompiling.
fn shader(name: &str) -> String {
    macro_rules! sources {
        ($($file:literal),*) => {
            match name {
                $($file => include_str!(concat!("shaders/", $file, ".wgsl")),)*
                _ => unreachable!("unknown shader {name}"),
            }
        };
    }
    let embedded = sources!(
        "common", "caustics", "beams", "water", "particles", "blur", "present", "glass", "song"
    );
    if cfg!(debug_assertions) {
        let path = format!("{}/src/scene/shaders/{name}.wgsl", env!("CARGO_MANIFEST_DIR"));
        return std::fs::read_to_string(path).unwrap_or_else(|_| embedded.to_string());
    }
    embedded.to_string()
}

/// Glass shows what the last pass makes of the scene, and one pane has a song in it.
const GLASS: [&str; 3] = ["present", "glass", "song"];

/// Textures that depend on the window size.
struct Targets {
    size: (u32, u32),
    quality: Quality,
    /// The samples behind `caustics`; tile memory only, where there is such a thing.
    rays: wgpu::TextureView,
    caustics: wgpu::TextureView,
    caustics_width: u32,
    scene: wgpu::TextureView,
    beams: [Smear; 2],
    shrink: Vec<Smear>,
    grow: Vec<Smear>,
    tank_bind: wgpu::BindGroup,
    present_bind: wgpu::BindGroup,
}

/// One texture filtered into another by a compute shader.
struct Smear {
    textures: wgpu::BindGroup,
    size: (u32, u32),
}

/// What the wall shows.
pub enum Backdrop<'a> {
    Plain,
    /// Tightly packed BGRA.
    Image {
        bgra: &'a [u8],
        width: u32,
        height: u32,
    },
    /// Nothing: whatever is under the scene shows through.
    SeeThrough,
}

struct BackdropTexture {
    texture: wgpu::Texture,
    size: (u32, u32),
    /// Each smaller level, with the one it's made from.
    mips: Vec<(wgpu::TextureView, wgpu::BindGroup)>,
    /// The smaller levels are of an older picture.
    stale: Cell<bool>,
}

pub struct Renderer {
    gpu: Arc<Gpu>,
    frame: wgpu::Buffer,
    waves: wgpu::Texture,
    waves_view: wgpu::TextureView,
    glyphs_view: wgpu::TextureView,
    sampler: wgpu::Sampler,
    grids: [wgpu::Buffer; 3],
    sprites: wgpu::Buffer,
    sprites_bind: wgpu::BindGroup,
    panes: wgpu::Buffer,
    panes_bind: wgpu::BindGroup,
    base_layout: wgpu::BindGroupLayout,
    one_texture: wgpu::BindGroupLayout,
    two_textures: wgpu::BindGroupLayout,
    smear_layout: wgpu::BindGroupLayout,
    base_bind: wgpu::BindGroup,
    /// The same without a background image.
    bare_bind: wgpu::BindGroup,
    backdrop: Option<BackdropTexture>,
    /// The background that is on its way out.
    leaving: Option<BackdropTexture>,
    see_through: bool,
    /// A 1x1 stand-in while there's no background image.
    blank: wgpu::TextureView,
    caustics: wgpu::RenderPipeline,
    beams: [wgpu::ComputePipeline; 2],
    tank: wgpu::RenderPipeline,
    particles: wgpu::RenderPipeline,
    shrink: wgpu::ComputePipeline,
    grow: wgpu::ComputePipeline,
    mip: wgpu::RenderPipeline,
    present: wgpu::RenderPipeline,
    glass: wgpu::RenderPipeline,
    nav: wgpu::RenderPipeline,
    targets: Option<Targets>,
    frames: u32,
    /// Carries what changes in every frame.
    data: StagingBelt,
    /// Carries the pictures of an animated background.
    pictures: StagingBelt,
    /// Commands the next frame starts with.
    waiting: Option<wgpu::CommandEncoder>,
}

/// Passes that use the shared bindings.
const STAGES: wgpu::ShaderStages =
    wgpu::ShaderStages::VERTEX_FRAGMENT.union(wgpu::ShaderStages::COMPUTE);

fn texture_entry(binding: u32, dimension: wgpu::TextureViewDimension) -> wgpu::BindGroupLayoutEntry {
    wgpu::BindGroupLayoutEntry {
        binding,
        visibility: STAGES,
        ty: wgpu::BindingType::Texture {
            sample_type: wgpu::TextureSampleType::Float { filterable: true },
            view_dimension: dimension,
            multisampled: false,
        },
        count: None,
    }
}

fn bind_views(
    device: &wgpu::Device,
    layout: &wgpu::BindGroupLayout,
    views: &[&wgpu::TextureView],
) -> wgpu::BindGroup {
    let entries: Vec<_> = views
        .iter()
        .enumerate()
        .map(|(ix, view)| wgpu::BindGroupEntry {
            binding: ix as u32,
            resource: wgpu::BindingResource::TextureView(view),
        })
        .collect();
    device.create_bind_group(&wgpu::BindGroupDescriptor {
        label: None,
        layout,
        entries: &entries,
    })
}

impl Renderer {
    pub fn new(gpu: Arc<Gpu>, output: wgpu::TextureFormat) -> Self {
        let device = &gpu.device;
        let flat = wgpu::TextureViewDimension::D2;
        let base_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("base"),
            entries: &[
                wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: STAGES,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Uniform,
                        has_dynamic_offset: false,
                        min_binding_size: None,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 1,
                    visibility: STAGES,
                    ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                    count: None,
                },
                texture_entry(2, flat),
                texture_entry(3, wgpu::TextureViewDimension::D2Array),
                texture_entry(4, flat),
                texture_entry(5, flat),
            ],
        });
        let one_texture = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("one texture"),
            entries: &[texture_entry(0, flat)],
        });
        let two_textures = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("two textures"),
            entries: &[texture_entry(0, flat), texture_entry(1, flat)],
        });
        let smear_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("smear"),
            entries: &[
                texture_entry(0, flat),
                wgpu::BindGroupLayoutEntry {
                    binding: 1,
                    visibility: wgpu::ShaderStages::COMPUTE,
                    ty: wgpu::BindingType::StorageTexture {
                        access: wgpu::StorageTextureAccess::WriteOnly,
                        format: HDR,
                        view_dimension: flat,
                    },
                    count: None,
                },
            ],
        });
        let list_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("list"),
            entries: &[wgpu::BindGroupLayoutEntry {
                binding: 0,
                visibility: wgpu::ShaderStages::VERTEX_FRAGMENT,
                ty: wgpu::BindingType::Buffer {
                    ty: wgpu::BufferBindingType::Storage { read_only: true },
                    has_dynamic_offset: false,
                    min_binding_size: None,
                },
                count: None,
            }],
        });

        let additive = wgpu::BlendComponent {
            src_factor: wgpu::BlendFactor::One,
            dst_factor: wgpu::BlendFactor::One,
            operation: wgpu::BlendOperation::Add,
        };
        let add = wgpu::BlendState {
            color: additive,
            alpha: additive,
        };
        let pipeline = |file: &str,
                        vertex: &str,
                        fragment: &str,
                        extra: &[&wgpu::BindGroupLayout],
                        format: wgpu::TextureFormat,
                        blend: Option<wgpu::BlendState>,
                        topology: wgpu::PrimitiveTopology| {
            let source = shader("common")
                + &if file == "glass" { GLASS.map(shader).concat() } else { shader(file) };
            let module = device.create_shader_module(wgpu::ShaderModuleDescriptor {
                label: Some(file),
                source: wgpu::ShaderSource::Wgsl(source.into()),
            });
            let mut layouts = vec![Some(&base_layout)];
            layouts.extend(extra.iter().copied().map(Some));
            let layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
                label: Some(file),
                bind_group_layouts: &layouts,
                immediate_size: 0,
            });
            device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some(fragment),
                layout: Some(&layout),
                vertex: wgpu::VertexState {
                    module: &module,
                    entry_point: Some(vertex),
                    compilation_options: Default::default(),
                    buffers: &[],
                },
                primitive: wgpu::PrimitiveState {
                    topology,
                    ..Default::default()
                },
                depth_stencil: None,
                multisample: wgpu::MultisampleState {
                    count: if file == "caustics" { LIGHT_SAMPLES } else { 1 },
                    ..Default::default()
                },
                fragment: Some(wgpu::FragmentState {
                    module: &module,
                    entry_point: Some(fragment),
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
        let compute = |file: &str, entry: &str| {
            let source = shader("common") + &shader(file);
            let module = device.create_shader_module(wgpu::ShaderModuleDescriptor {
                label: Some(file),
                source: wgpu::ShaderSource::Wgsl(source.into()),
            });
            let layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
                label: Some(file),
                bind_group_layouts: &[Some(&base_layout), Some(&smear_layout)],
                immediate_size: 0,
            });
            device.create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
                label: Some(entry),
                layout: Some(&layout),
                module: &module,
                entry_point: Some(entry),
                compilation_options: Default::default(),
                cache: None,
            })
        };
        let list = wgpu::PrimitiveTopology::TriangleList;
        let strip = wgpu::PrimitiveTopology::TriangleStrip;
        let over = Some(wgpu::BlendState::PREMULTIPLIED_ALPHA_BLENDING);
        let caustics = pipeline("caustics", "ray", "light", &[], HDR, Some(add), list);
        let beams = ["short_beams", "long_beams"].map(|name| compute("beams", name));
        let two = [&two_textures];
        let tank = pipeline("water", "fullscreen", "tank", &two, HDR, None, list);
        let particles = pipeline("particles", "sprite", "spark", &[&list_layout], HDR, over, strip);
        let shrink = compute("blur", "shrink");
        let grow = compute("blur", "grow");
        let mip = pipeline("blur", "fullscreen", "mip", &[&one_texture], BACKDROP, None, list);
        let present = pipeline("present", "fullscreen", "present", &two, output, None, list);
        let lists = [&two_textures, &list_layout];
        let glass = pipeline("glass", "pane", "glass", &lists, output, over, strip);
        let nav = pipeline("glass", "bar", "nav", &lists, output, over, strip);

        let frame = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("frame"),
            size: size_of::<FrameData>() as u64,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        // Things to draw in one go, each with its own values.
        let things = |label: &str, size: usize| {
            let buffer = device.create_buffer(&wgpu::BufferDescriptor {
                label: Some(label),
                size: size as u64,
                usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            });
            let bind = device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some(label),
                layout: &list_layout,
                entries: &[wgpu::BindGroupEntry {
                    binding: 0,
                    resource: buffer.as_entire_binding(),
                }],
            });
            (buffer, bind)
        };
        let (sprites, sprites_bind) =
            things("particles", size_of::<Sprite>() * (MAX_BEADS + MAX_PARTICLES));
        let (panes, panes_bind) = things("glass", size_of::<Pane>() * MAX_PANES);
        let sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("clamped"),
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            mipmap_filter: wgpu::MipmapFilterMode::Linear,
            ..Default::default()
        });
        let grids = GRIDS.map(|size| {
            device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
                label: Some("ray grid"),
                contents: bytemuck::cast_slice(&grid_indices(size)),
                usage: wgpu::BufferUsages::INDEX,
            })
        });

        let waves = device.create_texture(&texture("waterline", extent(COLUMNS as u32, 1, 1), 1, HDR, wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST));
        let fields = glyphs::distance_fields();
        let glyph_atlas = device.create_texture_with_data(
            &gpu.queue,
            &texture("digits", extent(
                    glyphs::CELL_WIDTH,
                    glyphs::CELL_HEIGHT,
                    glyphs::GLYPHS * glyphs::WEIGHTS,
                ), 1, wgpu::TextureFormat::R16Float, wgpu::TextureUsages::TEXTURE_BINDING),
            wgpu::util::TextureDataOrder::LayerMajor,
            bytemuck::cast_slice(&fields),
        );
        let blank = device
            .create_texture_with_data(
                &gpu.queue,
                &texture("blank", extent(1, 1, 1), 1, BACKDROP, wgpu::TextureUsages::TEXTURE_BINDING),
                wgpu::util::TextureDataOrder::LayerMajor,
                &[0, 0, 0, 255],
            )
            .create_view(&Default::default());
        let waves_view = waves.create_view(&Default::default());
        let glyphs_view = glyph_atlas.create_view(&wgpu::TextureViewDescriptor {
            dimension: Some(wgpu::TextureViewDimension::D2Array),
            ..Default::default()
        });
        let bare_bind = base_bind_group(
            device,
            &base_layout,
            &frame,
            &sampler,
            [&waves_view, &glyphs_view, &blank, &blank],
        );
        Self {
            frame,
            waves,
            waves_view,
            glyphs_view,
            sampler,
            grids,
            sprites,
            sprites_bind,
            panes,
            panes_bind,
            base_layout,
            one_texture,
            two_textures,
            smear_layout,
            base_bind: bare_bind.clone(),
            bare_bind,
            backdrop: None,
            leaving: None,
            see_through: false,
            blank,
            caustics,
            beams,
            tank,
            particles,
            shrink,
            grow,
            mip,
            present,
            glass,
            nav,
            targets: None,
            frames: 0,
            data: StagingBelt::new(gpu.device.clone(), 32 << 10),
            pictures: StagingBelt::new(gpu.device.clone(), 1),
            waiting: None,
            gpu,
        }
    }

    pub fn see_through(&self) -> bool {
        self.see_through
    }

    /// Keeps the current background around, to blend it into the next one.
    pub fn retire_backdrop(&mut self) {
        self.leaving = self.backdrop.take();
        // A picture that wasn't drawn yet still needs its buffer unmapped.
        self.pictures.finish();
        self.pictures = StagingBelt::new(self.gpu.device.clone(), 1);
    }

    pub fn set_backdrop(&mut self, backdrop: Backdrop) {
        self.see_through = matches!(backdrop, Backdrop::SeeThrough);
        let Backdrop::Image {
            bgra: pixels,
            width,
            height,
        } = backdrop
        else {
            self.backdrop = None;
            self.rebind();
            return;
        };
        if width == 0 || height == 0 || pixels.len() < (width * height * 4) as usize {
            return;
        }
        let pixels = &pixels[..(width * height * 4) as usize];
        if let Some(backdrop) = self.backdrop.as_ref().filter(|b| b.size == (width, height)) {
            // While nothing is drawn, pictures would only pile up.
            if !backdrop.stale.replace(true) {
                let commands = self.waiting.get_or_insert_with(|| commands(&self.gpu));
                send_pixels(&mut self.pictures, commands, &backdrop.texture, width * 4, pixels);
            }
        } else {
            let levels = (width.max(height).ilog2() + 1).min(7);
            let texture = self.gpu.device.create_texture(&texture("backdrop", extent(width, height, 1), levels, BACKDROP, wgpu::TextureUsages::TEXTURE_BINDING
                    | wgpu::TextureUsages::COPY_DST
                    | wgpu::TextureUsages::RENDER_ATTACHMENT));
            let view = |level: u32| {
                texture.create_view(&wgpu::TextureViewDescriptor {
                    base_mip_level: level,
                    mip_level_count: Some(1),
                    ..Default::default()
                })
            };
            let source = |level| bind_views(&self.gpu.device, &self.one_texture, &[&view(level)]);
            // Most backgrounds never change, so this one gets no buffer to keep.
            self.gpu.queue.write_texture(
                texture.as_image_copy(),
                pixels,
                wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(width * 4),
                    rows_per_image: None,
                },
                extent(width, height, 1),
            );
            self.backdrop = Some(BackdropTexture {
                mips: (1..levels).map(|n| (view(n), source(n - 1))).collect(),
                texture,
                size: (width, height),
                stale: Cell::new(true),
            });
            self.rebind();
        }
    }

    fn fill_mips(
        &self,
        encoder: &mut wgpu::CommandEncoder,
        backdrop: &BackdropTexture,
        levels: usize,
    ) {
        for (level, source) in backdrop.mips.iter().take(levels) {
            draw(encoder, "mips", (level, None), |pass| {
                pass.set_pipeline(&self.mip);
                // The usual base group binds the whole picture.
                pass.set_bind_group(0, &self.bare_bind, &[]);
                pass.set_bind_group(1, source, &[]);
                pass.draw(0..3, 0..1);
            });
        }
    }

    fn rebind(&mut self) {
        let view = |b: &Option<BackdropTexture>| {
            b.as_ref()
                .map(|b| b.texture.create_view(&Default::default()))
                .unwrap_or_else(|| self.blank.clone())
        };
        let (backdrop, leaving) = (view(&self.backdrop), view(&self.leaving));
        self.base_bind = base_bind_group(
            &self.gpu.device,
            &self.base_layout,
            &self.frame,
            &self.sampler,
            [&self.waves_view, &self.glyphs_view, &backdrop, &leaving],
        );
    }

    fn make_targets(&self, width: u32, height: u32, logical: (f32, f32), quality: Quality) -> Targets {
        let device = &self.gpu.device;
        let target = |label: &str, (w, h): (u32, u32), usage: wgpu::TextureUsages| {
            let usage = usage | wgpu::TextureUsages::TEXTURE_BINDING;
            device
                .create_texture(&texture(label, extent(w, h, 1), 1, HDR, usage))
                .create_view(&Default::default())
        };
        let detail = match quality {
            Quality::High => 1.25,
            Quality::Balanced => 0.9,
            Quality::Saver => 0.6,
        };
        let sized = |w: u32, h: u32| (w.max(1), h.max(1));
        let light = sized((logical.0 * detail) as u32, (logical.1 * detail) as u32);
        let drawn = wgpu::TextureUsages::RENDER_ATTACHMENT;
        let computed = wgpu::TextureUsages::STORAGE_BINDING;
        let caustics = target("caustics", light, drawn);
        let rays = device
            .create_texture(&wgpu::TextureDescriptor {
                sample_count: LIGHT_SAMPLES,
                ..texture(
                    "rays",
                    extent(light.0, light.1, 1),
                    1,
                    HDR,
                    drawn | wgpu::TextureUsages::TRANSIENT_ATTACHMENT,
                )
            })
            .create_view(&Default::default());
        let scene = target("scene", (width, height), drawn);
        let shaft = sized(light.0 / 3, light.1 / 3);
        let shafts = [(); 2].map(|_| target("beams", shaft, computed));
        let halves: Vec<_> = (1..=BLUR_LEVELS as u32)
            .map(|level| {
                let size = sized(width >> level, height >> level);
                (target("blur", size, computed), size)
            })
            .collect();
        let smear = |from, to, size| Smear {
            textures: bind_views(device, &self.smear_layout, &[from, to]),
            size,
        };
        let mut shrink = vec![smear(&scene, &halves[0].0, halves[0].1)];
        shrink.extend(halves.windows(2).map(|pair| smear(&pair[0].0, &pair[1].0, pair[1].1)));
        let grow = halves
            .windows(2)
            .rev()
            .map(|pair| smear(&pair[1].0, &pair[0].0, pair[0].1))
            .collect();
        Targets {
            size: (width, height),
            quality,
            tank_bind: bind_views(device, &self.two_textures, &[&caustics, &shafts[1]]),
            present_bind: bind_views(device, &self.two_textures, &[&scene, &halves[0].0]),
            beams: [
                smear(&caustics, &shafts[0], shaft),
                smear(&shafts[0], &shafts[1], shaft),
            ],
            shrink,
            grow,
            rays,
            caustics,
            caustics_width: light.0,
            scene,
        }
    }

    /// Returns how many sprites there are to draw.
    fn upload(
        &mut self,
        encoder: &mut wgpu::CommandEncoder,
        sim: &Simulation,
        caustic_texel: f32,
        grid: [u32; 2],
    ) -> u32 {
        let input = &sim.input;
        let width = input.width.max(1.0);

        // Waterline: front edge, back edge, slope.
        let heights = sim.waves.heights();
        let at = |ix: isize| heights[ix.clamp(0, COLUMNS as isize - 1) as usize];
        let step = width / COLUMNS as f32;
        let fronts: Vec<f32> = (-1..=COLUMNS as isize)
            .map(|ix| at(ix) + sim.ambient((ix as f32 + 0.5) * step))
            .collect();
        let mut row = Vec::with_capacity(COLUMNS * 4);
        for ix in 0..COLUMNS as isize {
            let x = (ix as f32 + 0.5) * step;
            // The far edge moves less, and a little out of step.
            let back = at(ix - 7) * 0.62 + sim.ambient(x * 0.93 + 71.0) * 0.6;
            // `fronts` starts one column to the left of the window.
            let [before, front, after] = [0, 1, 2].map(|next| fronts[ix as usize + next]);
            let slope = (after - before) / (2.0 * step);
            row.extend([front, back, slope, 0.0].map(f16::from_f32));
        }
        let row = bytemuck::cast_slice(&row);
        send_pixels(&mut self.data, encoder, &self.waves, COLUMNS as u32 * 8, row);

        let [row_x, row_y, bead_step, radius] = sim.bead_row;
        let beads = sim.beads.iter().map(|bead| Sprite {
            place: [
                row_x + bead.place.value * bead_step,
                row_y,
                radius * bead.size.value,
                bead.opacity.value.clamp(0.0, 1.0),
            ],
            shape: [BEAD, 1.0, 0.0, bead.level.value.clamp(0.0, 1.0)],
        });
        let sprites: Vec<Sprite> = beads
            .filter(|sprite| sprite.place[3] > 0.004)
            .chain(sim.particles.iter().map(|p| {
                let speed = p.vx.hypot(p.vy);
                let falling = matches!(p.kind, Kind::Drop | Kind::Spray);
                // Fast drops blur into streaks, small ones the most.
                let stretch = if falling {
                    1.0 + (speed / 420.0).min(3.2) * (5.0 / (p.size + 0.8)).clamp(1.0, 3.4)
                } else {
                    1.0
                };
                Sprite {
                    place: [p.x, p.y, p.size, p.opacity()],
                    shape: [p.kind as u32 as f32, stretch, p.vy.atan2(p.vx), p.seed],
                }
            }))
            .collect();
        send(&mut self.data, encoder, &self.sprites, bytemuck::cast_slice(&sprites));
        send(&mut self.data, encoder, &self.panes, bytemuck::cast_slice(&sim.glass));

        let look = &sim.look;
        let color = |[r, g, b]: [f32; 3]| [r, g, b, 1.0];
        let cover = |b: &Option<BackdropTexture>| {
            b.as_ref().map_or([1.0, 1.0, 0.0, 0.0], |b| {
                cover(b.size, (width, input.height))
            })
        };
        let mut slots = [[0.0; 4]; SLOTS];
        let mut slot_extra = [[0.0; 4]; SLOTS];
        for (ix, slot) in sim.slots.iter().enumerate() {
            slots[ix] = [slot.from as f32, slot.to as f32, slot.morph, slot.x.value];
            slot_extra[ix] = [slot.opacity.value.clamp(0.0, 1.0), slot.rise, 0.0, 0.0];
        }
        let bar = &sim.nav;
        let [first_x, first_y] = bar.first();
        let mut nav_items = [[0.0; 4]; nav::ITEMS];
        for (ix, item) in nav_items.iter_mut().enumerate() {
            let value = if ix == 0 { bar.left.value } else { 0.0 };
            *item = [bar.lit[ix].value, bar.motion[ix], bar.hover[ix].value, value];
        }
        let gauge = [
            sim.gauge_x,
            sim.waterline(sim.gauge_x) - sim.ambient(sim.gauge_x),
            6.5,
            sim.gauge_opacity.value.clamp(0.0, 1.0),
        ];
        let data = FrameData {
            view: [width, input.height, input.scale, (sim.time % 600.0) as f32],
            water: [
                sim.level.value,
                input.height * 0.46,
                PERSPECTIVE,
                1.0 - 0.45 * sim.frost.value,
            ],
            state: [sim.frost.value, sim.calm.value, sim.flash, look.light],
            backdrop: cover(&self.backdrop),
            backdrop_info: [
                match (self.see_through, &self.backdrop) {
                    (true, _) => 2.0,
                    (false, Some(_)) => 1.0,
                    (false, None) => 0.0,
                },
                look.dim,
                0.0,
                0.42,
            ],
            backdrop_was: cover(&self.leaving),
            fade: [
                sim.wall_fade.value.clamp(0.0, 1.0),
                f32::from(u8::from(self.leaving.is_some())),
                grid[0] as f32,
                grid[1] as f32,
            ],
            drift: [
                sim.drift(0.05),
                sim.drift(0.12),
                sim.drift(0.31),
                sim.drift(0.9),
            ],
            phases: sim.phases,
            air_top: color(look.air_top),
            air_low: color(look.air_low),
            shallow: color(look.shallow),
            mid: color(look.mid),
            deep: color(look.deep),
            glow: color(look.glow),
            ink: color(look.ink),
            ink_wet: color(look.ink_wet),
            scrim: color(look.scrim),
            digits: [
                sim.clock[0].value,
                sim.clock[1].value,
                sim.em(),
                sim.clock_opacity.value.clamp(0.0, 1.0),
            ],
            gauge,
            pointer: [0.0, 0.0, sim.pointer_presence.value, sim.grab.value],
            misc: [
                caustic_texel,
                sim.rain.value.clamp(0.0, 1.0),
                sim.rain_time,
                sim.beads[0].opacity.value.clamp(0.0, 1.0),
            ],
            nav_bar: [bar.at.0, bar.at.1, nav::WIDTH, nav::HEIGHT],
            nav_look: [nav::RADIUS, nav::STEP, first_x, first_y],
            nav_lens: bar.lens(),
            nav_state: [
                bar.clear.value.clamp(0.0, 1.0),
                1.0,
                bar.presence.value.clamp(0.0, 1.0),
                nav::LENS_RADIUS,
            ],
            nav_light: color(look.mark),
            nav_items,
            song: sim.song.state(),
            song_flow: sim.song.phases(),
            song_lit: color(look.song.lit),
            song_shallow: color(look.song.shallow),
            song_mid: color(look.song.mid),
            song_deep: color(look.song.deep),
            song_veins: color(look.song.veins),
            slots,
            slot_extra,
        };
        send(&mut self.data, encoder, &self.frame, bytemuck::bytes_of(&data));
        sprites.len() as u32
    }

    /// Draws one frame into `output`, `size` in device pixels. While the scene is
    /// `still` only what's in front of it is drawn again.
    pub fn render(
        &mut self,
        sim: &Simulation,
        output: &wgpu::TextureView,
        size: (u32, u32),
        still: bool,
    ) {
        let (width, height) = (size.0.max(1), size.1.max(1));
        let logical = (sim.input.width, sim.input.height);
        if self.leaving.is_some() && sim.wall_fade.value > 0.999 {
            self.leaving = None;
            self.rebind();
        }
        let quality = sim.input.quality;
        let fresh =
            self.targets.as_ref().map(|t| (t.size, t.quality)) != Some(((width, height), quality));
        if fresh {
            self.targets = Some(self.make_targets(width, height, logical, quality));
        }
        let grid = match quality {
            _ if logical.0 < 480.0 => 2,
            Quality::Saver => 1,
            _ => 0,
        };
        let mut encoder = self.waiting.take().unwrap_or_else(|| commands(&self.gpu));
        let rays_across = self.targets.as_ref().map_or(1, |t| t.caustics_width);
        let texel = logical.0 / rays_across as f32;
        let sprites = self.upload(&mut encoder, sim, texel, GRIDS[grid]);
        let Some(targets) = &self.targets else {
            return;
        };
        let hung = sim.wall_fade.value > 0.999;
        let levels = if hung { REFLECTED_LEVELS } else { usize::MAX };
        let mut same = still && !fresh;
        for picture in [&self.backdrop, &self.leaving].into_iter().flatten() {
            if picture.stale.take() {
                self.fill_mips(&mut encoder, picture, levels);
                same = false;
            }
        }
        if !same {
            self.frames = self.frames.wrapping_add(1);
            self.draw_scene(&mut encoder, targets, sim, grid, sprites, fresh);
        }
        draw(&mut encoder, "present", (output, None), |pass| {
            pass.set_pipeline(&self.present);
            pass.set_bind_group(0, &self.base_bind, &[]);
            pass.set_bind_group(1, &targets.present_bind, &[]);
            pass.draw(0..3, 0..1);
            if !sim.glass.is_empty() {
                pass.set_pipeline(&self.glass);
                pass.set_bind_group(2, &self.panes_bind, &[]);
                pass.draw(0..4, 0..sim.glass.len() as u32);
            }
            if sim.nav.presence.value > 0.004 {
                pass.set_pipeline(&self.nav);
                pass.set_bind_group(2, &self.panes_bind, &[]);
                pass.draw(0..4, 0..1);
            }
        });
        self.data.finish_and_recall_on_submit(&encoder);
        self.pictures.finish_and_recall_on_submit(&encoder);
        self.gpu.queue.submit([encoder.finish()]);
    }

    /// Everything behind the glass. The first one into `fresh` textures has nothing to
    /// go by yet.
    fn draw_scene(
        &self,
        encoder: &mut wgpu::CommandEncoder,
        targets: &Targets,
        sim: &Simulation,
        grid: usize,
        sprites: u32,
        fresh: bool,
    ) {
        // On the timer the blur is a trace of glow and what glass compares with: now
        // and then is enough, but not for a frame that stays.
        let pause = if sim.glass.is_empty() { 4 } else { 2 };
        let blur = sim.calm.value > 0.004 || sim.resting() || self.frames.is_multiple_of(pause);
        if !fresh {
            self.soften(encoder, targets, true, blur);
        }
        let rays = (&targets.rays, Some(&targets.caustics));
        draw(encoder, "caustics", rays, |pass| {
            pass.set_pipeline(&self.caustics);
            pass.set_bind_group(0, &self.base_bind, &[]);
            pass.set_index_buffer(self.grids[grid].slice(..), wgpu::IndexFormat::Uint32);
            pass.draw_indexed(0..GRIDS[grid][0] * GRIDS[grid][1] * 6, 0, 0..4);
        });
        if fresh {
            self.soften(encoder, targets, true, false);
        }
        draw(encoder, "tank", (&targets.scene, None), |pass| {
            pass.set_pipeline(&self.tank);
            pass.set_bind_group(0, &self.base_bind, &[]);
            pass.set_bind_group(1, &targets.tank_bind, &[]);
            pass.draw(0..3, 0..1);
            pass.set_pipeline(&self.particles);
            pass.set_bind_group(1, &self.sprites_bind, &[]);
            pass.draw(0..4, 0..sprites);
        });
        if fresh {
            self.soften(encoder, targets, false, true);
        }
    }

    fn soften(&self, encoder: &mut wgpu::CommandEncoder, targets: &Targets, beams: bool, blur: bool) {
        let mut pass = encoder.begin_compute_pass(&wgpu::ComputePassDescriptor {
            label: Some("soften"),
            timestamp_writes: None,
        });
        pass.set_bind_group(0, &self.base_bind, &[]);
        let mut run = |pipeline: &wgpu::ComputePipeline, smear: &Smear| {
            pass.set_pipeline(pipeline);
            pass.set_bind_group(1, &smear.textures, &[]);
            pass.dispatch_workgroups(smear.size.0.div_ceil(8), smear.size.1.div_ceil(8), 1);
        };
        if beams {
            for (pipeline, smear) in self.beams.iter().zip(&targets.beams) {
                run(pipeline, smear);
            }
        }
        if blur {
            targets.shrink.iter().for_each(|smear| run(&self.shrink, smear));
            targets.grow.iter().for_each(|smear| run(&self.grow, smear));
        }
    }
}

fn commands(gpu: &Gpu) -> wgpu::CommandEncoder {
    gpu.device.create_command_encoder(&Default::default())
}

/// Copies `bytes` to the start of a buffer.
fn send(
    belt: &mut StagingBelt,
    encoder: &mut wgpu::CommandEncoder,
    buffer: &wgpu::Buffer,
    bytes: &[u8],
) {
    if let Some(size) = wgpu::BufferSize::new(bytes.len() as u64) {
        belt.write_buffer(encoder, buffer, 0, size).copy_from_slice(bytes);
    }
}

/// Fills a texture with tightly packed pixels, `row` bytes in each line.
fn send_pixels(
    belt: &mut StagingBelt,
    encoder: &mut wgpu::CommandEncoder,
    texture: &wgpu::Texture,
    row: u32,
    pixels: &[u8],
) {
    let size = texture.size();
    let stride = row.next_multiple_of(wgpu::COPY_BYTES_PER_ROW_ALIGNMENT);
    let bytes = wgpu::BufferSize::new(u64::from(stride) * u64::from(size.height));
    let align = wgpu::BufferSize::new(u64::from(wgpu::COPY_BYTES_PER_ROW_ALIGNMENT));
    let (Some(bytes), Some(align)) = (bytes, align) else {
        return;
    };
    let room = belt.allocate(bytes, align);
    let Ok(mut mapped) = room.get_mapped_range_mut() else {
        return;
    };
    for (ix, line) in pixels.chunks_exact(row as usize).enumerate() {
        let start = ix * stride as usize;
        mapped.slice(start..start + line.len()).copy_from_slice(line);
    }
    drop(mapped);
    encoder.copy_buffer_to_texture(
        wgpu::TexelCopyBufferInfo {
            buffer: room.buffer(),
            layout: wgpu::TexelCopyBufferLayout {
                offset: room.offset(),
                bytes_per_row: Some(stride),
                rows_per_image: None,
            },
        },
        texture.as_image_copy(),
        size,
    );
}

fn base_bind_group(
    device: &wgpu::Device,
    layout: &wgpu::BindGroupLayout,
    frame: &wgpu::Buffer,
    sampler: &wgpu::Sampler,
    [waves, glyphs, backdrop, leaving]: [&wgpu::TextureView; 4],
) -> wgpu::BindGroup {
    let view = |binding, view| wgpu::BindGroupEntry {
        binding,
        resource: wgpu::BindingResource::TextureView(view),
    };
    device.create_bind_group(&wgpu::BindGroupDescriptor {
        label: Some("base"),
        layout,
        entries: &[
            wgpu::BindGroupEntry {
                binding: 0,
                resource: frame.as_entire_binding(),
            },
            wgpu::BindGroupEntry {
                binding: 1,
                resource: wgpu::BindingResource::Sampler(sampler),
            },
            view(2, waves),
            view(3, glyphs),
            view(4, backdrop),
            view(5, leaving),
        ],
    })
}

/// Runs a pass over a cleared target, or over its samples when a second view is
/// there to receive their average.
fn draw(
    encoder: &mut wgpu::CommandEncoder,
    label: &str,
    (target, resolved): (&wgpu::TextureView, Option<&wgpu::TextureView>),
    f: impl FnOnce(&mut wgpu::RenderPass<'_>),
) {
    let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
        label: Some(label),
        color_attachments: &[Some(wgpu::RenderPassColorAttachment {
            view: target,
            depth_slice: None,
            resolve_target: resolved,
            ops: wgpu::Operations {
                load: wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT),
                store: match resolved {
                    Some(_) => wgpu::StoreOp::Discard,
                    None => wgpu::StoreOp::Store,
                },
            },
        })],
        ..Default::default()
    });
    f(&mut pass);
}

fn texture(
    label: &str,
    size: wgpu::Extent3d,
    mip_level_count: u32,
    format: wgpu::TextureFormat,
    usage: wgpu::TextureUsages,
) -> wgpu::TextureDescriptor<'_> {
    wgpu::TextureDescriptor {
        label: Some(label),
        size,
        mip_level_count,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format,
        usage,
        view_formats: &[],
        texture_binding_view_dimension: None,
    }
}

fn extent(width: u32, height: u32, layers: u32) -> wgpu::Extent3d {
    wgpu::Extent3d {
        width,
        height,
        depth_or_array_layers: layers,
    }
}

fn grid_indices([columns, rows]: [u32; 2]) -> Vec<u32> {
    let mut indices = Vec::with_capacity((columns * rows * 6) as usize);
    for row in 0..rows {
        for column in 0..columns {
            let a = row * (columns + 1) + column;
            let (b, c) = (a + 1, a + columns + 1);
            indices.extend([a, b, c, b, c + 1, c]);
        }
    }
    indices
}

/// Texture coordinates that center an image and fill the window with it.
fn cover(image: (u32, u32), window: (f32, f32)) -> [f32; 4] {
    let image = image.0 as f32 / image.1.max(1) as f32;
    let window = window.0 / window.1.max(1.0);
    if image > window {
        let share = window / image;
        [share, 1.0, (1.0 - share) / 2.0, 0.0]
    } else {
        let share = image / window;
        [1.0, share, 0.0, (1.0 - share) / 2.0]
    }
}

/// Renders into memory instead of a window.
pub struct Offscreen {
    texture: wgpu::Texture,
    view: wgpu::TextureView,
    readback: wgpu::Buffer,
    size: (u32, u32),
    stride: u32,
}

impl Offscreen {
    pub const FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Bgra8Unorm;

    pub fn new(gpu: &Gpu, width: u32, height: u32) -> Self {
        let (width, height) = (width.max(1), height.max(1));
        let texture = gpu.device.create_texture(&texture("offscreen", extent(width, height, 1), 1, Self::FORMAT, wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC));
        let stride = (width * 4).next_multiple_of(wgpu::COPY_BYTES_PER_ROW_ALIGNMENT);
        let readback = gpu.device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("readback"),
            size: u64::from(stride * height),
            usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
            mapped_at_creation: false,
        });
        Self {
            view: texture.create_view(&Default::default()),
            texture,
            readback,
            size: (width, height),
            stride,
        }
    }

    pub fn size(&self) -> (u32, u32) {
        self.size
    }

    /// Draws a frame and returns it as tightly packed BGRA.
    pub fn render(&self, renderer: &mut Renderer, sim: &Simulation, still: bool) -> Option<Vec<u8>> {
        renderer.render(sim, &self.view, self.size, still);
        let gpu = renderer.gpu.clone();
        let (width, height) = self.size;
        let mut encoder = gpu.device.create_command_encoder(&Default::default());
        encoder.copy_texture_to_buffer(
            self.texture.as_image_copy(),
            wgpu::TexelCopyBufferInfo {
                buffer: &self.readback,
                layout: wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(self.stride),
                    rows_per_image: None,
                },
            },
            extent(width, height, 1),
        );
        gpu.queue.submit([encoder.finish()]);
        self.readback.map_async(wgpu::MapMode::Read, .., |_| {});
        gpu.device.poll(wgpu::PollType::wait_indefinitely()).ok()?;
        let pixels = {
            let mapped = self.readback.get_mapped_range(..).ok()?;
            let mut pixels = Vec::with_capacity((width * height * 4) as usize);
            for row in mapped.chunks(self.stride as usize) {
                pixels.extend_from_slice(&row[..(width * 4) as usize]);
            }
            pixels
        };
        self.readback.unmap();
        Some(pixels)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn frame_data_matches_the_shader_layout() {
        // Everything is a vec4, so the sizes only have to add up.
        assert_eq!(size_of::<FrameData>() % 16, 0);
        let module = naga_size("Frame");
        assert_eq!(size_of::<FrameData>(), module);
    }

    fn naga_size(name: &str) -> usize {
        let source = include_str!("shaders/common.wgsl");
        let body = source
            .split_once(&format!("struct {name} {{"))
            .and_then(|(_, rest)| rest.split_once("};"))
            .map(|(body, _)| body)
            .expect("struct exists");
        body.lines()
            .filter_map(|line| line.split("//").next())
            .filter(|line| line.contains(':'))
            .map(|line| {
                let count = line
                    .split_once(", ")
                    .and_then(|(_, rest)| rest.split_once('>'))
                    .and_then(|(n, _)| n.trim().parse::<usize>().ok())
                    .unwrap_or(1);
                count * 16
            })
            .sum()
    }

    #[test]
    fn shaders_are_valid() {
        use wgpu::naga::{front::wgsl, valid};
        let check = |name: &str, source: String| {
            let module = wgsl::parse_str(&source)
                .unwrap_or_else(|err| panic!("{name}: {}", err.emit_to_string(&source)));
            valid::Validator::new(valid::ValidationFlags::all(), valid::Capabilities::default())
                .validate(&module)
                .unwrap_or_else(|err| panic!("{name}: {}", err.emit_to_string(&source)));
        };
        let common = shader("common");
        for name in ["caustics", "beams", "water", "particles", "blur", "present"] {
            check(name, format!("{common}\n{}", shader(name)));
        }
        check("glass", common + &GLASS.map(shader).concat());
    }

    #[test]
    fn an_animated_background_changes() {
        // Machines that only emulate a GPU skip this one.
        let Some(gpu) = Gpu::get() else {
            return;
        };
        let errors = gpu.device.push_error_scope(wgpu::ErrorFilter::Validation);
        let screen = Offscreen::new(&gpu, 300, 200);
        let mut renderer = Renderer::new(gpu.clone(), Offscreen::FORMAT);
        let mut sim = Simulation::new(crate::scene::SceneInput {
            width: 300.0,
            height: 200.0,
            ..Default::default()
        });
        for _ in 0..240 {
            sim.step(1.0 / 60.0, sim.input.now);
        }
        // Lines of 101 pixels need padding on their way to the GPU.
        let hang = |renderer: &mut Renderer, shade: u8| {
            renderer.set_backdrop(Backdrop::Image {
                bgra: &[shade; 101 * 40 * 4],
                width: 101,
                height: 40,
            })
        };
        // How bright the first few lines are: wall, above the water.
        let brightness = |renderer: &mut Renderer| {
            let pixels = screen.render(renderer, &sim, false).expect("a frame");
            pixels[..300 * 4 * 8].iter().map(|v| u32::from(*v)).sum::<u32>() / (300 * 4 * 8)
        };
        hang(&mut renderer, 255);
        let light = brightness(&mut renderer);
        for _ in 0..5 {
            hang(&mut renderer, 0);
            let dark = brightness(&mut renderer);
            assert!(dark + 20 < light, "black after white: {dark}, {light}");
            hang(&mut renderer, 255);
            assert_eq!(brightness(&mut renderer), light);
        }
        // One nobody saw doesn't get in the way of the next background.
        hang(&mut renderer, 0);
        renderer.retire_backdrop();
        renderer.set_backdrop(Backdrop::Plain);
        brightness(&mut renderer);
        let error = pollster::block_on(errors.pop());
        assert!(error.is_none(), "{error:?}");
    }

    #[test]
    fn backgrounds_cover_the_window() {
        // A wide image loses its sides, a tall one its top and bottom.
        assert_eq!(cover((2000, 1000), (1000.0, 1000.0)), [0.5, 1.0, 0.25, 0.0]);
        assert_eq!(cover((1000, 2000), (1000.0, 1000.0)), [1.0, 0.5, 0.0, 0.25]);
        assert_eq!(cover((1500, 1000), (1500.0, 1000.0)), [1.0, 1.0, 0.0, 0.0]);
    }
}
