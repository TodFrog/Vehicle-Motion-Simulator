//! A vehicle of the list and its photo, which is read only when it is seen.
use super::*;

/// Same drawn body. Tuning such as springs or friction does not change what a photo shows.
fn same_body(a: &Params, b: &Params) -> bool {
    let close = |a: f64, b: f64| (a - b).abs() < 1e-6;
    a.vehicle_kind() == b.vehicle_kind()
        && close(a.a_m + a.b_m, b.a_m + b.b_m)
        && close(a.track_m, b.track_m)
        && close(a.wheel_radius_m, b.wheel_radius_m)
}

pub(super) fn upload(ctx: &Context, png: &[u8]) -> Option<TextureHandle> {
    let p = image::stored(png).ok()?;
    let size = [p.width as usize, p.height as usize];
    let picture = ColorImage::from_rgba_unmultiplied(size, &p.rgba);
    Some(ctx.load_texture("garage photo", picture, TextureOptions::LINEAR))
}

pub(super) enum Photo {
    /// Not read yet, or released.
    Waiting,
    Ready(TextureHandle),
    None,
    Damaged,
}

pub(super) struct Item {
    pub(super) saved: Saved,
    pub(super) photo: Photo,
}

impl Item {
    pub(super) fn new(saved: Saved) -> Self {
        let photo = if saved.has_photo {
            Photo::Waiting
        } else {
            Photo::None
        };
        Self { saved, photo }
    }

    pub(super) fn kind(&self) -> VehicleKind {
        self.saved.vehicle.kind()
    }

    pub(super) fn texture(&self) -> Option<TextureId> {
        match &self.photo {
            Photo::Ready(texture) => Some(texture.id()),
            _ => None,
        }
    }

    /// Reads the photo unless that was done or tried before. False if the file is no longer the
    /// listed one, so that the folder has to be read again.
    pub(super) fn load(&mut self, ctx: &Context, root: &Path) -> bool {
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
    pub(super) fn used(&self, label: Option<&str>, current: &Params) -> bool {
        let v = &self.saved.vehicle;
        in_use(&v.name, &v.params, label, current)
    }
}

pub(super) fn in_use(name: &str, params: &Params, label: Option<&str>, current: &Params) -> bool {
    label.is_some_and(|label| record::same_name(label, name))
        && Params {
            mu: current.mu,
            ..*params
        } == *current
}

pub(super) fn count(items: &Option<Vec<Item>>, kind: VehicleKind) -> usize {
    items.iter().flatten().filter(|i| i.kind() == kind).count()
}

pub(super) fn named<'a>(
    items: &'a mut Option<Vec<Item>>,
    p: &Params,
    label: &str,
) -> Option<&'a mut Item> {
    items.iter_mut().flatten().find(|i| {
        let v = &i.saved.vehicle;
        record::same_name(&v.name, label) && same_body(&v.params, p)
    })
}
