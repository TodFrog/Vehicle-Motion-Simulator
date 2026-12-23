//! Offscreen wgpu renderer: two shadow cascades, the roads of a map, then a multisampled colour pass.
use super::{
    body::{Body, LOOK},
    map::{self, Cell, Layout},
    mesh::{Car, Library, Mesh, STRIDE},
    road::{Road, Row},
    surface::{Divide, Trail},
    things::{self, Car as Standing},
};
use glam::{Mat4, Vec3, Vec4};
use std::ops::Range;
use vms_lab::map::Obstacle;
use vms_vehicle::VehicleKind;
use wgpu::util::DeviceExt;

pub const COLOR: wgpu::TextureFormat = wgpu::TextureFormat::Rgba8UnormSrgb;
const DEPTH: wgpu::TextureFormat = wgpu::TextureFormat::Depth32Float;
const LAYER: wgpu::TextureFormat = wgpu::TextureFormat::Rgba8Unorm;
const SAMPLES: u32 = 4;
const SHADOW_SIZE: u32 = 2048;
/// Model slots: 0 identity, 1 body, 2-5 wheels, 6-9 calipers, 10-13 scenery.
pub const MODELS: usize = 14;
pub const CHUNKS: Range<u32> = 10..14;

/// CPU copy of `Globals` in `scene.wgsl`, in the same order.
#[derive(Clone, PartialEq)]
pub struct Frame {
    pub view_proj: Mat4,
    pub light: [Mat4; 2],
    pub eye: Vec3,
    pub right: Vec3,
    pub up: Vec3,
    pub forward: Vec3,
    pub sun: Vec3,
    pub bump: Vec4,
    pub bump_y: Vec4,
    pub car: Vec4,
    pub fit: Vec4,
    pub model: [Mat4; MODELS],
    pub look: [[f32; 4]; LOOK],
    pub area: Vec4,
    pub road: Vec4,
    /// Overcast, rain, snowfall, time.
    pub weather: Vec4,
    /// Left and right: weights of water, snow and ice.
    pub cover: [Vec4; 2],
    pub divide: Vec4,
    pub middle: [f32; Divide::LEN],
    pub paint: Vec4,
    /// Boxes around the car: rear, front, half width, height.
    pub lower: Vec4,
    pub upper: Vec4,
    pub other: [Vec4; ACTORS],
    pub extent: [Vec4; ACTORS],
    /// Origin and range, then yaw, half angle and height of the drawn area.
    pub sensor: Vec4,
    pub sweep: Vec4,
}

/// Vehicles besides the simulated one.
pub const ACTORS: usize = 4;

impl Frame {
    const LEN: usize = 16 * (3 + MODELS) + 4 * (11 + LOOK) + 4 * (9 + 2 * ACTORS) + Divide::LEN;
    fn floats(&self) -> Vec<f32> {
        let mut out = Vec::with_capacity(Self::LEN);
        out.extend(self.view_proj.to_cols_array());
        self.light
            .iter()
            .for_each(|m| out.extend(m.to_cols_array()));
        [self.eye, self.right, self.up, self.forward, self.sun]
            .iter()
            .for_each(|v| out.extend(v.extend(0.0).to_array()));
        [self.bump, self.bump_y, self.car, self.fit]
            .iter()
            .for_each(|v| out.extend(v.to_array()));
        self.model
            .iter()
            .for_each(|m| out.extend(m.to_cols_array()));
        out.extend(self.look.as_flattened());
        out.extend(self.area.to_array());
        out.extend(self.road.to_array());
        let mut add = |v: &[Vec4]| v.iter().for_each(|v| out.extend(v.to_array()));
        add(&[self.weather, self.cover[0], self.cover[1], self.divide]);
        out.extend(self.middle);
        let mut add = |v: &[Vec4]| v.iter().for_each(|v| out.extend(v.to_array()));
        add(&[self.paint, self.lower, self.upper]);
        add(&self.other);
        add(&self.extent);
        add(&[self.sensor, self.sweep]);
        out
    }
}

struct Target {
    size: [u32; 2],
    color: wgpu::TextureView,
    depth: wgpu::TextureView,
    output: wgpu::Texture,
    view: wgpu::TextureView,
}

