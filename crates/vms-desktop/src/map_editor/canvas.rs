use super::*;

pub(super) mod replay;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn zoom_keeps_pointer_on_the_same_location() {
        let mid = pos2(200., 150.);
        let pos = pos2(123., 54.);
        let mut view = View::default();
        view.focus([10., 25.]);
        let p = view.local(mid, pos);
        view.zoom(mid, pos, 3.);
        assert!(view.screen(mid, p).distance(pos) < 1e-4);
    }

    #[test]
    fn pointer_drag_commits_once_on_release() {
        let ctx = Context::default();
        let mut e = Editor::default();
        let m = Map {
            obstacles: vec![Obstacle::new("a".into(), ObstacleKind::Car, [0., 0.])],
            ..Map::default()
        };
        e.view.focus([0., 0.]);
        let mut frame = |events| {
            let mut mid = Pos2::ZERO;
            let _ = ctx.run(
                RawInput {
                    events,
                    screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(680., 540.))),
                    ..Default::default()
                },
                |ctx| {
                    CentralPanel::default().show(ctx, |ui| {
                        let size = ui.available_size();
                        mid = ui.available_rect_before_wrap().center();
                        e.canvas(ui, &m, None, size);
                    });
                },
            );
            (mid, e.edit.take())
        };
        let (p, _) = frame(Vec::new());
        let button = |pos, pressed| Event::PointerButton {
            pos,
            button: PointerButton::Primary,
            pressed,
            modifiers: Modifiers::NONE,
        };
        let q = p + vec2(30., -50.);
        assert!(
            frame(vec![Event::PointerMoved(p), button(p, true)])
                .1
                .is_none()
        );
        assert!(frame(vec![Event::PointerMoved(q)]).1.is_none());
        assert!(matches!(
            frame(vec![button(q, false)]).1,
            Some(Edit::Move(Item::Object(0), [5., -3.]))
        ));
        assert!(frame(Vec::new()).1.is_none());
    }
}

#[derive(Default)]
pub(super) struct View {
    center: [f64; 2],
    scale: f32,
    drag: Option<(Item, Vec2)>,
    pub entry: [f64; 2],
}

