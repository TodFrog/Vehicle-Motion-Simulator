//! Painted views: the car with its sensors from above, and the situations.
use super::*;

const MARKER: f32 = 6.5;
/// Share of the height for the car in the narrow column and in the editor.
pub(super) const SMALL: f32 = 0.43;
pub(super) const LARGE: f32 = 0.58;
const GRID_M: f64 = 0.05;
const GRID_DEG: f64 = 5.;

/// What the user did in the picture.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum Act {
    Select(Option<usize>),
    /// New position, metres forward and left.
    Move(usize, [f64; 2]),
    Turn(usize, f64),
    /// A place for a new sensor and the nearest usual spot.
    Add([f64; 2], Spot),
}

/// A sensor held with the mouse.
#[derive(Clone, Debug)]
pub(super) struct Held {
    id: String,
    from: [f64; 2],
    origin: Pos2,
    turning: bool,
}

/// Keeps a sensor on the car and, unless `free`, on a grid of 5 cm.
pub(super) fn settle([x, y]: [f64; 2], car: &Outline, free: bool) -> [f64; 2] {
    let side = 0.5 * car.width_m + 0.1;
    let grid = |v: f64| {
        let v = if free {
            v
        } else {
            (v / GRID_M).round() * GRID_M
        };
        // No digits beyond a millimetre in the file.
        (v * 1000.).round() / 1000.
    };
    [
        grid(x).clamp(car.rear_m, car.front_m),
        grid(y).clamp(-side, side),
    ]
}

pub(super) struct View {
    canvas: Rect,
    /// Middle of the car on the screen, and in metres from its centre of gravity.
    center: Pos2,
    middle_m: f64,
    /// Points per metre of the car.
    scale: f32,
    reach: f32,
}

impl View {
    #[cfg(test)]
    pub(super) fn new(canvas: Rect, car: &Outline) -> Self {
        Self::filled(canvas, car, SMALL)
    }
    /// `share` of the height is taken by the car.
    pub(super) fn filled(canvas: Rect, car: &Outline, share: f32) -> Self {
        let length = (car.front_m - car.rear_m) as f32;
        let scale = share * canvas.height() / length.max(4.);
        Self {
            canvas,
            center: canvas.center(),
            middle_m: 0.5 * (car.front_m + car.rear_m),
            scale,
            reach: if share > SMALL {
                0.27 * canvas.height()
            } else {
                0.56 * (canvas.height() - scale * length)
            },
        }
    }
    /// Forward is up and left is left.
    pub(super) fn at(&self, x_m: f64, y_m: f64) -> Pos2 {
        self.center - vec2(y_m as f32, (x_m - self.middle_m) as f32) * self.scale
    }
    /// Metres forward and left for a way on the screen.
    fn metres(&self, way: Vec2) -> [f64; 2] {
        [-way.y, -way.x].map(|v| f64::from(v / self.scale))
    }
    /// 5 m and 160 m must both be visible, so the length is logarithmic.
    fn length(&self, range_m: f64) -> f32 {
        self.reach * ((1. + range_m.max(0.)).ln() / 501f64.ln()) as f32
    }
}

/// Unit vector on the screen for a direction, positive left of forward.
fn direction(deg: f64) -> Vec2 {
    let (sin, cos) = deg.to_radians().sin_cos();
    -vec2(sin as f32, cos as f32)
}

fn tint(c: Color32, alpha: u8) -> Color32 {
    Color32::from_rgba_unmultiplied(c.r(), c.g(), c.b(), alpha)
}

/// Field of view. A mesh, because more than half a circle is not convex.
fn wedge(p: &Painter, v: &View, s: &Sensor, selected: bool, quiet: bool) {
    let origin = v.at(s.position_m[0], s.position_m[1]);
    let (radius, fov) = (v.length(s.range_m), s.horizontal_fov_deg.clamp(0., 360.));
    let color = kind_color(s.kind);
    let (inner, outer, edge) = match (selected, quiet) {
        (true, _) => (120, 45, 255),
        (_, true) => (28, 8, 70),
        _ => (62, 16, 130),
    };
    let n = (fov / 6.).ceil().max(2.) as usize;
    let arc: Vec<Pos2> = (0..=n)
        .map(|i| {
            let part = i as f64 / n as f64 - 0.5;
            origin + direction(s.yaw_deg + fov * part) * radius
        })
        .collect();
    let mut mesh = Mesh::default();
    mesh.colored_vertex(origin, tint(color, inner));
    for &a in &arc {
        mesh.colored_vertex(a, tint(color, outer));
    }
    for i in 1..=n as u32 {
        mesh.add_triangle(0, i, i + 1);
    }
    p.add(Shape::mesh(mesh));
    let mut border = arc;
    if fov < 359.9 {
        border.push(origin);
        border.insert(0, origin);
    }
    let width = if selected { 1.8_f32 } else { 1. };
    p.add(Shape::line(border, Stroke::new(width, tint(color, edge))));
}

