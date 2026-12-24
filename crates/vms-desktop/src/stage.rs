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
        let (actors, sensor) = self.surroundings();
        self.scene.set_actors(&actors);
        self.scene.set_sensor(sensor);
    }

    fn surroundings(&self) -> (Vec<Actor>, Option<Sensor>) {
        let trace = self.run.experiment.as_ref();
        // Without a result the start of the present setup is shown. The result of a test without an
        // experiment has no surroundings.
        let visible = trace.is_some() || !self.has_trace();
        let world = &trace.map_or(&self.setup, |t| &t.setup).lab.world;
        let mut actors = Vec::new();
        if visible && self.movie.show_traffic {
            let frame = trace.map(|t| &t.frames[self.tick()]);
            let car = Outline::of(&self.draft.params);
            for (i, vehicle) in world.traffic.iter().enumerate().take(scene::MAX_ACTORS) {
                let pose = match frame {
                    Some(frame) => frame.targets.get(i).and_then(|t| Some(t.as_ref()?.pose)),
                    None => vehicle.pose(0., &car),
                };
                actors.extend(pose.map(|pose| actor(vehicle.kind, vehicle.size_m, pose)));
            }
        }
        let sensor = (visible && self.movie.show_sensor)
            .then(|| sensor(world, self.equipment.world_editor.selected))
            .flatten();
        (actors, sensor)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{testkit::App, work::Request};
    use std::sync::Arc;
    use vms_lab::world::{Example, Traffic};

    #[test]
    fn the_shown_moment_decides_which_vehicles_are_drawn() {
        let mut app = App::open(&["vms", "--fresh", "--staged"]);
        let mut world = Example::Following.world(&app.work.draft.params, 50., 2, true);
        world.acc.as_mut().unwrap().sensor = world.sensors[1].id.clone();
        world.traffic = (0..6)
            .map(|i| Traffic::leading(&format!("car-{i}"), 20. * f64::from(i + 1), 60.))
            .collect();
        Arc::make_mut(&mut app.work.setup).lab.world = world.clone();
        app.work.lab_changed();
        app.pass_edit_delay();
        let x = |app: &App| -> Vec<f64> {
            let (actors, _) = app.work.surroundings();
            actors.iter().map(|a| a.position_m[0]).collect()
        };

        // The first cars at the start, and the area of the sensor that the ACC uses.
        assert!(!app.work.has_trace());
        let car = Outline::of(&app.work.draft.params);
        let first = &world.traffic[..scene::MAX_ACTORS];
        let start: Vec<_> = first
            .iter()
            .map(|t| t.pose(0., &car).unwrap().x_m)
            .collect();
        assert_eq!(x(&app), start);
        let seen = |app: &App| app.work.surroundings().1.map(|s| s.origin_m);
        assert_eq!(seen(&app), Some(world.sensors[1].position_m));
        app.work.equipment.world_editor.selected = Some(0);
        assert_eq!(seen(&app), Some(world.sensors[0].position_m));

        // The recorded places at the shown time
        app.work.start(&app.window.ctx, Request::Preview);
        app.finish();
        app.work.time = app.work.duration();
        let trace = app.work.run.experiment.clone().unwrap();
        let last = trace.frames.last().unwrap().targets.iter().flatten();
        let last: Vec<_> = last.map(|t| t.pose.x_m).collect();
        assert_eq!(last.len(), scene::MAX_ACTORS);
        assert!(x(&app) == last && last[0] > start[0]);
        app.work.movie.show_traffic = false;
        app.work.movie.show_sensor = false;
        assert!(x(&app).is_empty() && seen(&app).is_none());

        // A result without an experiment
        app.work.movie.show_traffic = true;
        app.work.movie.show_sensor = true;
        app.work.run.experiment = None;
        assert!(app.work.has_trace() && x(&app).is_empty() && seen(&app).is_none());
    }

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
