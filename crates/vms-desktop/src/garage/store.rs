//! Files of the private garage: one JSON per vehicle, only in the given folder.
use super::{
    base64, image,
    record::{FILE_LIMIT, Vehicle, same_name},
};
use crate::{ui::names, workspace::json_file};
use std::{
    fs,
    hash::{DefaultHasher, Hash, Hasher},
    io::ErrorKind,
    path::{Path, PathBuf},
    time::{SystemTime, UNIX_EPOCH},
};
use vms_vehicle::VehicleKind;

#[cfg(test)]
pub mod tests;

/// Vehicles of one kind.
pub const MOST: usize = 24;
const MOST_IN_ALL: usize = MOST * VehicleKind::ALL.len();
/// Readers of a full folder. Few enough to leave the processor to a running test.
const READERS: usize = 4;

/// Tells two versions of a file apart without keeping the bytes of 168 photos.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Mark(usize, u64);

impl Mark {
    fn of(bytes: &[u8]) -> Self {
        let mut hasher = DefaultHasher::new();
        bytes.hash(&mut hasher);
        Self(bytes.len(), hasher.finish())
    }
}

/// A vehicle of the list together with the version of its file.
#[derive(Clone, Debug)]
pub struct Saved {
    pub id: String,
    /// Always without its photo. `load` reads that one.
    pub vehicle: Vehicle,
    pub has_photo: bool,
    mark: Mark,
}

impl Saved {
    pub fn same_version(&self, other: &Self) -> bool {
        self.id == other.id && self.mark == other.mark
    }
}

#[derive(Default)]
pub struct Listing {
    pub saved: Vec<Saved>,
    /// Files that look like vehicles but cannot be used. They are left as they are.
    pub unreadable: usize,
}

impl Listing {
    /// Whether this vehicle has a place and an unused name among its kind. `own` is its present
    /// file, if it has one.
    fn admit(&self, vehicle: &Vehicle, own: Option<&str>) -> Result<(), String> {
        let kind = vehicle.kind();
        let others = || {
            let other = |s: &&Saved| Some(s.id.as_str()) != own && s.vehicle.kind() == kind;
            self.saved.iter().filter(other)
        };
        if let Some(s) = others().find(|s| same_name(&s.vehicle.name, &vehicle.name)) {
            return Err(format!(
                "{} 보관함에 '{}'(이)라는 차가 이미 있습니다. 다른 이름을 쓰거나 그 차를 수정하세요.",
                names::body(kind),
                s.vehicle.name
            ));
        }
        if others().count() >= MOST {
            return Err(format!(
                "{} 보관함에는 {MOST}대까지 저장할 수 있습니다. 쓰지 않는 차를 먼저 지워 주세요.",
                names::body(kind)
            ));
        }
        Ok(())
    }
}

fn failed(what: &str, e: &std::io::Error) -> String {
    let reason = match e.kind() {
        ErrorKind::PermissionDenied => "폴더에 쓸 권한이 없습니다".to_owned(),
        ErrorKind::StorageFull => "디스크 공간이 부족합니다".to_owned(),
        ErrorKind::NotFound => "파일이나 폴더가 없습니다".to_owned(),
        _ => e.to_string(),
    };
    format!("{what}: {reason}")
}

/// File names are made here and never contain anything the user typed.
fn valid_id(id: &str) -> bool {
    id.strip_prefix("car-")
        .is_some_and(|s| s.len() == 32 && s.bytes().all(|b| b.is_ascii_hexdigit()))
}

fn file(root: &Path, id: &str) -> PathBuf {
    root.join(format!("{id}.json"))
}

fn is_plain_file(path: &Path) -> bool {
    fs::symlink_metadata(path).is_ok_and(|m| m.is_file())
}

fn read(path: &Path) -> Result<Vec<u8>, String> {
    vms_runner::read_file(path, FILE_LIMIT).map_err(|e| format!("차량 파일을 읽지 못했습니다: {e}"))
}

fn read_listed(root: &Path, id: &str) -> Option<Saved> {
    let path = file(root, id);
    if !is_plain_file(&path) {
        return None;
    }
    let bytes = read(&path).ok()?;
    let (vehicle, photo) = Vehicle::decode_texts(&bytes).ok()?;
    Some(Saved {
        id: id.to_owned(),
        vehicle,
        has_photo: photo.is_some(),
        mark: Mark::of(&bytes),
    })
}

