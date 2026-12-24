//! What the road looks like for the friction the model uses.
//!
//! This only selects a picture. Road heights come from the road table and never from here.
use vms_runner::full::Case;

/// Weights of water, snow and ice. The rest is dry.
pub type Cover = [f32; 3];

/// Friction coefficients at which a look is complete. Between two of them both are mixed.
const DRY: f64 = 0.80;
const WET: [f64; 2] = [0.44, 0.70];
const SNOW: [f64; 2] = [0.24, 0.38];
const ICE: f64 = 0.20;

fn ramp(from: f64, to: f64, x: f64) -> f32 {
    ((x - from) / (to - from)).clamp(0.0, 1.0) as f32
}

/// Look of one friction coefficient.
pub fn cover(mu: f64) -> Cover {
    let ice = ramp(SNOW[0], ICE, mu);
    let snow = ramp(WET[0], SNOW[1], mu) - ice;
    let wet = (ramp(DRY, WET[1], mu) - snow - ice).max(0.0);
    [wet, snow, ice]
}

/// Looks left and right of the vehicle at a time. A programmed change goes directly from the first
/// look to the last one, so a dry road that freezes does not pass through snow.
pub fn covers(case: &Case, time_s: f64) -> [Cover; 2] {
    let mu = case.params.mu;
    let Some(program) = &case.input.controls.program else {
        return [cover(mu); 2];
    };
    let now = program.grip_at(time_s);
    std::array::from_fn(|i| {
        let first = program.grip[i];
        let last = program.grip_after.map_or(first, |c| c.grip[i]);
        if first == last {
            return cover(mu * first);
        }
        let part = ((now[i] - first) / (last - first)).clamp(0.0, 1.0) as f32;
        let (a, b) = (cover(mu * first), cover(mu * last));
        std::array::from_fn(|k| a[k] + (b[k] - a[k]) * part)
    })
}

pub fn name([wet, snow, ice]: Cover) -> &'static str {
    let all = [
        (1.0 - wet - snow - ice, "마른 길"),
        (wet, "젖은 길"),
        (snow, "눈길"),
        (ice, "빙판"),
    ];
    let first = all[0];
    all.into_iter()
        .fold(first, |a, b| if b.0 > a.0 { b } else { a })
        .1
}

#[cfg(test)]
mod tests {
    use super::{super::tests::case_with_grip as case, *};

    #[test]
    fn friction_selects_the_look() {
        for (mu, expected) in [
            (1.2, "마른 길"),
            (0.95, "마른 길"),
            (0.6, "젖은 길"),
            (0.475, "젖은 길"),
            (0.3, "눈길"),
            (0.285, "눈길"),
            (0.19, "빙판"),
            (0.05, "빙판"),
        ] {
            let c = cover(mu);
            assert_eq!(name(c), expected, "{mu}");
            assert!(c.contains(&1.0) || mu > 0.8, "{mu} {c:?}");
        }
        let mut last = cover(0.0);
        for k in 0..=1000 {
            let c = cover(f64::from(k) * 0.001);
            assert!(c.iter().all(|w| (0.0..=1.0).contains(w)), "{k} {c:?}");
            assert!(c.iter().sum::<f32>() <= 1.0 + 1e-5);
            assert!((0..3).all(|i| (c[i] - last[i]).abs() < 0.04), "{k}");
            last = c;
        }
    }

    #[test]
    fn a_change_follows_the_programmed_friction_on_each_side() {
        let c = case([1.0, 1.0], Some([0.2, 0.6]));
        let names = |t| covers(&c, t).map(name);
        assert_eq!(names(0.0), ["마른 길"; 2]);
        assert_eq!(names(0.4), ["빙판", "젖은 길"]);
        let half = covers(&c, 0.3);
        assert!((half[0][2] - 0.5).abs() < 1e-5 && half[0][1] == 0.0);
        // Without a program the vehicle's own coefficient decides.
        let mut plain = Case::default();
        plain.params.mu = 0.3;
        assert_eq!(covers(&plain, 0.0).map(name), ["눈길"; 2]);
    }
}
