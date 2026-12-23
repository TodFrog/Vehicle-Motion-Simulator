//! Private garage: vehicles the user names and keeps on this PC only.
//!
//! The application ships no vehicle names or photos. Everything here comes from the user, stays in
//! one local folder and is sent nowhere.
mod image;
mod store;

use crate::{theme::*, vehicle_art};
use eframe::egui::*;
use std::path::{Path, PathBuf};
use store::{MOST, NAME_LIMIT, NOTE_LIMIT, Saved, Source, Vehicle};
use vms_vehicle::{Params, VehicleKind};

fn kind_name(kind: VehicleKind) -> &'static str {
    match kind {
        VehicleKind::Sedan => "세단",
        VehicleKind::Suv => "SUV",
        VehicleKind::Hatchback => "해치백",
        VehicleKind::Sport => "스포츠 쿠페",
        VehicleKind::Minivan => "미니밴",
        VehicleKind::Pickup => "픽업",
    }
}

/// The generic 3D body drawn for these values.
fn body_text(params: &Params) -> String {
    let kind = kind_name(params.vehicle_kind());
    if params.design.is_some() {
        format!("기본 3D 차종: {kind}")
    } else {
        format!("기본 3D 차종: {kind} (차종 정보 없음)")
    }
}

fn size_text(params: &Params) -> String {
    format!(
        "질량 {:.0} kg, 축거 {:.2} m, 윤거 {:.2} m",
        params.sprung_mass_kg + 4. * params.unsprung_mass_kg,
        params.a_m + params.b_m,
        params.track_m
    )
}

/// Same drawn body. Tuning such as springs or friction does not change what a photo shows.
fn same_body(a: &Params, b: &Params) -> bool {
    let close = |a: f64, b: f64| (a - b).abs() < 1e-6;
    a.vehicle_kind() == b.vehicle_kind()
        && close(a.a_m + a.b_m, b.a_m + b.b_m)
        && close(a.track_m, b.track_m)
        && close(a.wheel_radius_m, b.wheel_radius_m)
}

fn upload(ctx: &Context, png: &[u8]) -> Option<TextureHandle> {
    let p = image::stored(png).ok()?;
    let size = [p.width as usize, p.height as usize];
    let picture = ColorImage::from_rgba_unmultiplied(size, &p.rgba);
    Some(ctx.load_texture("garage photo", picture, TextureOptions::LINEAR))
}

struct Item {
    saved: Saved,
    texture: Option<TextureHandle>,
}

impl Item {
    fn texture(&mut self, ctx: &Context) -> Option<TextureId> {
        if self.texture.is_none() {
            self.texture = upload(ctx, self.saved.vehicle.photo.as_deref()?);
        }
        self.texture.as_ref().map(TextureHandle::id)
    }
}

struct Form {
    /// Vehicle that is changed, or nothing for a new one.
    id: Option<String>,
    vehicle: Vehicle,
    texture: Option<TextureHandle>,
    /// Take over the current values instead of the stored ones.
    renew: bool,
}

enum Page {
    List,
    Form(Box<Form>),
}

/// What the user chose in one frame. Carried out after the window is drawn.
enum Act {
    Close,
    Back,
    New,
    Edit(usize),
    Use(usize),
    AskRemove(Option<usize>),
    Remove(usize),
    PickPhoto,
    ClearPhoto,
    Save,
    NameOnly,
}

pub struct Garage {
    root: Option<PathBuf>,
    /// Nothing until the folder was read.
    items: Option<Vec<Item>>,
    unreadable: usize,
    open: bool,
    page: Page,
    current: Params,
    label: Option<String>,
    removing: Option<usize>,
    error: Option<String>,
}

impl Garage {
    /// `root` is the garage folder itself. Without one nothing is read or saved.
    pub fn new(root: Option<PathBuf>) -> Self {
        Self {
            root,
            items: None,
            unreadable: 0,
            open: false,
            page: Page::List,
            current: Params::default(),
            label: None,
            removing: None,
            error: None,
        }
    }

    /// Opens the window for the vehicle in use. `label` is its present name, if it has one.
    pub fn open(&mut self, p: &Params, label: Option<&str>) {
        self.open = true;
        self.page = Page::List;
        self.current = *p;
        self.label = label.map(str::to_owned);
        self.error = None;
        self.reload();
    }

