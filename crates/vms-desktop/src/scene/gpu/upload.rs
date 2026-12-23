//! What the graphics card keeps between frames: vehicles, the road, the wheel tracks and the map.
use super::Renderer;
use crate::scene::{
    map::{Cell, Layout},
    mesh::{Car, Mesh},
    road::{Road, Row},
    surface::Trail,
    things,
};
use crate::vehicle::Body;
use std::ops::Range;
use vms_lab::map::Obstacle;
use vms_vehicle::VehicleKind;
use wgpu::util::DeviceExt;

pub(super) struct Buffers {
    pub(super) vertices: wgpu::Buffer,
    pub(super) indices: wgpu::Buffer,
    pub(super) count: u32,
}

impl Buffers {
    pub(super) fn new(device: &wgpu::Device, label: &str, mesh: &Mesh) -> Self {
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
    pub(super) fn bind(&self, pass: &mut wgpu::RenderPass<'_>) {
        pass.set_vertex_buffer(0, self.vertices.slice(..));
        pass.set_index_buffer(self.indices.slice(..), wgpu::IndexFormat::Uint32);
    }
}

pub(super) struct Vehicle {
    pub(super) body: &'static Body,
    pub(super) buffers: Buffers,
    pub(super) shell: Range<u32>,
    pub(super) fittings: Range<u32>,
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
pub(super) struct Surface {
    pub(super) fine: wgpu::Buffer,
    pub(super) coarse: wgpu::Buffer,
}

/// Roads and obstacles of a map, uploaded once.
pub(super) struct Place {
    pub(super) pieces: Option<wgpu::Buffer>,
    pub(super) marks: Option<wgpu::Buffer>,
    pub(super) cells: Vec<Cell>,
    pub(super) solids: Option<Buffers>,
    pub(super) cars: Option<wgpu::Buffer>,
    /// Positions of the cars, m.
    pub(super) spots: Vec<[f32; 2]>,
}

impl Renderer {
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

    pub(super) fn body(&self, kind: VehicleKind) -> Option<&Vehicle> {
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
            let mesh = things::parked();
            self.parked = Some(Buffers::new(device, "scene standing cars", &mesh));
        }
        self.fit_layer(device);
    }
}
