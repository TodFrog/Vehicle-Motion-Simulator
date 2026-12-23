//! Every coefficient of the transient tire, one collapsed section per axle.
//! Showing or focusing a value never changes it, whatever the value is.
use super::*;
use vms_vehicle::Tire;

/// Width of the number box and of the unit beside it.
const INPUT: f32 = 74.;
const UNIT: f32 = 44.;
const ROW: f32 = 28.;
const PLOT: f32 = 112.;
/// Largest slip ratio and slip angle in degrees on the example curves.
const SLIP: [f64; 2] = [0.30, 15.];

struct Field {
    name: &'static str,
    unit: &'static str,
    /// Same limits as the solver.
    range: [f64; 2],
    speed: f64,
    help: &'static str,
    get: fn(&mut Tire) -> &mut f64,
}

macro_rules! tire_field {
    ($f:ident, $name:literal, $unit:literal, [$low:literal, $high:literal], $speed:literal, $help:literal) => {
        Field {
            name: $name,
            unit: $unit,
            range: [$low, $high],
            speed: $speed,
            help: $help,
            get: |t| &mut t.$f,
        }
    };
}

#[rustfmt::skip]
const GROUPS: [(&str, &[Field]); 4] = [
    ("기준", &[
        tire_field!(nominal_load_n, "기준 하중", "N", [100., 200_000.], 10.,
            "아래 마찰과 강성 계수를 정한 바퀴 하나의 수직하중입니다."),
        tire_field!(low_speed_mps, "저속 보정", "m/s", [0.001, 0.5], 0.001,
            "정지 부근에서 0으로 나누지 않도록 더하는 작은 속도입니다."),
    ]),
    ("앞뒤 방향 (가속, 제동)", &[
        tire_field!(peak_x, "최대 마찰", "", [0.1, 3.], 0.01,
            "기준 하중에서 낼 수 있는 최대 앞뒤 힘을 수직하중으로 나눈 값입니다. 차량의 마찰계수가 여기에 곱해집니다."),
        tire_field!(peak_load_x, "마찰 감소", "", [0., 2.], 0.01,
            "하중이 커질 때 최대 마찰 계수가 줄어드는 정도입니다. 0이면 줄지 않습니다."),
        tire_field!(stiffness_x, "미끄럼 강성", "", [1., 100.], 0.1,
            "미끄럼이 작을 때 힘이 늘어나는 기울기입니다. 하중과 미끄럼비로 나눈 값입니다."),
        tire_field!(stiffness_load_x, "강성 감소", "", [0., 5.], 0.01,
            "하중이 커질 때 하중당 미끄럼 강성이 줄어드는 정도입니다."),
        tire_field!(shape_x, "곡선 모양", "", [1., 1.9], 0.01,
            "값이 클수록 최대 힘을 지난 뒤 힘이 더 많이 줄어듭니다."),
        tire_field!(curvature_x, "곡선 휨", "", [-20., 1.], 0.02,
            "최대 힘 부근의 휘어짐입니다. 1에 가까울수록 최대 힘에 늦게 도달합니다."),
        tire_field!(carcass_x_n_per_m, "접지 강성", "N/m", [1e4, 1e7], 1_000.,
            "접지부가 휠에 대해 앞뒤로 밀릴 때의 강성입니다. 작을수록 힘이 늦게 생깁니다."),
        tire_field!(damping_x_n_s_per_m, "접지 감쇠", "N s/m", [0., 1e5], 10.,
            "정지 부근에서 접지부의 앞뒤 흔들림을 줄입니다."),
    ]),
    ("좌우 방향 (선회)", &[
        tire_field!(peak_y, "최대 마찰", "", [0.1, 3.], 0.01,
            "기준 하중에서 낼 수 있는 최대 좌우 힘을 수직하중으로 나눈 값입니다. 차량의 마찰계수가 여기에 곱해집니다."),
        tire_field!(peak_load_y, "마찰 감소", "", [0., 2.], 0.01,
            "하중이 커질 때 최대 마찰 계수가 줄어드는 정도입니다. 0이면 줄지 않습니다."),
        tire_field!(stiffness_y, "미끄럼 강성", "", [1., 100.], 0.1,
            "미끄럼각이 작을 때 힘이 늘어나는 기울기입니다. 하중과 미끄럼각의 탄젠트로 나눈 값입니다."),
        tire_field!(stiffness_load_y, "강성 감소", "", [0., 5.], 0.01,
            "하중이 커질 때 하중당 미끄럼 강성이 줄어드는 정도입니다."),
        tire_field!(shape_y, "곡선 모양", "", [1., 1.9], 0.01,
            "값이 클수록 최대 힘을 지난 뒤 힘이 더 많이 줄어듭니다."),
        tire_field!(curvature_y, "곡선 휨", "", [-20., 1.], 0.02,
            "최대 힘 부근의 휘어짐입니다. 1에 가까울수록 최대 힘에 늦게 도달합니다."),
        tire_field!(carcass_y_n_per_m, "접지 강성", "N/m", [1e4, 1e7], 1_000.,
            "접지부가 휠에 대해 좌우로 밀릴 때의 강성입니다. 작을수록 힘이 늦게 생깁니다."),
        tire_field!(damping_y_n_s_per_m, "접지 감쇠", "N s/m", [0., 1e5], 10.,
            "정지 부근에서 접지부의 좌우 흔들림을 줄입니다."),
        tire_field!(relaxation_speed_y_s_per_m, "지연 증가", "s/m", [0., 1.], 0.001,
            "빠르게 달릴수록 좌우 힘이 생기는 데 필요한 거리가 늘어나는 정도입니다. 0이면 속도와 무관합니다."),
        tire_field!(relaxation_cap_mps, "증가 한계", "m/s", [1., 100.], 0.1,
            "이 속도를 넘으면 위의 지연 거리가 더 늘어나지 않습니다."),
    ]),
    ("구름 저항", &[
        tire_field!(rolling_constant, "기본 저항", "", [0., 0.2], 0.0002,
            "속도와 무관한 구름 저항을 수직하중으로 나눈 값입니다."),
        tire_field!(rolling_linear_s_per_m, "속도 비례", "s/m", [0., 0.01], 1e-6,
            "속도에 비례해 늘어나는 구름 저항 계수입니다."),
        tire_field!(rolling_quartic_s4_per_m4, "고속 증가", "s⁴/m⁴", [0., 1e-6], 1e-11,
            "속도의 네제곱에 비례하는 구름 저항 계수입니다. 1e-9처럼 입력할 수 있습니다."),
    ]),
];

