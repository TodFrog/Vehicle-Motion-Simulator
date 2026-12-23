use eframe::egui::{self, *};
pub const BG: Color32 = rgb(16, 22, 30);
pub const PANEL: Color32 = rgb(23, 31, 41);
pub const RAISED: Color32 = rgb(29, 39, 52);
pub const BORDER: Color32 = rgb(46, 60, 75);
pub const ACTIVE: Color32 = rgb(28, 59, 64);
pub const MINT: Color32 = rgb(84, 225, 203);
pub const BLUE: Color32 = rgb(123, 175, 255);
pub const SOFT: Color32 = rgb(179, 196, 213);
pub const DIM: Color32 = rgb(137, 158, 178);
pub const WHITE: Color32 = rgb(235, 241, 248);
pub const BAD: Color32 = rgb(255, 128, 141);
pub const INK: Color32 = rgb(9, 37, 41);
pub const fn rgb(r: u8, g: u8, b: u8) -> Color32 {
    Color32::from_rgb(r, g, b)
}
pub fn font(size: f32) -> FontId {
    FontId::proportional(size)
}
pub fn bold(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name("strong".into()))
}
pub fn mono(size: f32) -> FontId {
    FontId::monospace(size)
}

pub fn install(ctx: &Context) {
    ctx.set_theme(Theme::Dark);
    let mut fonts = FontDefinitions::default();
    let root = std::env::var_os("WINDIR")
        .map(std::path::PathBuf::from)
        .unwrap_or_else(|| "C:\\Windows".into())
        .join("Fonts");
    let mut family = fonts.families[&FontFamily::Proportional].clone();
    for (name, path) in [
        ("ui", "segoeui.ttf"),
        ("kr", "malgun.ttf"),
        ("heavy", "seguisb.ttf"),
        ("kr-bold", "malgunbd.ttf"),
    ] {
        let Ok(bytes) = std::fs::read(root.join(path)) else {
            continue;
        };
        fonts
            .font_data
            .insert(name.into(), FontData::from_owned(bytes).into());
        match name {
            "ui" => fonts
                .families
                .get_mut(&FontFamily::Proportional)
                .unwrap()
                .insert(0, name.into()),
            "kr" => {
                fonts
                    .families
                    .get_mut(&FontFamily::Proportional)
                    .unwrap()
                    .push(name.into());
                fonts
                    .families
                    .get_mut(&FontFamily::Monospace)
                    .unwrap()
                    .push(name.into());
                family.push(name.into());
            }
            "heavy" => family.insert(0, name.into()),
            _ => family.insert(1, name.into()),
        }
    }
    fonts
        .families
        .insert(FontFamily::Name("strong".into()), family);
    ctx.set_fonts(fonts);
    let mut style = (*ctx.style()).clone();
    style.visuals = Visuals::dark();
    let v = &mut style.visuals;
    v.override_text_color = Some(WHITE);
    v.panel_fill = PANEL;
    v.window_fill = RAISED;
    v.window_stroke = Stroke::new(1_f32, BORDER);
    v.extreme_bg_color = BG;
    v.faint_bg_color = RAISED;
    v.selection.bg_fill = ACTIVE;
    v.selection.stroke = Stroke::new(1_f32, MINT);
    v.hyperlink_color = MINT;
    for state in [
        &mut v.widgets.inactive,
        &mut v.widgets.hovered,
        &mut v.widgets.active,
        &mut v.widgets.open,
    ] {
        state.corner_radius = 4.into();
        state.fg_stroke = Stroke::new(1.3_f32, WHITE);
        state.bg_stroke = Stroke::new(1_f32, BORDER);
        state.bg_fill = RAISED;
        state.weak_bg_fill = RAISED;
    }
    v.widgets.hovered.bg_stroke = Stroke::new(1_f32, MINT);
    v.widgets.active.bg_stroke = Stroke::new(1_f32, MINT);
    v.widgets.hovered.weak_bg_fill = ACTIVE;
    style.spacing.interact_size = vec2(32., 28.);
    style.spacing.item_spacing = vec2(7., 6.);
    style.spacing.button_padding = vec2(9., 5.);
    style.text_styles.insert(TextStyle::Body, font(14.));
    style.text_styles.insert(TextStyle::Button, font(14.));
    style.text_styles.insert(TextStyle::Monospace, mono(13.));
    style.text_styles.insert(TextStyle::Heading, bold(17.));
    ctx.set_style_of(Theme::Light, style.clone());
    ctx.set_style_of(Theme::Dark, style);
}

