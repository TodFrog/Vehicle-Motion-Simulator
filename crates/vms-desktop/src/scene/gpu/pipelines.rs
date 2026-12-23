//! How the parts of `scene.wgsl` are combined into the pipelines of the passes.
use super::{COLOR, DEPTH, LAYER, SAMPLES};
use crate::scene::{mesh::STRIDE, road::Row, surface::Trail, things::Car as Standing};
use wgpu::VertexStepMode::{Instance, Vertex};

pub(super) struct Pipelines {
    /// One for each cascade.
    pub shadow: [wgpu::RenderPipeline; 2],
    pub standing_shadow: [wgpu::RenderPipeline; 2],
    pub opaque: wgpu::RenderPipeline,
    pub standing: wgpu::RenderPipeline,
    pub uneven: wgpu::RenderPipeline,
    pub track: wgpu::RenderPipeline,
    pub sky: wgpu::RenderPipeline,
    pub sensor: wgpu::RenderPipeline,
    pub glass: wgpu::RenderPipeline,
    pub fall: wgpu::RenderPipeline,
    /// Gravel, edge lines and asphalt in this order.
    pub lanes: [wgpu::RenderPipeline; 3],
    pub marks: wgpu::RenderPipeline,
}

impl Pipelines {
    pub fn new(
        device: &wgpu::Device,
        globals: &wgpu::BindGroupLayout,
        shadows: &wgpu::BindGroupLayout,
    ) -> Self {
        let layout = |groups: &[&wgpu::BindGroupLayout]| {
            device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
                label: Some("scene"),
                bind_group_layouts: groups,
                push_constant_ranges: &[],
            })
        };
        let make = Maker {
            device,
            shader: device.create_shader_module(wgpu::ShaderModuleDescriptor {
                label: Some("scene"),
                source: wgpu::ShaderSource::Wgsl(include_str!("../scene.wgsl").into()),
            }),
            without_shadows: layout(&[globals]),
            with_shadows: layout(&[globals, shadows]),
        };
        let mesh = wgpu::vertex_attr_array![0 => Float32x3, 1 => Float32x3, 2 => Float32x4, 3 => Float32x4];
        let slot = wgpu::vertex_attr_array![4 => Uint32];
        let car = wgpu::vertex_attr_array![4 => Float32x4, 5 => Float32x4, 6 => Float32x4, 7 => Float32x4];
        let mesh = buffer(STRIDE * 4, Vertex, &mesh);
        let parts = [mesh.clone(), buffer(4, Instance, &slot)];
        let cars = [mesh, buffer(size_of::<Standing>(), Instance, &car)];
        // Each instance lies between two neighbours, so the same rows are bound twice.
        let from = wgpu::vertex_attr_array![0 => Float32x4, 1 => Float32x2];
        let to = wgpu::vertex_attr_array![2 => Float32x4, 3 => Float32x2];
        let rows = [&from, &to].map(|a| buffer(Row::LEN * 4, Instance, a));
        let from = wgpu::vertex_attr_array![0 => Float32x4, 1 => Float32x4, 2 => Float32x2];
        let to = wgpu::vertex_attr_array![3 => Float32x4, 4 => Float32x4, 5 => Float32x2];
        let ruts = [&from, &to].map(|a| buffer(Trail::LEN * 4, Instance, a));
        let piece = wgpu::vertex_attr_array![0 => Float32x4, 1 => Float32x4];
        let mark = wgpu::vertex_attr_array![0 => Float32x4, 1 => Float32x4, 2 => Float32x4, 3 => Float32x4];
        Self {
            shadow: ["vs_shadow_near", "vs_shadow_far"]
                .map(|vertex| make.scene(vertex, "fs_shadow", Pass::Shadow, &parts)),
            standing_shadow: ["vs_standing_near", "vs_standing_far"]
                .map(|vertex| make.scene(vertex, "fs_shadow", Pass::Shadow, &cars)),
            opaque: make.scene("vs_main", "fs_main", Pass::Opaque, &parts),
            standing: make.scene("vs_standing", "fs_main", Pass::Opaque, &cars),
            uneven: make.scene("vs_road", "fs_main", Pass::Road, &rows),
            track: make.scene("vs_track", "fs_track", Pass::Glass, &ruts),
            sky: make.scene("vs_sky", "fs_sky", Pass::Sky, &[]),
            sensor: make.scene("vs_sensor", "fs_sensor", Pass::Glass, &[]),
            glass: make.scene("vs_main", "fs_glass", Pass::Glass, &parts),
            fall: make.scene("vs_sky", "fs_fall", Pass::Fall, &[]),
            lanes: ["fs_shoulder", "fs_edge", "fs_paved"]
                .map(|fragment| make.map("vs_lane", fragment, &piece)),
            marks: make.map("vs_mark", "fs_mark", &mark),
        }
    }
}

