//! What every curve needs: its range, the grid with numbers, the points worth drawing and the
//! choice of a time.
use super::{theme::*, widgets::*};
use eframe::egui::*;

/// Lines of the grid, and the one at zero.
pub const FAINT: Color32 = rgb(34, 46, 60);
pub const ZERO: Color32 = rgb(64, 83, 101);

/// Grid lines across a plot and their numbers outside it.
#[derive(Clone, Copy)]
pub struct Axes<'a> {
    pub p: &'a Painter,
    pub area: Rect,
    /// Distance from the plot and size of the numbers below it.
    pub below: (f32, f32),
    /// Distance from the plot and size of the numbers left of it.
    pub left: (f32, f32),
}

impl Axes<'_> {
    pub fn column(&self, x: f32, shade: Color32, number: String) {
        let (a, (gap, size)) = (self.area, self.below);
        line(self.p, pos2(x, a.top()), pos2(x, a.bottom()), shade);
        let at = pos2(x, a.bottom() + gap);
        label(self.p, at, Align2::CENTER_CENTER, number, mono(size), DIM);
    }

    pub fn row(&self, y: f32, shade: Color32, number: String) {
        let (a, (gap, size)) = (self.area, self.left);
        line(self.p, pos2(a.left(), y), pos2(a.right(), y), shade);
        let at = pos2(a.left() - gap, y);
        label(self.p, at, Align2::RIGHT_CENTER, number, mono(size), DIM);
    }
}

/// Height of a value on the screen when `bounds` are the edges of `area`.
pub fn y_in(area: Rect, (lo, hi): (f64, f64)) -> impl Fn(f64) -> f32 {
    move |v| area.bottom() - ((v - lo) / (hi - lo)) as f32 * area.height()
}

/// Round interval giving at most `n` divisions of `span`.
pub fn tick_step(span: f64, n: f64) -> f64 {
    let raw = span / n;
    let unit = 10f64.powf(raw.log10().floor());
    [1., 2., 5., 10.]
        .into_iter()
        .map(|k| k * unit)
        .find(|&s| s >= raw * 0.999)
        .unwrap_or(10. * unit)
}

/// Digits behind the point that tell the multiples of `step` apart.
pub fn decimals(step: f64) -> usize {
    (-step.log10().floor()).clamp(0., 6.) as usize
}

pub fn value(v: f64) -> String {
    if v.abs() >= 1000. {
        format!("{v:.0}")
    } else if v.abs() >= 10. {
        format!("{v:.1}")
    } else if v.abs() < 0.0005 {
        "0.000".into()
    } else {
        format!("{v:.3}")
    }
}

pub fn bounds(values: &[f64]) -> (f64, f64) {
    let (mut lo, mut hi) = (0.0_f64, 0.0_f64);
    for &v in values {
        lo = lo.min(v);
        hi = hi.max(v);
    }
    if hi - lo < 1e-7 {
        return (-1., 1.);
    }
    let step = 10f64.powf((hi - lo).log10().floor()) * 0.1;
    let margin = (hi - lo) * 0.075;
    (
        ((lo - margin) / step).floor() * step,
        ((hi + margin) / step).ceil() * step,
    )
}

/// Emit extrema in source order for each occupied pixel bucket. Uniform
/// decimation can miss a one-tick unloading event.
pub fn trace_points(data: &[f64], w: usize) -> Vec<usize> {
    if data.len() <= w * 2 {
        return (0..data.len()).collect();
    }
    let mut indices = vec![0];
    for x in 0..w {
        let a = x * data.len() / w;
        let b = (x + 1) * data.len() / w;
        let (mut lo, mut hi) = (a, a);
        for k in a + 1..b {
            if data[k] < data[lo] {
                lo = k;
            }
            if data[k] > data[hi] {
                hi = k;
            }
        }
        indices.push(lo.min(hi));
        if lo != hi {
            indices.push(lo.max(hi));
        }
    }
    indices.push(data.len() - 1);
    indices.dedup();
    indices
}

pub fn scrub(ui: &mut Ui, id: &str, r: Rect, t: &mut f64, duration: f64) -> bool {
    let response = ui
        .interact(r, ui.id().with(id), Sense::click_and_drag())
        .on_hover_cursor(CursorIcon::Crosshair);
    if (response.clicked() || response.dragged())
        && let Some(v) = response.interact_pointer_pos()
    {
        *t = duration * f64::from(((v.x - r.left()) / r.width()).clamp(0., 1.));
        return true;
    }
    false
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn peak_preserving_display() {
        let mut signal = vec![0.; 1231];
        signal[410] = 100.;
        signal[411] = -123.;
        signal[1] = 42.;
        let ix = trace_points(&signal, 10);
        assert!(ix.windows(2).all(|w| w[0] < w[1]));
        for k in [0, 1, 410, 411, 1230] {
            assert!(ix.contains(&k));
        }
    }
}
