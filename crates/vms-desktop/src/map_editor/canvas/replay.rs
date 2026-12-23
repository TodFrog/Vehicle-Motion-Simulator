//! Read-only map synchronized to the physics trace. No frame interpolation.
use super::*;
use crate::work::Run;
use vms_lab::{experiment::Lab, world::Outline};
use vms_runner::full::Sample;
use vms_vehicle::idx;

#[derive(Default)]
pub(crate) struct Replay {
    view: View,
    size: Vec2,
    follow: bool,
}

fn xy(s: &Sample) -> [f64; 2] {
    [s.state[idx::X], s.state[idx::Y]]
}

fn nearest_tick(
    samples: &[Sample],
    [x, y]: [f64; 2],
    current: usize,
    radius: f64,
) -> Option<usize> {
    let mut best = None;
    let mut distance = radius * radius;
    for (k, sample) in samples.iter().enumerate() {
        let [a, b] = xy(sample);
        let d = (x - a).powi(2) + (y - b).powi(2);
        if d < distance
            || (d == distance
                && best.is_none_or(|prev: usize| k.abs_diff(current) < prev.abs_diff(current)))
        {
            distance = d;
            best = Some(k);
        }
    }
    best
}

impl Replay {
    fn fit_drive(&mut self, samples: &[Sample], size: Vec2) {
        let mut lo = [0_f64; 2];
        let mut hi = [0_f64; 2];
        for s in samples {
            let p = xy(s);
            for i in 0..2 {
                lo[i] = lo[i].min(p[i]);
                hi[i] = hi[i].max(p[i]);
            }
        }
        self.view.center = [(lo[0] + hi[0]) * 0.5, (lo[1] + hi[1]) * 0.5];
        self.view.scale = (size.x / ((hi[1] - lo[1]) as f32 + 28.))
            .min(size.y / ((hi[0] - lo[0]) as f32 + 28.))
            * 0.87;
    }

    pub(crate) fn show(
        &mut self,
        ui: &mut Ui,
        area: Rect,
        run: &Run,
        lab: &Lab,
        tick: usize,
    ) -> Option<usize> {
        let map = lab.map.as_ref()?;
        let samples = &run.samples;
        let s = samples.get(tick)?;
        let xy_now = xy(s);
        let body = Rect::from_min_max(area.min + vec2(0., 32.), area.max);
        let mid = body.center();
        let p = ui.painter_at(body);
        let has_drive = samples.len() > 1;
        let resized = self.size != body.size();
        let mut choose = |i: usize, name: &str, selected: bool, enabled: bool| {
            let a = rect(area.left() + i as f32 * 76., area.top(), 70., 26.);
            button(ui, ("plan-view", i), a, name, selected, enabled).clicked()
        };
        if choose(0, "전체 지도", false, true) || (resized && !has_drive && !self.follow) {
            self.view.fit(map, body.size());
            self.follow = false;
        }
        if choose(1, "주행 범위", false, has_drive) || (resized && has_drive && !self.follow) {
            self.fit_drive(samples, body.size());
            self.follow = false;
        }
        if choose(2, "차량 추적", self.follow, true) {
            self.follow = !self.follow;
            if self.follow {
                self.view.scale = (body.height() / 34.).clamp(3., 30.);
            }
        }
        self.size = body.size();
        let hit = ui.interact(body, ui.id().with("map-playback"), Sense::click_and_drag());
        if let Some(pos) = hit.hover_pos() {
            let wheel = ui.input(|i| i.raw_scroll_delta.y);
            if wheel != 0. {
                self.view.zoom(
                    mid,
                    if self.follow { mid } else { pos },
                    (wheel * 0.003).exp(),
                );
            }
        }
        if hit.dragged() {
            self.follow = false;
            let delta = hit.drag_delta() / self.view.scale;
            self.view.center[0] += f64::from(delta.y);
            self.view.center[1] += f64::from(delta.x);
        }
        if self.follow {
            self.view.center = xy_now;
        }
        let view = &self.view;
        let screen = |pos| view.screen(mid, pos);
        view.paint_map(&p, body, map, lab.follow_route.as_ref(), Item::None, None);
        if has_drive {
            // Keep vertices at subpixel resolution, including the exact playhead.
            for (part, color) in [(&samples[tick..], BLUE), (&samples[..=tick], WHITE)] {
                let mut points = Vec::with_capacity(part.len().min(1024));
                for sample in part {
                    let pos = screen(xy(sample));
                    if points
                        .last()
                        .is_none_or(|last: &Pos2| last.distance_sq(pos) > 0.25)
                    {
                        points.push(pos);
                    }
                }
                if points.len() > 1 {
                    p.add(Shape::line(points, Stroke::new(2_f32, color)));
                }
            }
        }
        let cursor = hit.hover_pos().map(|pos| view.local(mid, pos));
        let near = cursor
            .filter(|_| has_drive && !hit.dragged())
            .and_then(|pos| nearest_tick(samples, pos, tick, 10. / f64::from(view.scale)));
        let p_header = ui.painter_at(area);
        let at = cursor.unwrap_or(xy_now);
        let where_at = if cursor.is_some() { "커서" } else { "차량" };
        let text = if let Some([lat, lon]) = map.origin.and_then(|o| o.to_geo(at).ok()) {
            format!("{where_at}   위도 {lat:.7}°   경도 {lon:.7}°")
        } else {
            format!("{where_at}    x  {:.2} m    y  {:.2} m", at[0], at[1])
        };
        label(
            &p_header,
            area.right_top() + vec2(-2., 13.),
            Align2::RIGHT_CENTER,
            text,
            font(12.5),
            SOFT,
        );
        if let Some(i) = near {
            let pos = screen(xy(&samples[i]));
            p.circle_stroke(pos, 6., (1.5, WHITE));
            hit.clone()
                .on_hover_cursor(CursorIcon::PointingHand)
                .on_hover_text(format!("{:.3}초로 이동", samples[i].time_s));
        }
        let outline = Outline::of(&run.case.params);
        if let Some(trace) = &run.experiment {
            for (record, car) in trace.frames[tick].targets.iter().zip(&lab.world.traffic) {
                if let Some(t) = record {
                    let center = screen([t.pose.x_m, t.pose.y_m]);
                    vehicle(
                        &p,
                        center,
                        t.pose.yaw_rad,
                        car.size_m,
                        view.scale,
                        if t.overlap { BAD } else { BLUE },
                    );
                }
            }
        }
        let yaw = s.state[idx::YAW];
        let shift = (outline.front_m + outline.rear_m) * 0.5;
        let box_center = screen([xy_now[0] + shift * yaw.cos(), xy_now[1] + shift * yaw.sin()]);
        vehicle(
            &p,
            box_center,
            yaw,
            [
                outline.front_m - outline.rear_m,
                outline.width_m,
                outline.height_m,
            ],
            view.scale,
            MINT,
        );
        let footer = rect(body.left(), body.bottom() - 22., body.width(), 22.);
        p.rect_filled(footer, 0., BG.gamma_multiply(0.94));
        label(
            &p,
            footer.left_center() + vec2(7., 0.),
            Align2::LEFT_CENTER,
            if has_drive {
                "흰색  지나온 길     파란색  이후 경로     경로를 눌러 이동"
            } else {
                "출발 전     휠로 확대하고 끌어서 이동"
            },
            font(12.),
            SOFT,
        );
        if map.osm.is_some() {
            label(
                &p,
                footer.right_center() - vec2(6., 0.),
                Align2::RIGHT_CENTER,
                "© OpenStreetMap contributors (ODbL)",
                font(11.),
                WHITE,
            );
        }
        if hit.clicked() { near } else { None }
    }
}

