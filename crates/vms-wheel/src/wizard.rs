//! Finds the axes and their ends from five movements made by the user.
use crate::{AXES, Axes, Axis, Calibration, DeviceKey, Pedal, Pedals, Shape, Steering};

/// A movement smaller than this is treated as noise or a resting hand.
const MOVED: f64 = 0.15;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Step {
    Rest,
    Left,
    Right,
    Throttle,
    Brake,
}
impl Step {
    pub const COUNT: usize = 5;
    pub fn number(self) -> usize {
        self as usize + 1
    }
    pub fn instruction(self) -> &'static str {
        match self {
            Self::Rest => {
                "핸들과 페달을 한 번씩 끝까지 움직인 뒤, 핸들을 가운데 두고 페달에서 발을 떼세요."
            }
            Self::Left => "핸들을 왼쪽 끝까지 돌리세요.",
            Self::Right => "핸들을 오른쪽 끝까지 돌리세요.",
            Self::Throttle => "가속 페달만 끝까지 밟으세요.",
            Self::Brake => "가속 페달을 떼고 브레이크 페달만 끝까지 밟으세요.",
        }
    }
}

#[derive(Clone, Debug)]
pub struct Wizard {
    device: DeviceKey,
    step: Step,
    latest: Axes,
    rest: Axes,
    /// Lowest and highest value of each axis during this step.
    seen: [[f64; 2]; AXES],
    steering: Option<(Axis, f64)>,
    right: f64,
    throttle: Option<(Axis, f64)>,
}

impl Wizard {
    pub fn new(device: DeviceKey) -> Self {
        Self {
            device,
            step: Step::Rest,
            latest: [None; AXES],
            rest: [None; AXES],
            seen: [[f64::INFINITY, f64::NEG_INFINITY]; AXES],
            steering: None,
            right: 0.,
            throttle: None,
        }
    }
    pub fn step(&self) -> Step {
        self.step
    }

    /// Feed every new reading. The ends are kept, so the control may already
    /// be back at rest when the user confirms the step.
    pub fn observe(&mut self, raw: &Axes) {
        self.latest = *raw;
        for (seen, value) in self.seen.iter_mut().zip(raw) {
            if let Some(v) = value {
                *seen = [seen[0].min(*v), seen[1].max(*v)];
            }
        }
    }

    /// Farthest position of an axis from rest, limited to one direction when
    /// `away_from` names a position on the side to ignore.
    fn end(&self, axis: Axis, away_from: Option<f64>) -> Option<f64> {
        let rest = self.rest[axis as usize]?;
        self.seen[axis as usize]
            .into_iter()
            .filter(|v| v.is_finite() && (v - rest).abs() >= MOVED)
            .filter(|v| away_from.is_none_or(|other| (*v > rest) != (other > rest)))
            .max_by(|a, b| (a - rest).abs().total_cmp(&(b - rest).abs()))
    }
    fn farthest(&self, end: impl Fn(Axis) -> Option<f64>) -> Option<(Axis, f64)> {
        let travel =
            |(axis, v): &(Axis, f64)| self.rest[*axis as usize].map_or(0., |rest| (v - rest).abs());
        Axis::ALL
            .into_iter()
            .filter_map(|axis| end(axis).map(|v| (axis, v)))
            .max_by(|a, b| travel(a).total_cmp(&travel(b)))
    }

