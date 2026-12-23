use super::*;
use crate::testkit::App;
use vms_lab::map::Map;

#[test]
fn every_view_opens_by_its_name_and_traffic_or_a_map_is_seen_from_behind() {
    for (name, view) in [
        ("auto", View::Orbit),
        ("orbit", View::Orbit),
        ("side", View::Side),
        ("top", View::Top),
        ("chase", View::Chase),
    ] {
        let app = App::open(&["vms", "--fresh", "--view", name]);
        assert_eq!(app.work.view, view, "{name}");
    }
    // The sixth name shows the heights at the wheels and needs a road table.
    assert_eq!(views().count(), 6);
    let mut lab = Lab::default();
    assert_eq!(first_view("road", &lab), View::Orbit);
    lab.map = Some(Map::sample());
    assert_eq!(first_view("auto", &lab), View::Chase);
    assert_eq!(first_view("side", &lab), View::Side);
}