struct Buffers {
    vertices: wgpu::Buffer,
    indices: wgpu::Buffer,
    count: u32,
}

impl Buffers {
    fn new(device: &wgpu::Device, label: &str, mesh: &Mesh) -> Self {
        let buffer = |contents: &[u8], usage| {
            device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
                label: Some(label),
                contents,
                usage,
            })
        };
        Self {
            vertices: buffer(
                bytemuck::cast_slice(&mesh.vertices),
                wgpu::BufferUsages::VERTEX,
            ),
            indices: buffer(
                bytemuck::cast_slice(&mesh.indices),
                wgpu::BufferUsages::INDEX,
            ),
            count: mesh.indices.len() as u32,
        }
    }
    fn bind(&self, pass: &mut wgpu::RenderPass<'_>) {
        pass.set_vertex_buffer(0, self.vertices.slice(..));
        pass.set_index_buffer(self.indices.slice(..), wgpu::IndexFormat::Uint32);
    }
}

struct Vehicle {
    body: &'static Body,
    buffers: Buffers,
    shell: Range<u32>,
    fittings: Range<u32>,
}

impl Vehicle {
    fn new(device: &wgpu::Device, body: &'static Body, paint: [f32; 3]) -> Self {
        let car = Car::new(body, paint);
        Self {
            body,
            buffers: Buffers::new(device, "scene body", &car.mesh),
            shell: car.shell,
            fittings: car.fittings,
        }
    }
}

/// Uneven road. Each instance is the piece between two neighbouring rows, so the same buffer is
/// bound twice, one row apart, and nothing is rebuilt between frames.
struct Surface {
    fine: wgpu::Buffer,
    coarse: wgpu::Buffer,
}

/// Another vehicle has its own globals, so the shader places it like the simulated one.
struct Slot {
    globals: wgpu::Buffer,
    group: wgpu::BindGroup,
}

/// What changes between frames besides the globals.
pub struct Moving<'a> {
    pub road: Option<&'a Road>,
    pub trail: [Range<u32>; 4],
    pub actors: &'a [(VehicleKind, Frame)],
}

/// Roads and obstacles of a map, uploaded once.
struct Place {
    pieces: Option<wgpu::Buffer>,
    marks: Option<wgpu::Buffer>,
    cells: Vec<Cell>,
    solids: Option<Buffers>,
    cars: Option<wgpu::Buffer>,
    /// Positions of the cars, m.
    spots: Vec<[f32; 2]>,
}

/// Roads farther from the camera are lost in the haze, m.
const ROADS_REACH: f32 = 1000.0;
/// The same for standing cars, and for those whose shadow can be seen, m.
const CARS_REACH: f32 = 400.0;
const SHADOW_REACH: f32 = 140.0;

/// Triangles of the sensor area and its origin, as in `vs_sensor`.
const SENSOR_VERTICES: u32 = 64 * 3 + 6;