fn car(p: &Painter, v: &View, car: &Outline, params: &Params) {
    let half = 0.5 * car.width_m;
    let length = car.front_m - car.rear_m;
    // `u` runs from the front to the rear, `w` is a share of the half width.
    let at = |u: f64, w: f64| v.at(car.front_m - u * length, w * half);
    let shape = |profile: &[(f64, f64)], fill: Color32, edge: Color32| {
        let right = profile.iter().map(|&(u, w)| at(u, -w));
        let left = profile.iter().rev().map(|&(u, w)| at(u, w));
        p.add(Shape::convex_polygon(
            right.chain(left).collect(),
            fill,
            Stroke::new(1.2_f32, edge),
        ));
    };
    let wheel = params.wheel_radius_m;
    for x in [params.a_m, -params.b_m] {
        for side in [-1., 1.] {
            let center = v.at(x, side * (half - 0.07));
            let size = vec2(0.24, 2. * wheel as f32) * v.scale;
            p.rect_filled(Rect::from_center_size(center, size), 1.5, rgb(5, 9, 14));
        }
    }
    for side in [-1., 1.] {
        let mirror = [
            at(0.34, side * 0.95),
            at(0.33, side * 1.13),
            at(0.36, side * 1.13),
        ];
        p.add(Shape::convex_polygon(mirror.to_vec(), SOFT, Stroke::NONE));
    }
    let body = [
        (0., 0.5),
        (0.012, 0.7),
        (0.05, 0.88),
        (0.13, 0.96),
        (0.3, 0.98),
        (0.75, 0.98),
        (0.92, 0.93),
        (0.98, 0.8),
        (1., 0.6),
    ];
    shape(&body, rgb(70, 88, 107), rgb(164, 183, 202));
    let glass = rgb(20, 30, 41);
    let bed = crate::vehicle::Vehicle::for_params(params)
        .body
        .look
        .bed
        .is_some();
    let rear = if bed { 0.6 } else { 0.86 };
    shape(&[(0.27, 0.66), (0.31, 0.84), (rear, 0.8)], glass, glass);
    shape(
        &[(0.39, 0.68), (0.41, 0.72), (rear - 0.1, 0.7)],
        rgb(88, 108, 129),
        rgb(88, 108, 129),
    );
    if bed {
        shape(&[(0.65, 0.8), (0.96, 0.76)], rgb(41, 54, 68), glass);
    }
    for side in [-1., 1.] {
        let lamp = |u: f64, a: f64, b: f64, c: Color32| {
            p.line_segment([at(u, side * a), at(u, side * b)], Stroke::new(2.2_f32, c));
        };
        lamp(0.03, 0.5, 0.74, rgb(240, 244, 214));
        lamp(0.975, 0.5, 0.74, BAD);
    }
}

/// Markers on the car, moved apart just enough to read their numbers.
pub(super) fn markers(v: &View, sensors: &[Sensor]) -> Vec<Pos2> {
    let inside = v.canvas.shrink(MARKER + 2.);
    let mut points: Vec<Pos2> = sensors
        .iter()
        .map(|s| inside.clamp(v.at(s.position_m[0], s.position_m[1])))
        .collect();
    let apart = 2. * MARKER + 0.5;
    for _ in 0..24 {
        for i in 0..points.len() {
            for j in 0..i {
                let d = points[i] - points[j];
                let distance = d.length();
                if distance >= apart {
                    continue;
                }
                let way = if distance > 0.01 {
                    d / distance
                } else {
                    Vec2::angled(2.4 * i as f32)
                };
                let push = way * (0.5 * (apart - distance));
                points[i] = inside.clamp(points[i] + push);
                points[j] = inside.clamp(points[j] - push);
            }
        }
    }
    points
}