    pub fn is_open(&self) -> bool {
        self.open
    }

    /// Photo of the saved vehicle with this name and body, always twice as wide as high. Files are
    /// read once and not in every frame.
    pub fn photo(&mut self, ctx: &Context, p: &Params, label: &str) -> Option<TextureId> {
        if self.items.is_none() {
            self.reload();
        }
        self.items
            .as_mut()?
            .iter_mut()
            .find(|i| {
                let v = &i.saved.vehicle;
                store::same_name(&v.name, label) && same_body(&v.params, p)
            })?
            .texture(ctx)
    }

    fn reload(&mut self) {
        self.removing = None;
        let listing = match self.root.as_deref().map(store::list) {
            Some(Ok(listing)) => listing,
            Some(Err(e)) => {
                self.error = Some(e);
                store::Listing::default()
            }
            None => store::Listing::default(),
        };
        self.unreadable = listing.unreadable;
        let items = listing.saved.into_iter().map(|saved| Item {
            saved,
            texture: None,
        });
        self.items = Some(items.collect());
    }

    fn item(&self, k: usize) -> Option<&Item> {
        self.items.as_ref()?.get(k)
    }

    /// Draws the window while it is open. Returns the chosen vehicle and its name once, in the
    /// frame of the choice, with the friction coefficient `open` was given.
    pub fn show(&mut self, ctx: &Context) -> Option<(Params, String)> {
        if !self.open {
            return None;
        }
        let mut act = None;
        let frame = Frame::new()
            .fill(PANEL)
            .corner_radius(12)
            .stroke(Stroke::new(1_f32, BORDER))
            .inner_margin(22);
        let response = Modal::new(Id::new("private garage"))
            .frame(frame)
            .backdrop_color(Color32::from_black_alpha(162))
            .show(ctx, |ui| {
                ui.set_width(850_f32.min(ctx.screen_rect().width() - 80.));
                self.header(ui, &mut act);
                match &self.page {
                    Page::List => self.list(ui, &mut act),
                    Page::Form(_) => self.form(ui, &mut act),
                }
                if let Some(error) = &self.error {
                    ui.add_space(4.);
                    ui.colored_label(BAD, error);
                }
            });
        // A stray click beside the window must not discard what was typed.
        let beside = response.backdrop_response.clicked();
        if response.should_close() && act.is_none() {
            act = match self.page {
                Page::List => Some(Act::Close),
                Page::Form(_) if beside => None,
                Page::Form(_) => Some(Act::Back),
            };
        }
        self.perform(ctx, act?)
    }

    fn perform(&mut self, ctx: &Context, act: Act) -> Option<(Params, String)> {
        if !matches!(act, Act::AskRemove(_)) {
            self.removing = None;
        }
        self.error = None;
        match act {
            Act::Close => self.open = false,
            Act::Back => self.page = Page::List,
            Act::New => self.page = Page::Form(Box::new(self.blank())),
            Act::Edit(k) => {
                let vehicle = self.item(k)?.saved.vehicle.clone();
                self.page = Page::Form(Box::new(Form {
                    id: Some(self.item(k)?.saved.id.clone()),
                    texture: vehicle.photo.as_deref().and_then(|p| upload(ctx, p)),
                    vehicle,
                    renew: false,
                }));
            }
            Act::Use(k) => {
                let v = &self.item(k)?.saved.vehicle;
                let (params, name) = (v.params, v.name.clone());
                return self.choose(params, name);
            }
            Act::AskRemove(k) => self.removing = k,
            Act::Remove(k) => {
                let done = match (&self.root, self.item(k)) {
                    (Some(root), Some(item)) => store::remove(root, &item.saved),
                    _ => return None,
                };
                self.finish(done);
            }
            Act::PickPhoto => {
                if let Some(path) = pick_photo() {
                    self.take_photo(ctx, &path);
                }
            }
            Act::ClearPhoto => {
                if let Page::Form(form) = &mut self.page {
                    form.vehicle.photo = None;
                    form.texture = None;
                }
            }
            Act::Save => return self.save(),
            Act::NameOnly => {
                let Page::Form(form) = &self.page else {
                    return None;
                };
                match store::name(&form.vehicle.name) {
                    Ok(name) => return self.choose(self.current, name),
                    Err(e) => self.error = Some(e),
                }
            }
        }
        None
    }