/// Quads across the road, as in `vs_road`.
const ROAD_VERTICES: u32 = 17 * 6;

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

    /// Builds this body and drops the previous one. Does nothing if it is already loaded.
    pub fn set_vehicle(&mut self, device: &wgpu::Device, body: &'static Body, paint: [f32; 3]) {
        if self
            .car
            .as_ref()
            .is_some_and(|c| std::ptr::eq(c.body, body))
        {
            return;
        }
        self.car = Some(Vehicle::new(device, body, paint));
    }

    /// Builds the bodies of the other vehicles and drops the ones no longer used.
    pub fn set_others(&mut self, device: &wgpu::Device, kinds: &[VehicleKind], paint: [f32; 3]) {
        let used = |b: &Vehicle| kinds.iter().any(|&k| std::ptr::eq(b.body, Body::of(k)));
        self.bodies.retain(used);
        for &kind in kinds {
            if self.body(kind).is_none() {
                self.bodies
                    .push(Vehicle::new(device, Body::of(kind), paint));
            }
        }
    }

    fn body(&self, kind: VehicleKind) -> Option<&Vehicle> {
        let body = Body::of(kind);
        self.bodies.iter().find(|b| std::ptr::eq(b.body, body))
    }

    /// Uploads the wheel tracks once per run.
    pub fn set_trail(&mut self, device: &wgpu::Device, trail: &Trail) {
        self.trail = (!trail.rows.is_empty()).then(|| {
            device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
                label: Some("scene wheel tracks"),
                contents: bytemuck::cast_slice(&trail.rows),
                usage: wgpu::BufferUsages::VERTEX,
            })
        });
    }

    /// Uploads the uneven road once per run, or removes it.
    pub fn set_road(&mut self, device: &wgpu::Device, road: Option<&Road>) {
        self.surface = road.map(|road| {
            let buffer = |rows: Vec<f32>| {
                device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
                    label: Some("scene road"),
                    contents: bytemuck::cast_slice(&rows),
                    usage: wgpu::BufferUsages::VERTEX,
                })
            };
            Surface {
                fine: buffer(road.rows.iter().flat_map(Row::floats).collect()),
                coarse: buffer(
                    road.coarse
                        .iter()
                        .flat_map(|&k| road.rows[k as usize].floats())
                        .collect(),
                ),
            }
        });
    }

    /// Uploads the roads and obstacles of a map once, or removes them.
    pub fn set_map(&mut self, device: &wgpu::Device, map: Option<(&Layout, &[Obstacle])>) {
        self.place = map.map(|(layout, obstacles)| {
            let buffer = |contents: &[u8]| {
                (!contents.is_empty()).then(|| {
                    device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
                        label: Some("scene map"),
                        contents,
                        usage: wgpu::BufferUsages::VERTEX,
                    })
                })
            };
            let solids = things::solids(obstacles);
            let cars = things::cars(obstacles);
            Place {
                pieces: buffer(bytemuck::cast_slice(&layout.pieces)),
                marks: buffer(bytemuck::cast_slice(&layout.marks)),
                cells: layout.cells.clone(),
                solids: (!solids.indices.is_empty())
                    .then(|| Buffers::new(device, "scene obstacles", &solids)),
                cars: buffer(bytemuck::cast_slice(&cars)),
                spots: cars.iter().map(|c| [c[0], c[1]]).collect(),
            }
        });
        let cars = self.place.as_ref().is_some_and(|p| p.cars.is_some());
        if cars && self.parked.is_none() {
            let mesh = things::parked().mesh;
            self.parked = Some(Buffers::new(device, "scene standing cars", &mesh));
        }
        self.fit_layer(device);
    }

    /// Keeps the texture with the roads as large as the picture, and drops it without a map.
    fn fit_layer(&mut self, device: &wgpu::Device) {
        let size = self.target.as_ref().map(|t| t.size);
        let size = size.filter(|_| self.place.is_some());
        if self.layer.as_ref().map(|l| l.0) == size {
            return;
        }
        self.layer = size.map(|size| {
            let usage = wgpu::TextureUsages::TEXTURE_BINDING;
            let layer = texture(device, "scene map", size, 1, 1, LAYER, usage);
            (size, layer.create_view(&Default::default()))
        });
        self.shadow_group = shadow_group(
            device,
            &self.shadow_layout,
            &self.shadow_view,
            &self.shadow_sampler,
            self.layer.as_ref().map(|l| &l.1),
        );
    }

    /// Makes sure the target has this size. Returns true when a new output texture was created.
    pub fn resize(&mut self, device: &wgpu::Device, size: [u32; 2]) -> bool {
        if self.target.as_ref().is_some_and(|t| t.size == size) {
            return false;
        }
        let output = texture(
            device,
            "scene output",
            size,
            1,
            1,
            COLOR,
            wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_SRC,
        );
        let make = |label, format| {
            texture(
                device,
                label,
                size,
                1,
                SAMPLES,
                format,
                wgpu::TextureUsages::empty(),
            )
            .create_view(&Default::default())
        };
        self.target = Some(Target {
            size,
            color: make("scene colour", COLOR),
            depth: make("scene depth", DEPTH),
            view: output.create_view(&Default::default()),
            output,
        });
        self.fit_layer(device);
        true
    }

    pub fn output(&self) -> Option<(&wgpu::Texture, &wgpu::TextureView)> {
        self.target.as_ref().map(|t| (&t.output, &t.view))
    }

    pub fn render(
        &self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        frame: &Frame,
        moving: &Moving<'_>,
    ) {
        let Some(target) = &self.target else { return };
        queue.write_buffer(&self.globals, 0, bytemuck::cast_slice(&frame.floats()));
        for (slot, (_, frame)) in self.others.iter().zip(moving.actors) {
            queue.write_buffer(&slot.globals, 0, bytemuck::cast_slice(&frame.floats()));
        }
        let mut encoder = device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
            label: Some("scene"),
        });
        if self.place.as_ref().is_some_and(|p| p.cars.is_some()) {
            let mut frame = frame.clone();
            frame.look = things::body().look;
            frame.sweep.w = 2.0;
            queue.write_buffer(
                &self.standing.globals,
                0,
                bytemuck::cast_slice(&frame.floats()),
            );
        }
        let l = &self.library;
        // The proving ground has no barriers, trees or buildings that a turning car could cross.
        let open = frame.bump.w > 0.5;
        for layer in 0..2 {
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("scene shadow"),
                color_attachments: &[],
                depth_stencil_attachment: Some(depth_attachment(
                    &self.shadow_layers[layer],
                    1.0,
                    wgpu::StoreOp::Store,
                )),
                timestamp_writes: None,
                occlusion_query_set: None,
            });
            self.bind(&mut pass, &self.shadow[layer]);
            self.vehicles(&mut pass, moving.actors);
            if layer == 1 && !open {
                pass.draw_indexed(l.chunk.clone(), 0, CHUNKS);
            }
            self.solids(&mut pass);
            self.cars(&mut pass, &self.standing_shadow[layer], frame, SHADOW_REACH);
        }
        self.roads(&mut encoder, frame);
        {
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("scene colour"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &target.color,
                    resolve_target: Some(&target.view),
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(wgpu::Color::BLACK),
                        store: wgpu::StoreOp::Discard,
                    },
                })],
                depth_stencil_attachment: Some(depth_attachment(
                    &target.depth,
                    0.0,
                    wgpu::StoreOp::Discard,
                )),
                timestamp_writes: None,
                occlusion_query_set: None,
            });
            pass.set_bind_group(1, &self.shadow_group, &[]);
            self.bind(&mut pass, &self.opaque);
            // Near objects first, so the costly road and scenery shading is rejected behind them.
            self.vehicles(&mut pass, moving.actors);
            if frame.bump.z > 0.0 {
                pass.draw_indexed(l.bump.clone(), 0, 0..1);
            }
            if !open {
                pass.draw_indexed(l.chunk.clone(), 0, CHUNKS);
            }
            self.solids(&mut pass);
            self.cars(&mut pass, &self.standing_opaque, frame, CARS_REACH);
            self.bind(&mut pass, &self.opaque);
            pass.draw_indexed(l.ground.clone(), 0, 0..1);
            if let (Some(surface), Some(road)) = (&self.surface, moving.road) {
                pass.set_pipeline(&self.uneven);
                let [behind, near, ahead] = road.parts(frame.eye.x);
                for (rows, part) in [
                    (&surface.coarse, behind),
                    (&surface.fine, near),
                    (&surface.coarse, ahead),
                ] {
                    pass.set_vertex_buffer(0, rows.slice(..));
                    pass.set_vertex_buffer(1, rows.slice((Row::LEN * 4) as u64..));
                    pass.draw(0..ROAD_VERTICES, part);
                }
                // The glass pass reads the slots again.
                pass.set_vertex_buffer(1, self.slots.slice(..));
            }
            if let (Some(ruts), true) = (&self.trail, frame.cover.iter().any(|c| *c != Vec4::ZERO))
            {
                pass.set_pipeline(&self.track);
                pass.set_vertex_buffer(0, ruts.slice(..));
                pass.set_vertex_buffer(1, ruts.slice((Trail::LEN * 4) as u64..));
                for part in moving.trail.iter().filter(|part| !part.is_empty()) {
                    pass.draw(0..6, part.clone());
                }
                pass.set_vertex_buffer(1, self.slots.slice(..));
            }
            // The sky sits at the cleared far depth, so it only shades uncovered samples.
            pass.set_pipeline(&self.sky);
            pass.draw(0..3, 0..1);
            if frame.sensor.w > 0.0 {
                pass.set_pipeline(&self.sensor);
                pass.draw(0..SENSOR_VERTICES, 0..1);
            }
            pass.set_pipeline(&self.glass);
            for (slot, (kind, _)) in self.others.iter().zip(moving.actors) {
                if let Some(car) = self.body(*kind) {
                    pass.set_bind_group(0, &slot.group, &[]);
                    car.buffers.bind(&mut pass);
                    pass.draw_indexed(car.shell.clone(), 0, 1..2);
                }
            }
            pass.set_bind_group(0, &self.globals_group, &[]);
            if let Some(car) = &self.car {
                car.buffers.bind(&mut pass);
                pass.draw_indexed(car.shell.clone(), 0, 1..2);
            }
            if frame.weather.y > 0.0 || frame.weather.z > 0.0 {
                pass.set_pipeline(&self.fall);
                pass.draw(0..3, 0..1);
            }
        }
        queue.submit([encoder.finish()]);
    }

    fn bind(&self, pass: &mut wgpu::RenderPass<'_>, pipeline: &wgpu::RenderPipeline) {
        pass.set_pipeline(pipeline);
        pass.set_bind_group(0, &self.globals_group, &[]);
        pass.set_vertex_buffer(1, self.slots.slice(..));
        self.common.bind(pass);
    }

    /// Draws the roads of the map flat, as the camera sees them. The ground reads the result.
    fn roads(&self, encoder: &mut wgpu::CommandEncoder, frame: &Frame) {
        let (Some(place), Some((_, view))) = (&self.place, &self.layer) else {
            return;
        };
        let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("scene map"),
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view,
                resolve_target: None,
                ops: wgpu::Operations {
                    load: wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT),
                    store: wgpu::StoreOp::Store,
                },
            })],
            depth_stencil_attachment: None,
            timestamp_writes: None,
            occlusion_query_set: None,
        });
        pass.set_bind_group(0, &self.globals_group, &[]);
        let eye = [frame.eye.x, frame.eye.y];
        let [pieces, marks] = map::near(&place.cells, eye, ROADS_REACH);
        if let Some(buffer) = &place.pieces {
            pass.set_vertex_buffer(0, buffer.slice(..));
            for pipeline in &self.lanes {
                pass.set_pipeline(pipeline);
                pieces.iter().for_each(|part| pass.draw(0..6, part.clone()));
            }
        }
        if let Some(buffer) = &place.marks {
            pass.set_vertex_buffer(0, buffer.slice(..));
            pass.set_pipeline(&self.marks);
            marks.iter().for_each(|part| pass.draw(0..6, part.clone()));
        }
    }

    /// Obstacles other than cars. Needs a pipeline and the slots of `bind`.
    fn solids(&self, pass: &mut wgpu::RenderPass<'_>) {
        if let Some(solids) = self.place.as_ref().and_then(|p| p.solids.as_ref()) {
            solids.bind(pass);
            pass.draw_indexed(0..solids.count, 0, 0..1);
        }
    }

    /// Standing cars near the camera. Leaves another pipeline and other buffers behind.
    fn cars(
        &self,
        pass: &mut wgpu::RenderPass<'_>,
        pipeline: &wgpu::RenderPipeline,
        frame: &Frame,
        reach: f32,
    ) {
        let (Some(place), Some(mesh)) = (&self.place, &self.parked) else {
            return;
        };
        let Some(cars) = &place.cars else { return };
        pass.set_pipeline(pipeline);
        pass.set_bind_group(0, &self.standing.group, &[]);
        mesh.bind(pass);
        pass.set_vertex_buffer(1, cars.slice(..));
        for (k, [x, y]) in (0..).zip(&place.spots) {
            if (x - frame.eye.x).hypot(y - frame.eye.y) < reach {
                pass.draw_indexed(0..mesh.count, 0, k..k + 1);
            }
        }
    }

    /// The simulated vehicle and the others. Leaves the globals of the simulated one bound.
    fn vehicles(&self, pass: &mut wgpu::RenderPass<'_>, actors: &[(VehicleKind, Frame)]) {
        self.vehicle(pass, self.car.as_ref());
        for (slot, (kind, _)) in self.others.iter().zip(actors) {
            pass.set_bind_group(0, &slot.group, &[]);
            self.vehicle(pass, self.body(*kind));
        }
        pass.set_bind_group(0, &self.globals_group, &[]);
    }

    fn vehicle(&self, pass: &mut wgpu::RenderPass<'_>, car: Option<&Vehicle>) {
        let l = &self.library;
        if let Some(car) = car {
            car.buffers.bind(pass);
            pass.draw_indexed(car.shell.clone(), 0, 1..2);
            pass.draw_indexed(car.fittings.clone(), 0, 1..2);
            self.common.bind(pass);
        }
        pass.draw_indexed(l.wheel.clone(), 0, 2..6);
        pass.draw_indexed(l.caliper.clone(), 0, 6..10);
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

/// What the colour pass reads: shadows, and the roads of a map if there is one.
fn shadow_group(
    device: &wgpu::Device,
    layout: &wgpu::BindGroupLayout,
    shadows: &wgpu::TextureView,
    sampler: &wgpu::Sampler,
    roads: Option<&wgpu::TextureView>,
) -> wgpu::BindGroup {
    let empty;
    let roads = match roads {
        Some(roads) => roads,
        None => {
            let usage = wgpu::TextureUsages::TEXTURE_BINDING;
            let one = texture(device, "scene no map", [1; 2], 1, 1, LAYER, usage);
            empty = one.create_view(&Default::default());
            &empty
        }
    };
    let entry = |binding, resource| wgpu::BindGroupEntry { binding, resource };
    device.create_bind_group(&wgpu::BindGroupDescriptor {
        label: Some("scene shadows"),
        layout,
        entries: &[
            entry(0, wgpu::BindingResource::TextureView(shadows)),
            entry(1, wgpu::BindingResource::Sampler(sampler)),
            entry(2, wgpu::BindingResource::TextureView(roads)),
        ],
    })
}

fn depth_attachment(
    view: &wgpu::TextureView,
    clear: f32,
    store: wgpu::StoreOp,
) -> wgpu::RenderPassDepthStencilAttachment<'_> {
    wgpu::RenderPassDepthStencilAttachment {
        view,
        depth_ops: Some(wgpu::Operations {
            load: wgpu::LoadOp::Clear(clear),
            store,
        }),
        stencil_ops: None,
    }
}

