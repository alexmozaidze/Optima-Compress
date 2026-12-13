use std::path::{Path, PathBuf};

use slint::Model;

use crate::AppWindow;
use crate::import::Importer;
use crate::test_support::{
    TestDirectory, run_scenario, run_until, write_video_with_two_audio_tracks,
};

mod drops;
#[cfg(target_os = "linux")]
mod picker;

const FIXTURE_BYTES: u64 = 32 * 1024;

struct ImportFixture {
    _directory: TestDirectory,
    video: PathBuf,
    text: PathBuf,
    ui: AppWindow,
    importer: Importer,
}

impl ImportFixture {
    fn new() -> Self {
        crate::test_support::initialize_test_ui();
        let directory = TestDirectory::new("import");
        let video = directory.file("game.mkv");
        let text = directory.file("not-a-video.mp4");
        write_video_with_two_audio_tracks(&video);
        pad_to_size(&video, FIXTURE_BYTES);
        std::fs::write(&text, b"This is not a video.").expect("write non-video fixture");
        let ui = AppWindow::new().expect("create test window");
        let importer = Importer::new(&ui).expect("create test importer");
        crate::drag_drop::connect(&ui, &importer);
        Self {
            _directory: directory,
            video,
            text,
            ui,
            importer,
        }
    }
}

fn pad_to_size(path: &Path, size: u64) {
    use std::io::Write;

    let current = std::fs::metadata(path).expect("read fixture size").len();
    let padding = size.saturating_sub(current);
    // NOTE: trailing zeros keep discovery working and pin the fixture's size label.
    std::fs::OpenOptions::new()
        .append(true)
        .open(path)
        .expect("open fixture for padding")
        .write_all(&vec![0; padding as usize])
        .expect("pad media fixture");
}

fn wait_for_import(ui: &AppWindow) {
    run_until(ui, "import", |ui| !ui.get_importing());
}

fn wait_for_clip_count(ui: &AppWindow, expected: usize) {
    run_until(ui, "imported clip count", move |ui| {
        ui.get_clips().row_count() >= expected
    });
    assert_eq!(ui.get_clips().row_count(), expected);
}

#[test]
fn imports_validate_off_thread_preserve_edits_and_report_rejections() {
    let _gst = crate::test_support::lock_gst_tests();
    let fixture = ImportFixture::new();

    run_scenario("import", "drop overlay", || {
        drops::overlay_tracks_hover_and_cancel(&fixture);
    });
    run_scenario("import", "off-thread discovery", || {
        drops::dropped_files_import_off_thread_with_track_metadata(&fixture);
    });
    run_scenario("import", "model extension", || {
        drops::imports_extend_the_callers_model_and_keep_edits(&fixture);
    });
    run_scenario("import", "rejected files", || {
        drops::rejected_files_report_feedback_without_adding_clips(&fixture);
    });
    #[cfg(target_os = "linux")]
    run_scenario("import", "picker cancellation", || {
        picker::cancelled_and_failed_pickers_report_feedback(&fixture);
    });
    #[cfg(target_os = "linux")]
    run_scenario("import", "picker success", || {
        picker::successful_pickers_import_and_allow_retry(&fixture);
    });

    // NOTE: the compression host suite shares this thread-affine Slint event loop.
    crate::compression::tests::run_all();
}
