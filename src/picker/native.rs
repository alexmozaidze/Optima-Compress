use slint::ComponentHandle;

use crate::AppWindow;
use crate::import::Importer;

const VIDEO_EXTENSIONS: [&str; 6] = ["mp4", "mkv", "mov", "avi", "webm", "m4v"];

pub(crate) fn connect(ui: &AppWindow, importer: &Importer) {
    // NOTE: the native dialogs on Windows and macOS must run on the main thread.
    let picker_importer = importer.clone();
    ui.on_add_videos_requested(move || {
        let files = rfd::FileDialog::new()
            .add_filter("Videos", &VIDEO_EXTENSIONS)
            .add_filter("All files", &["*"])
            .pick_files()
            .unwrap_or_default();
        picker_importer.import_files(files);
    });
}
