use super::*;
use crate::testkit::{context, key, pointer};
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
        // A test from the command line has the car without a name.
        for (params, used) in [(p, true), (now, false)] {
            g.open(&params, None);
            assert_eq!(sees(&mut g, &ctx, "사용 중"), used);
        }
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
