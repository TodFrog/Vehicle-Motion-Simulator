//! Component shapes. Every function returns a height and its exact derivative.
use std::f64::consts::TAU;
use std::ops::RangeInclusive;

/// Cubic rise from 0 to 1 over `length`, level at both ends.
pub(super) fn smooth(x: f64, length: f64) -> (f64, f64) {
    let u = (x / length).clamp(0.0, 1.0);
    (u * u * (3.0 - 2.0 * u), 6.0 * u * (1.0 - u) / length)
}

/// One between two smooth tapers, zero outside `0..length`.
pub(super) fn window(x: f64, length: f64, taper: f64) -> (f64, f64) {
    let up = smooth(x, taper);
    let down = smooth(length - x, taper);
    // The tapers never overlap, so at most one factor differs from one.
    (up.0 * down.0, up.1 * down.0 - up.0 * down.1)
}

/// Tapered sine with a linearly changing spatial frequency.
pub(super) struct Wave {
    from: f64,
    /// Change of spatial frequency per metre.
    sweep: f64,
    length: f64,
    taper: f64,
}

impl Wave {
    pub fn new(from: f64, to: f64, length: f64, taper: f64) -> Self {
        Self {
            from,
            sweep: (to - from) / length,
            length,
            taper,
        }
    }

    pub fn at(&self, x: f64, phase: f64) -> (f64, f64) {
        if x <= 0.0 || x >= self.length {
            return (0.0, 0.0);
        }
        let (w, dw) = window(x, self.length, self.taper);
        let (sin, cos) = (TAU * x * (self.from + 0.5 * self.sweep * x) + phase).sin_cos();
        let rate = TAU * (self.from + self.sweep * x);
        (w * sin, dw * sin + w * rate * cos)
    }
}

/// Output `index` (from zero) of SplitMix64 started at `state`. Direct access
/// keeps each harmonic independent of evaluation order.
fn splitmix(state: u64, index: u64) -> u64 {
    let step = index.wrapping_add(1).wrapping_mul(0x9E37_79B9_7F4A_7C15);
    let mut z = state.wrapping_add(step);
    z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    z ^ (z >> 31)
}

struct Harmonic {
    /// Cycles per period of the component.
    k: f64,
    /// Angular spatial frequency, rad/m.
    rate: f64,
    /// Amplitude times cosine and sine of the phase, for each side.
    cos: [f64; 2],
    sin: [f64; 2],
}

/// Sum of cosines at multiples of 1/period.
pub(super) struct Roughness {
    period: f64,
    harmonics: Vec<Harmonic>,
}

/// Nodes evaluated between exact restarts of the angle recurrence.
const BLOCK: usize = 256;
/// Independent recurrences, which lets the compiler use vector instructions.
const LANES: usize = 8;

impl Roughness {
    /// Multiples of 1/period inside the band.
    pub fn harmonics(period: f64, low: f64, high: f64) -> RangeInclusive<u64> {
        let first = (low * period - 1e-9).ceil().max(1.0) as u64;
        let last = (high * period + 1e-9).floor() as u64;
        first..=last
    }

    /// `psd` is one-sided over spatial frequency. `coherence` is the real,
    /// normalized cross-spectrum from 0 to 1.
    pub fn new(
        seed: u64,
        period: f64,
        band: RangeInclusive<f64>,
        psd: impl Fn(f64) -> f64,
        coherence: impl Fn(f64) -> f64,
    ) -> Self {
        // Scramble once so that nearby seeds do not give shifted sequences.
        let state = splitmix(seed, 0);
        let harmonics = Self::harmonics(period, *band.start(), *band.end())
            .map(|k| {
                let n = k as f64 / period;
                let amplitude = (2.0 * psd(n) / period).sqrt();
                let unit = (splitmix(state, 2 * k) >> 11) as f64 / (1_u64 << 53) as f64;
                // Opposite phase shifts keep both spectra exact and give the
                // requested coherence as the cosine of the difference.
                let half = 0.5 * coherence(n).clamp(0.0, 1.0).acos();
                let half = if splitmix(state, 2 * k + 1) >> 63 == 0 {
                    half
                } else {
                    -half
                };
                let phases = [TAU * unit + half, TAU * unit - half];
                Harmonic {
                    k: k as f64,
                    rate: TAU * n,
                    cos: phases.map(|p| amplitude * p.cos()),
                    sin: phases.map(|p| amplitude * p.sin()),
                }
            })
            .collect();
        Self { period, harmonics }
    }

    /// Adds the road times `window` to the nodes from `start` for one period.
    pub fn add(
        &self,
        h: f64,
        start: f64,
        window: impl Fn(f64) -> (f64, f64),
        nodes: &mut [[f64; 4]],
    ) {
        let first = ((start / h).ceil() as usize).min(nodes.len());
        let count = ((start + self.period) / h).floor() as usize + 1;
        let end = count.clamp(first, nodes.len());
        for (b, block) in nodes[first..end].chunks_mut(BLOCK).enumerate() {
            let from = (first + b * BLOCK) as f64 * h - start;
            let sums = self.block(h, from);
            for (j, node) in block.iter_mut().enumerate() {
                let (w, dw) = window(from + j as f64 * h);
                for side in 0..2 {
                    let (z, m) = (sums[2 * side][j], sums[2 * side + 1][j]);
                    node[2 * side] += w * z;
                    node[2 * side + 1] += dw * z + w * m;
                }
            }
        }
    }