/// Reads the folder. A folder that does not exist yet is empty.
pub fn list(root: &Path) -> Result<Listing, String> {
    let entries = match fs::read_dir(root) {
        Ok(entries) => entries,
        Err(e) if e.kind() == ErrorKind::NotFound => return Ok(Listing::default()),
        Err(e) => return Err(failed("보관함을 열지 못했습니다", &e)),
    };
    let mut ids: Vec<String> = entries
        .flatten()
        .filter_map(|e| Some(e.file_name().to_str()?.strip_suffix(".json")?.to_owned()))
        .filter(|id| valid_id(id))
        .collect();
    ids.sort_unstable();
    let mut out = Listing::default();
    // Older files come first, so a file that is one too many never displaces a known vehicle.
    for part in ids.chunks(MOST_IN_ALL) {
        if out.saved.len() == MOST_IN_ALL {
            out.unreadable += part.len();
            continue;
        }
        let size = part.len().div_ceil(READERS);
        let read: Vec<Option<Saved>> = std::thread::scope(|scope| {
            let readers: Vec<_> = part
                .chunks(size)
                .map(|ids| {
                    let work = move || ids.iter().map(|id| read_listed(root, id));
                    scope.spawn(move || work().collect::<Vec<_>>())
                })
                .collect();
            readers
                .into_iter()
                .zip(part.chunks(size))
                .flat_map(|(r, ids)| r.join().unwrap_or_else(|_| vec![None; ids.len()]))
                .collect()
        });
        for saved in read {
            match saved.filter(|s| out.admit(&s.vehicle, None).is_ok()) {
                Some(saved) => out.saved.push(saved),
                None => out.unreadable += 1,
            }
        }
    }
    Ok(out)
}

/// The listed version of a vehicle with its photo. A damaged photo is left out and reported by
/// `true`, so the other values stay usable.
pub fn load(root: &Path, saved: &Saved) -> Result<(Vehicle, bool), String> {
    let (_, bytes) = unchanged(root, saved)?;
    let (vehicle, text) = Vehicle::decode_texts(&bytes)?;
    let photo = text
        .as_deref()
        .and_then(base64::decode)
        .filter(|photo| image::stored(photo).is_ok());
    let damaged = text.is_some() && photo.is_none();
    Ok((Vehicle { photo, ..vehicle }, damaged))
}

/// Writes a complete file beside the target, so a crash never leaves half a vehicle.
fn temporary(root: &Path, id: &str, bytes: &[u8]) -> Result<PathBuf, String> {
    json_file::beside(&file(root, id), bytes).map_err(|e| failed("차량을 저장하지 못했습니다", &e))
}

/// Saves a new vehicle. An existing file or name is never replaced.
pub fn add(root: &Path, vehicle: Vehicle) -> Result<String, String> {
    let vehicle = vehicle.checked()?;
    let listing = list(root)?;
    listing.admit(&vehicle, None)?;
    let bytes = vehicle.encode()?;
    fs::create_dir_all(root).map_err(|e| failed("보관함 폴더를 만들지 못했습니다", &e))?;
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_nanos());
    let id = format!("car-{now:024x}{:08x}", std::process::id());
    let temporary = temporary(root, &id, &bytes)?;
    // Unlike a rename, a link fails when the target already exists.
    let linked = fs::hard_link(&temporary, file(root, &id));
    let _ = fs::remove_file(&temporary);
    linked.map_err(|e| failed("차량을 저장하지 못했습니다", &e))?;
    Ok(id)
}

/// Path and content of the file, but only of the version the user has seen.
fn unchanged(root: &Path, saved: &Saved) -> Result<(PathBuf, Vec<u8>), String> {
    let path = file(root, &saved.id);
    let same = |bytes: &Vec<u8>| Mark::of(bytes) == saved.mark;
    (valid_id(&saved.id) && is_plain_file(&path))
        .then(|| read(&path))
        .transpose()?
        .filter(same)
        .map(|bytes| (path, bytes))
        .ok_or_else(|| {
            "보관함을 연 뒤에 이 차량 파일이 바뀌었습니다. 보관함을 다시 열어 확인하세요.".into()
        })
}

/// Replaces one vehicle after the user confirmed it, but only the version the user has seen.
pub fn replace(root: &Path, saved: &Saved, vehicle: Vehicle) -> Result<(), String> {
    let vehicle = vehicle.checked()?;
    list(root)?.admit(&vehicle, Some(&saved.id))?;
    let bytes = vehicle.encode()?;
    let temporary = temporary(root, &saved.id, &bytes)?;
    let done = unchanged(root, saved).and_then(|(path, _)| {
        fs::rename(&temporary, path).map_err(|e| failed("차량을 바꾸지 못했습니다", &e))
    });
    if done.is_err() {
        let _ = fs::remove_file(&temporary);
    }
    done
}

/// Deletes one vehicle after the user confirmed it.
pub fn remove(root: &Path, saved: &Saved) -> Result<(), String> {
    let (path, _) = unchanged(root, saved)?;
    fs::remove_file(path).map_err(|e| failed("차량을 지우지 못했습니다", &e))
}
