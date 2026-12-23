use super::*;

#[test]
fn osm_edit_keeps_credit_and_rejects_reverse_tracking_on_a_one_way() {
    let bytes=br#"{"elements":[{"type":"way","id":7,"geometry":[{"lat":37.0,"lon":127.0},{"lat":37.001,"lon":127.0}],"tags":{"highway":"service","oneway":"yes"}}]}"#;
    let mut map = Some(vms_lab::map::import_osm(bytes, None).unwrap());
    let saved = map.clone();
    let mut route = None;
    let mut e = Editor::default();
    assert!(
        e.commit(&mut map, &mut route, Edit::Align(0, 1, true, true))
            .is_err()
    );
    assert_eq!(map, saved);
    assert!(route.is_none());
    e.commit(
        &mut map,
        &mut route,
        Edit::Add(ObstacleKind::Cone, [12., 1.]),
    )
    .unwrap();
    e.commit(
        &mut map,
        &mut route,
        Edit::Resize(0, ObstacleKind::Car, [4., 2., 1.6], 90.),
    )
    .unwrap();
    let restored: Map = serde_json::from_slice(&serde_json::to_vec(&map).unwrap()).unwrap();
    restored.validate().unwrap();
    assert_eq!(restored.osm, saved.unwrap().osm);
    assert_eq!(restored.obstacles[0].yaw_deg, 90.);
    e.reset();
    assert!(e.undo.is_empty());
    assert!(!e.changed);
}

#[test]
fn exact_length_and_radius_extensions() {
    for sign in [-1., 1.] {
        let mut e = Editor::default();
        let mut map = Some(Map::default());
        let mut route = None;
        e.commit(&mut map, &mut route, Edit::Road(vec![[0., 0.], [5., 0.]]))
            .unwrap();
        e.commit(&mut map, &mut route, Edit::Extend(0, 15., 0.))
            .unwrap();
        assert!(
            e.commit(&mut map, &mut route, Edit::Extend(0, 3., 90.))
                .is_err()
        );
        e.commit(&mut map, &mut route, Edit::Extend(0, 20., sign * 90.))
            .unwrap();
        let r = &map.as_ref().unwrap().roads[0];
        assert_eq!(r.centerline.len(), 33);
        assert_eq!(r.centerline[2], [20., 0.]);
        for [x, y] in &r.centerline[2..] {
            assert!(((x - 20.).hypot(y - sign * 20.) - 20.).abs() < 1e-10)
        }
        let [x, y] = r.centerline[32];
        assert!((x - 40.).abs() < 1e-10 && (y - sign * 20.).abs() < 1e-10);
    }
}

#[test]
fn moving_and_undo_preserve_follow_selection() {
    let mut editor = Editor::default();
    let mut map = Some(Map::sample());
    let mut follow = None;
    editor
        .commit(&mut map, &mut follow, Edit::Align(0, 0, false, true))
        .unwrap();
    let saved = map.clone();
    assert_eq!(follow.as_ref().unwrap().road_id, "main");
    assert!(
        editor
            .commit(
                &mut map,
                &mut follow,
                Edit::Move(Item::Point(0, 1), [0.; 2])
            )
            .is_err()
    );
    assert_eq!(map, saved);
    editor
        .commit(
            &mut map,
            &mut follow,
            Edit::Move(Item::Point(0, 1), [60., 5.]),
        )
        .unwrap();
    assert!(follow.is_none());
    editor.restore(&mut map, &mut follow, false);
    assert_eq!(map, saved);
    assert!(follow.is_some());
    editor.restore(&mut map, &mut follow, true);
    assert_ne!(map, saved);
    assert!(follow.is_none());
}

#[test]
fn panel_runs_without_mutating_the_map() {
    let ctx = Context::default();
    let mut e = Editor {
        open: true,
        ..Default::default()
    };
    let mut m = Some(Map::sample());
    let mut route = None;
    let saved = m.clone();
    for sel in [Item::None, Item::Point(0, 0), Item::Object(1)] {
        e.select(sel);
        let _ = ctx.run(
            RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(1100., 680.))),
                ..Default::default()
            },
            |ctx| {
                SidePanel::left("test").exact_width(215.).show(ctx, |ui| {
                    assert_eq!(e.show(ui, &mut m, &mut route), None);
                });
            },
        );
        assert_eq!(m, saved);
        assert!(!e.changed);
    }
}