pub fn app_icon() -> egui::IconData {
    let width = 64;
    let mut rgba = Vec::new();
    for j in 0..width {
        for i in 0..width {
            let (x, y) = (i as f32 / 64., j as f32 / 64.);
            let ink = if (0.19..0.85).contains(&y)
                && (x - 0.5).abs() < 0.405 - (y - 0.19) * 0.615
                && ((x - 0.5).abs() > 0.19 - (y - 0.19) * 0.615 || x > 0.51 + (y - 0.19) * 0.55)
            {
                MINT
            } else {
                PANEL
            };
            rgba.extend(ink.to_array());
        }
    }
    IconData {
        rgba,
        width,
        height: width,
    }
}

pub fn rect(x: f32, y: f32, w: f32, h: f32) -> Rect {
    Rect::from_min_size(pos2(x, y), vec2(w.max(0.), h.max(0.)))
}
pub fn line(p: &Painter, a: Pos2, b: Pos2, c: Color32) {
    p.line_segment([a, b], Stroke::new(1_f32, c));
}
pub fn label(
    p: &Painter,
    pos: Pos2,
    align: Align2,
    text: impl ToString,
    font: FontId,
    color: Color32,
) {
    p.text(pos, align, text, font, color);
}
pub fn box_fill(p: &Painter, r: Rect, fill: Color32) {
    p.rect_filled(r, 0, fill);
}
pub fn outline(p: &Painter, r: Rect, c: Color32) {
    p.rect_stroke(r, 5., Stroke::new(1_f32, c), StrokeKind::Inside);
}
pub fn click(ui: &mut Ui, id: impl std::hash::Hash, r: Rect) -> Response {
    ui.interact(r, ui.id().with(id), Sense::click())
        .on_hover_cursor(CursorIcon::PointingHand)
}
pub fn button(
    ui: &mut Ui,
    id: impl std::hash::Hash,
    r: Rect,
    title: &str,
    primary: bool,
    enabled: bool,
) -> Response {
    let response = if enabled {
        click(ui, id, r)
    } else {
        ui.interact(r, ui.id().with(id), Sense::hover())
    };
    let hover = response.hovered() && enabled;
    response.widget_info(|| {
        WidgetInfo::labeled(WidgetType::Button, enabled && ui.is_enabled(), title.trim())
    });
    let (fill, fg) = if !enabled {
        (RAISED, DIM)
    } else if primary {
        (if hover { rgb(130, 247, 227) } else { MINT }, INK)
    } else {
        (
            if hover { ACTIVE } else { RAISED },
            if hover { MINT } else { WHITE },
        )
    };
    ui.painter().rect_filled(r, 5., fill);
    if !primary {
        outline(ui.painter(), r, if hover { MINT } else { BORDER });
    }
    label(
        ui.painter(),
        r.center(),
        Align2::CENTER_CENTER,
        title,
        bold(13.),
        fg,
    );
    response
}

#[derive(Clone, Copy)]
pub enum Icon {
    Folder,
    Save,
    Play,
    Pause,
    Back,
    Next,
    Car,
    Sliders,
    Road,
    Chart,
    Grid,
    Cpu,
    Close,
    File,
    History,
    Check,
    Reset,
    Arrow,
    Download,
    Repeat,
    Terminal,
}

