//! The axes of a grid and the input of each of its cases.
use super::MAX_CASES;
use crate::{Error, Result};
use serde::Serialize;
use serde_json::{Value, json};

/// A sweep axis, never a stored vehicle field. Scale both directions at
/// both axles without changing the knee speeds or stop characteristics.
pub const DAMPING_SCALE: &str = "/vehicle/damping_scale";
pub(super) const DAMPERS: [&str; 4] = [
    "compression_low_n_s_per_m",
    "compression_high_n_s_per_m",
    "rebound_low_n_s_per_m",
    "rebound_high_n_s_per_m",
];

#[derive(Clone, Debug, Serialize)]
pub struct Axis {
    pub path: String,
    pub values: Vec<f64>,
}

impl Axis {
    /// /speed_kmh=20,30,40 or /speed_kmh=20:40:21 (inclusive endpoints).
    pub fn parse(s: &str) -> Result<Self> {
        let invalid = || {
            Error::invalid(
                "/axis",
                "expected /path=1,2,3 or /path=start:end:count with 2..65536 finite samples",
            )
        };
        let (path, list) = s.split_once('=').ok_or_else(invalid)?;
        let number = |s: &str| {
            s.trim()
                .parse::<f64>()
                .ok()
                .filter(|v| v.is_finite())
                .ok_or_else(invalid)
        };
        let values = if list.contains(':') {
            let v = list.split(':').collect::<Vec<_>>();
            if v.len() != 3 {
                return Err(invalid());
            }
            let n = v[2].parse::<usize>().map_err(|_| invalid())?;
            if !(2..=MAX_CASES).contains(&n) {
                return Err(invalid());
            }
            let (a, b) = (number(v[0])?, number(v[1])?);
            let mut xs = (0..n)
                .map(|i| a + (b - a) * (i as f64 / (n - 1) as f64))
                .collect::<Vec<_>>();
            xs[n - 1] = b;
            xs
        } else {
            list.split(',').map(number).collect::<Result<Vec<_>>>()?
        };
        Ok(Self {
            path: path.into(),
            values,
        })
    }
}

pub(super) fn position(axes: &[Axis], index: usize) -> Vec<f64> {
    let mut remaining = index;
    let mut coords = Vec::with_capacity(axes.len());
    for axis in axes.iter().rev() {
        coords.push(axis.values[remaining % axis.values.len()]);
        remaining /= axis.values.len();
    }
    coords.reverse();
    coords
}

/// Writes the values of a case into `row`, a copy of `input` that may still
/// hold those of another case.
pub(super) fn place(row: &mut Value, input: &Value, axes: &[Axis], index: usize) {
    for (axis, x) in axes.iter().zip(position(axes, index)) {
        if axis.path == DAMPING_SCALE {
            for axle in 0..2 {
                for field in DAMPERS {
                    let damper = &input["vehicle"]["suspension"][axle][field];
                    let damper = damper.as_f64().expect("expanded damper");
                    row["vehicle"]["suspension"][axle][field] = json!(damper * x);
                }
            }
            continue;
        }
        // Axis existence and numeric type were checked once during expansion.
        *row.pointer_mut(&axis.path).expect("validated axis") = json!(x);
    }
}

pub(super) fn dimension(input: &Value, axes: &[Axis], max_cases: usize) -> Result<usize> {
    if !(1..=MAX_CASES).contains(&max_cases) || axes.is_empty() || axes.len() > 8 {
        return Err(Error::invalid(
            "/axis",
            "use 1..8 axes and a case limit of 1..65536",
        ));
    }
    let mut n = 1usize;
    for (i, a) in axes.iter().enumerate() {
        let scale = a.path == DAMPING_SCALE;
        if scale {
            let available = input
                .pointer("/vehicle/suspension")
                .and_then(Value::as_array)
                .is_some_and(|list| {
                    list.len() == 2
                        && list
                            .iter()
                            .all(|v| DAMPERS.iter().all(|&k| v[k].is_number()))
                });
            let overlaps = axes.iter().any(|other| {
                other.path.starts_with("/vehicle/suspension/")
                    && DAMPERS.contains(&other.path.rsplit('/').next().unwrap_or(""))
            });
            if !available || overlaps || a.values.iter().any(|&v| v < 0.) {
                return Err(Error::invalid(
                    DAMPING_SCALE,
                    "use nonnegative scale factors for nonlinear suspension without overlapping damper axes",
                ));
            }
        }
        let allowed = a.path == "/speed_kmh"
            || ["/vehicle/", "/controls/", "/road/"]
                .iter()
                .any(|prefix| a.path.starts_with(prefix));
        if !allowed
            || (!scale && !input.pointer(&a.path).is_some_and(Value::is_number))
            || axes[..i].iter().any(|p| p.path == a.path)
        {
            return Err(Error::invalid(
                "/axis",
                "expected a unique numeric road, vehicle, speed or control field",
            )
            .at(&a.path));
        }
        if a.values.is_empty() || a.values.iter().any(|x| !x.is_finite()) {
            return Err(Error::invalid("/axis", "expected finite values").at(&a.path));
        }
        n = n
            .checked_mul(a.values.len())
            .filter(|&x| x <= max_cases)
            .ok_or_else(|| {
                Error::new(
                    2,
                    "WORK_LIMIT",
                    "validate",
                    format!("grid exceeds --max-cases {max_cases}"),
                )
            })?;
    }
    Ok(n)
}