pub(super) struct Picture<'a> {
    pub size: Vec2,
    pub share: f32,
    pub sensors: &'a [Sensor],
    pub selected: Option<usize>,
    /// Waiting for a place for a new sensor of this kind.
    pub adding: Option<SensorKind>,
    pub acc: Option<&'a str>,
}

/// The car from above. Sensors are chosen, dragged and turned in it.
pub(super) fn top_view(
    ui: &mut Ui,
    params: &Params,
    held: &mut Option<Held>,
    picture: &Picture,
) -> Option<Act> {
    let &Picture {
        size,
        share,
        sensors,
        selected,
        adding,
        acc,
    } = picture;
    let large = share > SMALL;
    let (r, response) = ui.allocate_exact_size(size, Sense::click_and_drag());
    let outline_m = Outline::of(params);
    let v = View::filled(r, &outline_m, share);
    let p = ui.painter_at(r);
    p.rect_filled(r, 6., BG);
    // The large car would hide a view from behind the windshield.
    if large {
        car(&p, &v, &outline_m, params);
    }
    for i in sensors
        .iter()
        .enumerate()
        .filter(|(i, _)| selected != Some(*i))
        .map(|(i, _)| i)
        .chain(selected)
    {
        if let Some(s) = sensors.get(i) {
            let quiet = selected.is_some() || adding.is_some();
            wedge(&p, &v, s, selected == Some(i), quiet);
        }
    }
    if !large {
        car(&p, &v, &outline_m, params);
    }
    let points = markers(&v, sensors);
    let near = |at: Pos2| {
        (0..points.len())
            .filter(|&i| points[i].distance(at) < 13.)
            .min_by(|&a, &b| points[a].distance(at).total_cmp(&points[b].distance(at)))
    };
    let arm = if large { 48. } else { 28. };
    let knob = selected
        .filter(|&i| i < sensors.len() && adding.is_none())
        .map(|i| (i, points[i] + direction(sensors[i].yaw_deg) * arm));
    // The knob lies free of its own marker, but may cover another one.
    let on_knob = |at: Pos2| knob.is_some_and(|(_, k)| k.distance(at) < 9.);
    let pointer = response.hover_pos();
    let hovered = pointer
        .filter(|&at| adding.is_none() && !on_knob(at))
        .and_then(near);

    if let Some((i, k)) = knob {
        let hot = pointer.is_some_and(on_knob) || held.as_ref().is_some_and(|h| h.turning);
        let c = if hot {
            WHITE
        } else {
            kind_color(sensors[i].kind)
        };
        p.line_segment([points[i], k], Stroke::new(1.6_f32, c));
        p.circle_filled(k, 5., BG);
        p.circle_stroke(k, 5., Stroke::new(2_f32, c));
    }
    for (i, (s, &at)) in sensors.iter().zip(&points).enumerate() {
        let active = selected == Some(i) || hovered == Some(i);
        p.circle_filled(at, MARKER, kind_color(s.kind));
        let ring = if active { WHITE } else { BG };
        p.circle_stroke(
            at,
            MARKER,
            Stroke::new(if active { 2_f32 } else { 1. }, ring),
        );
        label(&p, at, Align2::CENTER_CENTER, i + 1, bold(10.), INK);
        if large && adding.is_none() && acc == Some(s.id.as_str()) {
            let below = at + vec2(0., MARKER + 3.);
            label(&p, below, Align2::CENTER_TOP, "ACC", bold(10.5), MINT);
        }
    }
    let mut act = None;
    if let Some(kind) = adding {
        let spots = Spot::ALL.map(|spot| {
            let [x, y, _] = spot.mount(params, kind).position_m;
            (spot, [x, y], v.at(x, y))
        });
        let nearest = pointer.and_then(|at| {
            spots
                .iter()
                .min_by(|a, b| a.2.distance(at).total_cmp(&b.2.distance(at)))
                .map(|&(spot, place, dot)| (spot, place, dot.distance(at) < 11., at))
        });
        for (spot, _, dot) in spots {
            let hot = nearest.is_some_and(|(near, _, close, _)| close && near == spot);
            let c = if hot { WHITE } else { kind_color(kind) };
            p.circle_filled(dot, if hot { 8. } else { 6. }, tint(BG, 220));
            p.circle_stroke(dot, if hot { 8. } else { 6. }, Stroke::new(1.5_f32, c));
            for way in [vec2(3., 0.), vec2(0., 3.)] {
                p.line_segment([dot - way, dot + way], Stroke::new(1.5_f32, c));
            }
        }
        if let Some((spot, place, close, at)) = nearest {
            let free = v.metres(at - v.center);
            let free = [free[0] + v.middle_m, free[1]];
            let settled = settle(free, &outline_m, false);
            let reachable = (0..2).all(|i| (settled[i] - free[i]).abs() < 0.25);
            if close || reachable {
                ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
                if response.clicked() {
                    act = Some(Act::Add(if close { place } else { settled }, spot));
                }
            }
            if close {
                label(
                    &p,
                    pos2(r.center().x, r.bottom() - 9.),
                    Align2::CENTER_BOTTOM,
                    spot.name(),
                    bold(13.),
                    WHITE,
                );
            }
        }
    } else {
        act = grasp(
            ui,
            &response,
            &v,
            &outline_m,
            picture,
            held,
            |at| match knob.filter(|_| on_knob(at)) {
                Some((i, _)) => Some((i, true)),
                None => near(at).map(|i| (i, false)),
            },
        );
        if act.is_none() && response.clicked() && !pointer.is_some_and(on_knob) {
            act = Some(Act::Select(hovered));
        }
        if held.is_some() {
            ui.ctx().set_cursor_icon(CursorIcon::Grabbing);
        } else if hovered.is_some() || pointer.is_some_and(on_knob) {
            ui.ctx().set_cursor_icon(CursorIcon::Grab);
        }
    }

    let corner = r.left_top() + vec2(9., 8.);
    label(&p, corner, Align2::LEFT_TOP, "앞", bold(12.), SOFT);
    p.arrow(
        corner + vec2(19., 14.),
        vec2(0., -12.),
        Stroke::new(1.5_f32, SOFT),
    );
    outline(&p, r, if adding.is_some() { MINT } else { BORDER });
    response.widget_info(|| {
        let text = format!("차량 위 센서 배치, 센서 {}개", sensors.len());
        WidgetInfo::labeled(WidgetType::Other, ui.is_enabled(), text)
    });
    if let Some(i) = hovered.filter(|_| held.is_none()) {
        let s = &sensors[i];
        response.on_hover_text_at_pointer(format!(
            "{}번 {}\n방향: {}\n시야각: {:.0}도, 거리: {:.0} m",
            i + 1,
            place(s, &outline_m),
            heading_name(s.yaw_deg),
            s.horizontal_fov_deg,
            s.range_m
        ));
    }
    act
}