pub fn icon(p: &Painter, center: Pos2, size: f32, c: Color32, i: Icon) {
    let xy = |x: f32, y: f32| center + vec2(x - 10., y - 10.) * (size / 20.);
    let stroke = Stroke::new((size / 13.).max(1.25), c);
    let path = |coords: &[(f32, f32)]| {
        p.add(Shape::line(
            coords.iter().map(|&(x, y)| xy(x, y)).collect(),
            stroke,
        ));
    };
    let square = |x: f32, y: f32, w: f32, h: f32| {
        p.rect_stroke(
            Rect::from_two_pos(xy(x, y), xy(x + w, y + h)),
            1.5,
            stroke,
            StrokeKind::Middle,
        );
    };
    let fill = |coords: &[(f32, f32)]| {
        p.add(Shape::convex_polygon(
            coords.iter().map(|&(x, y)| xy(x, y)).collect(),
            c,
            Stroke::NONE,
        ));
    };
    match i {
        Icon::Folder => {
            path(&[
                (1., 16.),
                (1., 4.),
                (7., 4.),
                (9., 6.),
                (17., 6.),
                (17., 9.),
            ]);
            path(&[(1., 16.), (4., 9.), (19., 9.), (16., 16.), (1., 16.)]);
        }
        Icon::Save => {
            path(&[
                (3., 18.),
                (3., 2.),
                (14., 2.),
                (18., 6.),
                (18., 18.),
                (3., 18.),
            ]);
            square(6., 11., 9., 7.);
            square(6., 2., 7., 5.);
        }
        Icon::Play => fill(&[(5., 2.), (18., 10.), (5., 18.)]),
        Icon::Pause => {
            for x in [4., 12.] {
                p.rect_filled(Rect::from_two_pos(xy(x, 3.), xy(x + 4., 17.)), 1., c);
            }
        }
        Icon::Back => {
            path(&[(3., 3.), (3., 17.)]);
            fill(&[(17., 3.), (6., 10.), (17., 17.)]);
        }
        Icon::Next => {
            path(&[(17., 3.), (17., 17.)]);
            fill(&[(3., 3.), (14., 10.), (3., 17.)]);
        }
        Icon::Car => {
            path(&[
                (2., 15.),
                (2., 10.),
                (5., 4.),
                (15., 4.),
                (18., 10.),
                (18., 15.),
                (2., 15.),
            ]);
            path(&[(3., 9.), (17., 9.)]);
            for x in [5., 15.] {
                path(&[(x - 1., 12.), (x + 1., 12.)]);
                path(&[(x, 15.), (x, 17.)]);
            }
        }
        Icon::Sliders => {
            for (x, y) in [(6., 4.), (13., 10.), (8., 16.)] {
                path(&[(2., y), (x - 2., y)]);
                path(&[(x + 2., y), (18., y)]);
                p.circle_stroke(xy(x, y), size / 10., stroke);
            }
        }
        Icon::Road => {
            path(&[(6., 2.), (2., 18.)]);
            path(&[(14., 2.), (18., 18.)]);
            for y in [3., 9., 15.] {
                path(&[(10., y), (10., y + 2.)]);
            }
        }
        Icon::Chart => path(&[
            (0., 11.),
            (4., 11.),
            (7., 4.),
            (11., 17.),
            (14., 8.),
            (16., 11.),
            (20., 11.),
        ]),
        Icon::Grid => {
            for x in [2., 11.] {
                for y in [2., 11.] {
                    square(x, y, 6.5, 6.5);
                }
            }
        }
        Icon::Cpu => {
            square(4., 4., 12., 12.);
            square(7., 7., 6., 6.);
            for s in [7., 13.] {
                for (a, b) in [(1., 4.), (16., 19.)] {
                    path(&[(s, a), (s, b)]);
                    path(&[(a, s), (b, s)]);
                }
            }
        }
        Icon::Close => {
            path(&[(5., 5.), (15., 15.)]);
            path(&[(15., 5.), (5., 15.)]);
        }
        Icon::File => {
            path(&[
                (4., 2.),
                (12., 2.),
                (16., 6.),
                (16., 18.),
                (4., 18.),
                (4., 2.),
            ]);
            path(&[(7., 10.), (13., 10.)]);
            path(&[(7., 14.), (12., 14.)]);
        }
        Icon::History => {
            p.circle_stroke(center, size * 0.41, stroke);
            path(&[(10., 5.), (10., 10.), (14., 12.)]);
        }
        Icon::Check => path(&[(3., 10.), (8., 15.), (17., 5.)]),
        Icon::Reset => {
            path(&[(3., 3.), (3., 8.), (9., 8.)]);
            p.add(Shape::line(
                (0..27)
                    .map(|j| {
                        let a = 3.55 + j as f32 * 0.21;
                        center + vec2(a.cos(), a.sin()) * size * 0.36
                    })
                    .collect(),
                stroke,
            ));
        }
        Icon::Arrow => path(&[(7., 4.), (13., 10.), (7., 16.)]),
        Icon::Download => {
            path(&[(10., 2.), (10., 13.)]);
            path(&[(5., 9.), (10., 14.), (15., 9.)]);
            path(&[(3., 14.), (3., 18.), (17., 18.), (17., 14.)]);
        }
        Icon::Repeat => {
            path(&[(2., 9.), (2., 5.), (16., 5.), (13., 2.)]);
            path(&[(18., 11.), (18., 15.), (4., 15.), (7., 18.)]);
        }
        Icon::Terminal => {
            path(&[(2., 4.), (8., 10.), (2., 16.)]);
            path(&[(10., 16.), (18., 16.)]);
        }
    }
}
pub fn icon_button(
    ui: &mut Ui,
    id: impl std::hash::Hash,
    r: Rect,
    i: Icon,
    hint: &str,
    active: bool,
) -> Response {
    let response = click(ui, id, r).on_hover_text(hint);
    if response.hovered() || active {
        ui.painter()
            .rect_filled(r, 4., if active { ACTIVE } else { BORDER });
    }
    icon(
        ui.painter(),
        r.center(),
        17.,
        if active || response.hovered() {
            MINT
        } else {
            SOFT
        },
        i,
    );
    response
}