fn texture(
    device: &wgpu::Device,
    label: &str,
    size: [u32; 2],
    layers: u32,
    samples: u32,
    format: wgpu::TextureFormat,
    usage: wgpu::TextureUsages,
) -> wgpu::Texture {
    device.create_texture(&wgpu::TextureDescriptor {
        label: Some(label),
        size: wgpu::Extent3d {
            width: size[0],
            height: size[1],
            depth_or_array_layers: layers,
        },
        mip_level_count: 1,
        sample_count: samples,
        dimension: wgpu::TextureDimension::D2,
        format,
        usage: usage | wgpu::TextureUsages::RENDER_ATTACHMENT,
        view_formats: &[],
    })
}

#[cfg(test)]
mod tests {
    #[test]
    fn shader_is_valid_and_matches_the_uniform_size() {
        use wgpu::naga::{
            front::wgsl,
            valid::{Capabilities, ValidationFlags, Validator},
        };
        let module = wgsl::parse_str(include_str!("scene.wgsl")).unwrap();
        Validator::new(ValidationFlags::all(), Capabilities::empty())
            .validate(&module)
            .unwrap();
        let size = module
            .types
            .iter()
            .find(|(_, t)| t.name.as_deref() == Some("Globals"))
            .map(|(_, t)| match t.inner {
                wgpu::naga::TypeInner::Struct { span, .. } => span as usize,
                _ => 0,
            });
        assert_eq!(size, Some(super::Frame::LEN * 4));
    }
}
