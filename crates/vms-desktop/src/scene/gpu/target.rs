//! The textures the scene is drawn into. They follow the size of the picture.
use super::{COLOR, DEPTH, LAYER, Renderer, SAMPLES};

pub(super) struct Target {
    pub(super) size: [u32; 2],
    pub(super) color: wgpu::TextureView,
    pub(super) depth: wgpu::TextureView,
    pub(super) output: wgpu::Texture,
    pub(super) view: wgpu::TextureView,
}

impl Renderer {
    /// Keeps the texture with the roads as large as the picture, and drops it without a map.
    pub(super) fn fit_layer(&mut self, device: &wgpu::Device) {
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
}

/// What the colour pass reads: shadows, and the roads of a map if there is one.
pub(super) fn shadow_group(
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

pub(super) fn texture(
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
