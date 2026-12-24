//! Private garage: vehicles the user names and keeps on this PC only.
//!
//! Saved vehicles come from the user, stay in one local folder and are sent nowhere. The only
//! built-in entry is a recommended vehicle made of published figures. It has no photo or logo and
//! takes no place in the garage.
mod base64;
mod card;
mod form;
mod image;
mod item;
mod list;
mod record;
mod store;
#[cfg(test)]
mod tests;
#[cfg(test)]
pub use store::tests::{write_examples, write_vehicle};

use crate::{
    ui::{icons::*, names, theme::*, widgets::*},
    vehicle,
    work::dialogs,
};
use eframe::egui::*;
use item::*;
use record::{NAME_LIMIT, NOTE_LIMIT, Source, Vehicle};
use std::path::{Path, PathBuf};
pub use store::MOST;
use store::Saved;
use vms_vehicle::{Params, VehicleKind};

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
                let name = card::drawn_name(&self.recommended);
                return self.choose(self.recommended, name.to_owned());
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
                if let Some(path) = dialogs::open_photo() {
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
                match record::name(&form.vehicle.name) {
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
        if let Err(e) = record::check_params(&params) {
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
            return match record::name(&vehicle.name)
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
}
