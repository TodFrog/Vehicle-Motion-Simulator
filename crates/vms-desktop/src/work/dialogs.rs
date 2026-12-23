//! Every file dialog of the application and the message box for a fatal error. Nothing is chosen
//! on systems without these dialogs, and none ever opens in a test.
use std::path::PathBuf;

/// Name of the file type in the dialog and its extensions.
type Filter<'a> = (&'a str, &'a [&'a str]);

/// A test, a session or a map written by this application.
pub fn open_json() -> Option<PathBuf> {
    open(("VMS JSON", &["json"]))
}
pub fn open_osm() -> Option<PathBuf> {
    open(("OSM XML / Overpass JSON", &["osm", "xml", "json"]))
}
pub fn open_traffic() -> Option<PathBuf> {
    open(("VMS 교통 기록", &["csv", "json"]))
}
pub fn open_driver() -> Option<PathBuf> {
    open(("CSV", &["csv"]))
}
pub fn open_photo() -> Option<PathBuf> {
    open(("PNG 사진", &["png"]))
}

pub fn save_driver() -> Option<PathBuf> {
    save("driver.csv", ("CSV", &["csv"]))
}
pub fn save_as(name: &str, extension: &str) -> Option<PathBuf> {
    save(name, (extension, &[extension]))
}

#[cfg(all(windows, not(test)))]
fn open((name, extensions): Filter) -> Option<PathBuf> {
    rfd::FileDialog::new()
        .add_filter(name, extensions)
        .pick_file()
}
#[cfg(all(windows, not(test)))]
fn save(file: &str, (name, extensions): Filter) -> Option<PathBuf> {
    rfd::FileDialog::new()
        .set_file_name(file)
        .add_filter(name, extensions)
        .save_file()
}
#[cfg(any(test, not(windows)))]
fn open(_: Filter) -> Option<PathBuf> {
    None
}
#[cfg(any(test, not(windows)))]
fn save(_: &str, _: Filter) -> Option<PathBuf> {
    None
}

/// The application cannot start or continue, and there may be no console to read why.
#[cfg(windows)]
pub fn fatal(message: &str) {
    rfd::MessageDialog::new()
        .set_title("Vehicle Motion Simulator")
        .set_description(message)
        .set_level(rfd::MessageLevel::Error)
        .show();
}
#[cfg(not(windows))]
pub fn fatal(_: &str) {}