fn vehicle(p: &Painter, center: Pos2, yaw: f64, size: [f64; 3], scale: f32, color: Color32) {
    let forward = vec2(-yaw.sin() as f32, -yaw.cos() as f32);
    if (size[0] as f32) * scale < 11. && (size[1] as f32) * scale < 11. {
        let a = forward * 7.;
        let b = forward.rot90() * 4.;
        p.add(Shape::convex_polygon(
            vec![center - a * 0.65 - b, center - a * 0.65 + b, center + a],
            color,
            (1., BG),
        ));
        return;
    }
    let a = forward * (0.5 * size[0] as f32 * scale);
    let b = forward.rot90() * (0.5 * size[1] as f32 * scale);
    let corners = vec![
        center - a - b,
        center - a + b,
        center + a * 0.55 + b,
        center + a,
        center + a * 0.55 - b,
    ];
    p.add(Shape::convex_polygon(corners, color, (1., BG)));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn map_click_seeks_the_unchanged_junction_trace() {
        let source = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../examples/lab/junction.json");
        let (case, setup) = crate::work::read_input(&source).unwrap();
        let run = Run::preview_with(case, setup.clone()).unwrap();
        let samples = &run.samples;
        assert_eq!(samples.len(), 16001);
        let ctx = Context::default();
        install(&ctx);
        let mut playback = Replay::default();
        let area = Rect::from_min_size(pos2(12., 13.), vec2(550., 190.));
        let frame = |playback: &mut Replay, events| {
            let mut seek = None;
            let _ = ctx.run(
                RawInput {
                    events,
                    ..Default::default()
                },
                |ctx| {
                    CentralPanel::default().show(ctx, |ui| {
                        seek = playback.show(ui, area, &run, &setup.lab, 0);
                    });
                },
            );
            seek
        };
        assert!(frame(&mut playback, vec![]).is_none());
        let at = 8_774;
        let pos = playback
            .view
            .screen(area.center() + vec2(0., 16.), xy(&samples[at]));
        let button = |pressed| Event::PointerButton {
            pos,
            button: PointerButton::Primary,
            pressed,
            modifiers: Modifiers::NONE,
        };
        frame(&mut playback, vec![Event::PointerMoved(pos)]);
        frame(&mut playback, vec![button(true)]);
        let selected = frame(&mut playback, vec![button(false)]).unwrap();
        assert_eq!(selected, at);
        assert_eq!(nearest_tick(samples, [1e7, 1e7], at, 20.), None);
        // A stopped car may have many identical positions. Stay at the
        // displayed time instead of jumping back to the earliest sample.
        let repeated = [samples[at]; 4];
        assert_eq!(nearest_tick(&repeated, xy(&samples[at]), 2, 1.), Some(2));
    }
}
