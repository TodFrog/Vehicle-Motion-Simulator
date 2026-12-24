//! Side views, painted with egui shapes only. The wheelbase and wheel size come from the vehicle
//! catalog.
mod canvas;
mod painter;

use eframe::egui::{Pos2, pos2};
pub use painter::paint;
use std::sync::OnceLock;

/// Metres from the front axle, x forward and z up. `true` marks a corner, other points are smoothed.
type Path = &'static [(f32, f32, bool)];

/// Closed outline from the lower front corner over the roof to the lower rear corner.
pub struct Outline {
    points: Path,
    /// Made when the vehicle is first painted.
    smooth: OnceLock<Vec<Pos2>>,
}

impl Outline {
    pub const fn new(points: Path) -> Self {
        Self {
            points,
            smooth: OnceLock::new(),
        }
    }
    fn smooth(&self) -> &[Pos2] {
        self.smooth.get_or_init(|| smooth(self.points))
    }
    /// Smallest and largest x, and the height of the roof.
    fn extent(&self) -> (f32, f32, f32) {
        let start = (f32::MAX, f32::MIN, 0.0_f32);
        self.smooth()
            .iter()
            .fold(start, |s, p| (s.0.min(p.x), s.1.max(p.x), s.2.max(p.y)))
    }
}

/// Side window between two leaning edges: front x, front lean, rear x, rear lean.
/// Edges are given at the window line and move by the lean per metre of height.
type Pane = [f32; 4];

pub struct SideView {
    pub outline: Outline,
    /// Window line heights at the front axle and per metre towards the front.
    pub belt: [f32; 2],
    /// Distance between the roof edge and the windows.
    pub frame: f32,
    pub panes: &'static [Pane],
    /// Door shut lines: x at the window line and lean.
    pub doors: &'static [[f32; 2]],
    pub handles: &'static [f32],
    /// Height of the dark lower trim.
    pub trim: f32,
    pub head: &'static [(f32, f32)],
    pub tail: &'static [(f32, f32)],
    pub mirror: [f32; 2],
    pub spokes: usize,
    /// Dark cladding around the wheel openings instead of a painted lip.
    pub clad: bool,
    pub roof: Roof,
    pub wing: Option<Wing>,
    pub bed: Option<BedSide>,
}

impl SideView {
    /// Height of the window line.
    fn window_line(&self, x: f32) -> f32 {
        self.belt[0] + self.belt[1] * x
    }
}

/// What stands on the roof.
pub enum Roof {
    Plain,
    Rails,
    /// Line above the rear window.
    Spoiler([(f32, f32); 3]),
}

/// Rear wing on the boot.
pub struct Wing {
    pub stand: [(f32, f32); 4],
    pub blade: [(f32, f32); 3],
}

/// Cargo bed of a high vehicle, which also gets side steps and bright bumpers.
pub struct BedSide {
    /// Upper end of the gap behind the cabin.
    pub gap: (f32, f32),
    /// Front end of the upper edge, and the height of its rear end.
    pub rim: (f32, f32),
    pub rim_rear: f32,
}

/// Catmull-Rom outline through the smooth points, with straight tangents at corners.
fn smooth(path: Path) -> Vec<Pos2> {
    let at = |i: usize| pos2(path[i].0, path[i].1);
    let mut out = Vec::with_capacity(path.len() * 8);
    for i in 0..path.len() - 1 {
        let (a, b) = (at(i), at(i + 1));
        let before = if path[i].2 { a } else { at(i - 1) };
        let after = if path[i + 1].2 { b } else { at(i + 2) };
        // Limited tangents keep uneven spacing from overshooting.
        let length = (b - a).length();
        let tangent = |v: eframe::egui::Vec2| v.normalized() * length;
        let ta = tangent(b - before);
        let tb = tangent(after - a);
        for k in 0..8 {
            let t = k as f32 / 8.0;
            let (t2, t3) = (t * t, t * t * t);
            let p = a.to_vec2() * (2.0 * t3 - 3.0 * t2 + 1.0)
                + ta * (t3 - 2.0 * t2 + t)
                + b.to_vec2() * (3.0 * t2 - 2.0 * t3)
                + tb * (t3 - t2);
            out.push(p.to_pos2());
        }
    }
    out.push(at(path.len() - 1));
    out
}

