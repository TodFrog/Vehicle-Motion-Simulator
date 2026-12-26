//! Tests that go through several parts of the app with real controls and an isolated event stream.
//! A test of one part belongs to that part. The native viewport and its renderer are exercised
//! separately by --capture on the target machine.
use crate::testkit::App;

mod batch;
mod form_cost;
mod interaction;
mod restored_vehicle;
mod saved_files;
mod usability;

fn preview() -> App {
    App::open(&["VMS-Desktop", "--preview"])
}
