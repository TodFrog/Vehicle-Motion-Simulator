//! What every curve needs: its range, the points worth drawing and the choice of a time.
use eframe::egui::*;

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