impl View {
    pub(super) fn cancel_drag(&mut self) {
        self.drag = None
    }
    pub fn focus(&mut self, p: [f64; 2]) {
        self.center = p;
        self.scale = 10.;
    }
    fn fit(&mut self, m: &Map, size: Vec2) {
        let mut lo = [-10., -10.];
        let mut hi = [40., 10.];
        let mut include = |p: [f64; 2], margin: f64| {
            for i in 0..2 {
                lo[i] = f64::min(lo[i], p[i] - margin);
                hi[i] = f64::max(hi[i], p[i] + margin);
            }
        };
        for r in &m.roads {
            for &p in &r.centerline {
                include(p, r.width_m * 0.5);
            }
        }
        for o in &m.obstacles {
            include(o.position_m, o.size_m[0].hypot(o.size_m[1]) * 0.5)
        }
        self.center = [(hi[0] + lo[0]) * 0.5, (hi[1] + lo[1]) * 0.5];
        self.scale = (0.82
            * (size.x / (hi[1] - lo[1]) as f32).min(size.y / (hi[0] - lo[0]) as f32))
        .clamp(0.002, 200.);
    }
    fn screen(&self, mid: Pos2, p: [f64; 2]) -> Pos2 {
        mid + vec2(
            (self.center[1] - p[1]) as f32,
            (self.center[0] - p[0]) as f32,
        ) * self.scale
    }
    fn local(&self, mid: Pos2, p: Pos2) -> [f64; 2] {
        let d = (mid - p) / self.scale;
        [
            self.center[0] + f64::from(d.y),
            self.center[1] + f64::from(d.x),
        ]
    }
    fn zoom(&mut self, mid: Pos2, p: Pos2, factor: f32) {
        let before = self.local(mid, p);
        self.scale = (self.scale * factor).clamp(0.002, 200.);
        let after = self.local(mid, p);
        for i in 0..2 {
            self.center[i] += before[i] - after[i];
        }
    }
    /// Shared geometry for editing and replay. Drag previews belong to the editor.
    fn paint_map(
        &self,
        painter: &Painter,
        rect: Rect,
        m: &Map,
        route: Option<&Route>,
        selection: Item,
        drag: Option<(Item, [f64; 2])>,
    ) {
        let view = self;
        let mid = rect.center();
        view.grid(painter, rect);
        let screen = |p| view.screen(mid, p);
        let preview = |item, p| {
            if let Some((it, v)) = drag
                && it == item
            {
                screen(v)
            } else {
                screen(p)
            }
        };
        for (i, r) in m.roads.iter().enumerate() {
            let selected = matches!(selection,Item::Point(k,_) if k==i);
            let follows = route.is_some_and(|v| v.road_id == r.id);
            let width = (r.width_m as f32 * view.scale).max(1.5);
            let color = if follows {
                MINT
            } else if selected {
                BLUE
            } else {
                DIM
            };
            let clip = rect.expand(width * 0.5 + 4.);
            let mut last_arrow = None::<Pos2>;
            for (j, w) in r.centerline.windows(2).enumerate() {
                let a = preview(Item::Point(i, j), w[0]);
                let b = preview(Item::Point(i, j + 1), w[1]);
                if !clip.intersects(Rect::from_two_pos(a, b)) {
                    continue;
                }
                let length = a.distance(b);
                if !selected && !follows && width <= 2. {
                    painter.line_segment([a, b], (1.5, DIM));
                    continue;
                }
                let dir = (b - a).normalized();
                let normal = dir.rot90();
                let fill = if selected || follows {
                    rgb(44, 69, 88)
                } else {
                    rgb(53, 64, 78)
                };
                painter.line_segment([a, b], (width, fill));
                if width > 4. {
                    painter.circle_filled(a, width * 0.5, fill);
                }
                for sign in [-1., 1.] {
                    let d = normal * (width * 0.5 * sign);
                    painter.line_segment(
                        [a + d, b + d],
                        (if selected || follows { 1.8 } else { 0.8 }, color),
                    );
                }
                if width / f32::from(r.lanes) > 6. && length > 2. {
                    for lane in 1..r.lanes {
                        let d = normal * (width * (f32::from(lane) / f32::from(r.lanes) - 0.5));
                        painter.line_segment([a + d, b + d], (0.8, DIM));
                    }
                }
                let center = a.lerp(b, 0.5);
                if (r.one_way || selected || follows)
                    && length > 20.
                    && last_arrow.is_none_or(|v| v.distance(center) > 58.)
                {
                    let sign = if follows && route.is_some_and(|v| v.reverse) {
                        -1.
                    } else {
                        1.
                    };
                    painter.arrow(center - dir * 8. * sign, dir * 16. * sign, (1.8, color));
                    last_arrow = Some(center);
                }
            }
        }
        if let Item::Point(i, j) = selection {
            for (k, &p) in m.roads[i].centerline.iter().enumerate() {
                let a = preview(Item::Point(i, k), p);
                if rect.contains(a) {
                    painter.circle(
                        a,
                        if k == j { 6. } else { 3. },
                        if k == j { MINT } else { BLUE },
                        (1., BG),
                    );
                }
            }
        }
        for (i, o) in m.obstacles.iter().enumerate() {
            let item = Item::Object(i);
            let pos = preview(item, o.position_m);
            let (s, c) = (o.yaw_deg as f32).to_radians().sin_cos();
            let d = vec2(-s, -c);
            let a = d * (o.size_m[0] as f32 * view.scale * 0.5).max(3.);
            let b = d.rot90() * (o.size_m[1] as f32 * view.scale * 0.5).max(3.);
            let edge = if selection == item {
                Stroke::new(2_f32, MINT)
            } else {
                Stroke::new(1_f32, BG)
            };
            let fill = BAD;
            let round = match o.kind {
                ObstacleKind::Cone | ObstacleKind::Pedestrian => true,
                ObstacleKind::Box | ObstacleKind::Barrier | ObstacleKind::Car => false,
            };
            if round {
                painter.circle(pos, a.length().max(b.length()), fill, edge);
            } else {
                painter.add(Shape::convex_polygon(
                    vec![pos + a + b, pos - a + b, pos - a - b, pos + a - b],
                    fill,
                    edge,
                ));
            }
            if selection == item {
                painter.circle_stroke(pos, a.length().max(b.length()) + 5., (1.5, MINT));
                painter.arrow(pos, d * 18., (2., WHITE));
            }
        }
        let zero = screen([0., 0.]);
        painter.circle_stroke(zero, 8., (1.5, MINT));
        painter.arrow(zero, vec2(0., -23.), (2., MINT));
        painter.text(
            zero + vec2(10., 0.),
            Align2::LEFT_CENTER,
            "출발",
            font(12.),
            MINT,
        );
    }