    fn blank(&self) -> Form {
        Form {
            id: None,
            vehicle: Vehicle {
                name: self.label.clone().unwrap_or_default(),
                source: Source::Unstated,
                note: String::new(),
                params: self.current,
                photo: None,
            },
            texture: None,
            renew: false,
        }
    }

    /// Reads the folder again after a change and keeps the message of a failed one.
    fn finish(&mut self, done: Result<(), String>) {
        self.reload();
        if let Err(e) = done {
            self.error = Some(e);
        }
    }

    /// Friction belongs to the test, so the present coefficient stays.
    fn choose(&mut self, params: Params, name: String) -> Option<(Params, String)> {
        let params = Params {
            mu: self.current.mu,
            ..params
        };
        if let Err(e) = store::check_params(&params) {
            self.error = Some(e);
            return None;
        }
        self.open = false;
        self.page = Page::List;
        Some((params, name))
    }

    fn take_photo(&mut self, ctx: &Context, path: &Path) {
        let Page::Form(form) = &mut self.page else {
            return;
        };
        let read = vms_runner::read_file(path, image::FILE_LIMIT).map_err(|_| {
            format!(
                "사진을 열지 못했습니다. {} MB 이하의 PNG 파일인지 확인하세요.",
                image::FILE_LIMIT / 1024 / 1024
            )
        });
        match read.and_then(|bytes| image::import(&bytes)) {
            Ok(photo) => {
                form.texture = upload(ctx, &photo);
                form.vehicle.photo = Some(photo);
            }
            Err(e) => self.error = Some(e),
        }
    }

    /// Saves the form. A new vehicle is also used at once, since its values are the current ones.
    fn save(&mut self) -> Option<(Params, String)> {
        let (Page::Form(form), Some(root)) = (&self.page, &self.root) else {
            return None;
        };
        let mut vehicle = form.vehicle.clone();
        let Some(id) = &form.id else {
            return match store::name(&vehicle.name)
                .and_then(|name| store::add(root, vehicle).map(|_| name))
            {
                Ok(name) => {
                    self.reload();
                    self.choose(self.current, name)
                }
                Err(e) => {
                    self.error = Some(e);
                    None
                }
            };
        };
        if form.renew {
            vehicle.params = self.current;
        }
        let old = self.items.iter().flatten().find(|i| i.saved.id == *id)?;
        let result = store::replace(root, &old.saved, vehicle);
        match result {
            Ok(()) => {
                self.page = Page::List;
                self.finish(Ok(()));
            }
            // The form stays, so nothing typed is lost.
            Err(e) => self.error = Some(e),
        }
        None
    }

    fn header(&self, ui: &mut Ui, act: &mut Option<Act>) {
        let title = match &self.page {
            Page::List => "개인 보관함",
            Page::Form(f) if f.id.is_some() => "저장한 차 수정",
            Page::Form(_) => "현재 차량 저장",
        };
        let r = ui.allocate_space(vec2(ui.available_width(), 31.)).1;
        label(
            ui.painter(),
            r.left_center(),
            Align2::LEFT_CENTER,
            title,
            bold(21.),
            WHITE,
        );
        let close = Rect::from_center_size(r.right_center() - vec2(15., 0.), vec2(30., 30.));
        if icon_button(ui, "close-garage", close, Icon::Close, "닫기", false).clicked() {
            *act = Some(Act::Close);
        }
    }

