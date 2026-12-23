//! Offscreen wgpu renderer: two shadow cascades, the roads of a map, then a multisampled colour pass.
mod draw;
mod target;
mod upload;

use super::{
    mesh::{Library, STRIDE},
    road::Row,
    surface::Trail,
    things::Car as Standing,
    uniforms::{ACTORS, Frame, MODELS, SHADOW_SIZE},
};
pub use draw::Moving;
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
    surface: Option<Surface>,
    uneven: wgpu::RenderPipeline,
    trail: Option<wgpu::Buffer>,
    track: wgpu::RenderPipeline,
    fall: wgpu::RenderPipeline,
    sensor: wgpu::RenderPipeline,
    /// Bodies of the other vehicles, one per kind in use.
    bodies: Vec<Vehicle>,
    others: [Slot; ACTORS],
    library: Library,
    common: Buffers,
    car: Option<Vehicle>,
    slots: wgpu::Buffer,
    globals: wgpu::Buffer,
    globals_group: wgpu::BindGroup,
    shadow_layout: wgpu::BindGroupLayout,
    shadow_view: wgpu::TextureView,
    shadow_sampler: wgpu::Sampler,
    shadow_group: wgpu::BindGroup,
    place: Option<Place>,
    /// Shared mesh of all standing cars, built for the first one.
    parked: Option<Buffers>,
    standing: Slot,
    standing_opaque: wgpu::RenderPipeline,
    standing_shadow: [wgpu::RenderPipeline; 2],
    /// Gravel, edge lines and asphalt in this order.
    lanes: [wgpu::RenderPipeline; 3],
    marks: wgpu::RenderPipeline,
    /// Roads as seen by the camera, only while there is a map.
    layer: Option<([u32; 2], wgpu::TextureView)>,
    shadow_layers: [wgpu::TextureView; 2],
    shadow: [wgpu::RenderPipeline; 2],
    sky: wgpu::RenderPipeline,
    opaque: wgpu::RenderPipeline,
    glass: wgpu::RenderPipeline,
    target: Option<Target>,
}