    fn grid(&self, painter: &Painter, rect: Rect) {
        painter.rect_filled(rect, 0., BG);
        let mid = rect.center();
        let power = 10f32.powf((50. / self.scale).log10().ceil());
        let step = if power * self.scale > 250. {
            power / 5.
        } else if power * self.scale > 125. {
            power / 2.
        } else {
            power
        };
        let pixels = step * self.scale;
        let zero = self.screen(mid, [0., 0.]);
        let mut x = rect.left() + (zero.x - rect.left()).rem_euclid(pixels);
        while x < rect.right() {
            painter.vline(x, rect.y_range(), (1., PANEL));
            x += pixels;
        }
        let mut y = rect.top() + (zero.y - rect.top()).rem_euclid(pixels);
        while y < rect.bottom() {
            painter.hline(rect.x_range(), y, (1., PANEL));
            y += pixels;
        }
        let base = rect.left_bottom() + vec2(12., -34.);
        painter.line_segment([base, base + vec2(pixels, 0.)], (2., SOFT));
        painter.text(
            base - vec2(0., 2.),
            Align2::LEFT_BOTTOM,
            format!("{step} m"),
            font(12.),
            SOFT,
        );
    }
}

fn nearest(a: Pos2, b: Pos2, p: Pos2) -> (f32, f32) {
    let d = b - a;
    let t = ((p - a).dot(d) / d.length_sq().max(1e-12)).clamp(0., 1.);
    (p.distance(a + d * t), t)
}

fn hit(view: &View, mid: Pos2, pos: Pos2, m: &Map, selection: Item) -> (Item, bool) {
    for (i, o) in m.obstacles.iter().enumerate().rev() {
        let d = pos - view.screen(mid, o.position_m);
        let (s, c) = (o.yaw_deg as f32).to_radians().sin_cos();
        if d.length() <= 8.
            || ((s * d.x + c * d.y).abs() <= o.size_m[0] as f32 * view.scale * 0.5
                && (c * d.x - s * d.y).abs() <= o.size_m[1] as f32 * view.scale * 0.5)
        {
            return (Item::Object(i), true);
        }
    }
    let mut best = (Item::None, false);
    let mut score = f32::INFINITY;
    for (i, r) in m.roads.iter().enumerate() {
        let active = matches!(selection,Item::Point(k,_) if k==i);
        for (j, w) in r.centerline.windows(2).enumerate() {
            let a = view.screen(mid, w[0]);
            let b = view.screen(mid, w[1]);
            let (dist, t) = nearest(a, b, pos);
            if dist > (r.width_m as f32 * view.scale * 0.5).max(10.) {
                continue;
            }
            let d = a.distance(pos).min(b.distance(pos));
            let node = d < 9.;
            let cost = if node {
                d - 20. - if active { 10. } else { 0. }
            } else {
                dist
            };
            if cost < score {
                best = (Item::Point(i, j + usize::from(t > 0.5)), node);
                score = cost;
            }
        }
    }
    best
}