    fn list(&mut self, ui: &mut Ui, act: &mut Option<Act>) {
        ui.colored_label(
            SOFT,
            "이름, 제원과 사진은 이 PC에만 저장되고 어디로도 보내지 않습니다. 차를 바꿔도 노면 마찰은 지금 시험 조건을 유지합니다.",
        );
        ui.add_space(4.);
        let (saving, current, removing) = (self.root.is_some(), self.current, self.removing);
        let label_now = self.label.clone();
        let items = self.items.get_or_insert_default();
        let count = items.len() + self.unreadable;
        if items.is_empty() {
            let r = ui.allocate_space(vec2(ui.available_width(), 150.)).1;
            outline(ui.painter(), r, BORDER);
            label(
                ui.painter(),
                r.center(),
                Align2::CENTER_CENTER,
                if saving {
                    "저장한 차가 없습니다. 아래에서 현재 차량에 이름을 붙여 저장하세요."
                } else {
                    "이번 실행에서는 저장할 수 없습니다. 이름만 붙여 쓸 수 있습니다."
                },
                font(14.),
                SOFT,
            );
        }
        let most = (ui.ctx().screen_rect().height() - 290.).max(200.);
        ScrollArea::vertical().max_height(most).show(ui, |ui| {
            let w = ((ui.available_width() - 24.) / 3.).floor();
            for (row, cars) in items.chunks_mut(3).enumerate() {
                let r = ui.allocate_space(vec2(ui.available_width(), 252.)).1;
                for (i, item) in cars.iter_mut().enumerate() {
                    let k = 3 * row + i;
                    let v = &item.saved.vehicle;
                    let used = label_now
                        .as_deref()
                        .is_some_and(|n| store::same_name(n, &v.name))
                        && Params {
                            mu: current.mu,
                            ..v.params
                        } == current;
                    let r = rect(r.left() + i as f32 * (w + 12.), r.top(), w, 252.);
                    card(ui, r, k, item, used, removing == Some(k), act);
                }
            }
        });
        if self.unreadable > 0 {
            ui.colored_label(
                BAD,
                format!(
                    "사용할 수 없는 차량 파일 {}개는 바꾸지 않고 그대로 두었습니다.",
                    self.unreadable
                ),
            );
        }
        ui.add_space(6.);
        let r = ui.allocate_space(vec2(ui.available_width(), 34.)).1;
        let full = saving && count >= MOST;
        let title = if saving {
            "현재 차량 저장"
        } else {
            "현재 차량에 이름 붙이기"
        };
        let add = rect(r.right() - 190., r.top(), 190., 34.);
        if button(ui, "garage-new", add, title, true, true).clicked() {
            *act = Some(Act::New);
        }
        let text = if full {
            format!("{count}/{MOST}대, 새로 저장하려면 먼저 한 대를 지워 주세요.")
        } else {
            format!("{count}/{MOST}대")
        };
        let at = r.left_center();
        label(ui.painter(), at, Align2::LEFT_CENTER, text, font(13.), SOFT);
    }