/// Follows a drag that started on a marker or on the knob for turning.
fn grasp(
    ui: &Ui,
    response: &Response,
    v: &View,
    car: &Outline,
    picture: &Picture,
    held: &mut Option<Held>,
    target: impl Fn(Pos2) -> Option<(usize, bool)>,
) -> Option<Act> {
    let sensors = picture.sensors;
    if response.drag_started_by(PointerButton::Primary) {
        let origin = ui.input(|i| i.pointer.press_origin())?;
        let (i, turning) = target(origin)?;
        let [x, y, _] = sensors[i].position_m;
        *held = Some(Held {
            id: sensors[i].id.clone(),
            from: [x, y],
            origin,
            turning,
        });
        return Some(Act::Select(Some(i)));
    }
    let done = response.drag_stopped();
    if !done && !response.dragged() {
        return None;
    }
    let act = held.as_ref().and_then(|h| {
        let at = response.interact_pointer_pos()?;
        let i = sensors.iter().position(|s| s.id == h.id)?;
        let free = ui.input(|i| i.modifiers.shift);
        if !h.turning {
            let [dx, dy] = v.metres(at - h.origin);
            let to = settle([h.from[0] + dx, h.from[1] + dy], car, free);
            return Some(Act::Move(i, to));
        }
        let [x, y, _] = sensors[i].position_m;
        let way = at - v.at(x, y);
        if way.length() < 4. {
            return None;
        }
        let deg = f64::from(-way.x).atan2(f64::from(-way.y)).to_degrees();
        let grid = if free { 1. } else { GRID_DEG };
        let deg = (deg / grid).round() * grid;
        let limit = if picture.acc == Some(h.id.as_str()) {
            45.
        } else {
            180.
        };
        Some(Act::Turn(i, deg.clamp(-limit, limit)))
    });
    if done {
        *held = None;
    }
    act
}