    /// Left height, left slope, right height and right slope on one block.
    fn block(&self, h: f64, from: f64) -> [[f64; BLOCK]; 4] {
        let mut sums = [[0.0; BLOCK]; 4];
        for wave in &self.harmonics {
            let angle = |x: f64| (TAU * (wave.k * (x / self.period)).fract()).sin_cos();
            let start: [(f64, f64); LANES] = std::array::from_fn(|l| angle(from + l as f64 * h));
            let mut sin = start.map(|v| v.0);
            let mut cos = start.map(|v| v.1);
            let (turn_sin, turn_cos) = angle(LANES as f64 * h);
            for j in (0..BLOCK).step_by(LANES) {
                for side in 0..2 {
                    let (a, b) = (wave.cos[side], wave.sin[side]);
                    let z = &mut sums[2 * side][j..j + LANES];
                    for l in 0..LANES {
                        z[l] += a * cos[l] - b * sin[l];
                    }
                    let (a, b) = (-wave.rate * a, -wave.rate * b);
                    let m = &mut sums[2 * side + 1][j..j + LANES];
                    for l in 0..LANES {
                        m[l] += a * sin[l] + b * cos[l];
                    }
                }
                for l in 0..LANES {
                    let s = sin[l] * turn_cos + cos[l] * turn_sin;
                    cos[l] = cos[l] * turn_cos - sin[l] * turn_sin;
                    sin[l] = s;
                }
            }
        }
        sums
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::profile::Profile;

    #[test]
    fn splitmix_matches_published_outputs() {
        let expected = [
            6457827717110365317,
            3203168211198807973,
            9817491932198370423,
        ];
        assert_eq!([0, 1, 2].map(|i| splitmix(1234567, i)), expected);
    }

    /// Direct Fourier coefficient at `k` cycles per record, scaled so that
    /// its squared magnitude is the one-sided spectral power of the bin.
    fn coefficient(values: &[f64], k: usize) -> (f64, f64) {
        let n = values.len();
        let (mut re, mut im) = (0.0, 0.0);
        for (j, v) in values.iter().enumerate() {
            let (s, c) = (TAU * ((j * k) % n) as f64 / n as f64).sin_cos();
            re += v * c;
            im -= v * s;
        }
        let scale = 2.0_f64.sqrt() / n as f64;
        (re * scale, im * scale)
    }

    /// Analyses the finished table, not the synthesis coefficients.
    #[test]
    fn table_spectrum_variance_and_coherence_match_the_request() {
        let (h, count) = (0.05, 2000);
        let period = h * count as f64;
        let psd = |n: f64| 64e-6 * (n / 0.1_f64).powi(-2);
        let coherence = |n: f64| (-n / 0.4_f64).exp();
        let road = Roughness::new(42, period, 0.011..=2.83, psd, coherence);
        let mut nodes = vec![[0.0; 4]; count + 1];
        road.add(h, 0.0, |_| (1.0, 0.0), &mut nodes);
        for i in 0..4 {
            assert!((nodes[0][i] - nodes[count][i]).abs() < 1e-12, "periodic");
        }
        let left: Vec<f64> = nodes[..count].iter().map(|v| v[0]).collect();
        let right: Vec<f64> = nodes[..count].iter().map(|v| v[2]).collect();
        let slope: Vec<f64> = nodes[..count].iter().map(|v| v[1]).collect();
        let (mut total, mut worst) = (0.0, 0.0_f64);
        for k in 0..=count / 2 {
            let n = k as f64 / period;
            let (l, r) = (coefficient(&left, k), coefficient(&right, k));
            let power = |c: (f64, f64)| (c.0 * c.0 + c.1 * c.1) * period;
            if !(2..=283).contains(&k) {
                assert!(power(l) + power(r) < 1e-20, "leak at {n} 1/m");
                continue;
            }
            total += psd(n) / period;
            let cross = (l.0 * r.0 + l.1 * r.1) * period;
            let m = coefficient(&slope, k);
            for (actual, expected) in [
                (power(l), psd(n)),
                (power(r), psd(n)),
                (cross, coherence(n) * psd(n)),
                (power(m), (TAU * n).powi(2) * psd(n)),
            ] {
                worst = worst.max((actual / expected - 1.0).abs());
            }
        }
        println!("largest relative spectral error at the nodes: {worst:.2e}");
        assert!(worst < 1e-6);
        let variance = left.iter().map(|z| z * z).sum::<f64>() / count as f64;
        assert!((variance / total - 1.0).abs() < 1e-9);
    }

    /// The Hermite curve between nodes against a direct cosine sum.
    #[test]
    fn interpolation_error_between_nodes_is_small() {
        let (h, period) = (0.05, 100.0);
        let psd = |n: f64| 64e-6 * (n / 0.1_f64).powi(-2);
        let road = Roughness::new(7, period, 0.011..=2.83, psd, |_| 0.5);
        let mut nodes = vec![[0.0; 4]; 2001];
        road.add(h, 0.0, |x| window(x, period, 5.0), &mut nodes);
        nodes[2000] = [0.0; 4];
        let profile = Profile::from_nodes(h, nodes).unwrap();
        let mut sums = [0.0_f64; 4];
        for i in 0..4000 {
            let x = 6.0 + 0.0213 * i as f64;
            let (mut z, mut m) = (0.0, 0.0);
            for wave in &road.harmonics {
                let (s, c) = (wave.rate * x).sin_cos();
                z += wave.cos[1] * c - wave.sin[1] * s;
                m -= wave.rate * (wave.cos[1] * s + wave.sin[1] * c);
            }
            let (height, slope) = profile.sample(x, false);
            for (sum, v) in sums.iter_mut().zip([height - z, z, slope - m, m]) {
                *sum += v * v;
            }
        }
        let height = (sums[0] / sums[1]).sqrt();
        let slope = (sums[2] / sums[3]).sqrt();
        println!("relative RMS interpolation error: height {height:.2e}, slope {slope:.2e}");
        assert!(height < 1e-4 && slope < 5e-3);
    }
}
