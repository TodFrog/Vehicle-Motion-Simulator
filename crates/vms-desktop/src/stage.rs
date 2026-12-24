//! Puts the simulated world into the 3D view: the other vehicles at the shown moment and the area
//! that one sensor sees.
use crate::{
    app::Workbench,
    scene::{self, Actor, Sensor},
};
use vms_lab::world::{Outline, Pose, World};
use vms_vehicle::VehicleKind;

// Carry the ground centre and the physical box dimensions all the way to
// the renderer, including imported actors with non-catalogue dimensions.
fn actor(kind: VehicleKind, size_m: [f64; 3], pose: Pose) -> Actor {
    Actor {
        kind,
        size_m,
        position_m: [pose.x_m, pose.y_m, pose.z_m],
        yaw_rad: pose.yaw_rad,
    }
}

fn sensor(world: &World, selected: Option<usize>) -> Option<Sensor> {
    let s = selected
        .and_then(|i| world.sensors.get(i))
        .or_else(|| {
            world
                .acc
                .as_ref()
                .and_then(|acc| world.sensors.iter().find(|s| s.id == acc.sensor))
        })
        .or_else(|| world.sensors.first())?;
    Some(Sensor {
        origin_m: s.position_m,
        yaw_rad: s.yaw_deg.to_radians(),
        half_angle_rad: 0.5 * s.horizontal_fov_deg.to_radians(),
        range_m: s.range_m,
    })
}

impl Workbench {
    pub(crate) fn stage_scene(&mut self) {
        let Some(trace) = &self.run.experiment else {
            let world = &self.setup.lab.world;
            let mut actors =
                [actor(VehicleKind::Sedan, [1.; 3], Pose::default()); scene::MAX_ACTORS];
            let mut n = 0;
            if !self.has_trace() && self.movie.show_traffic {
                let outline = Outline::of(&self.draft.params);
                for vehicle in world.traffic.iter().take(scene::MAX_ACTORS) {
                    if let Some(pose) = vehicle.pose(0., &outline) {
                        actors[n] = actor(vehicle.kind, vehicle.size_m, pose);
                        n += 1;
                    }
                }
            }
            self.scene.set_actors(&actors[..n]);
            self.scene
                .set_sensor(if !self.has_trace() && self.movie.show_sensor {
                    sensor(world, self.equipment.world_editor.selected)
                } else {
                    None
                });
            return;
        };
        let world = &trace.setup.lab.world;
        let tick = self.tick();
        if self.movie.show_traffic {
            let mut actors =
                [actor(VehicleKind::Sedan, [1.; 3], Pose::default()); scene::MAX_ACTORS];
            let mut count = 0;
            for (target, vehicle) in trace.frames[tick]
                .targets
                .iter()
                .zip(&world.traffic)
                .take(actors.len())
            {
                if let Some(t) = target {
                    actors[count] = actor(vehicle.kind, vehicle.size_m, t.pose);
                    count += 1;
                }
            }
            self.scene.set_actors(&actors[..count]);
        } else {
            self.scene.set_actors(&[]);
        }
        self.scene.set_sensor(if self.movie.show_sensor {
            sensor(world, self.equipment.world_editor.selected)
        } else {
            None
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn traffic_uses_its_recorded_box_not_the_catalogue_dimensions() {
        for kind in VehicleKind::ALL {
            for yaw_rad in [0., 1.2, -2.8] {
                let a = actor(
                    kind,
                    [12., 2.5, 2.8],
                    Pose {
                        x_m: 11.,
                        y_m: -3.,
                        z_m: 0.2,
                        yaw_rad,
                        ..Default::default()
                    },
                );
                assert_eq!(a.position_m, [11., -3., 0.2]);
                assert_eq!(a.size_m, [12., 2.5, 2.8]);
                assert_eq!(a.yaw_rad, yaw_rad);
            }
        }
    }
}