/// Card with a small road seen from above, driving to the right.
pub(super) fn situation(ui: &mut Ui, r: Rect, scene: Scene, selected: bool, enabled: bool) -> bool {
    let (name, hint) = match scene {
        Scene::Example(Example::Following) => {
            ("앞차 따라가기", "앞차가 내 시험 속도로 일정하게 달립니다.")
        }
        Scene::Example(Example::HardBraking) => {
            ("앞차 급제동", "앞차가 3초 뒤 강하게 제동해 멈춥니다.")
        }
        Scene::Example(Example::CutIn) => ("끼어들기", "느린 차가 왼쪽에서 내 앞으로 들어옵니다."),
        _ => ("교통 없음", "주변 차량 없이 달립니다."),
    };
    let enabled = enabled && ui.is_enabled();
    let response = if enabled {
        click(ui, ("situation", name), r)
    } else {
        ui.interact(r, ui.id().with(("situation", name)), Sense::hover())
    };
    response
        .widget_info(|| WidgetInfo::selected(WidgetType::SelectableLabel, enabled, selected, name));
    let hot = enabled && (response.hovered() || response.has_focus());
    let p = ui.painter_at(r);
    p.rect_filled(r, 6., if selected { ACTIVE } else { RAISED });
    outline(&p, r, if selected || hot { MINT } else { BORDER });
    let road = Rect::from_min_max(r.min + vec2(6., 6.), pos2(r.right() - 6., r.top() + 38.));
    p.rect_filled(road, 3., BG);
    let mid = road.center().y;
    for i in 0..6 {
        let x = road.left() + (i as f32 + 0.25) * road.width() / 6.;
        line(
            &p,
            pos2(x, mid),
            pos2(x + 0.5 * road.width() / 6., mid),
            BORDER,
        );
    }
    let (upper, lower) = (mid - 8., mid + 8.);
    let x = |part: f32| road.left() + part * road.width();
    let car = |x: f32, y: f32, c: Color32| {
        let body = Rect::from_center_size(pos2(x, y), vec2(18., 8.));
        p.rect_filled(body, 2.5, c);
        let glass = Rect::from_center_size(pos2(x + 2.5, y), vec2(3., 6.));
        p.rect_filled(glass, 1., BG);
    };
    let fade = |c: Color32| if enabled { c } else { DIM.gamma_multiply(0.5) };
    car(x(0.16), lower, fade(MINT));
    let arrow = Stroke::new(1.4_f32, fade(SOFT));
    match scene {
        Scene::Example(Example::Following) => {
            car(x(0.68), lower, fade(BLUE));
            p.arrow(pos2(x(0.8), lower), vec2(11., 0.), arrow);
        }
        Scene::Example(Example::HardBraking) => {
            car(x(0.72), lower, fade(BLUE));
            for dy in [-2.5, 2.5] {
                p.circle_filled(pos2(x(0.72) - 10., lower + dy), 1.8, fade(BAD));
            }
            for i in 1..4 {
                let at = x(0.72) - 13. - 4. * i as f32;
                line(&p, pos2(at, lower - 3.), pos2(at, lower + 3.), fade(BAD));
            }
        }
        Scene::Example(Example::CutIn) => {
            car(x(0.46), upper, fade(BLUE));
            p.arrow(
                pos2(x(0.46) + 12., upper),
                vec2(0.24 * road.width(), lower - upper),
                arrow,
            );
        }
        _ => {
            p.arrow(pos2(x(0.3), lower), vec2(16., 0.), arrow);
        }
    }
    label(
        &p,
        pos2(r.center().x, r.bottom() - 12.),
        Align2::CENTER_CENTER,
        name,
        bold(12.5),
        if !enabled {
            DIM
        } else if selected {
            MINT
        } else {
            WHITE
        },
    );
    response.on_hover_text(hint).clicked()
}