/// Front and rear sections, collapsed at first. `mu` scales the curves only.
pub(super) fn editor(ui: &mut Ui, axles: &mut [Tire; 2], mu: f64) {
    let focus = ui
        .ctx()
        .data_mut(|data| data.remove_temp::<bool>(Id::new("focus-tire")))
        .unwrap_or(false);
    if focus {
        ui.scroll_to_cursor(Some(Align::Min));
    }
    note(
        ui,
        "기본값은 합성값이며 실제 타이어의 측정값이 아닙니다. 이름에 마우스를 올리면 뜻과 범위를 볼 수 있습니다.",
    );
    for (i, (title, tire)) in ["앞축 타이어", "뒤축 타이어"]
        .into_iter()
        .zip(axles)
        .enumerate()
    {
        CollapsingHeader::new(RichText::new(title).font(bold(13.)))
            .id_salt(("tire-axle", i))
            .open((focus && i == 0).then_some(true))
            .show_unindented(ui, |ui| axle(ui, i, tire, mu));
    }
}

fn axle(ui: &mut Ui, index: usize, tire: &mut Tire, mu: f64) {
    plot(ui, tire, mu);
    for (title, fields) in &GROUPS {
        ui.add_space(3.);
        ui.label(RichText::new(*title).font(bold(12.5)).color(SOFT));
        for (n, f) in fields.iter().enumerate() {
            row(ui, (index, *title, n), f, (f.get)(tire));
        }
    }
}

fn inside(value: f64, [low, high]: [f64; 2]) -> bool {
    (low..=high).contains(&value)
}

/// Shortest text that reads back as the same number.
fn exact(value: f64) -> String {
    let plain = format!("{value}");
    if plain.len() <= 10 {
        return plain;
    }
    let short = format!("{value:e}");
    if short.len() < plain.len() {
        short
    } else {
        plain
    }
}

/// Fits the number box; the hover text and the text editor show [`exact`].
fn compact(value: f64) -> String {
    let text = exact(value);
    if text.len() <= 8 || !value.is_finite() {
        return text;
    }
    if (1e-3..1e6).contains(&value.abs()) {
        let digits = (4 - value.abs().log10().floor() as i32).max(0) as usize;
        let digits = digits.min(6);
        let text = format!("{value:.digits$}");
        if text.contains('.') {
            return text.trim_end_matches('0').trim_end_matches('.').into();
        }
        return text;
    }
    format!("{value:.2e}")
}