impl Renderer {
    pub fn new(device: &wgpu::Device) -> Self {
        let mut library = Library::new();
        let common = Buffers::new(device, "scene parts", &library.mesh);
        library.mesh = Default::default();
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
        let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("scene"),
            source: wgpu::ShaderSource::Wgsl(include_str!("scene.wgsl").into()),
        });
        let layout = |groups: &[&wgpu::BindGroupLayout]| {
            device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
                label: Some("scene"),
                bind_group_layouts: groups,
                push_constant_ranges: &[],
            })
        };
        let (depth_layout, color_layout) = (
            layout(&[&globals_layout]),
            layout(&[&globals_layout, &shadow_layout]),
        );
        let attributes = wgpu::vertex_attr_array![0 => Float32x3, 1 => Float32x3, 2 => Float32x4, 3 => Float32x4];
        let slot = wgpu::vertex_attr_array![4 => Uint32];
        let geometry = [
            wgpu::VertexBufferLayout {
                array_stride: (STRIDE * 4) as u64,
                step_mode: wgpu::VertexStepMode::Vertex,
                attributes: &attributes,
            },
            wgpu::VertexBufferLayout {
                array_stride: 4,
                step_mode: wgpu::VertexStepMode::Instance,
                attributes: &slot,
            },
        ];
        let car = wgpu::vertex_attr_array![4 => Float32x4, 5 => Float32x4, 6 => Float32x4, 7 => Float32x4];
        let standing_geometry = [
            geometry[0].clone(),
            wgpu::VertexBufferLayout {
                array_stride: size_of::<Standing>() as u64,
                step_mode: wgpu::VertexStepMode::Instance,
                attributes: &car,
            },
        ];
        let row = (Row::LEN * 4) as u64;
        let from = wgpu::vertex_attr_array![0 => Float32x4, 1 => Float32x2];
        let to = wgpu::vertex_attr_array![2 => Float32x4, 3 => Float32x2];
        let rows = [&from, &to].map(|attributes| wgpu::VertexBufferLayout {
            array_stride: row,
            step_mode: wgpu::VertexStepMode::Instance,
            attributes,
        });
        let rut = (Trail::LEN * 4) as u64;
        let from = wgpu::vertex_attr_array![0 => Float32x4, 1 => Float32x4, 2 => Float32x2];
        let to = wgpu::vertex_attr_array![3 => Float32x4, 4 => Float32x4, 5 => Float32x2];
        let ruts = [&from, &to].map(|attributes| wgpu::VertexBufferLayout {
            array_stride: rut,
            step_mode: wgpu::VertexStepMode::Instance,
            attributes,
        });
        let pipeline = |vertex: &str, fragment: &str, pass: Pass| {
            let color = [Some(wgpu::ColorTargetState {
                format: COLOR,
                blend: matches!(pass, Pass::Glass | Pass::Track | Pass::Fall)
                    .then_some(wgpu::BlendState::PREMULTIPLIED_ALPHA_BLENDING),
                // Alpha only drives coverage; the output stays opaque for the interface.
                write_mask: wgpu::ColorWrites::COLOR,
            })];
            let shadow = matches!(pass, Pass::Shadow | Pass::StandingShadow);
            device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some(fragment),
                layout: Some(if shadow { &depth_layout } else { &color_layout }),
                vertex: wgpu::VertexState {
                    module: &shader,
                    entry_point: Some(vertex),
                    compilation_options: Default::default(),
                    buffers: match pass {
                        Pass::Sky | Pass::Fall => &[],
                        Pass::Track => &ruts,
                        Pass::Road => &rows,
                        Pass::Standing | Pass::StandingShadow => &standing_geometry,
                        _ => &geometry,
                    },
                },
                fragment: Some(wgpu::FragmentState {
                    module: &shader,
                    entry_point: Some(fragment),
                    compilation_options: Default::default(),
                    targets: if shadow { &[] } else { &color },
                }),
                primitive: wgpu::PrimitiveState::default(),
                depth_stencil: Some(wgpu::DepthStencilState {
                    format: DEPTH,
                    depth_write_enabled: shadow
                        || matches!(pass, Pass::Opaque | Pass::Road | Pass::Standing),
                    // The colour pass uses reversed depth for even precision over the long road.
                    depth_compare: match pass {
                        _ if shadow => wgpu::CompareFunction::Less,
                        Pass::Sky => wgpu::CompareFunction::Equal,
                        Pass::Fall if vertex == "vs_sky" => wgpu::CompareFunction::Always,
                        _ => wgpu::CompareFunction::Greater,
                    },
                    stencil: Default::default(),
                    bias: if shadow {
                        wgpu::DepthBiasState {
                            constant: 2,
                            slope_scale: 2.0,
                            clamp: 0.0,
                        }
                    } else {
                        Default::default()
                    },
                }),
                multisample: wgpu::MultisampleState {
                    count: if shadow { 1 } else { SAMPLES },
                    mask: !0,
                    alpha_to_coverage_enabled: matches!(pass, Pass::Opaque | Pass::Standing),
                },
                multiview: None,
                cache: None,
            })
        };
        let piece = wgpu::vertex_attr_array![0 => Float32x4, 1 => Float32x4];
        let mark = wgpu::vertex_attr_array![0 => Float32x4, 1 => Float32x4, 2 => Float32x4, 3 => Float32x4];
        let flat = |vertex: &str, fragment: &str, attributes: &[wgpu::VertexAttribute]| {
            device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some(fragment),
                layout: Some(&depth_layout),
                vertex: wgpu::VertexState {
                    module: &shader,
                    entry_point: Some(vertex),
                    compilation_options: Default::default(),
                    buffers: &[wgpu::VertexBufferLayout {
                        array_stride: (attributes.len() * 16) as u64,
                        step_mode: wgpu::VertexStepMode::Instance,
                        attributes,
                    }],
                },
                fragment: Some(wgpu::FragmentState {
                    module: &shader,
                    entry_point: Some(fragment),
                    compilation_options: Default::default(),
                    targets: &[Some(wgpu::ColorTargetState {
                        format: LAYER,
                        blend: Some(wgpu::BlendState::PREMULTIPLIED_ALPHA_BLENDING),
                        write_mask: wgpu::ColorWrites::ALL,
                    })],
                }),
                primitive: Default::default(),
                depth_stencil: None,
                multisample: Default::default(),
                multiview: None,
                cache: None,
            })
        };
        Self {
            place: None,
            parked: None,
            standing,
            standing_opaque: pipeline("vs_standing", "fs_main", Pass::Standing),
            standing_shadow: ["vs_standing_near", "vs_standing_far"]
                .map(|entry| pipeline(entry, "fs_shadow", Pass::StandingShadow)),
            lanes: ["fs_shoulder", "fs_edge", "fs_paved"]
                .map(|entry| flat("vs_lane", entry, &piece)),
            marks: flat("vs_mark", "fs_mark", &mark),
            layer: None,
            shadow: ["vs_shadow_near", "vs_shadow_far"]
                .map(|entry| pipeline(entry, "fs_shadow", Pass::Shadow)),
            sky: pipeline("vs_sky", "fs_sky", Pass::Sky),
            surface: None,
            trail: None,
            track: pipeline("vs_track", "fs_track", Pass::Track),
            fall: pipeline("vs_sky", "fs_fall", Pass::Fall),
            sensor: pipeline("vs_sensor", "fs_sensor", Pass::Fall),
            bodies: Vec::new(),
            others,
            uneven: pipeline("vs_road", "fs_main", Pass::Road),
            opaque: pipeline("vs_main", "fs_main", Pass::Opaque),
            glass: pipeline("vs_main", "fs_glass", Pass::Glass),
            library,
            common,
            car: None,
            slots,
            globals: own.globals,
            globals_group: own.group,
            shadow_layout,
            shadow_view,
            shadow_sampler: sampler,
            shadow_group,
            shadow_layers,
            target: None,
        }
    }
}

#[derive(Clone, Copy, PartialEq)]
enum Pass {
    Road,
    Standing,
    StandingShadow,
    Shadow,
    Sky,
    Opaque,
    Glass,
    Track,
    Fall,
}
