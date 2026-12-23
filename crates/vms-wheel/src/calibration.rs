use crate::{Axes, Axis, DeviceInfo};
use serde::{Deserialize, Serialize};

/// Smallest usable travel between two calibrated points.
pub(crate) const MIN_TRAVEL: f64 = 0.05;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct DeviceKey {
    pub vendor: u16,
    pub product: u16,
}

/// Saved by the application. No calibration means the wizard has not run.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Settings {
    pub calibration: Option<Calibration>,
}

/// Dead zone and response of one control.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Shape {
    /// Ignored share of the travel at rest.
    pub deadzone: f64,
    /// Slope at rest. 1 is linear, and full travel always gives full output.
    pub sensitivity: f64,
}
impl Default for Shape {
    fn default() -> Self {
        Self {
            deadzone: 0.02,
            sensitivity: 1.,
        }
    }
}
impl Shape {
    pub const DEADZONE: [f64; 2] = [0., 0.3];
    /// Above 1.5 the response would no longer rise all the way to the end.
    pub const SENSITIVITY: [f64; 2] = [0.3, 1.5];

    fn apply(self, travel: f64) -> f64 {
        let x = ((travel - self.deadzone) / (1. - self.deadzone)).clamp(0., 1.);
        (self.sensitivity * x + (1. - self.sensitivity) * x.powi(3)).clamp(0., 1.)
    }
    fn valid(self) -> bool {
        let inside = |v: f64, [low, high]: [f64; 2]| (low..=high).contains(&v);
        inside(self.deadzone, Self::DEADZONE) && inside(self.sensitivity, Self::SENSITIVITY)
    }
}

