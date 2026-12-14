// NOTE: one process-wide Slint platform forces every scenario here onto one shared event loop.

mod cancellation;
mod duplicate_deletion;
mod duplicates;
mod encode;

use std::path::PathBuf;
use std::time::Duration;

use slint::{ComponentHandle, ModelRc, VecModel};

use crate::test_support::{encoding_options, run_scenario, run_until};
use crate::{AppWindow, AudioTrack, ClipData, ClipState};

fn test_ui() -> AppWindow {
    crate::test_support::initialize_test_ui();
    let ui = AppWindow::new().expect("create test window");
    ui.show().expect("show test window");
    ui
}

pub(super) struct TestClip {
    pub(super) source: PathBuf,
    pub(super) selected: bool,
    pub(super) target_size: &'static str,
}

fn clip(spec: TestClip) -> ClipData {
    let file_name = spec
        .source
        .file_name()
        .expect("a test source needs a file name")
        .to_string_lossy()
        .into_owned();
    ClipData {
        file_name: file_name.into(),
        source_path: spec.source.to_string_lossy().into_owned().into(),
        output_path: "".into(),
        metadata: "".into(),
        state: ClipState::Waiting,
        progress: 0.0,
        selected: spec.selected,
        audio_tracks: ModelRc::new(VecModel::from(vec![
            AudioTrack {
                name: "Audio 1".into(),
                info: "Vorbis · Mono · 44.1 kHz".into(),
                enabled: false,
            },
            AudioTrack {
                name: "Audio 2".into(),
                info: "Vorbis · Stereo · 48 kHz".into(),
                enabled: true,
            },
        ])),
        options: encoding_options(spec.target_size),
    }
}

fn set_clips(ui: &AppWindow, clips: Vec<ClipData>) {
    ui.set_clips(ModelRc::new(VecModel::from(clips)));
}

fn run_for(ui: &AppWindow, duration: Duration) {
    let timer = slint::Timer::default();
    let handle = ui.as_weak();
    timer.start(slint::TimerMode::Repeated, duration, move || {
        handle.unwrap();
        slint::quit_event_loop().expect("quit compression delay");
    });
    slint::run_event_loop().expect("run compression delay");
    timer.stop();
}

pub(crate) fn run_all() {
    run_scenario(
        "compression",
        "host encode lifecycle",
        encode::host_encode_finishes_and_refreshes_selection_action_counts,
    );
    run_scenario(
        "compression",
        "host encode error",
        encode::host_encode_errors_return_the_clip_to_waiting_with_feedback,
    );
    run_scenario(
        "compression",
        "duplicate source rows",
        duplicates::duplicate_source_rows_keep_the_unqueued_row_waiting,
    );
    run_scenario(
        "compression",
        "duplicate deletion",
        duplicates::deleting_a_waiting_duplicate_lets_the_running_job_finish,
    );
    run_scenario(
        "compression",
        "refused duplicate after a deletion",
        duplicates::a_refused_duplicate_after_a_deletion_stays_waiting,
    );
    run_scenario(
        "compression",
        "earlier duplicate deletion",
        duplicate_deletion::deleting_an_earlier_duplicate_still_records_the_output,
    );
    run_scenario(
        "compression",
        "earlier duplicate deletion keeps the job row",
        duplicate_deletion::deleting_an_earlier_duplicate_keeps_the_job_on_the_real_row,
    );
    run_scenario(
        "compression",
        "cancel after an earlier duplicate deletion",
        duplicate_deletion::cancelling_after_an_earlier_duplicate_deletion_stops_the_job,
    );
    run_scenario(
        "compression",
        "cancel and delete",
        cancellation::cancel_and_delete_stop_workers_and_ignore_stale_progress,
    );
}