/// Typed text to a number. Text of an untouched value gives it back even if
/// it is out of range; a new value is moved into the range.
fn typed(text: &str, before: f64, [low, high]: [f64; 2]) -> Option<f64> {
    let text = text.trim().replace(',', "").replace('−', "-");
    let value: f64 = text.parse().ok()?;
    if value == before {
        return Some(before);
    }
    value.is_finite().then(|| value.clamp(low, high))
}

fn row(ui: &mut Ui, id: impl std::hash::Hash, f: &Field, value: &mut f64) {
    let (r, name) = ui.allocate_exact_size(vec2(ui.available_width(), ROW), Sense::hover());
    let input = rect(r.right() - UNIT - INPUT, r.top(), INPUT, ROW);
    // A detached child: a long number is clipped and cannot move the rows.
    let mut child = ui.new_child(
        UiBuilder::new()
            .id_salt(id)
            .max_rect(input)
            .layout(Layout::centered_and_justified(Direction::TopDown)),
    );
    child.set_clip_rect(input.expand(1.).intersect(ui.clip_rect()));
    if resting(&child, input).is_some() {
        return;
    }
    let valid = inside(*value, f.range);
    let text = |at, align, text: &str, size, color| {
        label(ui.painter(), at, align, text, font(size), color);
    };
    let color = if valid { SOFT } else { BAD };
    text(r.left_center(), Align2::LEFT_CENTER, f.name, 13., color);
    text(r.right_center(), Align2::RIGHT_CENTER, f.unit, 11.5, DIM);
    child.spacing_mut().button_padding = vec2(4., 5.);
    let before = *value;
    let mut edited = before;
    let (ctx, widget) = (ui.ctx().clone(), child.next_auto_id());
    let response = child.add(
        DragValue::new(&mut edited)
            .speed(f.speed)
            .update_while_editing(false)
            .custom_formatter(move |v, _| {
                // Leaving the editor parses its text, so that must be exact.
                if ctx.memory(|m| m.has_focus(widget)) {
                    exact(v)
                } else {
                    compact(v)
                }
            })
            .custom_parser(|s| typed(s, before, f.range)),
    );
    follow(&response);
    if edited.is_finite() && edited != before {
        *value = edited.clamp(f.range[0], f.range[1]);
    }
    let help = || {
        let [low, high] = f.range.map(exact);
        format!(
            "{}\n현재 값: {} {}\n입력 범위: {low} ~ {high}",
            f.help,
            exact(before),
            f.unit
        )
    };
    for response in [name, response] {
        if response.hovered() {
            response.on_hover_text(help());
        }
    }
}

/// Settled pure-slip forces at the nominal load, along and across the wheel.
/// `None` if any input is outside the range that the solver accepts.
fn curves(tire: &Tire, mu: f64) -> Option<[[f64; 41]; 2]> {
    let mut copy = *tire;
    let valid = GROUPS
        .iter()
        .flat_map(|(_, fields)| *fields)
        .all(|f| inside(*(f.get)(&mut copy), f.range));
    if !valid || !inside(mu, [0.05, 2.]) {
        return None;
    }
    let result: [[f64; 41]; 2] = std::array::from_fn(|axis| {
        std::array::from_fn(|n| {
            let part = n as f64 / 40.;
            let slip = if axis == 0 {
                [part * SLIP[0], 0.]
            } else {
                [0., (part * SLIP[1]).to_radians().tan()]
            };
            tire.steady_force_n(tire.nominal_load_n, mu, slip)[axis]
        })
    });
    result
        .iter()
        .flatten()
        .all(|x| x.is_finite())
        .then_some(result)
}

/// Smallest of 1, 2 or 5 times a power of ten that is not below `x` > 0.
fn axis_top(x: f64) -> f64 {
    let unit = 10_f64.powf(x.log10().floor());
    [1., 2., 5.]
        .into_iter()
        .map(|k| k * unit)
        .find(|top| *top >= x)
        .unwrap_or(10. * unit)
}

