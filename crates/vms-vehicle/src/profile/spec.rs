//! User-facing description of a profile and its conversion to a table.
use super::synth::{Roughness, Wave, smooth, window};
use super::{MAX_NODES, Profile, check_spacing};
use crate::range::within;
use serde::{Deserialize, Serialize};

/// Table intervals required per shortest wavelength.
const PER_WAVE: f64 = 6.0;
/// Table intervals required per ramp or taper.
const PER_RAMP: f64 = 4.0;
const MAX_COMPONENTS: usize = 16;
const MAX_LENGTH_M: f64 = 65_535.0;

/// Road description as stored in a case file. Pairs are `[left, right]`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum ProfileSpec {
    /// Heights at uniform distances from zero, joined without overshoot.
    Samples {
        spacing_m: f64,
        heights_m: Vec<[f64; 2]>,
    },
    /// Explicit `[left height, left slope, right height, right slope]` nodes,
    /// used unchanged to reproduce a finished profile exactly.
    Table {
        spacing_m: f64,
        nodes: Vec<[f64; 4]>,
    },
    /// Sum of analytic components, evaluated at uniform distances.
    Synthetic {
        spacing_m: f64,
        components: Vec<Component>,
    },
}

/// One additive part of a synthetic road, flat at zero before `start_m`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum Component {
    /// Random road with a power-law displacement spectrum.
    Roughness {
        start_m: f64,
        length_m: f64,
        taper_m: f64,
        /// One-sided displacement PSD at `reference_per_m`, m³.
        psd_m3: f64,
        /// Spatial frequency at which left-right coherence falls to 1/e.
        coherence_cutoff_per_m: f64,
        #[serde(default = "reference")]
        reference_per_m: f64,
        #[serde(default = "waviness")]
        waviness: f64,
        #[serde(default = "lowest")]
        min_per_m: f64,
        #[serde(default = "highest")]
        max_per_m: f64,
    },
    Sine {
        start_m: f64,
        length_m: f64,
        taper_m: f64,
        wavelength_m: f64,
        amplitudes_m: [f64; 2],
        phases_deg: [f64; 2],
    },
    /// Sine whose spatial frequency changes linearly with distance.
    Chirp {
        start_m: f64,
        length_m: f64,
        taper_m: f64,
        start_wavelength_m: f64,
        end_wavelength_m: f64,
        amplitudes_m: [f64; 2],
        phases_deg: [f64; 2],
    },
    /// Permanent change of height.
    SmoothStep {
        start_m: f64,
        length_m: f64,
        heights_m: [f64; 2],
    },
    Trapezoid {
        start_m: f64,
        rise_m: f64,
        plateau_m: f64,
        fall_m: f64,
        heights_m: [f64; 2],
    },
}

fn reference() -> f64 {
    0.1
}
fn waviness() -> f64 {
    2.0
}
fn lowest() -> f64 {
    0.011
}
fn highest() -> f64 {
    2.83
}

impl ProfileSpec {
    pub fn samples(spacing_m: f64, heights_m: Vec<[f64; 2]>) -> Self {
        Self::Samples {
            spacing_m,
            heights_m,
        }
    }

    pub fn table(spacing_m: f64, nodes: Vec<[f64; 4]>) -> Self {
        Self::Table { spacing_m, nodes }
    }

    /// Checks the description and evaluates it. Only roughness uses `seed`.
    /// Errors about one field start with its path, such as
    /// `components/0/length_m`.
    pub fn build(&self, seed: u64) -> Result<Profile, String> {
        match self {
            Self::Samples {
                spacing_m,
                heights_m,
            } => interpolate(*spacing_m, heights_m),
            Self::Table { spacing_m, nodes } => Profile::from_nodes(*spacing_m, nodes.clone()),
            Self::Synthetic {
                spacing_m,
                components,
            } => synthesize(*spacing_m, components, seed),
        }
    }
}

fn interpolate(h: f64, heights: &[[f64; 2]]) -> Result<Profile, String> {
    check_spacing(h)?;
    if !(2..=MAX_NODES).contains(&heights.len()) {
        return Err(format!(
            "heights_m must have 2 to {MAX_NODES} rows, got {}",
            heights.len()
        ));
    }
    if let Some(i) = heights
        .iter()
        .position(|row| row.iter().any(|z| !z.is_finite()))
    {
        return Err(format!("heights_m/{i} must be finite"));
    }
    if heights[0] != [0.0; 2] {
        return Err(
            "heights_m/0 must be [0, 0]: the car starts at rest on a flat road at zero height"
                .into(),
        );
    }
    let slope = |i: usize, side: usize| {
        if i == 0 || i + 1 == heights.len() {
            return 0.0;
        }
        let before = (heights[i][side] - heights[i - 1][side]) / h;
        let after = (heights[i + 1][side] - heights[i][side]) / h;
        // Harmonic mean, or level at a local extreme: no overshoot.
        if (before > 0.0 && after > 0.0) || (before < 0.0 && after < 0.0) {
            before * (2.0 * (after / (before + after)))
        } else {
            0.0
        }
    };
    let nodes = heights
        .iter()
        .enumerate()
        .map(|(i, z)| [z[0], slope(i, 0), z[1], slope(i, 1)])
        .collect();
    Profile::from_nodes(h, nodes)
}