fn buffer(
    stride: usize,
    step_mode: wgpu::VertexStepMode,
    attributes: &[wgpu::VertexAttribute],
) -> wgpu::VertexBufferLayout<'_> {
    wgpu::VertexBufferLayout {
        array_stride: stride as u64,
        step_mode,
        attributes,
    }
}

/// What a pipeline does with the depth and with the colour behind it.
#[derive(Clone, Copy, PartialEq)]
enum Pass {
    /// Depth only.
    Shadow,
    /// Alpha softens the edges.
    Opaque,
    Road,
    /// Only where nothing else was drawn.
    Sky,
    /// Blended over what lies behind it.
    Glass,
    /// Blended over the whole picture.
    Fall,
}

struct Maker<'a> {
    device: &'a wgpu::Device,
    shader: wgpu::ShaderModule,
    without_shadows: wgpu::PipelineLayout,
    with_shadows: wgpu::PipelineLayout,
}

impl Maker<'_> {
    fn vertex<'a>(
        &'a self,
        entry: &'a str,
        buffers: &'a [wgpu::VertexBufferLayout<'a>],
    ) -> wgpu::VertexState<'a> {
        wgpu::VertexState {
            module: &self.shader,
            entry_point: Some(entry),
            compilation_options: Default::default(),
            buffers,
        }
    }

    fn fragment<'a>(
        &'a self,
        entry: &'a str,
        targets: &'a [Option<wgpu::ColorTargetState>],
    ) -> Option<wgpu::FragmentState<'a>> {
        Some(wgpu::FragmentState {
            module: &self.shader,
            entry_point: Some(entry),
            compilation_options: Default::default(),
            targets,
        })
    }

    /// For the shadow maps and for the colour pass.
    fn scene(
        &self,
        vertex: &str,
        fragment: &str,
        pass: Pass,
        buffers: &[wgpu::VertexBufferLayout<'_>],
    ) -> wgpu::RenderPipeline {
        let shadow = pass == Pass::Shadow;
        let color = [Some(wgpu::ColorTargetState {
            format: COLOR,
            blend: matches!(pass, Pass::Glass | Pass::Fall)
                .then_some(wgpu::BlendState::PREMULTIPLIED_ALPHA_BLENDING),
            // Alpha only drives coverage; the output stays opaque for the interface.
            write_mask: wgpu::ColorWrites::COLOR,
        })];
        let bias = wgpu::DepthBiasState {
            constant: 2,
            slope_scale: 2.0,
            clamp: 0.0,
        };
        self.device
            .create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some(fragment),
                layout: Some(if shadow {
                    &self.without_shadows
                } else {
                    &self.with_shadows
                }),
                vertex: self.vertex(vertex, buffers),
                fragment: self.fragment(fragment, if shadow { &[] } else { &color }),
                primitive: Default::default(),
                depth_stencil: Some(wgpu::DepthStencilState {
                    format: DEPTH,
                    depth_write_enabled: matches!(pass, Pass::Shadow | Pass::Opaque | Pass::Road),
                    // The colour pass uses reversed depth for even precision over the long road.
                    depth_compare: match pass {
                        Pass::Shadow => wgpu::CompareFunction::Less,
                        Pass::Opaque | Pass::Road | Pass::Glass => wgpu::CompareFunction::Greater,
                        Pass::Sky => wgpu::CompareFunction::Equal,
                        Pass::Fall => wgpu::CompareFunction::Always,
                    },
                    stencil: Default::default(),
                    bias: if shadow { bias } else { Default::default() },
                }),
                multisample: wgpu::MultisampleState {
                    count: if shadow { 1 } else { SAMPLES },
                    mask: !0,
                    alpha_to_coverage_enabled: pass == Pass::Opaque,
                },
                multiview: None,
                cache: None,
            })
    }

    /// For the flat picture of the roads of a map. Each instance is one piece.
    fn map(
        &self,
        vertex: &str,
        fragment: &str,
        attributes: &[wgpu::VertexAttribute],
    ) -> wgpu::RenderPipeline {
        self.device
            .create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some(fragment),
                layout: Some(&self.without_shadows),
                vertex: self.vertex(
                    vertex,
                    &[buffer(attributes.len() * 16, Instance, attributes)],
                ),
                fragment: self.fragment(
                    fragment,
                    &[Some(wgpu::ColorTargetState {
                        format: LAYER,
                        blend: Some(wgpu::BlendState::PREMULTIPLIED_ALPHA_BLENDING),
                        write_mask: wgpu::ColorWrites::ALL,
                    })],
                ),
                primitive: Default::default(),
                depth_stencil: None,
                multisample: Default::default(),
                multiview: None,
                cache: None,
            })
    }
}
