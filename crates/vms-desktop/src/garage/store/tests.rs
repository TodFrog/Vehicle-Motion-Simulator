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
