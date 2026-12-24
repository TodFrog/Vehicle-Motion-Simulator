//! Offscreen wgpu renderer: two shadow cascades, the roads of a map, then a multisampled colour pass.
mod draw;
mod pipelines;
mod target;
mod upload;

use super::{
    mesh::Library,
    uniforms::{ACTORS, Frame, MODELS, SHADOW_SIZE},
};
pub use draw::Moving;
use pipelines::Pipelines;
use target::{Target, shadow_group, texture};
use upload::{Buffers, Place, Surface, Vehicle};
use wgpu::util::DeviceExt;

pub const COLOR: wgpu::TextureFormat = wgpu::TextureFormat::Rgba8UnormSrgb;
const DEPTH: wgpu::TextureFormat = wgpu::TextureFormat::Depth32Float;
const LAYER: wgpu::TextureFormat = wgpu::TextureFormat::Rgba8Unorm;
const SAMPLES: u32 = 4;

/// Another vehicle has its own globals, so the shader places it like the simulated one.
struct Slot {
    globals: wgpu::Buffer,
    group: wgpu::BindGroup,
}

pub struct Renderer {
    pipelines: Pipelines,
    library: Library,
    common: Buffers,
    slots: wgpu::Buffer,
    globals: wgpu::Buffer,
    globals_group: wgpu::BindGroup,
    others: [Slot; ACTORS],
    standing: Slot,
    shadow_layout: wgpu::BindGroupLayout,
    shadow_view: wgpu::TextureView,
    shadow_sampler: wgpu::Sampler,
    shadow_group: wgpu::BindGroup,
    shadow_layers: [wgpu::TextureView; 2],
    car: Option<Vehicle>,
    /// Bodies of the other vehicles, one per kind that was shown.
    bodies: Vec<Vehicle>,
    surface: Option<Surface>,
    trail: Option<wgpu::Buffer>,
    place: Option<Place>,
    /// Shared mesh of all standing cars, built for the first one.
    parked: Option<Buffers>,
    /// Roads as seen by the camera, only while there is a map.
    layer: Option<([u32; 2], wgpu::TextureView)>,
    target: Option<Target>,
}

impl Renderer {
    pub fn new(device: &wgpu::Device) -> Self {
        // The shared parts are built while the driver compiles the pipelines.
        let library = std::thread::spawn(Library::new);
        // Model slots come from an instance buffer: `instance_index` ignored the first instance on DX12.
        let slots = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("scene slots"),
            contents: bytemuck::cast_slice(&std::array::from_fn::<u32, MODELS, _>(|k| k as u32)),
            usage: wgpu::BufferUsages::VERTEX,
        });
        let globals_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("scene globals"),
            entries: &[wgpu::BindGroupLayoutEntry {
                binding: 0,
                visibility: wgpu::ShaderStages::VERTEX_FRAGMENT,
                count: None,
                ty: wgpu::BindingType::Buffer {
                    ty: wgpu::BufferBindingType::Uniform,
                    has_dynamic_offset: false,
                    min_binding_size: None,
                },
            }],
        });
        let shadow_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("scene shadows"),
            entries: &[
                wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    count: None,
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Depth,
                        view_dimension: wgpu::TextureViewDimension::D2Array,
                        multisampled: false,
                    },
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 1,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    count: None,
                    ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Comparison),
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 2,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    count: None,
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Float { filterable: false },
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                },
            ],
        });
        let shadow_map = texture(
            device,
            "scene shadow map",
            [SHADOW_SIZE; 2],
            2,
            1,
            DEPTH,
            wgpu::TextureUsages::TEXTURE_BINDING,
        );
        let shadow_layers = [0, 1].map(|layer| {
            shadow_map.create_view(&wgpu::TextureViewDescriptor {
                dimension: Some(wgpu::TextureViewDimension::D2),
                base_array_layer: layer,
                array_layer_count: Some(1),
                ..Default::default()
            })
        });
        let sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("scene shadows"),
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            compare: Some(wgpu::CompareFunction::LessEqual),
            ..Default::default()
        });
        let slot = || {
            let globals = device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("scene globals"),
                size: (Frame::LEN * 4) as u64,
                usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            });
            let group = device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("scene globals"),
                layout: &globals_layout,
                entries: &[wgpu::BindGroupEntry {
                    binding: 0,
                    resource: globals.as_entire_binding(),
                }],
            });
            Slot { globals, group }
        };
        let own = slot();
        let others = std::array::from_fn(|_| slot());
        let standing = slot();
        let shadow_view = shadow_map.create_view(&wgpu::TextureViewDescriptor {
            dimension: Some(wgpu::TextureViewDimension::D2Array),
            ..Default::default()
        });
        let shadow_group = shadow_group(device, &shadow_layout, &shadow_view, &sampler, None);
        let pipelines = Pipelines::new(device, &globals_layout, &shadow_layout);
        let mut library = library.join().expect("the shared parts");
        let common = Buffers::new(device, "scene parts", &library.mesh);
        library.mesh = Default::default();
        Self {
            pipelines,
            library,
            common,
            slots,
            globals: own.globals,
            globals_group: own.group,
            others,
            standing,
            shadow_layout,
            shadow_view,
            shadow_sampler: sampler,
            shadow_group,
            shadow_layers,
            car: None,
            bodies: Vec::new(),
            surface: None,
            trail: None,
            place: None,
            parked: None,
            layer: None,
            target: None,
        }
    }
}
