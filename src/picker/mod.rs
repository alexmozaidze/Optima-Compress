use crate::AppWindow;
use crate::import::Importer;

#[cfg(not(target_os = "linux"))]
mod native;
#[cfg(target_os = "linux")]
mod portal;

#[cfg(not(target_os = "linux"))]
use native as platform;
#[cfg(target_os = "linux")]
use portal as platform;

#[cfg(all(test, target_os = "linux"))]
pub(crate) use portal::{PickerError, connect_with_opener, poll_picker};

pub(crate) const VIDEO_EXTENSIONS: [&str; 6] = ["mp4", "mkv", "mov", "avi", "webm", "m4v"];

pub(crate) fn connect(ui: &AppWindow, importer: &Importer) {
    platform::connect(ui, importer);
}