#[cfg(test)]
mod tests {
    use super::{super::Vehicle, *};
    use eframe::egui::{self, Context, Painter, RawInput, Rect, vec2};
    use vms_vehicle::{VehicleKind, catalog::Design};

    #[test]
    fn the_reference_vehicle_has_its_own_drawing_in_its_listed_size() {
        let ctx = Context::default();
        let shapes = |rect: Rect, f: &dyn Fn(&Painter, Rect)| {
            let out = ctx.run(RawInput::default(), |ctx| {
                f(&ctx.layer_painter(egui::LayerId::background()), rect);
            });
            let shapes = out.shapes.into_iter().map(|s| s.shape);
            shapes.collect::<Vec<_>>()
        };
        let params = vms_vehicle::ioniq5();
        let size = params.vehicle_size();
        let car = Vehicle::for_params(&params);
        let (tail, nose, roof) = car.side.outline.extent();
        for (drawn, listed) in [
            (nose - tail, size.length_m),
            (roof, size.height_m),
            (nose, size.front_overhang_m),
        ] {
            assert!((drawn - listed as f32).abs() < 0.01, "{drawn} {listed}");
        }
        for (w, h) in [(160.0, 60.0), (280.0, 100.0), (90.0, 80.0), (104.0, 44.0)] {
            let rect = Rect::from_min_size(pos2(20.0, 30.0), vec2(w, h));
            let own = shapes(rect, &|p, r| paint(p, r, car));
            assert!(own.len() > 30);
            for shape in &own {
                let bounds = shape.visual_bounding_rect();
                assert!(rect.expand(1.0).contains_rect(bounds), "{bounds:?}");
            }
            let suv = Vehicle::of(VehicleKind::Suv);
            let shared = shapes(rect, &|p, r| paint(p, r, suv));
            assert!(own != shared);
        }
    }

    #[test]
    fn a_vehicle_without_a_variant_has_the_drawing_of_its_kind() {
        for kind in VehicleKind::ALL {
            let plain = Design::standard(kind).params();
            let own = Vehicle::for_params(&plain);
            assert!(std::ptr::eq(own, Vehicle::of(kind)), "{kind:?}");
        }
    }

    #[test]
    fn drawings_match_the_catalog_and_stay_inside_their_card() {
        let ctx = Context::default();
        for kind in VehicleKind::ALL {
            let size = kind.size();
            let (tail, nose, roof) = Vehicle::of(kind).side.outline.extent();
            for (drawn, listed) in [
                (nose - tail, size.length_m),
                (roof, size.height_m),
                (nose, size.front_overhang_m),
            ] {
                assert!(
                    (drawn - listed as f32).abs() < 0.03,
                    "{kind:?} {drawn} {listed}"
                );
            }
            for (w, h) in [(160.0, 60.0), (280.0, 100.0), (90.0, 80.0)] {
                let rect = Rect::from_min_size(pos2(20.0, 30.0), vec2(w, h));
                let out = ctx.run(RawInput::default(), |ctx| {
                    let layer = egui::LayerId::background();
                    paint(&ctx.layer_painter(layer), rect, Vehicle::of(kind));
                });
                assert!(out.shapes.len() > 30);
                for shape in out.shapes {
                    let bounds = shape.shape.visual_bounding_rect();
                    assert!(bounds.is_finite(), "{kind:?}");
                    assert!(
                        rect.expand(1.0).contains_rect(bounds),
                        "{kind:?} {bounds:?}"
                    );
                }
            }
        }
    }
}
