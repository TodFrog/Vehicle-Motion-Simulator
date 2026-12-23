//! Private garage: vehicles the user names and keeps on this PC only.
//!
//! Saved vehicles come from the user, stay in one local folder and are sent nowhere. The only
//! built-in entry is a recommended vehicle made of published figures. It has no photo or logo and
//! takes no place in the garage.
mod image;
mod store;
#[cfg(test)]
pub use store::tests::write_examples;

use crate::{theme::*, vehicle_art};
use eframe::egui::*;
use std::path::{Path, PathBuf};
use store::{MOST, NAME_LIMIT, NOTE_LIMIT, Saved, Source, Vehicle};
use vms_vehicle::{Params, VehicleKind};

const RECOMMENDED: &str = "Hyundai IONIQ 5";
const RECOMMENDED_TRIM: &str = "롱레인지 2WD 19인치, 84 kWh, 후륜, 공차 2,015 kg";
const RECOMMENDED_BASIS: &str = "공개 제원으로 만든 근사 모델, 보관 대수에 포함되지 않음";
const CARD_HIGH: f32 = 252.;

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

/// The 3D body drawn for these values.
fn body_text(params: &Params) -> String {
    if params.design.is_some_and(|d| d.variant.is_some()) {
        return format!("전용 3D 외형: {RECOMMENDED}");
    }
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

enum Photo {
    /// Not read yet, or released.
    Waiting,
    Ready(TextureHandle),
    None,
    Damaged,
}

struct Item {
    saved: Saved,
    photo: Photo,
}

impl Item {
    fn new(saved: Saved) -> Self {
        let photo = if saved.has_photo {
            Photo::Waiting
        } else {
            Photo::None
        };
        Self { saved, photo }
    }

    fn kind(&self) -> VehicleKind {
        self.saved.vehicle.kind()
    }

    fn texture(&self) -> Option<TextureId> {
        match &self.photo {
            Photo::Ready(texture) => Some(texture.id()),
            _ => None,
        }
    }

    /// Reads the photo unless that was done or tried before. False if the file is no longer the
    /// listed one, so that the folder has to be read again.
    fn load(&mut self, ctx: &Context, root: &Path) -> bool {
        if matches!(self.photo, Photo::Waiting) {
            let Ok((vehicle, _)) = store::load(root, &self.saved) else {
                return false;
            };
            self.photo = vehicle
                .photo
                .and_then(|photo| upload(ctx, &photo))
                .map_or(Photo::Damaged, Photo::Ready);
        }
        true
    }

    /// The vehicle in use, apart from the friction of the test.
    fn used(&self, label: Option<&str>, current: &Params) -> bool {
        let v = &self.saved.vehicle;
        in_use(&v.name, &v.params, label, current)
    }
}

fn in_use(name: &str, params: &Params, label: Option<&str>, current: &Params) -> bool {
    label.is_some_and(|label| store::same_name(label, name))
        && Params {
            mu: current.mu,
            ..*params
        } == *current
}

fn count(items: &Option<Vec<Item>>, kind: VehicleKind) -> usize {
    items.iter().flatten().filter(|i| i.kind() == kind).count()
}

fn named<'a>(items: &'a mut Option<Vec<Item>>, p: &Params, label: &str) -> Option<&'a mut Item> {
    items.iter_mut().flatten().find(|i| {
        let v = &i.saved.vehicle;
        store::same_name(&v.name, label) && same_body(&v.params, p)
    })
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
    Reload,
    Back,
    New,
    Kind(VehicleKind),
    Edit(usize),
    Use(usize),
    UseRecommended,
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
    /// Why the folder could not be read the last time. The items are those of an earlier reading.
    unread: Option<String>,
    open: bool,
    page: Page,
    /// Kind whose vehicles are listed.
    kind: VehicleKind,
    current: Params,
    recommended: Params,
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
            unread: None,
            open: false,
            page: Page::List,
            kind: VehicleKind::Sedan,
            current: Params::default(),
            recommended: vms_vehicle::ioniq5(),
            label: None,
            removing: None,
            error: None,
        }
    }

    /// Opens the window for the vehicle in use. `label` is its present name, if it has one.
    pub fn open(&mut self, p: &Params, label: Option<&str>) {
        self.open = true;
        self.page = Page::List;
        self.kind = p.vehicle_kind();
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
        if self.items.is_none() && self.unread.is_none() {
            self.reload();
        }
        let item = named(&mut self.items, p, label)?;
        // Nothing is tried in every frame while the folder cannot be read.
        if self.unread.is_none() && !item.load(ctx, self.root.as_deref()?) {
            self.reload();
            let item = named(&mut self.items, p, label)?;
            item.load(ctx, self.root.as_deref()?);
            return item.texture();
        }
        item.texture()
    }

    fn reload(&mut self) {
        self.removing = None;
        let listing = match self.root.as_deref().map(store::list).transpose() {
            Ok(listing) => listing.unwrap_or_default(),
            Err(e) => {
                self.unread = Some(e);
                return;
            }
        };
        self.unread = None;
        self.unreadable = listing.unreadable;
        // Photos of unchanged files are kept.
        let mut known = self.items.take().unwrap_or_default();
        let items = listing.saved.into_iter().map(|saved| {
            match known.iter().position(|i| i.saved.same_version(&saved)) {
                Some(k) => known.swap_remove(k),
                None => Item::new(saved),
            }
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
            Act::Reload => self.reload(),
            Act::Back => self.page = Page::List,
            Act::New => self.page = Page::Form(Box::new(self.blank())),
            Act::Kind(kind) => {
                self.kind = kind;
                // Only one kind keeps its photos in graphics memory.
                for item in self.items.iter_mut().flatten() {
                    if item.kind() != kind && matches!(item.photo, Photo::Ready(_)) {
                        item.photo = Photo::Waiting;
                    }
                }
            }
            Act::Edit(k) => {
                let saved = &self.item(k)?.saved;
                let id = Some(saved.id.clone());
                let (vehicle, damaged) = match store::load(self.root.as_deref()?, saved) {
                    Ok(read) => read,
                    Err(e) => {
                        self.finish(Err(e));
                        return None;
                    }
                };
                if damaged {
                    self.error = Some(
                        "저장된 사진이 손상되어 열 수 없습니다. 이대로 저장하면 그 사진은 파일에서 빠집니다."
                            .into(),
                    );
                }
                self.page = Page::Form(Box::new(Form {
                    id,
                    texture: vehicle.photo.as_deref().and_then(|p| upload(ctx, p)),
                    vehicle,
                    renew: false,
                }));
            }
            Act::UseRecommended => {
                return self.choose(self.recommended, RECOMMENDED.to_owned());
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
        let kind = vehicle.kind();
        let old = self.items.iter().flatten().find(|i| i.saved.id == *id)?;
        let result = store::replace(root, &old.saved, vehicle);
        match result {
            Ok(()) => {
                self.page = Page::List;
                self.kind = kind;
                self.finish(Ok(()));
            }
            // The form stays, so nothing typed is lost.
            Err(e) => self.error = Some(e),
        }
        None
    }

    fn header(&self, ui: &mut Ui, act: &mut Option<Act>) {
        let title = match &self.page {
            Page::List => "내 차량 보관함",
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

    /// Height left for a scrolled part above `below` points of other content.
    fn room(ui: &Ui, below: f32) -> f32 {
        let above = ui.cursor().top() - ui.min_rect().top();
        // Frame margins and a rim around the window.
        (ui.ctx().screen_rect().height() - 44. - 28. - above - below).max(120.)
    }

    fn tabs(&self, ui: &mut Ui, act: &mut Option<Act>) {
        let r = ui.allocate_space(vec2(ui.available_width(), 42.)).1;
        let n = VehicleKind::ALL.len() as f32;
        let w = (r.width() - 6. * (n - 1.)) / n;
        for (i, kind) in VehicleKind::ALL.into_iter().enumerate() {
            let r = rect(r.left() + i as f32 * (w + 6.), r.top(), w, r.height());
            let (on, count) = (kind == self.kind, count(&self.items, kind));
            let response = click(ui, ("garage-kind", kind.id()), r);
            response.widget_info(|| {
                let text = format!("{} {count}/{MOST}대", kind_name(kind));
                WidgetInfo::selected(WidgetType::SelectableLabel, ui.is_enabled(), on, text)
            });
            let lit = on || response.hovered() || response.has_focus();
            let p = ui.painter();
            p.rect_filled(r, 5., if on { ACTIVE } else { RAISED });
            outline(p, r, if lit { MINT } else { BORDER });
            let (x, middle) = (r.center().x, Align2::CENTER_CENTER);
            let color = if on { MINT } else { WHITE };
            label(
                p,
                pos2(x, r.top() + 14.),
                middle,
                kind_name(kind),
                bold(13.),
                color,
            );
            let color = if count >= MOST { BAD } else { SOFT };
            let text = format!("{count}/{MOST}");
            label(p, pos2(x, r.top() + 30.), middle, text, font(12.), color);
            if response.clicked() && !on {
                *act = Some(Act::Kind(kind));
            }
        }
    }

    fn recommendation(&self, ui: &mut Ui, act: &mut Option<Act>) {
        let r = ui.allocate_space(vec2(ui.available_width(), 74.)).1;
        let used = in_use(
            RECOMMENDED,
            &self.recommended,
            self.label.as_deref(),
            &self.current,
        );
        ui.painter().rect_filled(r, 6., RAISED);
        outline(ui.painter(), r, if used { MINT } else { BORDER });
        let art = rect(r.left() + 7., r.top() + 7., 120., 60.);
        picture(ui, art, None, &self.recommended);
        let wide = 116.;
        let at = rect(r.right() - wide - 12., r.center().y - 16., wide, 32.);
        let title = if used { "사용 중" } else { "이 차 사용" };
        if button(ui, "garage-recommended", at, title, !used, !used).clicked() {
            *act = Some(Act::UseRecommended);
        }
        let x = art.right() + 12.;
        let wide = at.left() - 10. - x;
        let title = format!("추천 SUV: {RECOMMENDED}");
        let color = if used { MINT } else { WHITE };
        short(ui, pos2(x, r.top() + 8.), wide, &title, bold(15.), color);
        let y = r.top() + 31.;
        short(ui, pos2(x, y), wide, RECOMMENDED_TRIM, font(12.), SOFT);
        short(
            ui,
            pos2(x, y + 18.),
            wide,
            RECOMMENDED_BASIS,
            font(12.),
            SOFT,
        );
        ui.interact(
            Rect::from_min_max(r.min, pos2(at.left() - 6., r.bottom())),
            ui.id().with("garage-recommended-about"),
            Sense::hover(),
        )
        .on_hover_text(format!(
            "{RECOMMENDED}\n{RECOMMENDED_TRIM}\n{}\n제조사 공식 모델이 아니며, 공개되지 않은 값은 추정했습니다. 그림과 3D는 제원에 맞춘 자체 외형이며 실제 디자인이 아닙니다.",
            size_text(&self.recommended)
        ));
    }

    fn list(&mut self, ui: &mut Ui, act: &mut Option<Act>) {
        ui.colored_label(
            SOFT,
            "저장한 차는 이 PC에만 있고 어디로도 보내지 않습니다. 차를 바꿔도 노면 마찰은 지금 시험 조건을 유지합니다.",
        );
        self.recommendation(ui, act);
        self.tabs(ui, act);
        let (saving, current, removing) = (self.root.is_some(), self.current, self.removing);
        let (kind, own) = (self.kind, current.vehicle_kind());
        let (shown, places) = (count(&self.items, kind), count(&self.items, own));
        let notes = [
            self.unread.is_some(),
            self.unreadable > 0,
            self.error.is_some(),
        ];
        let below = 62. + 26. * notes.iter().filter(|&&note| note).count() as f32;
        let high = Self::room(ui, below).min(2. * CARD_HIGH + 6.);
        let mut outdated = false;
        if shown == 0 {
            let r = ui.allocate_space(vec2(ui.available_width(), high)).1;
            outline(ui.painter(), r, BORDER);
            let text = if self.unread.is_some() {
                "저장한 차를 확인하지 못했습니다.".to_owned()
            } else if saving {
                format!("{} 보관함이 비어 있습니다.", kind_name(kind))
            } else {
                "이번 실행에서는 저장할 수 없습니다.".to_owned()
            };
            let hint = if saving && places >= MOST {
                format!(
                    "현재 차량이 들어갈 {} 보관함은 가득 찼습니다.",
                    kind_name(own)
                )
            } else if saving {
                format!("현재 차량은 {} 보관함에 저장됩니다.", kind_name(own))
            } else {
                "현재 차량에 이름만 붙여 쓸 수 있습니다.".to_owned()
            };
            let (p, c) = (ui.painter(), r.center());
            let middle = Align2::CENTER_CENTER;
            label(p, c - vec2(0., 12.), middle, text, bold(15.), WHITE);
            label(p, c + vec2(0., 12.), middle, hint, font(13.), SOFT);
        } else {
            // Nothing is tried in every frame while the folder cannot be read.
            let root = self.root.as_deref().filter(|_| self.unread.is_none());
            let label_now = self.label.as_deref();
            let mut cars: Vec<_> = self
                .items
                .iter_mut()
                .flatten()
                .enumerate()
                .filter(|(_, item)| item.kind() == kind)
                .collect();
            // A new place in the list for every kind, so each starts at its top.
            ScrollArea::vertical()
                .id_salt(("garage-list", kind.id()))
                .auto_shrink([false, false])
                .max_height(high)
                .show(ui, |ui| {
                    let wide = ui.available_width();
                    let n = ((wide + 12.) / 237.).floor().clamp(1., 3.);
                    let w = ((wide - 12. * (n - 1.)) / n).floor();
                    let mut read = false;
                    for row in cars.chunks_mut(n as usize) {
                        let r = ui.allocate_space(vec2(wide, CARD_HIGH)).1;
                        let visible = ui.is_rect_visible(r);
                        for (i, (k, item)) in row.iter_mut().enumerate() {
                            // One photo in a frame keeps scrolling smooth.
                            if let Some(root) = root
                                && visible
                                && matches!(item.photo, Photo::Waiting)
                            {
                                if !read {
                                    outdated = !item.load(ui.ctx(), root);
                                    read = true;
                                }
                                ui.ctx().request_repaint();
                            }
                            let r = rect(r.left() + i as f32 * (w + 12.), r.top(), w, CARD_HIGH);
                            let used = item.used(label_now, &current);
                            card(ui, r, *k, item, used, removing == Some(*k), act);
                        }
                    }
                });
        }
        // A choice refers to a place in the list, so the list may not change before it is carried out.
        if outdated && act.is_none() {
            self.reload();
        }
        if let Some(reason) = &self.unread {
            ui.horizontal_wrapped(|ui| {
                if ui.button("다시 읽기").clicked() {
                    *act = Some(Act::Reload);
                }
                ui.colored_label(BAD, reason);
            });
        }
        if self.unreadable > 0 {
            ui.colored_label(
                BAD,
                format!(
                    "사용할 수 없는 차량 파일 {}개는 바꾸지 않고 그대로 두었습니다.",
                    self.unreadable
                ),
            );
        }
        ui.add_space(4.);
        let r = ui.allocate_space(vec2(ui.available_width(), 34.)).1;
        let title = if saving {
            format!("현재 차량 저장 ({})", kind_name(own))
        } else {
            "현재 차량에 이름 붙이기".to_owned()
        };
        let add = rect(r.right() - 220., r.top(), 220., 34.);
        if button(ui, "garage-new", add, &title, true, true).clicked() {
            *act = Some(Act::New);
        }
        let all = self.items.as_ref().map_or(0, Vec::len);
        let text = if saving && places >= MOST {
            format!(
                "{} 보관함이 가득 찼습니다. 한 대를 지워 주세요.",
                kind_name(own)
            )
        } else {
            format!(
                "{} {shown}/{MOST}대, 전체 {all}/{}대",
                kind_name(kind),
                MOST * VehicleKind::ALL.len()
            )
        };
        let at = pos2(r.left(), r.center().y - 9.);
        short(ui, at, add.left() - 10. - r.left(), &text, font(13.), SOFT);
    }

    fn form(&mut self, ui: &mut Ui, act: &mut Option<Act>) {
        let saving = self.root.is_some();
        let Page::Form(form) = &mut self.page else {
            return;
        };
        let editing = form.id.is_some();
        let stored = form.vehicle.kind();
        let kind = if form.renew || !editing {
            self.current.vehicle_kind()
        } else {
            stored
        };
        let places = count(&self.items, kind);
        ui.add_space(6.);
        let high = Self::room(ui, if self.error.is_some() { 82. } else { 56. });
        let body = ScrollArea::vertical()
            .auto_shrink([false, true])
            .max_height(high);
        body.show(ui, |ui| ui.horizontal_top(|ui| {
            let left = 330_f32.min(0.42 * ui.available_width());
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
                if saving {
                    let name = kind_name(kind);
                    let text = if editing && kind != stored {
                        format!("저장하면 {name} 보관함({places}/{MOST}대)으로 옮깁니다.")
                    } else {
                        format!("보관 위치: {name} {places}/{MOST}대")
                    };
                    let own = editing && kind == stored;
                    let color = if places >= MOST && !own { BAD } else { SOFT };
                    ui.colored_label(color, text);
                }
            });
        }));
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

/// Photo in its 2:1 area, or the drawing of the vehicle.
fn picture(ui: &Ui, r: Rect, texture: Option<TextureId>, params: &Params) {
    let p = ui.painter_at(r);
    p.rect_filled(r, 5., BG);
    match texture {
        Some(id) => {
            let all = Rect::from_min_max(pos2(0., 0.), pos2(1., 1.));
            p.image(id, r, all, Color32::WHITE);
        }
        None => vehicle_art::paint_params(&p, r.shrink(8.), params, true),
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
    item: &Item,
    used: bool,
    removing: bool,
    act: &mut Option<Act>,
) {
    let texture = item.texture();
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
    let photo = match item.photo {
        Photo::Damaged => "\n저장된 사진을 읽을 수 없어 기본 그림을 표시합니다.",
        _ => "",
    };
    about.on_hover_text(format!("{}\n{note}{photo}", v.name));
    let bar = rect(x, inner.bottom() - 28., wide, 28.);
    let part = |from: f32, to: f32| {
        Rect::from_x_y_ranges(
            bar.left() + from * wide..=bar.left() + to * wide,
            bar.y_range(),
        )
    };
    // Reached by the Tab key, a button outside the visible part is scrolled to.
    let mut press = |id: &str, from: f32, to: f32, title: &str, primary: bool, enabled: bool| {
        let response = button(ui, (id, k), part(from, to), title, primary, enabled);
        if response.gained_focus() {
            response.scroll_to_me(None);
        }
        response.clicked()
    };
    if removing {
        if press("garage-sure", 0., 0.60, "이 차 완전히 삭제", false, true) {
            *act = Some(Act::Remove(k));
        }
        if press("garage-keep", 0.63, 1., "그대로 두기", false, true) {
            *act = Some(Act::AskRemove(None));
        }
        return;
    }
    let title = if used { "사용 중" } else { "이 차 사용" };
    if press("garage-use", 0., 0.44, title, !used, !used) {
        *act = Some(Act::Use(k));
    }
    if press("garage-edit", 0.47, 0.72, "수정", false, true) {
        *act = Some(Act::Edit(k));
    }
    if press("garage-remove", 0.75, 1., "삭제", false, true) {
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
    use crate::testkit::{key, pointer};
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

    fn named(name: &str, kind: VehicleKind, photo: Option<Vec<u8>>) -> Vehicle {
        Vehicle {
            name: name.into(),
            source: Source::Synthetic,
            note: String::new(),
            params: params(kind),
            photo,
        }
    }

    #[test]
    fn the_recommended_vehicle_is_used_without_taking_a_place() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().join("garage");
        let ctx = context();
        for root in [None, Some(root.clone())] {
            let mut g = Garage::new(root);
            let now = Params {
                mu: 0.4,
                ..params(VehicleKind::Sedan)
            };
            g.open(&now, None);
            frame(&mut g, &ctx, vec![]);
            let (p, name) = g.perform(&ctx, Act::UseRecommended).unwrap();
            assert_eq!(name, "Hyundai IONIQ 5");
            assert_eq!((p.mu, p.vehicle_kind()), (0.4, VehicleKind::Suv));
            assert!(p.aero.is_some() && !g.is_open());
            assert!(in_use(&name, &g.recommended, Some(&name), &p));
            assert!(g.photo(&ctx, &p, &name).is_none());
            g.open(&p, Some(&name));
            assert_eq!(
                (g.kind, count(&g.items, VehicleKind::Suv)),
                (VehicleKind::Suv, 0)
            );
        }
        assert!(!root.exists());
    }

    #[test]
    fn kinds_are_listed_apart_and_a_renewed_vehicle_moves() {
        let dir = tempfile::tempdir().unwrap();
        let ctx = context();
        let png = image::tests::sample(400, 200, png::ColorType::Rgb);
        let png = image::import(&png).unwrap();
        for kind in [VehicleKind::Suv, VehicleKind::Pickup] {
            store::add(dir.path(), named("같은 이름", kind, Some(png.clone()))).unwrap();
        }
        let mut g = Garage::new(Some(dir.path().into()));
        let pickup = params(VehicleKind::Pickup);
        g.open(&pickup, Some("같은 이름"));
        assert_eq!(g.kind, VehicleKind::Pickup);
        // The first frame only finds the size of the window.
        let draw = |g: &mut Garage| (0..2).for_each(|_| drop(frame(g, &ctx, vec![])));
        draw(&mut g);
        // Only the photo in view is read.
        let ready = |g: &Garage| -> Vec<bool> {
            let items = g.items.as_ref().unwrap();
            items.iter().map(|i| i.texture().is_some()).collect()
        };
        assert_eq!(ready(&g), [false, true]);
        g.perform(&ctx, Act::Kind(VehicleKind::Suv));
        draw(&mut g);
        assert_eq!(ready(&g), [true, false]);
        let suv = g.photo(&ctx, &params(VehicleKind::Suv), "같은 이름");
        assert_ne!(suv, g.photo(&ctx, &pickup, "같은 이름"));

        // The name is taken among pickups, so the move waits for another one.
        g.perform(&ctx, Act::Edit(0));
        if let Page::Form(form) = &mut g.page {
            form.renew = true;
        }
        frame(&mut g, &ctx, vec![]);
        g.perform(&ctx, Act::Save);
        assert!(g.error.is_some() && matches!(g.page, Page::Form(_)));
        write(&mut g, "옮긴 차");
        g.perform(&ctx, Act::Save);
        assert!(g.error.is_none() && g.kind == VehicleKind::Pickup);
        assert_eq!(count(&g.items, VehicleKind::Pickup), 2);
        assert_eq!(count(&g.items, VehicleKind::Suv), 0);
        frame(&mut g, &ctx, vec![]);
    }

    #[test]
    fn a_vehicle_changed_elsewhere_is_not_opened_for_editing() {
        let dir = tempfile::tempdir().unwrap();
        let ctx = context();
        store::add(dir.path(), named("원본", VehicleKind::Suv, None)).unwrap();
        let mut g = Garage::new(Some(dir.path().into()));
        g.open(&params(VehicleKind::Suv), None);
        let seen = store::list(dir.path()).unwrap().saved.remove(0);
        store::replace(dir.path(), &seen, named("바뀐 차", VehicleKind::Suv, None)).unwrap();
        g.perform(&ctx, Act::Edit(0));
        assert!(matches!(g.page, Page::List) && g.error.is_some());
        // The list shows the new version now, and that one can be changed.
        assert_eq!(g.item(0).unwrap().saved.vehicle.name, "바뀐 차");
        g.perform(&ctx, Act::Edit(0));
        assert!(matches!(g.page, Page::Form(_)));
    }

    fn sees(garage: &mut Garage, ctx: &Context, text: &str) -> bool {
        let input = RawInput {
            screen_rect: Some(rect(0., 0., 1200., 800.)),
            ..Default::default()
        };
        // The first frame only finds the size of the window.
        frame(garage, ctx, vec![]);
        let out = ctx.run(input, |ctx| drop(garage.show(ctx)));
        crate::testkit::texts(&out).any(|(t, ..)| t.contains(text))
    }

    #[test]
    fn a_folder_that_cannot_be_read_is_not_an_empty_garage() {
        let dir = tempfile::tempdir().unwrap();
        let (root, away) = (dir.path().join("garage"), dir.path().join("away"));
        let ctx = context();
        store::add(&root, named("흰 자동차", VehicleKind::Suv, None)).unwrap();
        // A file in the place of the folder
        std::fs::rename(&root, &away).unwrap();
        std::fs::write(&root, "").unwrap();
        let suv = params(VehicleKind::Suv);
        let mut g = Garage::new(Some(root.clone()));
        g.open(&suv, None);
        for kind in [VehicleKind::Sedan, VehicleKind::Suv] {
            g.perform(&ctx, Act::Kind(kind));
            assert!(!sees(&mut g, &ctx, "비어 있습니다"));
            assert!(sees(&mut g, &ctx, "보관함을 열지 못했습니다"));
        }
        std::fs::remove_file(&root).unwrap();
        std::fs::rename(&away, &root).unwrap();
        g.perform(&ctx, Act::Reload);
        assert!(sees(&mut g, &ctx, "흰 자동차"));
        assert!(!sees(&mut g, &ctx, "보관함을 열지 못했습니다"));

        // Vehicles that are known already stay in the list.
        std::fs::rename(&root, &away).unwrap();
        std::fs::write(&root, "").unwrap();
        g.open(&suv, None);
        g.perform(&ctx, Act::Kind(VehicleKind::Sedan));
        g.perform(&ctx, Act::Kind(VehicleKind::Suv));
        assert!(sees(&mut g, &ctx, "흰 자동차"));
        assert!(sees(&mut g, &ctx, "보관함을 열지 못했습니다"));
    }

    #[test]
    fn a_photo_changed_elsewhere_is_read_again_and_not_called_damaged() {
        let dir = tempfile::tempdir().unwrap();
        let ctx = context();
        let photo = |shade: u32| {
            let png = image::tests::sample(400 + shade, 200, png::ColorType::Rgb);
            Some(image::import(&png).unwrap())
        };
        let suv = |shade| named("내 차", VehicleKind::Suv, photo(shade));
        let change = |shade| {
            let seen = store::list(dir.path()).unwrap().saved.remove(0);
            store::replace(dir.path(), &seen, suv(shade)).unwrap();
        };
        store::add(dir.path(), suv(0)).unwrap();
        let mut g = Garage::new(Some(dir.path().into()));
        g.open(&params(VehicleKind::Suv), None);
        change(20);
        for _ in 0..4 {
            frame(&mut g, &ctx, vec![]);
        }
        assert!(matches!(g.item(0).unwrap().photo, Photo::Ready(_)));

        // The card of the vehicle in use asks for the photo without the window.
        g.open(&params(VehicleKind::Suv), None);
        g.items = None;
        g.reload();
        change(40);
        assert!(g.photo(&ctx, &params(VehicleKind::Suv), "내 차").is_some());

        let file = std::fs::read_dir(dir.path()).unwrap().next().unwrap();
        let path = file.unwrap().path();
        let text = std::fs::read_to_string(&path).unwrap();
        let start = text.find("iVBOR").unwrap() + 400;
        let broken = [&text[..start], &"A".repeat(80), &text[start + 80..]].concat();
        std::fs::write(&path, broken).unwrap();
        g.open(&params(VehicleKind::Suv), None);
        frame(&mut g, &ctx, vec![]);
        frame(&mut g, &ctx, vec![]);
        assert!(matches!(g.item(0).unwrap().photo, Photo::Damaged));
    }

    #[test]
    fn the_window_fits_small_screens() {
        let dir = tempfile::tempdir().unwrap();
        for k in 0..MOST {
            let vehicle = named(&format!("차 {k}"), VehicleKind::Suv, None);
            store::add(dir.path(), vehicle).unwrap();
        }
        std::fs::write(dir.path().join(format!("car-{:032x}.json", 1)), "{").unwrap();
        for (w, h) in [(700., 512.), (910., 512.), (1060., 680.), (2560., 1440.)] {
            let ctx = context();
            let mut g = Garage::new(Some(dir.path().into()));
            g.open(&params(VehicleKind::Suv), None);
            for form in [false, true] {
                if form {
                    g.perform(&ctx, Act::New);
                }
                g.error = Some("시험용 오류".into());
                g.unread = Some("보관함을 열지 못했습니다: 폴더에 쓸 권한이 없습니다".into());
                let screen = rect(0., 0., w, h);
                let input = || RawInput {
                    screen_rect: Some(screen),
                    ..Default::default()
                };
                for _ in 0..3 {
                    let _ = ctx.run(input(), |ctx| {
                        g.show(ctx);
                    });
                }
                let area = ctx
                    .memory(|m| m.area_rect(Id::new("private garage")))
                    .unwrap();
                assert!(screen.contains_rect(area), "{w}x{h}, form {form}: {area:?}");
            }
        }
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
        let press = vec![Event::PointerMoved(corner), pointer(corner, true)];
        frame(&mut g, &ctx, press);
        frame(&mut g, &ctx, vec![pointer(corner, false)]);
        assert!(matches!(&g.page, Page::Form(f) if f.vehicle.name == "입력한 이름"));
        let escape = || vec![key(Key::Escape, true, Modifiers::NONE)];
        frame(&mut g, &ctx, escape());
        assert!(g.is_open() && matches!(g.page, Page::List));
        frame(&mut g, &ctx, escape());
        assert!(!g.is_open());
    }
}