fn synthesize(h: f64, components: &[Component], seed: u64) -> Result<Profile, String> {
    check_spacing(h)?;
    if !(1..=MAX_COMPONENTS).contains(&components.len()) {
        return Err(format!(
            "components must have 1 to {MAX_COMPONENTS} entries, got {}",
            components.len()
        ));
    }
    let mut end = 0.0_f64;
    let mut random = 0;
    for (i, component) in components.iter().enumerate() {
        component
            .check(h)
            .map_err(|e| format!("components/{i}/{e}"))?;
        end = end.max(component.end());
        random += usize::from(matches!(component, Component::Roughness { .. }));
    }
    if random > 1 {
        return Err("components must contain at most one roughness".into());
    }
    let intervals = (end / h - 1e-9).ceil().max(1.0);
    if intervals > (MAX_NODES - 1) as f64 {
        return Err(format!(
            "spacing_m gives {} nodes over {end} m, limit {MAX_NODES}",
            intervals + 1.0
        ));
    }
    let mut nodes = vec![[0.0; 4]; intervals as usize + 1];
    for component in components {
        component.add(h, seed, &mut nodes);
    }
    // The last node lies at or beyond every end, up to rounding.
    let last = nodes.len() - 1;
    nodes[last][1] = 0.0;
    nodes[last][3] = 0.0;
    Profile::from_nodes(h, nodes)
}

impl Component {
    fn end(&self) -> f64 {
        match *self {
            Self::Roughness {
                start_m, length_m, ..
            }
            | Self::Sine {
                start_m, length_m, ..
            }
            | Self::Chirp {
                start_m, length_m, ..
            }
            | Self::SmoothStep {
                start_m, length_m, ..
            } => start_m + length_m,
            Self::Trapezoid {
                start_m,
                rise_m,
                plateau_m,
                fall_m,
                ..
            } => start_m + rise_m + plateau_m + fall_m,
        }
    }

    fn check(&self, h: f64) -> Result<(), String> {
        let ramp = PER_RAMP * h;
        let shortest = PER_WAVE * h;
        let start = |value| within("start_m", value, 0.0, MAX_LENGTH_M);
        let pair = |name: &str, values: [f64; 2], limit: f64| {
            (0..2).try_for_each(|i| within(format_args!("{name}/{i}"), values[i], -limit, limit))
        };
        let span = |length: f64, taper: f64| {
            within("length_m", length, 2.0 * ramp, MAX_LENGTH_M)?;
            within("taper_m", taper, ramp, 0.5 * length)
        };
        match *self {
            Self::Roughness {
                start_m,
                length_m,
                taper_m,
                psd_m3,
                coherence_cutoff_per_m,
                reference_per_m,
                waviness,
                min_per_m,
                max_per_m,
            } => {
                start(start_m)?;
                span(length_m, taper_m)?;
                within("psd_m3", psd_m3, 0.0, 1.0)?;
                within("coherence_cutoff_per_m", coherence_cutoff_per_m, 1e-6, 1e6)?;
                within("reference_per_m", reference_per_m, 1e-3, 100.0)?;
                within("waviness", waviness, 0.0, 5.0)?;
                within("max_per_m", max_per_m, 1e-4, 1.0 / shortest)?;
                within("min_per_m", min_per_m, 1e-4, max_per_m)?;
                if length_m * min_per_m < 1.0 - 1e-9 {
                    return Err(format!(
                        "length_m must cover the longest wavelength of {:.3} m, got {length_m}",
                        1.0 / min_per_m
                    ));
                }
                if Roughness::harmonics(length_m, min_per_m, max_per_m).is_empty() {
                    return Err("max_per_m must leave at least one multiple of 1/length_m".into());
                }
                Ok(())
            }
            Self::Sine {
                start_m,
                length_m,
                taper_m,
                wavelength_m,
                amplitudes_m,
                phases_deg,
            } => {
                start(start_m)?;
                span(length_m, taper_m)?;
                within("wavelength_m", wavelength_m, shortest, MAX_LENGTH_M)?;
                pair("amplitudes_m", amplitudes_m, 1.0)?;
                pair("phases_deg", phases_deg, 360.0)
            }
            Self::Chirp {
                start_m,
                length_m,
                taper_m,
                start_wavelength_m,
                end_wavelength_m,
                amplitudes_m,
                phases_deg,
            } => {
                start(start_m)?;
                span(length_m, taper_m)?;
                within(
                    "start_wavelength_m",
                    start_wavelength_m,
                    shortest,
                    MAX_LENGTH_M,
                )?;
                within("end_wavelength_m", end_wavelength_m, shortest, MAX_LENGTH_M)?;
                pair("amplitudes_m", amplitudes_m, 1.0)?;
                pair("phases_deg", phases_deg, 360.0)
            }
            Self::SmoothStep {
                start_m,
                length_m,
                heights_m,
            } => {
                start(start_m)?;
                within("length_m", length_m, ramp, MAX_LENGTH_M)?;
                pair("heights_m", heights_m, 1.0)
            }
            Self::Trapezoid {
                start_m,
                rise_m,
                plateau_m,
                fall_m,
                heights_m,
            } => {
                start(start_m)?;
                within("rise_m", rise_m, ramp, MAX_LENGTH_M)?;
                within("plateau_m", plateau_m, 0.0, MAX_LENGTH_M)?;
                within("fall_m", fall_m, ramp, MAX_LENGTH_M)?;
                pair("heights_m", heights_m, 1.0)
            }
        }
    }

