//! Colours, fonts and the style of the standard egui controls.
use eframe::egui::*;
use std::path::Path;

pub const BG: Color32 = rgb(16, 22, 30);
pub const PANEL: Color32 = rgb(23, 31, 41);
pub const RAISED: Color32 = rgb(29, 39, 52);
pub const BORDER: Color32 = rgb(46, 60, 75);
pub const ACTIVE: Color32 = rgb(28, 59, 64);
/// Edge of the chosen button of a row.
pub const CHOSEN: Color32 = rgb(44, 119, 114);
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

/// `folder` holds the fonts of Windows. Without them egui draws with its own, which know no Korean.
pub fn install(ctx: &Context, folder: &Path) {
    ctx.set_theme(Theme::Dark);
    let mut fonts = FontDefinitions::default();
    let mut family = fonts.families[&FontFamily::Proportional].clone();
    for (name, path) in [
        ("ui", "segoeui.ttf"),
        ("kr", "malgun.ttf"),
        ("heavy", "seguisb.ttf"),
        ("kr-bold", "malgunbd.ttf"),
    ] {
        let Ok(bytes) = std::fs::read(folder.join(path)) else {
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
