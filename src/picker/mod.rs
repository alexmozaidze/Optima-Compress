use crate::AppWindow;
use crate::import::Importer;

#[cfg(target_os = "linux")]
mod portal;
#[cfg(not(target_os = "linux"))]
mod native;

#[cfg(all(test, target_os = "linux"))]
pub(crate) use portal::{PickerError, connect_with_opener, poll_picker};

pub(crate) fn connect(ui: &AppWindow, importer: &Importer) {
    #[cfg(target_os = "linux")]
    portal::connect(ui, importer);
    #[cfg(not(target_os = "linux"))]
    native::connect(ui, importer);
}