    /// Adds heights and slopes at every node.
    fn add(&self, h: f64, seed: u64, nodes: &mut [[f64; 4]]) {
        match *self {
            Self::Roughness {
                start_m,
                length_m,
                taper_m,
                psd_m3,
                coherence_cutoff_per_m,
                reference_per_m,
                waviness,
                min_per_m,
                max_per_m,
            } => {
                let road = Roughness::new(
                    seed,
                    length_m,
                    min_per_m..=max_per_m,
                    |n| psd_m3 * (n / reference_per_m).powf(-waviness),
                    |n| (-n / coherence_cutoff_per_m).exp(),
                );
                road.add(h, start_m, |x| window(x, length_m, taper_m), nodes);
            }
            Self::Sine {
                start_m,
                length_m,
                taper_m,
                wavelength_m,
                amplitudes_m,
                phases_deg,
            } => {
                let n = 1.0 / wavelength_m;
                let wave = Wave::new(n, n, length_m, taper_m);
                add_waves(h, start_m, &wave, amplitudes_m, phases_deg, nodes);
            }
            Self::Chirp {
                start_m,
                length_m,
                taper_m,
                start_wavelength_m,
                end_wavelength_m,
                amplitudes_m,
                phases_deg,
            } => {
                let (from, to) = (1.0 / start_wavelength_m, 1.0 / end_wavelength_m);
                let wave = Wave::new(from, to, length_m, taper_m);
                add_waves(h, start_m, &wave, amplitudes_m, phases_deg, nodes);
            }
            Self::SmoothStep {
                start_m,
                length_m,
                heights_m,
            } => add_shape(h, nodes, heights_m, |x| smooth(x - start_m, length_m)),
            Self::Trapezoid {
                start_m,
                rise_m,
                plateau_m,
                fall_m,
                heights_m,
            } => add_shape(h, nodes, heights_m, |x| {
                let up = smooth(x - start_m, rise_m);
                let down = smooth(x - start_m - rise_m - plateau_m, fall_m);
                (up.0 - down.0, up.1 - down.1)
            }),
        }
    }
}

/// Adds one unit shape, given as height and slope, scaled for each side.
fn add_shape(h: f64, nodes: &mut [[f64; 4]], scale: [f64; 2], shape: impl Fn(f64) -> (f64, f64)) {
    for (j, node) in nodes.iter_mut().enumerate() {
        let (z, m) = shape(j as f64 * h);
        for side in 0..2 {
            node[2 * side] += scale[side] * z;
            node[2 * side + 1] += scale[side] * m;
        }
    }
}

fn add_waves(
    h: f64,
    start: f64,
    wave: &Wave,
    amplitudes: [f64; 2],
    phases_deg: [f64; 2],
    nodes: &mut [[f64; 4]],
) {
    for side in 0..2 {
        let mut scale = [0.0; 2];
        scale[side] = amplitudes[side];
        let phase = phases_deg[side].to_radians();
        add_shape(h, nodes, scale, |x| wave.at(x - start, phase));
    }
}