    fn form(&mut self, ui: &mut Ui, act: &mut Option<Act>) {
        let saving = self.root.is_some();
        let Page::Form(form) = &mut self.page else {
            return;
        };
        let editing = form.id.is_some();
        ui.add_space(6.);
        ui.horizontal_top(|ui| {
            let left = 330.;
            ui.vertical(|ui| {
                ui.set_width(left);
                let r = ui.allocate_space(vec2(left, 0.5 * left)).1;
                picture(ui, r, form.texture.as_ref().map(TextureHandle::id), &form.vehicle.params);
                let r = ui.allocate_space(vec2(left, 30.)).1;
                let half = 0.5 * (left - 8.);
                let pick = rect(r.left(), r.top(), half, 30.);
                if button(ui, "garage-photo", pick, "PNG 사진 선택", false, saving).clicked() {
                    *act = Some(Act::PickPhoto);
                }
                let clear = rect(r.right() - half, r.top(), half, 30.);
                let has = form.vehicle.photo.is_some();
                if button(ui, "garage-no-photo", clear, "사진 빼기", false, has).clicked() {
                    *act = Some(Act::ClearPhoto);
                }
                ui.label(
                    RichText::new("내가 사용할 권한이 있는 사진만 고르세요. 작은 미리보기만 저장하고 촬영 정보는 지웁니다. 3D 화면에는 기본 차종이 나옵니다.")
                        .color(SOFT)
                        .size(12.),
                );
            });
            ui.add_space(14.);
            ui.vertical(|ui| {
                let wide = ui.available_width();
                let title = ui.strong("차 이름");
                ui.add(
                    TextEdit::singleline(&mut form.vehicle.name)
                        .char_limit(NAME_LIMIT)
                        .hint_text(RichText::new("예: 내 시험차").color(DIM))
                        .desired_width(wide - 20.),
                )
                .labelled_by(title.id);
                ui.add_space(4.);
                ui.strong("제원 자료 구분");
                ComboBox::from_id_salt("garage-source")
                    .width(180.)
                    .selected_text(form.vehicle.source.title())
                    .show_ui(ui, |ui| {
                        for s in Source::ALL {
                            ui.selectable_value(&mut form.vehicle.source, s, s.title());
                        }
                    });
                ui.add_space(4.);
                let title = ui.strong("근거 메모 (선택)");
                ui.add(
                    TextEdit::multiline(&mut form.vehicle.note)
                        .char_limit(NOTE_LIMIT)
                        .hint_text(RichText::new("예: 제원표를 보고 질량과 축거만 입력").color(DIM))
                        .desired_rows(3)
                        .desired_width(wide - 20.),
                )
                .labelled_by(title.id);
                ui.add_space(4.);
                if editing {
                    ui.checkbox(&mut form.renew, "저장된 제원을 지금 차량 값으로 바꾸기");
                }
                let shown = if form.renew { &self.current } else { &form.vehicle.params };
                ui.colored_label(WHITE, body_text(shown));
                ui.colored_label(SOFT, size_text(shown));
            });
        });
        ui.add_space(8.);
        let r = ui.allocate_space(vec2(ui.available_width(), 34.)).1;
        let mut right = r.right();
        let mut place = |w: f32| {
            right -= w;
            let at = rect(right, r.top(), w, 34.);
            right -= 8.;
            at
        };
        let title = if editing {
            "기존 저장값 바꾸기"
        } else {
            "저장하고 사용"
        };
        if saving && button(ui, "garage-save", place(170.), title, true, true).clicked() {
            *act = Some(Act::Save);
        }
        if !editing
            && button(
                ui,
                "garage-name",
                place(170.),
                "저장 없이 이름만 사용",
                !saving,
                true,
            )
            .clicked()
        {
            *act = Some(Act::NameOnly);
        }
        if button(ui, "garage-back", place(90.), "취소", false, true).clicked() {
            *act = Some(Act::Back);
        }
    }
}

/// Photo in its 2:1 area, or the generic drawing.
fn picture(ui: &Ui, r: Rect, texture: Option<TextureId>, params: &Params) {
    let p = ui.painter_at(r);
    p.rect_filled(r, 5., BG);
    match texture {
        Some(id) => {
            let all = Rect::from_min_max(pos2(0., 0.), pos2(1., 1.));
            p.image(id, r, all, Color32::WHITE);
        }
        None => {
            let kind = params.vehicle_kind();
            vehicle_art::paint(&p, r.shrink(8.), kind, vehicle_art::color(kind), true);
        }
    }
}

/// One line that ends with dots when it does not fit.
fn short(ui: &Ui, at: Pos2, wide: f32, text: &str, font: FontId, color: Color32) {
    let mut job =
        text::LayoutJob::single_section(text.replace('\n', " "), TextFormat::simple(font, color));
    job.wrap = text::TextWrapping::truncate_at_width(wide);
    let galley = ui.fonts(|f| f.layout_job(job));
    ui.painter().galley(at, galley, color);
}