/// An axis with a rest point and an end on either side of it.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Steering {
    pub axis: Axis,
    pub left: f64,
    pub center: f64,
    pub right: f64,
    pub shape: Shape,
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Pedal {
    pub axis: Axis,
    pub released: f64,
    pub pressed: f64,
    pub shape: Shape,
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
pub enum Pedals {
    Separate {
        throttle: Pedal,
        brake: Pedal,
    },
    /// Both pedals move one axis in opposite directions. Pressing both at
    /// once cannot be told apart from pressing neither.
    Combined {
        axis: Axis,
        throttle: f64,
        released: f64,
        brake: f64,
        shape: Shape,
    },
}

/// Which axis does what, and where its ends are. Reversed axes need no flag:
/// the ends are simply stored the other way round.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Calibration {
    pub device: DeviceKey,
    pub steering: Steering,
    pub pedals: Pedals,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Controls {
    /// -1..1, positive to the left like the vehicle model.
    pub steering: f64,
    /// 0..1
    pub throttle: f64,
    /// 0..1
    pub brake: f64,
}

/// Travel towards `a` and towards `b`; at most one is above zero.
fn split(raw: f64, a: f64, center: f64, b: f64) -> [f64; 2] {
    [a, b].map(|end| ((raw - center) / (end - center)).clamp(0., 1.))
}

impl Calibration {
    /// Starting point for manual mapping. The ends are guesses to be edited.
    pub fn draft(device: &DeviceInfo) -> Option<Self> {
        let mut axes = Axis::ALL.into_iter().filter(|&a| device.axes[a as usize]);
        let pedal = |axis| Pedal {
            axis,
            released: 1.,
            pressed: 0.,
            shape: Shape::default(),
        };
        let steering = Steering {
            axis: axes.next()?,
            left: 0.,
            center: 0.5,
            right: 1.,
            shape: Shape::default(),
        };
        let first = axes.next()?;
        Some(Self {
            device: device.key,
            steering,
            pedals: match axes.next() {
                Some(second) => Pedals::Separate {
                    throttle: pedal(first),
                    brake: pedal(second),
                },
                None => Pedals::Combined {
                    axis: first,
                    throttle: 0.,
                    released: 0.5,
                    brake: 1.,
                    shape: Shape::default(),
                },
            },
        })
    }

    /// Axes in use: steering, then one or two pedal axes.
    pub fn axes(&self) -> impl Iterator<Item = Axis> {
        let (a, b) = match self.pedals {
            Pedals::Separate { throttle, brake } => (throttle.axis, Some(brake.axis)),
            Pedals::Combined { axis, .. } => (axis, None),
        };
        [Some(self.steering.axis), Some(a), b].into_iter().flatten()
    }

    pub fn check(&self, device: &DeviceInfo) -> Result<(), &'static str> {
        if self.device != device.key {
            return Err("다른 장치의 보정입니다. 이 장치로 다시 보정하세요.");
        }
        let axes: Vec<_> = self.axes().collect();
        if axes.iter().any(|&a| !device.axes[a as usize]) {
            return Err("장치에 없는 축이 선택되어 있습니다.");
        }
        if (1..axes.len()).any(|i| axes[..i].contains(&axes[i])) {
            return Err("핸들과 페달에 서로 다른 축을 선택하세요.");
        }
        let position = |v: f64| (0. ..=1.).contains(&v);
        let two_sided = |a: f64, center: f64, b: f64| {
            [a, center, b].into_iter().all(position)
                && (a - center).abs() >= MIN_TRAVEL
                && (b - center).abs() >= MIN_TRAVEL
                && (a > center) != (b > center)
        };
        let s = &self.steering;
        if !two_sided(s.left, s.center, s.right) {
            return Err("핸들의 가운데 값은 왼쪽 끝과 오른쪽 끝 사이에 있어야 합니다.");
        }
        let (pedals, shapes) = match self.pedals {
            Pedals::Separate { throttle, brake } => (
                [throttle, brake].iter().all(|p| {
                    position(p.released)
                        && position(p.pressed)
                        && (p.pressed - p.released).abs() >= MIN_TRAVEL
                }),
                [throttle.shape, brake.shape],
            ),
            Pedals::Combined {
                throttle,
                released,
                brake,
                shape,
                ..
            } => (two_sided(throttle, released, brake), [shape; 2]),
        };
        if !pedals {
            return Err("페달을 뗀 값과 끝까지 밟은 값을 다시 확인하세요.");
        }
        if !s.shape.valid() || !shapes.into_iter().all(Shape::valid) {
            return Err("데드존이나 민감도가 허용 범위를 벗어났습니다.");
        }
        Ok(())
    }

    /// `None` when a mapped axis is missing. Call `check` on the calibration
    /// before trusting the result.
    pub fn apply(&self, raw: &Axes) -> Option<Controls> {
        let value = |axis: Axis| raw[axis as usize].filter(|v| v.is_finite());
        let s = &self.steering;
        let [left, right] = split(value(s.axis)?, s.left, s.center, s.right);
        let (throttle, brake) = match self.pedals {
            Pedals::Separate { throttle, brake } => {
                let travel = |p: Pedal| {
                    let x = (value(p.axis)? - p.released) / (p.pressed - p.released);
                    Some(p.shape.apply(x.clamp(0., 1.)))
                };
                (travel(throttle)?, travel(brake)?)
            }
            Pedals::Combined {
                axis,
                throttle,
                released,
                brake,
                shape,
            } => {
                let [t, b] = split(value(axis)?, throttle, released, brake);
                (shape.apply(t), shape.apply(b))
            }
        };
        let controls = Controls {
            steering: s.shape.apply(left) - s.shape.apply(right),
            throttle,
            brake,
        };
        [controls.steering, throttle, brake]
            .iter()
            .all(|v| v.is_finite())
            .then_some(controls)
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::{Backend, Synthetic};

    const EXACT: Shape = Shape {
        deadzone: 0.,
        sensitivity: 1.,
    };
    /// Pedals that read 1 when released, as on common USB wheels.
    pub fn separate() -> Calibration {
        let pedal = |axis| Pedal {
            axis,
            released: 1.,
            pressed: 0.,
            shape: EXACT,
        };
        Calibration {
            device: Synthetic::KEY,
            steering: Steering {
                axis: Axis::X,
                left: 0.,
                center: 0.4,
                right: 1.,
                shape: EXACT,
            },
            pedals: Pedals::Separate {
                throttle: pedal(Axis::Y),
                brake: pedal(Axis::Z),
            },
        }
    }
    fn device() -> DeviceInfo {
        Synthetic::new([Some(0.4), Some(1.), Some(1.), None, None, None])
            .scan()
            .remove(0)
    }
    fn at(c: &Calibration, x: f64, y: f64, z: f64) -> Controls {
        c.apply(&[Some(x), Some(y), Some(z), None, None, None])
            .unwrap()
    }

    #[test]
    fn maps_an_off_center_wheel_and_reversed_pedals() {
        let c = separate();
        assert_eq!(c.check(&device()), Ok(()));
        assert_eq!(at(&c, 0.4, 1., 1.), Controls::default());
        assert_eq!(at(&c, 0., 0., 1.).steering, 1.);
        assert_eq!(at(&c, 0.2, 0.25, 0.5).steering, 0.5);
        assert!((at(&c, 0.7, 1., 1.).steering + 0.5).abs() < 1e-12);
        assert_eq!(at(&c, 1., 0.25, 0.5).throttle, 0.75);
        assert_eq!(at(&c, 1., 0.25, 0.5).brake, 0.5);
        let mut flipped = c;
        std::mem::swap(&mut flipped.steering.left, &mut flipped.steering.right);
        assert_eq!(at(&flipped, 0., 1., 1.).steering, -1.);
    }

    #[test]
    fn combined_pedals_split_one_axis() {
        let mut c = separate();
        c.pedals = Pedals::Combined {
            axis: Axis::Y,
            throttle: 0.,
            released: 0.5,
            brake: 1.,
            shape: EXACT,
        };
        assert_eq!(c.check(&device()), Ok(()));
        for (raw, throttle, brake) in [(0.5, 0., 0.), (0.25, 0.5, 0.), (1., 0., 1.)] {
            let out = at(&c, 0.4, raw, 0.);
            assert_eq!((out.throttle, out.brake), (throttle, brake));
        }
    }

    #[test]
    fn every_allowed_shape_is_monotonic_with_fixed_ends() {
        for deadzone in [0., 0.1, 0.3] {
            for sensitivity in [0.3, 1., 1.5] {
                let s = Shape {
                    deadzone,
                    sensitivity,
                };
                assert!(s.valid());
                assert_eq!(s.apply(deadzone), 0.);
                assert!((s.apply(1.) - 1.).abs() < 1e-12);
                let y: Vec<_> = (0..=1000).map(|i| s.apply(f64::from(i) / 1000.)).collect();
                assert!(y.windows(2).all(|w| w[1] >= w[0] - 1e-12));
            }
        }
    }

    #[test]
    fn rejects_unusable_mappings() {
        let device = device();
        let bad = |edit: fn(&mut Calibration)| {
            let mut c = separate();
            edit(&mut c);
            c.check(&device).is_err()
        };
        assert!(bad(|c| c.device.product = 9));
        assert!(bad(|c| c.steering.axis = Axis::Y));
        assert!(bad(|c| c.steering.axis = Axis::V));
        assert!(bad(|c| c.steering.center = 0.));
        assert!(bad(|c| c.steering.left = 0.9));
        assert!(bad(|c| c.steering.right = f64::NAN));
        assert!(bad(|c| c.steering.shape.deadzone = 1.));
        assert!(bad(|c| {
            if let Pedals::Separate { brake, .. } = &mut c.pedals {
                brake.pressed = brake.released;
            }
        }));
        assert_eq!(
            separate().apply(&[Some(0.4), None, Some(1.), None, None, None]),
            None
        );
        assert_eq!(
            separate().apply(&[Some(f64::NAN), Some(1.), Some(1.), None, None, None]),
            None
        );
    }

    #[test]
    fn settings_survive_json() {
        let settings = Settings {
            calibration: Some(separate()),
        };
        let json = serde_json::to_string(&settings).unwrap();
        assert_eq!(serde_json::from_str::<Settings>(&json).unwrap(), settings);
        assert_eq!(
            serde_json::from_str::<Settings>(r#"{"calibration":null}"#).unwrap(),
            Settings::default()
        );
    }
}
