use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use slint::{Model, ModelRc, VecModel};

use super::{TestClip, clip, run_for, run_until, set_clips, test_ui};
use crate::ClipState;
use crate::compression::worker::{JobControl, cancel_discarding_output, cancel_keeping_output};
use crate::compression::{Compressor, connect_compression};
use crate::test_support::{TestDirectory, write_compression_video};

pub(super) fn cancel_and_delete_stop_workers_and_ignore_stale_progress() {
    let directory = TestDirectory::new("compression-host-cancel");
    let source = directory.file("long.mkv");
    write_compression_video(&source);
    let ui = test_ui();
    let mut long_clip = clip(TestClip {
        source: source.clone(),
        selected: true,
        target_size: "1",
    });
    long_clip.audio_tracks = ModelRc::new(VecModel::from(Vec::new()));
    set_clips(&ui, vec![long_clip]);
    let output_directory = directory.file("output");
    let mut compressor = Compressor::new(&ui, output_directory.clone()).expect("create compressor");
    connect_compression(&ui, &compressor);

    ui.invoke_compress_requested();
    run_until(&ui, "visible compression progress", |ui| {
        let clip = ui.get_clips().row_data(0).unwrap();
        clip.state == ClipState::Compressing && clip.progress > 0.0 && clip.progress < 1.0
    });
    ui.invoke_cancel_requested();
    run_until(&ui, "refreshed cancelled state", |ui| {
        ui.get_clips().row_data(0).unwrap().state == ClipState::Waiting
            && ui.get_selected_waiting_count() == 1
            && ui.get_selected_compressing_count() == 0
    });
    let cancelled = ui.get_clips().row_data(0).unwrap();
    assert_eq!(cancelled.state, ClipState::Waiting);
    assert_eq!(cancelled.progress, 0.0);
    assert_eq!(ui.get_selected_waiting_count(), 1);
    assert_eq!(ui.get_selected_compressing_count(), 0);

    ui.invoke_compress_requested();
    run_until(&ui, "progress after restart", |ui| {
        let clip = ui.get_clips().row_data(0).unwrap();
        clip.state == ClipState::Compressing && clip.progress > 0.0
    });
    ui.invoke_delete_requested();
    let mut replacement = clip(TestClip {
        source,
        selected: false,
        target_size: "1",
    });
    replacement.audio_tracks = ModelRc::new(VecModel::from(Vec::new()));
    set_clips(&ui, vec![replacement]);
    // NOTE: this wait is the assertion: an in-flight progress update must not reach the new row.
    run_for(&ui, Duration::from_millis(500));

    let replacement = ui.get_clips().row_data(0).unwrap();
    assert_eq!(replacement.state, ClipState::Waiting);
    assert_eq!(replacement.progress, 0.0);
    assert!(replacement.output_path.is_empty());
    assert!(!output_directory.join("long.mp4").exists());
    assert!(
        ui.get_import_message().is_empty(),
        "{}",
        ui.get_import_message()
    );

    compressor.shutdown();
}

#[test]
fn cancel_keeping_output_keeps_a_finalized_output_that_was_not_polled() {
    let directory = TestDirectory::new("compression-shutdown-finalized");
    let output = directory.file("finished.mp4");
    std::fs::write(&output, b"encoded output").expect("write finalized output");
    let control = JobControl {
        cancel: AtomicBool::new(false),
        completed_output: Mutex::new(Some(output.clone())),
    };

    cancel_keeping_output(&control);

    assert!(control.cancel.load(Ordering::Relaxed));
    assert!(
        output.exists(),
        "shutdown must not delete an output the worker already finalized"
    );
}

#[test]
fn cancel_discarding_output_removes_an_unaccepted_output() {
    let directory = TestDirectory::new("compression-finalize-cancel");
    let output = directory.file("finalized.mp4");
    std::fs::write(&output, b"encoded output").expect("write finalized output");
    let control = JobControl {
        cancel: AtomicBool::new(false),
        completed_output: Mutex::new(Some(output.clone())),
    };

    cancel_discarding_output(&control);

    assert!(control.cancel.load(Ordering::Relaxed));
    assert!(
        !output.exists(),
        "cancel must remove an output the UI never accepted"
    );
}