fn card(
    ui: &mut Ui,
    r: Rect,
    k: usize,
    item: &mut Item,
    used: bool,
    removing: bool,
    act: &mut Option<Act>,
) {
    let texture = item.texture(ui.ctx());
    let v = &item.saved.vehicle;
    ui.painter().rect_filled(r, 6., RAISED);
    outline(ui.painter(), r, if used { MINT } else { BORDER });
    let inner = r.shrink(10.);
    let high = 0.5 * inner.width();
    let high = high.min(124.);
    let photo = Rect::from_center_size(
        pos2(inner.center().x, inner.top() + 0.5 * high),
        vec2(2. * high, high),
    );
    picture(ui, photo, texture, &v.params);
    let (x, wide) = (inner.left(), inner.width());
    let y = photo.bottom() + 6.;
    let color = if used { MINT } else { WHITE };
    short(ui, pos2(x, y), wide, &v.name, bold(15.), color);
    let line = format!("{}, {}", v.source.title(), body_text(&v.params));
    short(ui, pos2(x, y + 22.), wide, &line, font(12.), SOFT);
    short(
        ui,
        pos2(x, y + 39.),
        wide,
        &size_text(&v.params),
        font(12.),
        SOFT,
    );
    let about = ui.interact(
        rect(x, inner.top(), wide, y + 56. - inner.top()),
        ui.id().with(("garage-about", k)),
        Sense::hover(),
    );
    let note = if v.note.is_empty() {
        "근거 메모 없음"
    } else {
        &v.note
    };
    about.on_hover_text(format!("{}\n{note}", v.name));
    let bar = rect(x, inner.bottom() - 28., wide, 28.);
    let part = |from: f32, to: f32| {
        Rect::from_x_y_ranges(
            bar.left() + from * wide..=bar.left() + to * wide,
            bar.y_range(),
        )
    };
    if removing {
        if button(
            ui,
            ("garage-sure", k),
            part(0., 0.60),
            "이 차 완전히 삭제",
            false,
            true,
        )
        .clicked()
        {
            *act = Some(Act::Remove(k));
        }
        if button(
            ui,
            ("garage-keep", k),
            part(0.63, 1.),
            "그대로 두기",
            false,
            true,
        )
        .clicked()
        {
            *act = Some(Act::AskRemove(None));
        }
        return;
    }
    let title = if used { "사용 중" } else { "이 차 사용" };
    if button(ui, ("garage-use", k), part(0., 0.44), title, !used, !used).clicked() {
        *act = Some(Act::Use(k));
    }
    if button(
        ui,
        ("garage-edit", k),
        part(0.47, 0.72),
        "수정",
        false,
        true,
    )
    .clicked()
    {
        *act = Some(Act::Edit(k));
    }
    if button(
        ui,
        ("garage-remove", k),
        part(0.75, 1.),
        "삭제",
        false,
        true,
    )
    .clicked()
    {
        *act = Some(Act::AskRemove(Some(k)));
    }
}