    /// Confirm the current step. Returns the calibration after the last one.
    /// On an error the step stays and the user can repeat the movement.
    pub fn confirm(&mut self) -> Result<Option<Calibration>, &'static str> {
        const STILL: &str = "움직임을 찾지 못했습니다. 끝까지 움직인 뒤 다시 누르세요.";
        let steering_axis = self.steering.map(|s| s.0);
        let next = match self.step {
            Step::Rest => {
                if self.latest.iter().all(Option::is_none) {
                    return Err("장치에서 읽은 값이 없습니다.");
                }
                self.rest = self.latest;
                Step::Left
            }
            Step::Left => {
                self.steering = Some(self.farthest(|a| self.end(a, None)).ok_or(STILL)?);
                Step::Right
            }
            Step::Right => {
                let (axis, left) = self.steering.ok_or(STILL)?;
                self.right = self.end(axis, Some(left)).ok_or(STILL)?;
                Step::Throttle
            }
            Step::Throttle => {
                let found =
                    self.farthest(|a| (Some(a) != steering_axis).then(|| self.end(a, None))?);
                self.throttle = Some(found.ok_or(STILL)?);
                Step::Brake
            }
            Step::Brake => {
                let (throttle_axis, throttle) = self.throttle.ok_or(STILL)?;
                // The throttle may still be coming back up, so on its axis only
                // the opposite direction can be the brake.
                let (brake_axis, brake) = self
                    .farthest(|a| {
                        if Some(a) == steering_axis {
                            None
                        } else if a == throttle_axis {
                            self.end(a, Some(throttle))
                        } else {
                            self.end(a, None)
                        }
                    })
                    .ok_or(STILL)?;
                return self
                    .finish((throttle_axis, throttle), (brake_axis, brake))
                    .ok_or(STILL)
                    .map(Some);
            }
        };
        self.step = next;
        self.seen = [[f64::INFINITY, f64::NEG_INFINITY]; AXES];
        Ok(None)
    }

    fn finish(&self, throttle: (Axis, f64), brake: (Axis, f64)) -> Option<Calibration> {
        let shape = Shape::default();
        let (axis, left) = self.steering?;
        let pedal = |(axis, pressed): (Axis, f64)| {
            Some(Pedal {
                axis,
                released: self.rest[axis as usize]?,
                pressed,
                shape,
            })
        };
        Some(Calibration {
            device: self.device,
            steering: Steering {
                axis,
                left,
                center: self.rest[axis as usize]?,
                right: self.right,
                shape,
            },
            pedals: if throttle.0 == brake.0 {
                Pedals::Combined {
                    axis: throttle.0,
                    throttle: throttle.1,
                    released: self.rest[throttle.0 as usize]?,
                    brake: brake.1,
                    shape,
                }
            } else {
                Pedals::Separate {
                    throttle: pedal(throttle)?,
                    brake: pedal(brake)?,
                }
            },
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Synthetic;

    fn run(rest: [f64; 3], moves: [[f64; 3]; 4]) -> Result<Calibration, &'static str> {
        let raw = |v: [f64; 3]| [Some(v[0]), Some(v[1]), Some(v[2]), None, None, None];
        let mut w = Wizard::new(Synthetic::KEY);
        w.observe(&raw(rest));
        assert_eq!(w.confirm()?, None);
        let mut previous = rest;
        for (i, m) in moves.into_iter().enumerate() {
            // The last control is still held when a step begins.
            w.observe(&raw(previous));
            w.observe(&raw(m));
            previous = m;
            if let Some(c) = w.confirm()? {
                assert_eq!(i, 3);
                return Ok(c);
            }
        }
        unreachable!()
    }

    #[test]
    fn finds_separate_reversed_pedals_while_the_throttle_returns() {
        let c = run(
            [0.5, 1., 1.],
            [[0., 1., 1.], [1., 1., 1.], [0.5, 0., 1.], [0.5, 1., 0.1]],
        )
        .unwrap();
        assert_eq!((c.steering.left, c.steering.right), (0., 1.));
        let Pedals::Separate { throttle, brake } = c.pedals else {
            panic!("expected separate pedals")
        };
        assert_eq!((throttle.axis, throttle.pressed), (Axis::Y, 0.));
        assert_eq!((brake.axis, brake.pressed), (Axis::Z, 0.1));
    }

    #[test]
    fn finds_combined_pedals_and_a_reversed_wheel() {
        let c = run(
            [0.5, 0.5, 0.],
            [[1., 0.5, 0.], [0., 0.5, 0.], [0.5, 0., 0.], [0.5, 1., 0.]],
        )
        .unwrap();
        assert_eq!((c.steering.left, c.steering.right), (1., 0.));
        assert!(matches!(
            c.pedals,
            Pedals::Combined {
                axis: Axis::Y,
                throttle: 0.,
                brake: 1.,
                ..
            }
        ));
    }

    #[test]
    fn a_missing_movement_keeps_the_step() {
        let mut w = Wizard::new(Synthetic::KEY);
        assert!(w.confirm().is_err());
        w.observe(&[Some(0.5), Some(1.), None, None, None, None]);
        w.confirm().unwrap();
        w.observe(&[Some(0.52), Some(1.), None, None, None, None]);
        assert!(w.confirm().is_err());
        assert_eq!(w.step(), Step::Left);
    }
}
