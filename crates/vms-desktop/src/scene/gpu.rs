//! Offscreen wgpu renderer: two shadow cascades, then a multisampled colour pass.
use super::mesh::{Library, STRIDE};
use glam::{Mat4, Vec3, Vec4};
use std::ops::Range;
use wgpu::util::DeviceExt;

pub const COLOR: wgpu::TextureFormat = wgpu::TextureFormat::Rgba8UnormSrgb;
const DEPTH: wgpu::TextureFormat = wgpu::TextureFormat::Depth32Float;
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
}

impl Frame {
    const LEN: usize = 16 * (3 + MODELS) + 4 * 9;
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

pub struct Renderer {
    library: Library,
    vertices: wgpu::Buffer,
    indices: wgpu::Buffer,
    slots: wgpu::Buffer,
    globals: wgpu::Buffer,
    globals_group: wgpu::BindGroup,
    shadow_group: wgpu::BindGroup,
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
        let buffer = |label, contents: &[u8], usage| {
            device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
                label: Some(label),
                contents,
                usage,
            })
        };
        let vertices = buffer(
            "scene vertices",
            bytemuck::cast_slice(&library.mesh.vertices),
            wgpu::BufferUsages::VERTEX,
        );
        let indices = buffer(
            "scene indices",
            bytemuck::cast_slice(&library.mesh.indices),
            wgpu::BufferUsages::INDEX,
        );
        library.mesh = Default::default();
        // Model slots come from an instance buffer: `instance_index` ignored the first instance on DX12.
        let slots = buffer(
            "scene slots",
            bytemuck::cast_slice(&std::array::from_fn::<u32, MODELS, _>(|k| k as u32)),
            wgpu::BufferUsages::VERTEX,
        );
        let globals = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("scene globals"),
            size: (Frame::LEN * 4) as u64,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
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
        let globals_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("scene globals"),
            layout: &globals_layout,
            entries: &[wgpu::BindGroupEntry {
                binding: 0,
                resource: globals.as_entire_binding(),
            }],
        });
        let shadow_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("scene shadows"),
            layout: &shadow_layout,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: wgpu::BindingResource::TextureView(&shadow_map.create_view(
                        &wgpu::TextureViewDescriptor {
                            dimension: Some(wgpu::TextureViewDimension::D2Array),
                            ..Default::default()
                        },
                    )),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::Sampler(&sampler),
                },
            ],
        });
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
        let pipeline = |vertex: &str, fragment: &str, pass: Pass| {
            let color = [Some(wgpu::ColorTargetState {
                format: COLOR,
                blend: (pass == Pass::Glass)
                    .then_some(wgpu::BlendState::PREMULTIPLIED_ALPHA_BLENDING),
                // Alpha only drives coverage; the output stays opaque for the interface.
                write_mask: wgpu::ColorWrites::COLOR,
            })];
            let shadow = pass == Pass::Shadow;
            device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some(fragment),
                layout: Some(if shadow { &depth_layout } else { &color_layout }),
                vertex: wgpu::VertexState {
                    module: &shader,
                    entry_point: Some(vertex),
                    compilation_options: Default::default(),
                    buffers: if pass == Pass::Sky { &[] } else { &geometry },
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
                    depth_write_enabled: matches!(pass, Pass::Shadow | Pass::Opaque),
                    // The colour pass uses reversed depth for even precision over the long road.
                    depth_compare: match pass {
                        Pass::Shadow => wgpu::CompareFunction::Less,
                        Pass::Sky => wgpu::CompareFunction::Equal,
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
                    alpha_to_coverage_enabled: pass == Pass::Opaque,
                },
                multiview: None,
                cache: None,
            })
        };
        Self {
            shadow: ["vs_shadow_near", "vs_shadow_far"]
                .map(|entry| pipeline(entry, "fs_shadow", Pass::Shadow)),
            sky: pipeline("vs_sky", "fs_sky", Pass::Sky),
            opaque: pipeline("vs_main", "fs_main", Pass::Opaque),
            glass: pipeline("vs_main", "fs_glass", Pass::Glass),
            library,
            vertices,
            indices,
            slots,
            globals,
            globals_group,
            shadow_group,
            shadow_layers,
            target: None,
        }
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
        true
    }

    pub fn output(&self) -> Option<(&wgpu::Texture, &wgpu::TextureView)> {
        self.target.as_ref().map(|t| (&t.output, &t.view))
    }

    pub fn render(&self, device: &wgpu::Device, queue: &wgpu::Queue, frame: &Frame) {
        let Some(target) = &self.target else { return };
        queue.write_buffer(&self.globals, 0, bytemuck::cast_slice(&frame.floats()));
        let mut encoder = device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
            label: Some("scene"),
        });
        let l = &self.library;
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
            self.vehicle(&mut pass);
            if layer == 1 {
                pass.draw_indexed(l.chunk.clone(), 0, CHUNKS);
            }
        }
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
            self.vehicle(&mut pass);
            if frame.bump.z > 0.0 {
                pass.draw_indexed(l.bump.clone(), 0, 0..1);
            }
            pass.draw_indexed(l.chunk.clone(), 0, CHUNKS);
            pass.draw_indexed(l.ground.clone(), 0, 0..1);
            // The sky sits at the cleared far depth, so it only shades uncovered samples.
            pass.set_pipeline(&self.sky);
            pass.draw(0..3, 0..1);
            pass.set_pipeline(&self.glass);
            pass.draw_indexed(l.shell.clone(), 0, 1..2);
        }
        queue.submit([encoder.finish()]);
    }

    fn bind(&self, pass: &mut wgpu::RenderPass<'_>, pipeline: &wgpu::RenderPipeline) {
        pass.set_pipeline(pipeline);
        pass.set_bind_group(0, &self.globals_group, &[]);
        pass.set_vertex_buffer(0, self.vertices.slice(..));
        pass.set_vertex_buffer(1, self.slots.slice(..));
        pass.set_index_buffer(self.indices.slice(..), wgpu::IndexFormat::Uint32);
    }

    fn vehicle(&self, pass: &mut wgpu::RenderPass<'_>) {
        let l = &self.library;
        pass.draw_indexed(l.shell.clone(), 0, 1..2);
        pass.draw_indexed(l.fittings.clone(), 0, 1..2);
        pass.draw_indexed(l.wheel.clone(), 0, 2..6);
        pass.draw_indexed(l.caliper.clone(), 0, 6..10);
    }
}

#[derive(Clone, Copy, PartialEq)]
enum Pass {
    Shadow,
    Sky,
    Opaque,
    Glass,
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
