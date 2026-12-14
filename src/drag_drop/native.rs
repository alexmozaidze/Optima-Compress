use crate::AppWindow;
use crate::import::Importer;

// NOTE: winit reports drops on Windows and macOS, so the window events are the whole worker.
pub(super) fn attach(_window: &slint::Window, _ui: &AppWindow, _importer: &Importer) {}

pub(super) fn detach() {}
