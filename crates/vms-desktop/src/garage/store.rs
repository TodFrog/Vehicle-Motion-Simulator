//! Files of the private garage: one JSON per vehicle, only in the given folder.
use super::image;
use serde::{Deserialize, Serialize};
use std::{
    fs,
    hash::{DefaultHasher, Hash, Hasher},
    io::{ErrorKind, Write},
    path::{Path, PathBuf},
    time::{SystemTime, UNIX_EPOCH},
};
use vms_vehicle::{Input, Params, VehicleKind};

/// Vehicles of one kind.
pub const MOST: usize = 24;
const MOST_IN_ALL: usize = MOST * VehicleKind::ALL.len();
pub const NAME_LIMIT: usize = 64;
pub const NOTE_LIMIT: usize = 500;
const FORMAT: u32 = 1;
const FILE_LIMIT: u64 = 2 * 1024 * 1024;
/// Readers of a full folder. Few enough to leave the processor to a running test.
const READERS: usize = 4;

/// Where the numbers come from, as stated by the user.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Source {
    #[default]
    Unstated,
    Synthetic,
    Estimated,
    Published,
    Measured,
}

impl Source {
    pub const ALL: [Self; 5] = [
        Self::Unstated,
        Self::Synthetic,
        Self::Estimated,
        Self::Published,
        Self::Measured,
    ];
    pub fn title(self) -> &'static str {
        match self {
            Self::Unstated => "구분하지 않음",
            Self::Synthetic => "합성 예시",
            Self::Estimated => "추정값",
            Self::Published => "공개 자료",
            Self::Measured => "직접 측정",
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Vehicle {
    pub name: String,
    pub source: Source,
    pub note: String,
    pub params: Params,
    /// PNG made by `image::import`.
    pub photo: Option<Vec<u8>>,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct File {
    format: u32,
    name: String,
    source: Source,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    note: String,
    params: Params,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    photo_png_base64: Option<String>,
}

/// Trimmed name, or the reason why it cannot be used.
pub fn name(text: &str) -> Result<String, String> {
    let text = text.trim();
    let count = text.chars().count();
    if count == 0 {
        return Err("차 이름을 입력하세요.".into());
    }
    if count > NAME_LIMIT {
        return Err(format!("차 이름은 {NAME_LIMIT}자까지 쓸 수 있습니다."));
    }
    if text
        .chars()
        .any(|c| c.is_control() || matches!(c, '/' | '\\' | ':'))
    {
        return Err("차 이름에는 / \\ : 와 줄바꿈 같은 제어문자를 쓸 수 없습니다.".into());
    }
    Ok(text.to_owned())
}

/// Names that a user would read as the same vehicle.
pub fn same_name(a: &str, b: &str) -> bool {
    a.trim().to_lowercase() == b.trim().to_lowercase()
}

/// Checks the vehicle alone. The smallest step leaves the limits of a test to that test.
pub fn check_params(params: &Params) -> Result<(), String> {
    vms_vehicle::validate(params, &Input::default(), 1)
        .map_err(|e| format!("차량 제원을 사용할 수 없습니다: {e}"))
}

impl Vehicle {
    /// Checks every field and trims the texts.
    pub fn checked(mut self) -> Result<Self, String> {
        self.name = name(&self.name)?;
        self.note = self.note.trim().to_owned();
        if self.note.chars().count() > NOTE_LIMIT {
            return Err(format!("근거 메모는 {NOTE_LIMIT}자까지 쓸 수 있습니다."));
        }
        if self.note.chars().any(|c| c.is_control() && c != '\n') {
            return Err("근거 메모에는 제어문자를 쓸 수 없습니다.".into());
        }
        check_params(&self.params)?;
        if let Some(photo) = &self.photo {
            image::stored(photo)?;
        }
        Ok(self)
    }

    fn encode(&self) -> Result<Vec<u8>, String> {
        let file = File {
            format: FORMAT,
            name: self.name.clone(),
            source: self.source,
            note: self.note.clone(),
            params: self.params,
            photo_png_base64: self.photo.as_deref().map(to_base64),
        };
        let bytes = serde_json::to_vec_pretty(&file).map_err(|e| e.to_string())?;
        // Never write what could not be read back.
        if Self::decode(&bytes)? != *self {
            return Err("저장할 내용을 다시 읽었을 때 값이 달라집니다.".into());
        }
        Ok(bytes)
    }

    fn decode(bytes: &[u8]) -> Result<Self, String> {
        let (vehicle, photo) = Self::decode_texts(bytes)?;
        let photo = match photo {
            Some(text) => Some(from_base64(&text).ok_or("사진 내용이 손상되었습니다.")?),
            None => None,
        };
        Self { photo, ..vehicle }.checked()
    }

    /// Everything but the photo, which is returned as it is stored. Only its header was checked.
    fn decode_texts(bytes: &[u8]) -> Result<(Self, Option<String>), String> {
        if bytes.len() as u64 > FILE_LIMIT {
            return Err("차량 파일이 너무 큽니다.".into());
        }
        let file: File = serde_json::from_slice(bytes).map_err(|e| e.to_string())?;
        if file.format != FORMAT {
            return Err(format!("지원하지 않는 형식 {}입니다.", file.format));
        }
        let vehicle = Self {
            name: file.name,
            source: file.source,
            note: file.note,
            params: file.params,
            photo: None,
        }
        .checked()?;
        let head = |text: &String| {
            let head = text
                .get(..image::HEAD.div_ceil(3) * 4)
                .and_then(from_base64);
            head.is_some_and(|head| image::may_be_stored(&head))
        };
        if !file.photo_png_base64.as_ref().is_none_or(head) {
            return Err("사진 내용이 손상되었습니다.".into());
        }
        Ok((vehicle, file.photo_png_base64))
    }

    pub fn kind(&self) -> VehicleKind {
        self.params.vehicle_kind()
    }
}

/// Tells two versions of a file apart without keeping the bytes of 144 photos.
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
                super::kind_name(kind),
                s.vehicle.name
            ));
        }
        if others().count() >= MOST {
            return Err(format!(
                "{} 보관함에는 {MOST}대까지 저장할 수 있습니다. 쓰지 않는 차를 먼저 지워 주세요.",
                super::kind_name(kind)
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
        .and_then(from_base64)
        .filter(|photo| image::stored(photo).is_ok());
    let damaged = text.is_some() && photo.is_none();
    Ok((Vehicle { photo, ..vehicle }, damaged))
}

/// Writes a complete file beside the target, so a crash never leaves half a vehicle.
fn temporary(root: &Path, id: &str, bytes: &[u8]) -> Result<PathBuf, String> {
    let path = root.join(format!("{id}.{}.tmp", std::process::id()));
    let what = "차량을 저장하지 못했습니다";
    let mut file = fs::File::create_new(&path).map_err(|e| failed(what, &e))?;
    let written = file.write_all(bytes).and_then(|()| file.sync_all());
    drop(file);
    if let Err(e) = written {
        let _ = fs::remove_file(&path);
        return Err(failed(what, &e));
    }
    Ok(path)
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

const DIGITS: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";

/// Value of every digit, 64 for anything else.
const VALUES: [u8; 256] = {
    let mut values = [64; 256];
    let mut k = 0;
    while k < DIGITS.len() {
        values[DIGITS[k] as usize] = k as u8;
        k += 1;
    }
    values
};

fn to_base64(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for part in bytes.chunks(3) {
        let word = part
            .iter()
            .enumerate()
            .fold(0, |w, (i, &b)| w | u32::from(b) << (16 - 8 * i));
        for i in 0..4 {
            out.push(if i <= part.len() {
                char::from(DIGITS[(word >> (18 - 6 * i) & 63) as usize])
            } else {
                '='
            });
        }
    }
    out
}

fn from_base64(text: &str) -> Option<Vec<u8>> {
    let text = text.as_bytes();
    if !text.len().is_multiple_of(4) {
        return None;
    }
    let end = text.iter().rposition(|&b| b != b'=').map_or(0, |k| k + 1);
    if text.len() - end > 2 {
        return None;
    }
    let mut out = Vec::with_capacity(text.len() / 4 * 3);
    for part in text[..end].chunks(4) {
        let mut word = 0;
        for (i, b) in part.iter().enumerate() {
            let value = VALUES[usize::from(*b)];
            if value > 63 {
                return None;
            }
            word |= u32::from(value) << (18 - 6 * i);
        }
        out.extend(&word.to_be_bytes()[1..part.len()]);
    }
    Some(out)
}

#[cfg(test)]
pub mod tests {
    use super::*;
    use vms_vehicle::{Aero, VehicleKind, catalog::Design};

    /// The vehicles of `testkit::saved`.
    pub fn write_examples(root: &Path) {
        let plain = Vehicle {
            name: "기본 제원".into(),
            source: Source::Unstated,
            note: String::new(),
            params: Params::default(),
            photo: None,
        };
        let reference = Vehicle {
            name: "연습용 전용 외형".into(),
            source: Source::Published,
            params: vms_vehicle::ioniq5(),
            ..plain.clone()
        };
        for vehicle in [car("연습용 SUV"), plain, reference] {
            add(root, vehicle).unwrap();
        }
    }

    fn car(name: &str) -> Vehicle {
        let mut params = Design::standard(VehicleKind::Suv).params();
        params.aero = Some(Aero {
            cd: 0.31,
            front_area_m2: 2.6,
            density_kg_m3: 1.2,
        });
        params.sprung_mass_kg += 0.1 + 0.2;
        let photo = image::tests::sample(120, 90, png::ColorType::Rgb);
        Vehicle {
            name: name.into(),
            source: Source::Measured,
            note: "합성 시험 값\n두 번째 줄".into(),
            params,
            photo: Some(image::import(&photo).unwrap()),
        }
    }

    fn kinds(name: &str, kind: VehicleKind) -> Vehicle {
        Vehicle {
            params: Design::standard(kind).params(),
            photo: None,
            ..car(name)
        }
    }

    fn count(listing: &Listing, kind: VehicleKind) -> usize {
        let same = |s: &&Saved| s.vehicle.kind() == kind;
        listing.saved.iter().filter(same).count()
    }

    /// The vehicle of the list, completed by its photo.
    fn full(root: &Path, k: usize) -> Vehicle {
        let (vehicle, damaged) = load(root, &list(root).unwrap().saved[k]).unwrap();
        assert!(!damaged);
        vehicle
    }

    #[test]
    fn a_vehicle_returns_exactly_and_holds_nothing_else() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().join("a/garage");
        assert!(list(&root).unwrap().saved.is_empty());
        assert!(!root.exists());
        let plain = Vehicle {
            name: "기본 제원".into(),
            source: Source::Unstated,
            note: String::new(),
            params: Params::default(),
            photo: None,
        };
        assert!(plain.params.design.is_none());
        let first = add(&root, car("  시험 차 1 ")).unwrap();
        add(&root, plain.clone()).unwrap();
        let listing = list(&root).unwrap();
        assert!(listing.saved[0].has_photo && !listing.saved[1].has_photo);
        assert!(listing.saved[0].vehicle.photo.is_none());
        assert_eq!(full(&root, 0), car("시험 차 1"));
        assert_eq!(full(&root, 1), plain);
        assert_eq!(fs::read_dir(&root).unwrap().count(), 2);
        let text = fs::read_to_string(file(&root, &first)).unwrap();
        let json: serde_json::Value = serde_json::from_str(&text).unwrap();
        let mut keys: Vec<_> = json.as_object().unwrap().keys().cloned().collect();
        keys.sort();
        assert_eq!(
            keys,
            [
                "format",
                "name",
                "note",
                "params",
                "photo_png_base64",
                "source"
            ]
        );
        assert!(!text.contains(dir.path().to_str().unwrap()));
    }

    #[test]
    fn vehicles_of_earlier_versions_come_back_byte_for_byte() {
        use crate::testkit::saved::{VERSIONS, copied};
        for version in VERSIONS {
            let dir = copied(version);
            let root = dir.path().join("user/garage");
            let listing = list(&root).unwrap();
            assert_eq!(listing.unreadable, 0);
            assert_eq!(listing.saved.len(), fs::read_dir(&root).unwrap().count());
            for (k, saved) in listing.saved.iter().enumerate() {
                let bytes = full(&root, k).encode().unwrap();
                assert_eq!(bytes, fs::read(file(&root, &saved.id)).unwrap());
            }
        }
    }

    #[test]
    fn names_are_checked_and_never_reach_the_file_system() {
        for bad in [
            "",
            "   ",
            "a/b",
            "a\\b",
            "C:car",
            "a\nb",
            "a\u{7}",
            &"가".repeat(65),
        ] {
            assert!(name(bad).is_err(), "{bad:?}");
        }
        assert_eq!(name(&"가".repeat(64)).unwrap().chars().count(), 64);
        let dir = tempfile::tempdir().unwrap();
        for good in ["..", "CON", "내 차 (2024) \"흰색\"", "a.json", "차*?<>|"] {
            let id = add(dir.path(), car(good)).unwrap();
            assert!(valid_id(&id));
        }
        assert_eq!(list(dir.path()).unwrap().saved.len(), 5);
    }

    #[test]
    fn nothing_is_replaced_without_the_version_the_user_saw() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        add(root, car("Car")).unwrap();
        assert!(add(root, car("cAR ")).unwrap_err().contains("이미"));
        add(root, car("다른 차")).unwrap();
        let seen = list(root).unwrap().saved;
        assert!(replace(root, &seen[0], car("다른 차")).is_err());
        let mut new = car("새 이름");
        new.photo = None;
        replace(root, &seen[0], new.clone()).unwrap();
        assert_eq!(full(root, 0), new);
        // Another window changed it since.
        assert!(replace(root, &seen[0], car("늦은 저장")).is_err());
        assert!(remove(root, &seen[0]).is_err());
        assert!(load(root, &seen[0]).is_err());
        assert_eq!(full(root, 0), new);
        remove(root, &seen[1]).unwrap();
        assert_eq!(fs::read_dir(root).unwrap().count(), 1);
    }

    #[test]
    fn damaged_files_are_kept_unused_and_the_number_is_limited() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        let id = add(root, car("원본")).unwrap();
        let text = fs::read_to_string(file(root, &id)).unwrap();
        let bad = [
            "{".to_owned(),
            text.replace("\"format\": 1", "\"format\": 2"),
            text.replace("\"name\"", "\"other\": 1, \"name\""),
            text.replace("\"a_m\":", "\"a_m\": -5, \"x\":"),
            text.replace("원본", "a/b"),
            text.replace("iVBOR", "AAAAA"),
        ];
        for (k, text) in bad.iter().enumerate() {
            fs::write(root.join(format!("car-{k:032x}.json")), text).unwrap();
        }
        fs::write(root.join("notes.json"), "{}").unwrap();
        let listing = list(root).unwrap();
        assert_eq!((listing.saved.len(), listing.unreadable), (1, bad.len()));
        assert_eq!(fs::read_to_string(root.join("notes.json")).unwrap(), "{}");
        for k in 1..MOST {
            add(root, car(&format!("차 {k}"))).unwrap();
        }
        assert!(add(root, car("하나 더")).unwrap_err().contains("24대"));
        // One too many, copied by hand, does not displace a vehicle that was there before.
        let extra = text.replace("원본", "복사본");
        fs::write(root.join(format!("car-{}.json", "f".repeat(32))), extra).unwrap();
        let listing = list(root).unwrap();
        assert_eq!(
            (listing.saved.len(), listing.unreadable),
            (MOST, bad.len() + 1)
        );
        let mut broken = car("고장");
        broken.params.track_m = f64::NAN;
        assert!(broken.checked().is_err());
    }

    #[test]
    fn every_kind_has_its_own_places_and_names() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        for kind in VehicleKind::ALL {
            for k in 0..MOST {
                add(root, kinds(&format!("차 {k}"), kind)).unwrap();
            }
            assert!(
                add(root, kinds("하나 더", kind))
                    .unwrap_err()
                    .contains("24대")
            );
        }
        let listing = list(root).unwrap();
        assert_eq!((listing.saved.len(), listing.unreadable), (MOST_IN_ALL, 0));
        assert!(VehicleKind::ALL.iter().all(|&k| count(&listing, k) == MOST));

        // A changed kind moves the vehicle only to a free place with a free name.
        let sedan = &listing.saved[0];
        assert_eq!(sedan.vehicle.kind(), VehicleKind::Sedan);
        let full = replace(root, sedan, kinds("새 이름", VehicleKind::Suv));
        assert!(full.unwrap_err().contains("24대"));
        let at = |k: usize| &listing.saved[k];
        assert_eq!(at(MOST).vehicle.kind(), VehicleKind::Suv);
        remove(root, at(MOST)).unwrap();
        let taken = replace(root, sedan, kinds("차 1", VehicleKind::Suv));
        assert!(taken.unwrap_err().contains("이미"));
        replace(root, sedan, kinds("차 0", VehicleKind::Suv)).unwrap();
        let listing = list(root).unwrap();
        assert_eq!(count(&listing, VehicleKind::Sedan), MOST - 1);
        assert_eq!(count(&listing, VehicleKind::Suv), MOST);
        // A full kind still allows changes in place.
        let own = listing
            .saved
            .iter()
            .find(|s| s.vehicle.kind() == VehicleKind::Suv);
        replace(root, own.unwrap(), kinds("바꾼 이름", VehicleKind::Suv)).unwrap();
    }

    /// Written by version 0.5. Must be read, and written again, byte for byte.
    #[test]
    fn a_file_of_the_last_version_is_unchanged() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        let params = serde_json::to_string_pretty(&Params::default()).unwrap();
        let text = format!(
            "{{\n  \"format\": 1,\n  \"name\": \"옛 차\",\n  \"source\": \"estimated\",\n  \"note\": \"메모\",\n  \"params\": {}\n}}",
            params.replace('\n', "\n  ")
        );
        let id = format!("car-{:032x}", 7);
        fs::write(file(root, &id), &text).unwrap();
        let listing = list(root).unwrap();
        assert_eq!((listing.saved.len(), listing.unreadable), (1, 0));
        let old = full(root, 0);
        assert_eq!(
            (old.name.as_str(), old.source),
            ("옛 차", Source::Estimated)
        );
        assert_eq!(old.kind(), VehicleKind::Sedan);
        replace(root, &listing.saved[0], old).unwrap();
        assert_eq!(fs::read_to_string(file(root, &id)).unwrap(), text);
    }

    #[test]
    fn a_photo_damaged_inside_leaves_the_vehicle_usable() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        let id = add(root, car("사진 고장")).unwrap();
        let path = file(root, &id);
        let text = fs::read_to_string(&path).unwrap();
        let start = text.find("iVBOR").unwrap() + 400;
        let broken = format!(
            "{}{}{}",
            &text[..start],
            "A".repeat(80),
            &text[start + 80..]
        );
        fs::write(&path, broken).unwrap();
        let listing = list(root).unwrap();
        assert!(listing.saved[0].has_photo);
        let (vehicle, damaged) = load(root, &listing.saved[0]).unwrap();
        assert!(damaged && vehicle.photo.is_none());
        assert_eq!(vehicle.params, car("").params);
    }

    /// Prints the time to list a full garage whose photos hardly compress.
    #[test]
    #[ignore = "measurement"]
    fn full_garage_cost() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        let mut seed = 1_u32;
        let noise: Vec<u8> = (0..512 * 256 * 4)
            .map(|k| {
                seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
                if k % 4 == 3 {
                    255
                } else {
                    96 + (seed >> 27) as u8
                }
            })
            .collect();
        let mut photo = Vec::new();
        let mut encoder = png::Encoder::new(&mut photo, 512, 256);
        encoder.set_color(png::ColorType::Rgba);
        encoder
            .write_header()
            .unwrap()
            .write_image_data(&noise)
            .unwrap();
        let photo = image::import(&photo).unwrap();
        println!("photo {} KB", photo.len() / 1024);
        for (i, kind) in VehicleKind::ALL.into_iter().enumerate() {
            for k in 0..MOST {
                let vehicle = Vehicle {
                    photo: Some(photo.clone()),
                    ..kinds(&format!("차 {k}"), kind)
                };
                let id = format!("car-{:032x}", i * MOST + k);
                fs::write(file(root, &id), vehicle.encode().unwrap()).unwrap();
            }
        }
        for _ in 0..5 {
            let start = std::time::Instant::now();
            let listing = list(root).unwrap();
            let listed = start.elapsed();
            assert_eq!(listing.saved.len(), MOST_IN_ALL);
            let start = std::time::Instant::now();
            let (vehicle, _) = load(root, &listing.saved[9]).unwrap();
            assert!(image::stored(&vehicle.photo.unwrap()).is_ok());
            println!("list {listed:?}, one photo {:?}", start.elapsed());
        }
    }

    #[test]
    fn base64_matches_known_values() {
        for (bytes, text) in [
            ("", ""),
            ("f", "Zg=="),
            ("fo", "Zm8="),
            ("foo", "Zm9v"),
            ("foobar", "Zm9vYmFy"),
        ] {
            assert_eq!(to_base64(bytes.as_bytes()), text);
            assert_eq!(from_base64(text).unwrap(), bytes.as_bytes());
        }
        for bad in ["Zg", "Z===", "Zg=a", "Z g=", "===="] {
            assert!(from_base64(bad).is_none(), "{bad}");
        }
    }
}