impl Editor {
    pub(super) fn push_point(&mut self, p: [f64; 2]) {
        if p.iter().any(|v| v.abs() > 20_000.) {
            self.error = "위치가 지도 범위 ±20 km를 벗어났습니다.".into();
            return;
        }
        if self
            .draft
            .last()
            .is_some_and(|q| (q[0] - p[0]).hypot(q[1] - p[1]) < 0.01)
        {
            self.error = "바로 전 점에서 1 cm 이상 떨어진 위치를 선택하세요.".into();
            return;
        }
        if self.draft.len() >= vms_lab::map::MAX_POINTS {
            self.error = "도로 점 한도를 초과했습니다.".into();
            return;
        }
        self.draft.push(p);
        self.error.clear();
    }

    pub(super) fn canvas(&mut self, ui: &mut Ui, m: &Map, route: Option<&Route>, size: Vec2) {
        let (resp, painter) = ui.allocate_painter(size, Sense::click_and_drag());
        let rect = resp.rect;
        let mid = rect.center();
        if self.view.scale == 0. {
            self.view.fit(m, size)
        }
        if let Some(pos) = resp.hover_pos() {
            let delta = ui.input(|i| i.raw_scroll_delta.y);
            if delta != 0. {
                self.view.zoom(mid, pos, (delta * 0.003).exp());
            }
        }
        if resp.drag_started_by(PointerButton::Primary)
            && self.tool == Tool::Select
            && let Some(p) = ui.input(|i| i.pointer.press_origin())
        {
            let (item, node) = hit(&self.view, mid, p, m, self.selection);
            if node && let Some(v) = item.at(m) {
                self.select(item);
                self.view.drag = Some((item, self.view.screen(mid, v) - p));
            }
        }
        if resp.dragged() && self.view.drag.is_none() {
            let delta = resp.drag_delta() / self.view.scale;
            self.view.center[0] += f64::from(delta.y);
            self.view.center[1] += f64::from(delta.x);
        }
        let drag = self.view.drag.and_then(|(item, offset)| {
            resp.interact_pointer_pos()
                .map(|pos| (item, self.view.local(mid, pos + offset)))
        });
        if resp.drag_stopped() {
            if let Some((item, p)) = drag
                && resp
                    .interact_pointer_pos()
                    .is_some_and(|v| rect.contains(v))
            {
                self.edit = Some(Edit::Move(item, p));
            }
            self.view.cancel_drag();
        }
        if !ui.input(|i| i.pointer.primary_down()) {
            self.view.cancel_drag();
        }
        if resp.clicked()
            && let Some(pos) = resp.interact_pointer_pos()
        {
            let p = self.view.local(mid, pos);
            match self.tool {
                Tool::Draw => self.push_point(p),
                Tool::Place => {
                    self.edit = Some(Edit::Add(self.kind.unwrap_or(ObstacleKind::Cone), p))
                }
                Tool::Select => self.select(hit(&self.view, mid, pos, m, self.selection).0),
            }
        }
        let view = &self.view;
        view.paint_map(&painter, rect, m, route, self.selection, drag);
        let screen = |p| view.screen(mid, p);
        if self.tool == Tool::Draw {
            for w in self.draft.windows(2) {
                painter.line_segment([screen(w[0]), screen(w[1])], (2., MINT));
            }
            for &p in &self.draft {
                painter.circle_filled(screen(p), 4., MINT);
            }
            if let (Some(&p), Some(pos)) = (self.draft.last(), resp.hover_pos()) {
                painter.line_segment([screen(p), pos], (1., MINT));
            }
        }
        if let Some(pos) = resp.hover_pos() {
            let [x, y] = view.local(mid, pos);
            let status = format!("x {x:.2} m   y {y:.2} m");
            let r = Rect::from_min_size(rect.left_top(), vec2(rect.width(), 24.));
            painter.rect_filled(r, 0., BG.gamma_multiply(0.9));
            painter.text(
                r.left_center() + vec2(9., 0.),
                Align2::LEFT_CENTER,
                status,
                font(13.),
                WHITE,
            );
        }
        if m.osm.is_some() {
            painter.text(
                rect.left_bottom() + vec2(9., -6.),
                Align2::LEFT_BOTTOM,
                names::OSM,
                font(11.),
                SOFT,
            );
        }
    }
}