fn plot(ui: &mut Ui, tire: &Tire, mu: f64) {
    // The height is the same with and without curves.
    let (r, response) = ui.allocate_exact_size(vec2(ui.available_width(), PLOT), Sense::hover());
    if !ui.is_rect_visible(r) {
        return;
    }
    let p = ui.painter_at(r);
    p.rect_filled(r, 4., BG);
    let peak = |c: &[f64; 41]| c.iter().copied().fold(0., f64::max);
    let Some((curves, top)) = curves(tire, mu).and_then(|c| {
        let most = peak(&c[0]).max(peak(&c[1])) / 1000.;
        (most > 0.).then(|| (c, axis_top(most)))
    }) else {
        for (dy, s) in [
            (-9., "범위를 벗어난 값이 있어"),
            (9., "곡선을 그리지 않습니다."),
        ] {
            let at = r.center() + vec2(0., dy);
            label(&p, at, Align2::CENTER_CENTER, s, font(12.), BAD);
        }
        return;
    };
    let half = r.width() / 2.;
    for (i, (title, end, color)) in [
        ("앞뒤 힘", "미끄럼 30%", MINT),
        ("좌우 힘", "미끄럼각 15°", BLUE),
    ]
    .into_iter()
    .enumerate()
    {
        let left = r.left() + half * i as f32;
        let area = rect(left + 8., r.top() + 37., half - 16., PLOT - 56.);
        let at = pos2(area.left(), r.top() + 11.);
        label(&p, at, Align2::LEFT_CENTER, title, bold(11.5), color);
        let at = pos2(area.left(), r.top() + 27.);
        let scale = format!("{} kN", compact(top));
        label(&p, at, Align2::LEFT_CENTER, scale, font(10.5), DIM);
        line(&p, area.left_top(), area.right_top(), BORDER);
        line(&p, area.left_top(), area.left_bottom(), BORDER);
        line(&p, area.left_bottom(), area.right_bottom(), BORDER);
        let at = pos2(area.right(), r.bottom() - 9.);
        label(&p, at, Align2::RIGHT_CENTER, end, font(10.5), DIM);
        let points = curves[i]
            .iter()
            .enumerate()
            .map(|(n, force)| {
                pos2(
                    area.left() + area.width() * n as f32 / 40.,
                    area.bottom() - area.height() * (force / 1000. / top) as f32,
                )
            })
            .collect();
        p.add(Shape::line(points, Stroke::new(1.8_f32, color)));
    }
    if response.hovered() {
        response.on_hover_text(format!(
            "현재 계수로 계산한 정상 상태의 힘입니다. 한 방향으로만 미끄러질 때의 값입니다.\n기준 하중 {} N, 마찰계수 {}\n표시 범위의 최대 힘: 앞뒤 {:.2} kN, 좌우 {:.2} kN",
            exact(tire.nominal_load_n),
            exact(mu),
            peak(&curves[0]) / 1000.,
            peak(&curves[1]) / 1000.,
        ));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fields() -> impl Iterator<Item = &'static Field> {
        const { &GROUPS }.iter().flat_map(|(_, fields)| *fields)
    }

    fn bits(t: &Tire) -> Vec<u64> {
        let mut t = *t;
        fields().map(|f| (f.get)(&mut t).to_bits()).collect()
    }

    fn frame(ctx: &Context, tire: &mut Tire, mu: f64, width: f32, events: Vec<Event>) -> f32 {
        let input = RawInput {
            screen_rect: Some(rect(0., 0., 400., 1200.)),
            events,
            ..RawInput::default()
        };
        let mut height = 0.;
        let _ = ctx.run(input, |ctx| {
            CentralPanel::default().show(ctx, |ui| {
                let used = ui.scope(|ui| {
                    ui.set_max_width(width);
                    axle(ui, 0, tire, mu);
                });
                let size = used.response.rect.size();
                height = size.y;
                assert!(size.x <= width + 0.5, "{} > {width}", size.x);
            });
        });
        height
    }

    fn context() -> Context {
        let ctx = Context::default();
        install(&ctx);
        ctx
    }

    fn press(key: Key, modifiers: Modifiers) -> Event {
        Event::Key {
            key,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers,
        }
    }

    #[test]
    fn table_covers_every_coefficient_once_with_the_solver_limits() {
        let mut all = Tire::default();
        for (i, f) in fields().enumerate() {
            *(f.get)(&mut all) = 1000. + i as f64;
        }
        let json = serde_json::to_value(all).unwrap();
        let mut values: Vec<_> = json
            .as_object()
            .unwrap()
            .values()
            .map(|v| v.as_f64().unwrap())
            .collect();
        values.sort_by(f64::total_cmp);
        let expected: Vec<_> = (0..23).map(|i| 1000. + f64::from(i)).collect();
        assert_eq!(values, expected);

        let check = |t: Tire| {
            let p = vms_vehicle::Params {
                tire: Some([t; 2]),
                ..Default::default()
            };
            vms_vehicle::validate(&p, &Default::default(), 1000)
        };
        let limit = |r: Result<(), String>| r.is_err_and(|e| e.contains("must be between"));
        for f in fields() {
            let [low, high] = f.range;
            let margin = (high - low) * 1e-6;
            for (value, rejected) in [
                (low, false),
                (high, false),
                (low - margin, true),
                (high + margin, true),
            ] {
                let mut t = Tire::default();
                *(f.get)(&mut t) = value;
                assert_eq!(limit(check(t)), rejected, "{} {value}", f.name);
            }
        }
    }

    #[test]
    fn showing_and_focusing_never_change_a_value_or_the_layout() {
        let mut odd = Tire::default();
        for (i, f) in fields().enumerate() {
            *(f.get)(&mut odd) = [1. / 3., 1e300, -1e-300, 123_456.789_012_345, 0.1 + 0.2][i % 5];
        }
        let mut broken = odd;
        broken.peak_x = f64::NAN;
        broken.nominal_load_n = f64::INFINITY;
        broken.shape_y = f64::NEG_INFINITY;
        for (start, mu) in [(Tire::default(), 0.95), (odd, 0.95), (broken, f64::NAN)] {
            for width in [211., 297.] {
                let (ctx, mut tire) = (context(), start);
                frame(&ctx, &mut tire, mu, width, vec![]);
                let height = frame(&ctx, &mut tire, mu, width, vec![]);
                let mut focused = std::collections::HashSet::new();
                for _ in 0..30 {
                    let tab = vec![press(Key::Tab, Modifiers::NONE)];
                    assert_eq!(frame(&ctx, &mut tire, mu, width, tab), height);
                    assert_eq!(frame(&ctx, &mut tire, mu, width, vec![]), height);
                    focused.extend(ctx.memory(|m| m.focused()));
                }
                assert_eq!(focused.len(), 23);
                assert_eq!(bits(&tire), bits(&start));
            }
        }
    }

    #[test]
    fn typing_changes_only_that_value_and_keeps_it_in_range() {
        for (text, expected) in [
            ("5,200", 5200.),
            ("7", 100.),
            ("1e400", 4000.),
            ("x", 4000.),
        ] {
            let (ctx, mut tire) = (context(), Tire::default());
            frame(&ctx, &mut tire, 1., 250., vec![]);
            let tab = vec![press(Key::Tab, Modifiers::NONE)];
            frame(&ctx, &mut tire, 1., 250., tab);
            frame(&ctx, &mut tire, 1., 250., vec![]);
            let write = vec![press(Key::A, Modifiers::COMMAND), Event::Text(text.into())];
            frame(&ctx, &mut tire, 1., 250., write);
            let enter = vec![press(Key::Enter, Modifiers::NONE)];
            frame(&ctx, &mut tire, 1., 250., enter);
            frame(&ctx, &mut tire, 1., 250., vec![]);
            let wanted = Tire {
                nominal_load_n: expected,
                ..Tire::default()
            };
            assert_eq!(tire, wanted, "{text}");
        }
    }

    #[test]
    fn numbers_read_back_exactly_and_fit_the_box() {
        for v in [
            0.,
            1e-9,
            2.5e-7,
            1. / 3.,
            1e7,
            299_999.99,
            -19.999_999,
            1e300,
            5e-324,
        ] {
            assert_eq!(exact(v).parse::<f64>().unwrap(), v);
            assert_eq!(typed(&exact(v), v, [1., 2.]), Some(v));
            assert!(compact(v).len() <= 9, "{}", compact(v));
        }
        assert_eq!(
            compact(1e-9),
            "0.000000001".parse::<f64>().map(exact).unwrap()
        );
        assert_eq!(compact(300_000.), "300000");
        assert_eq!(typed("1e-9", 0., [0., 1e-6]), Some(1e-9));
        assert_eq!(typed("NaN", 0., [0., 1.]), None);
    }

    #[test]
    fn curves_are_the_model_forces_or_absent() {
        let t = Tire::default();
        let c = curves(&t, 0.9).unwrap();
        assert_eq!([c[0][0], c[1][0]], [0.; 2]);
        let peak = t.peak_n(t.nominal_load_n, 0.9);
        for i in 0..2 {
            let most = c[i].iter().copied().fold(0., f64::max);
            assert!(most <= peak[i] * (1. + 1e-12) && most > 0.95 * peak[i]);
        }
        for f in fields() {
            for bad in [f64::NAN, f64::INFINITY, f.range[1] * 2. + 1.] {
                let mut t = t;
                *(f.get)(&mut t) = bad;
                assert!(curves(&t, 0.9).is_none(), "{}", f.name);
            }
        }
        for mu in [f64::NAN, 0., -1., 3.] {
            assert!(curves(&t, mu).is_none());
        }
        for (x, top) in [(0.7, 1.), (1., 1.), (4.2, 5.), (6., 10.), (380., 500.)] {
            assert!((axis_top(x) - top).abs() < 1e-9 * top);
        }
    }
}