#[cfg(windows)]
fn pick_photo() -> Option<PathBuf> {
    rfd::FileDialog::new()
        .add_filter("PNG 사진", &["png"])
        .pick_file()
}
#[cfg(not(windows))]
fn pick_photo() -> Option<PathBuf> {
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    use vms_vehicle::catalog::Design;

    fn params(kind: VehicleKind) -> Params {
        Design::standard(kind).params()
    }

    fn frame(garage: &mut Garage, ctx: &Context, events: Vec<Event>) -> Option<(Params, String)> {
        let mut out = None;
        let input = RawInput {
            screen_rect: Some(rect(0., 0., 1200., 800.)),
            events,
            ..Default::default()
        };
        let _ = ctx.run(input, |ctx| out = out.take().or(garage.show(ctx)));
        out
    }

    fn write(garage: &mut Garage, name: &str) {
        let Page::Form(form) = &mut garage.page else {
            panic!("no form")
        };
        form.vehicle.name = name.into();
    }

    fn context() -> Context {
        let ctx = Context::default();
        install(&ctx);
        ctx
    }

    #[test]
    fn a_vehicle_is_saved_changed_and_used_with_the_present_friction() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().join("garage");
        let ctx = context();
        let mut g = Garage::new(Some(root.clone()));
        let suv = params(VehicleKind::Suv);
        assert!(g.photo(&ctx, &suv, "내 차").is_none());
        assert!(!root.exists());
        g.open(&suv, None);
        assert!(g.is_open() && frame(&mut g, &ctx, vec![]).is_none());
        g.perform(&ctx, Act::New);
        assert!(g.perform(&ctx, Act::Save).is_none() && g.error.is_some());
        write(&mut g, " 내 차 ");
        let png = dir.path().join("synthetic.png");
        let bytes = image::tests::sample(400, 300, png::ColorType::Rgb);
        std::fs::write(&png, bytes).unwrap();
        g.take_photo(&ctx, &png);
        frame(&mut g, &ctx, vec![]);
        let (p, name) = g.perform(&ctx, Act::Save).unwrap();
        assert_eq!((p, name.as_str()), (suv, "내 차"));
        assert!(!g.is_open());

        // The photo follows name and body, not the tuning, and needs no file any more.
        let id = g.photo(&ctx, &suv, "내 차").unwrap();
        let soft = Params {
            spring_n_per_m: 20_000.,
            mu: 0.3,
            ..suv
        };
        std::fs::rename(&root, dir.path().join("away")).unwrap();
        assert_eq!(g.photo(&ctx, &soft, "내 차"), Some(id));
        assert!(g.photo(&ctx, &suv, "다른 차").is_none());
        assert!(
            g.photo(&ctx, &params(VehicleKind::Sedan), "내 차")
                .is_none()
        );
        std::fs::rename(dir.path().join("away"), &root).unwrap();

        let now = Params {
            mu: 0.3,
            ..Params::default()
        };
        g.open(&now, Some("기본"));
        frame(&mut g, &ctx, vec![]);
        // A saved vehicle keeps its values unless the user asks for the present ones.
        g.perform(&ctx, Act::Edit(0));
        write(&mut g, "새 이름");
        g.perform(&ctx, Act::ClearPhoto);
        assert!(g.perform(&ctx, Act::Save).is_none() && g.error.is_none());
        let (p, name) = g.perform(&ctx, Act::Use(0)).unwrap();
        assert_eq!((p, name.as_str()), (Params { mu: 0.3, ..suv }, "새 이름"));
        g.open(&now, None);
        g.perform(&ctx, Act::Edit(0));
        if let Page::Form(form) = &mut g.page {
            form.renew = true;
        }
        g.perform(&ctx, Act::Save);
        assert_eq!(g.perform(&ctx, Act::Use(0)).unwrap().0, now);
        g.open(&now, None);
        g.perform(&ctx, Act::AskRemove(Some(0)));
        frame(&mut g, &ctx, vec![]);
        g.perform(&ctx, Act::Remove(0));
        assert!(g.items.as_ref().unwrap().is_empty() && g.error.is_none());
    }

    #[test]
    fn a_name_alone_works_without_a_folder() {
        let ctx = context();
        let mut g = Garage::new(None);
        let p = Params::default();
        g.open(&p, Some("기존 이름"));
        g.perform(&ctx, Act::New);
        frame(&mut g, &ctx, vec![]);
        assert!(g.perform(&ctx, Act::Save).is_none());
        write(&mut g, "a:b");
        assert!(g.perform(&ctx, Act::NameOnly).is_none() && g.error.is_some());
        write(&mut g, "이름만");
        assert_eq!(g.perform(&ctx, Act::NameOnly), Some((p, "이름만".into())));
    }

    #[test]
    fn a_bad_photo_keeps_the_form_and_escape_goes_back_one_step() {
        let dir = tempfile::tempdir().unwrap();
        let ctx = context();
        let mut g = Garage::new(Some(dir.path().join("garage")));
        g.open(&Params::default(), None);
        g.perform(&ctx, Act::New);
        write(&mut g, "입력한 이름");
        let bad = dir.path().join("bad.png");
        std::fs::write(&bad, b"text").unwrap();
        g.take_photo(&ctx, &bad);
        assert!(g.error.is_some());
        g.take_photo(&ctx, &dir.path().join("none.png"));
        frame(&mut g, &ctx, vec![]);
        let corner = pos2(5., 5.);
        let click = |pressed| Event::PointerButton {
            pos: corner,
            button: PointerButton::Primary,
            pressed,
            modifiers: Modifiers::NONE,
        };
        frame(&mut g, &ctx, vec![Event::PointerMoved(corner), click(true)]);
        frame(&mut g, &ctx, vec![click(false)]);
        assert!(matches!(&g.page, Page::Form(f) if f.vehicle.name == "입력한 이름"));
        let escape = || {
            vec![Event::Key {
                key: Key::Escape,
                physical_key: None,
                pressed: true,
                repeat: false,
                modifiers: Modifiers::NONE,
            }]
        };
        frame(&mut g, &ctx, escape());
        assert!(g.is_open() && matches!(g.page, Page::List));
        frame(&mut g, &ctx, escape());
        assert!(!g.is_open());
    }
}
