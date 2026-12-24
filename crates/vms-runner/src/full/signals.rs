//! The recorded signals of the full car: their names, their places in a row
//! and their CSV. Stored runs rely on all three, so a new signal can only be
//! appended, together with a new version of the model.

use super::models::Model;
use std::io::{self, Write};
use std::ops::Range;
use std::panic::resume_unwind;
use std::thread;
use vms_vehicle::{Observations, State};

const WIDTH: usize = 80;
/// The time in seconds comes first.
const TIME: usize = 0;
/// The state without the deformation of the tires.
const MOTION: Range<usize> = 1..29;
/// In the order of `Observations::channels`.
const OBSERVED: Range<usize> = 29..72;
/// The rest of the state. Only the extended models record it.
const TIRES: Range<usize> = 72..WIDTH;

#[derive(Clone, Copy, Debug)]
pub struct Sample {
    pub time_s: f64,
    pub state: State,
    pub obs: Observations,
}

pub fn columns() -> Vec<String> {
    let mut names = [
        "time_s",
        "x_m",
        "y_m",
        "heave_m",
        "roll_rad",
        "pitch_rad",
        "yaw_rad",
    ]
    .map(String::from)
    .to_vec();
    let corners = |name: &str| ["fl", "fr", "rl", "rr"].map(|corner| format!("{corner}_{name}"));
    names.extend(corners("wheel_z_m"));
    names.extend(corners("wheel_angle_rad"));
    names.extend(
        [
            "vx_mps",
            "vy_mps",
            "vz_mps",
            "roll_rate_rad_s",
            "pitch_rate_rad_s",
            "yaw_rate_rad_s",
        ]
        .map(String::from),
    );
    names.extend(corners("wheel_vz_mps"));
    names.extend(corners("spin_rad_s"));
    names.extend(["body_ax_mps2", "body_ay_mps2", "body_az_mps2"].map(String::from));
    for name in [
        "road_m",
        "tire_fz_n",
        "tire_fx_n",
        "tire_fy_n",
        "slip_ratio",
        "slip_angle_rad",
        "compression_m",
        "suspension_n",
        "wheel_torque_nm",
        "steer_rad",
    ] {
        names.extend(corners(name));
    }
    names
}

/// Keep all original signal positions stable. Eight additional internal
/// deformation states are last in traces of the extended model.
pub fn extended_columns() -> Vec<String> {
    let mut names = columns();
    for name in ["tire_ux_m", "tire_uy_m"] {
        names.extend(["fl", "fr", "rl", "rr"].map(|corner| format!("{corner}_{name}")));
    }
    names
}

impl Sample {
    fn row(&self) -> [f64; WIDTH] {
        let (motion, tires) = self.state.split_at(MOTION.len());
        let mut row = [0.; WIDTH];
        row[TIME] = self.time_s;
        row[MOTION].copy_from_slice(motion);
        row[OBSERVED].copy_from_slice(&self.obs.channels());
        row[TIRES].copy_from_slice(tires);
        row
    }

    /// From a recorded row, with or without the deformation of the tires.
    pub(super) fn from_row(row: &[f64]) -> Self {
        let mut state: State = [0.; 36];
        let (motion, tires) = state.split_at_mut(MOTION.len());
        motion.copy_from_slice(&row[MOTION]);
        if row.len() == WIDTH {
            tires.copy_from_slice(&row[TIRES]);
        }
        let (body, corners) = row[OBSERVED].split_at(3);
        let wheels = |signal: usize| std::array::from_fn(|i| corners[4 * signal + i]);
        Self {
            time_s: row[TIME],
            state,
            obs: Observations {
                body_ax_mps2: body[0],
                body_ay_mps2: body[1],
                body_az_mps2: body[2],
                road_m: wheels(0),
                tire_fz_n: wheels(1),
                tire_fx_n: wheels(2),
                tire_fy_n: wheels(3),
                slip_ratio: wheels(4),
                slip_angle_rad: wheels(5),
                compression_m: wheels(6),
                suspension_n: wheels(7),
                wheel_torque_nm: wheels(8),
                steer_rad: wheels(9),
            },
        }
    }
}

/// Rows that a thread encodes at once, about 1.5 MB of text.
const BLOCK: usize = 1024;

/// Writes the signals that this model records, one row per sample below their
/// names, and returns the flushed writer.
pub fn write_signals<W: Write>(mut writer: W, model: &Model, samples: &[Sample]) -> io::Result<W> {
    let names = model.columns();
    let mut header = csv_writer();
    header.write_record(&names)?;
    writer.write_all(&text(header)?)?;
    let width = names.len();
    // Most of the time of a long run goes into the text of these numbers.
    let threads = thread::available_parallelism().map_or(1, usize::from);
    for samples in samples.chunks(BLOCK * threads) {
        thread::scope(|scope| {
            let encode = |rows| scope.spawn(move || encode(rows, width));
            let blocks: Vec<_> = samples.chunks(BLOCK).map(encode).collect();
            for block in blocks {
                writer.write_all(&block.join().unwrap_or_else(|e| resume_unwind(e))?)?;
            }
            Ok::<_, io::Error>(())
        })?;
    }
    writer.flush()?;
    Ok(writer)
}

fn encode(samples: &[Sample], width: usize) -> io::Result<Vec<u8>> {
    let mut csv = csv_writer();
    for sample in samples {
        let row = sample.row();
        if !row.iter().all(|x| x.is_finite()) {
            return Err(io::Error::other("nonfinite output sample"));
        }
        csv.serialize(&row[..width])?;
    }
    text(csv)
}

fn csv_writer() -> csv::Writer<Vec<u8>> {
    csv::WriterBuilder::new()
        .has_headers(false)
        .from_writer(Vec::new())
}

fn text(csv: csv::Writer<Vec<u8>>) -> io::Result<Vec<u8>> {
    csv.into_inner().map_err(|e| e.into_error())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_buffered_writer_comes_back_empty() {
        let writer = io::BufWriter::new(Vec::new());
        let writer = write_signals(writer, &crate::full::models::ALL[0], &[]).unwrap();
        assert!(writer.buffer().is_empty() && !writer.get_ref().is_empty());
    }

    #[test]
    fn a_row_holds_every_signal_once() {
        let row: [f64; WIDTH] = std::array::from_fn(|i| i as f64 + 0.5);
        assert_eq!(Sample::from_row(&row).row(), row);
        assert_eq!(extended_columns().len(), WIDTH);
        let mut short = row;
        short[TIRES].fill(0.);
        assert_eq!(columns().len(), TIRES.start);
        assert_eq!(Sample::from_row(&row[..TIRES.start]).row(), short);
    }
}
