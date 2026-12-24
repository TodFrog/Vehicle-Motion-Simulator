//! The curve of one signal, reduced once per run and width. A frame of the user interface never
//! walks through the samples.
use crate::ui::plot::trace_points;
use eframe::egui::{Id, Ui};
use std::sync::{Arc, Weak};
use vms_runner::full::Sample;

pub(super) struct Curve {
    /// A weak pointer keeps the address from being reused by a later run.
    samples: Weak<Vec<Sample>>,
    pixels: usize,
    /// Least and greatest value of the run, and zero.
    pub range: [f64; 2],
    /// The ticks worth drawing and their values.
    pub points: Vec<(usize, f64)>,
}

impl Curve {
    /// The curve that is kept under this name, or a new one for another run or width.
    pub fn of(
        ui: &Ui,
        name: impl std::hash::Hash,
        samples: &Arc<Vec<Sample>>,
        width: f32,
        value: impl Fn(&Sample) -> f64,
    ) -> Arc<Self> {
        let id = Id::new("curve").with(name);
        let pixels = width.ceil().max(1.) as usize;
        if let Some(kept) = ui.data(|d| d.get_temp::<Arc<Self>>(id))
            && std::ptr::eq(kept.samples.as_ptr(), Arc::as_ptr(samples))
            && kept.pixels == pixels
        {
            return kept;
        }
        let values: Vec<_> = samples.iter().map(value).collect();
        let curve = Arc::new(Self {
            samples: Arc::downgrade(samples),
            pixels,
            range: [
                values.iter().copied().fold(0., f64::min),
                values.iter().copied().fold(0., f64::max),
            ],
            points: trace_points(&values, pixels)
                .into_iter()
                .map(|tick| (tick, values[tick]))
                .collect(),
        });
        ui.data_mut(|d| d.insert_temp(id, Arc::clone(&curve)));
        curve
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{testkit, work::Run};
    use vms_runner::full::Case;

    #[test]
    fn a_curve_is_kept_until_the_run_or_the_width_changes() {
        let run = || Run::preview(Case::default()).unwrap().samples;
        let (first, second) = (run(), run());
        let ctx = testkit::context();
        let _ = ctx.run(Default::default(), |ctx| {
            eframe::egui::CentralPanel::default().show(ctx, |ui| {
                let vertical = |s: &Sample| s.obs.body_az_mps2;
                let of = |samples, width| Curve::of(ui, "vertical", samples, width, vertical);
                let a = of(&first, 300.);
                assert!(Arc::ptr_eq(&a, &of(&first, 300.)));
                assert!(!Arc::ptr_eq(&a, &of(&first, 301.)));
                let b = of(&second, 300.);
                assert!(!Arc::ptr_eq(&a, &b));
                assert_eq!((a.range, &a.points), (b.range, &b.points));
                let largest = first.iter().map(vertical).fold(0., f64::max);
                assert_eq!(a.range[1], largest);
                assert!(a.points.iter().any(|p| p.1 == largest));
            });
        });
    }
}
