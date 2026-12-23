//! The passes of one picture and their order.
use super::{Renderer, upload::Vehicle};
use crate::scene::{
    map,
    road::{Road, Row},
    surface::Trail,
    things,
    uniforms::{CHUNKS, Frame, ROAD_VERTICES, SENSOR_VERTICES},
};
use glam::Vec4;
use std::ops::Range;
use vms_vehicle::VehicleKind;

/// What changes between frames besides the globals.
pub struct Moving<'a> {
    pub road: Option<&'a Road>,
    pub trail: [Range<u32>; 4],
    pub actors: &'a [(VehicleKind, Frame)],
}

/// Roads farther from the camera are lost in the haze, m.
const ROADS_REACH: f32 = 1000.0;
/// The same for standing cars, and for those whose shadow can be seen, m.
const CARS_REACH: f32 = 400.0;
const SHADOW_REACH: f32 = 140.0;

impl Renderer {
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
            frame.style = things::body().style();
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
            self.bind(&mut pass, &self.pipelines.shadow[layer]);
            self.vehicles(&mut pass, moving.actors);
            if layer == 1 && !open {
                pass.draw_indexed(l.chunk.clone(), 0, CHUNKS);
            }
            self.solids(&mut pass);
            self.cars(
                &mut pass,
                &self.pipelines.standing_shadow[layer],
                frame,
                SHADOW_REACH,
            );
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
            self.bind(&mut pass, &self.pipelines.opaque);
            // Near objects first, so the costly road and scenery shading is rejected behind them.
            self.vehicles(&mut pass, moving.actors);
            if frame.bump.z > 0.0 {
                pass.draw_indexed(l.bump.clone(), 0, 0..1);
            }
            if !open {
                pass.draw_indexed(l.chunk.clone(), 0, CHUNKS);
            }
            self.solids(&mut pass);
            self.cars(&mut pass, &self.pipelines.standing, frame, CARS_REACH);
            self.bind(&mut pass, &self.pipelines.opaque);
            pass.draw_indexed(l.ground.clone(), 0, 0..1);
            if let (Some(surface), Some(road)) = (&self.surface, moving.road) {
                pass.set_pipeline(&self.pipelines.uneven);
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
                pass.set_pipeline(&self.pipelines.track);
                pass.set_vertex_buffer(0, ruts.slice(..));
                pass.set_vertex_buffer(1, ruts.slice((Trail::LEN * 4) as u64..));
                for part in moving.trail.iter().filter(|part| !part.is_empty()) {
                    pass.draw(0..6, part.clone());
                }
                pass.set_vertex_buffer(1, self.slots.slice(..));
            }
            // The sky sits at the cleared far depth, so it only shades uncovered samples.
            pass.set_pipeline(&self.pipelines.sky);
            pass.draw(0..3, 0..1);
            if frame.sensor.w > 0.0 {
                pass.set_pipeline(&self.pipelines.sensor);
                pass.draw(0..SENSOR_VERTICES, 0..1);
            }
            pass.set_pipeline(&self.pipelines.glass);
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
                pass.set_pipeline(&self.pipelines.fall);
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
            for pipeline in &self.pipelines.lanes {
                pass.set_pipeline(pipeline);
                pieces.iter().for_each(|part| pass.draw(0..6, part.clone()));
            }
        }
        if let Some(buffer) = &place.marks {
            pass.set_vertex_buffer(0, buffer.slice(..));
            pass.set_pipeline(&self.pipelines.marks);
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
