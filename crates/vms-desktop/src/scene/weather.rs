//! What the road looks like for the friction the model uses.
//!
//! This only selects a picture. Road heights come from the road table and never from here.
use vms_runner::full::Case;

/// Something slippery that covers the dry road.
struct Covering {
    name: &'static str,
    /// Usual friction coefficient, for its button in the settings.
    usual: f64,
    /// Friction coefficients at which it starts to replace the one before and at which it is
    /// complete. Between them both are mixed.
    friction: [f64; 2],
}

/// From the least to the most slippery. A new one also needs its sky in [`Weather::new`], and in
/// `shader/weather.wgsl` its constant and its look in `covered` and `track_left`. The record of the
/// shader has room for four.
const COVERINGS: [Covering; 3] = [
    Covering {
        name: "젖은 길",
        usual: 0.6,
        friction: [0.80, 0.70],
    },
    Covering {
        name: "눈길",
        usual: 0.3,
        friction: [0.44, 0.38],
    },
    Covering {
        name: "빙판",
        usual: 0.15,
        friction: [0.24, 0.20],
    },
];
const DRY: &str = "마른 길";
const DRY_FRICTION: f64 = 0.95;

/// Usual friction coefficient and name of every road, from dry to the most slippery one.
pub fn usual_roads() -> [(f64, &'static str); COVERINGS.len() + 1] {
    let mut roads = [(DRY_FRICTION, DRY); _];
    for (road, covering) in roads[1..].iter_mut().zip(COVERINGS) {
        *road = (covering.usual, covering.name);
    }
    roads
}

/// Weights of the coverings. The rest is dry.
type Cover = [f32; COVERINGS.len()];

/// Look of one friction coefficient.
fn cover(mu: f64) -> Cover {
    let mut cover = COVERINGS.map(|c| {
        let [from, to] = c.friction;
        ((mu - from) / (to - from)).clamp(0.0, 1.0) as f32
    });
    // Every one leaves room for the more slippery ones, whose weights are final by then.
    for k in (0..cover.len()).rev() {
        let rest = cover[k + 1..].iter();
        cover[k] = rest.fold(cover[k], |weight, other| (weight - other).max(0.0));
    }
    cover
}

/// Looks left and right of the vehicle at a time. A programmed change goes directly from the first
/// look to the last one, so a dry road that freezes does not pass through snow.
fn covers(case: &Case, time_s: f64) -> [Cover; 2] {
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

/// What lies on the road, what falls and how the sky looks at one moment. The same record as
/// `Weather` in `shader/weather.wgsl`.
#[derive(Clone, PartialEq, Default)]
pub struct Weather {
    /// Clouds, from 0 for a clear sky to 1. They dim the sun too.
    pub overcast: f32,
    pub rain: f32,
    pub snowfall: f32,
    /// Moves what falls and ages the wheel tracks, s.
    pub time: f32,
    /// Left and right of the vehicle.
    pub cover: [Cover; 2],
}

impl Weather {
    /// Four numbers, then room for four weights on each side.
    pub const LEN: usize = 4 + 2 * 4;

    /// `precipitation` lets rain and snow fall over a wet and a snowy road.
    pub fn new(case: &Case, time_s: f64, precipitation: bool) -> Self {
        let cover = covers(case, time_s);
        // The sky follows the road only when both sides agree; split friction is a test track.
        // A new covering does not compile before it is considered here.
        let [wet, snow, _]: Cover = std::array::from_fn(|k| cover[0][k].min(cover[1][k]));
        let fall = f32::from(u8::from(precipitation));
        let mut weather = Self {
            overcast: (wet + snow).min(1.0),
            rain: wet * fall,
            snowfall: snow * fall,
            time: 0.0,
            cover,
        };
        // A dry road does not depend on time, so a standing picture is not drawn again.
        if weather.covered() {
            // Reduced so that long runs keep an even motion.
            weather.time = time_s.rem_euclid(4096.0) as f32;
        }
        weather
    }

    /// Something lies on the road, so the wheels leave tracks.
    pub fn covered(&self) -> bool {
        self.cover != [Cover::default(); 2]
    }

    pub fn falling(&self) -> bool {
        self.rain > 0.0 || self.snowfall > 0.0
    }

    /// In the order of the shader.
    pub fn floats(&self) -> [f32; Self::LEN] {
        let mut out = [0.0; Self::LEN];
        let (sky, sides) = out.split_at_mut(4);
        sky.copy_from_slice(&[self.overcast, self.rain, self.snowfall, self.time]);
        for (side, cover) in sides.as_chunks_mut::<4>().0.iter_mut().zip(self.cover) {
            side[..cover.len()].copy_from_slice(&cover);
        }
        out
    }
}

/// Names of the road left and right of the vehicle, by the same rule as the picture.
pub fn names(case: &Case, time_s: f64) -> [&'static str; 2] {
    covers(case, time_s).map(name)
}

/// The one with the largest weight.
fn name(cover: Cover) -> &'static str {
    let dry = cover.iter().fold(1.0, |rest, weight| rest - weight);
    let coverings = cover.into_iter().zip(COVERINGS.map(|c| c.name));
    coverings
        .fold((dry, DRY), |a, b| if b.0 > a.0 { b } else { a })
        .1
}

#[cfg(test)]
mod tests {
    use super::{super::tests::case_with_grip as case, *};

    #[test]
    fn the_usual_friction_of_a_road_shows_that_road() {
        for (mu, road) in usual_roads() {
            assert_eq!(name(cover(mu)), road);
        }
    }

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
        let names = |t| names(&c, t);
        assert_eq!(names(0.0), ["마른 길"; 2]);
        assert_eq!(names(0.4), ["빙판", "젖은 길"]);
        let half = covers(&c, 0.3);
        assert!((half[0][2] - 0.5).abs() < 1e-5 && half[0][1] == 0.0);
        // Without a program the vehicle's own coefficient decides.
        let mut plain = Case::default();
        plain.params.mu = 0.3;
        assert_eq!(super::names(&plain, 0.0), ["눈길"; 2]);
    }

    #[test]
    fn the_sky_follows_the_road_when_both_sides_agree() {
        let dry = Weather::new(&case([1.0, 1.0], None), 0.1, true);
        assert!(dry == Weather::default() && !dry.covered() && !dry.falling());
        let wet = case([0.6, 0.6], None);
        let rain = Weather::new(&wet, 0.1, true);
        assert!(rain.covered() && rain.falling());
        assert_eq!([rain.overcast, rain.rain, rain.snowfall], [1.0, 1.0, 0.0]);
        let after = Weather::new(&wet, 0.1, false);
        assert!(after.covered() && !after.falling() && after.overcast == 1.0);
        let split = Weather::new(&case([1.0, 0.3], None), 0.1, true);
        assert!(split.covered() && !split.falling() && split.overcast == 0.0);
    }
}
