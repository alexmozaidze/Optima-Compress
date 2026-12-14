use std::path::PathBuf;
use std::time::Duration;

use slint::Model;

use super::{TestClip, clip, run_for, run_until, set_clips, test_ui};
use crate::ClipState;
use crate::compression::{Compressor, connect_compression};
use crate::test_support::{TestDirectory, write_compression_video_with_two_audio_tracks};

pub(super) fn host_encode_finishes_and_refreshes_selection_action_counts() {
    let directory = TestDirectory::new("compression-host-success");
    let source = directory.file("selected.mkv");
    write_compression_video_with_two_audio_tracks(&source);
    let ui = test_ui();
    set_clips(
        &ui,
        vec![clip(TestClip {
            source,
            selected: true,
            target_size: "1",
        })],
    );
    let output_directory = directory.file("output");
    let mut compressor = Compressor::new(&ui, output_directory.clone()).expect("create compressor");
    connect_compression(&ui, &compressor);

    ui.invoke_compress_requested();
    run_until(&ui, "finished host encode", |ui| {
        ui.get_clips().row_data(0).unwrap().state == ClipState::Finished
            && ui.get_selected_finished_count() == 1
    });

    let finished = ui.get_clips().row_data(0).unwrap();
    assert_eq!(finished.progress, 1.0);
    assert_eq!(
        finished.output_path,
        output_directory
            .join("selected.mp4")
            .to_string_lossy()
            .as_ref()
    );
    assert!(PathBuf::from(finished.output_path.as_str()).exists());
    assert_eq!(ui.get_selected_count(), 1);
    assert_eq!(ui.get_selected_waiting_count(), 0);
    assert_eq!(ui.get_selected_compressing_count(), 0);
    assert_eq!(ui.get_selected_finished_count(), 1);
    assert!(
        ui.get_import_message().is_empty(),
        "{}",
        ui.get_import_message()
    );
    run_for(&ui, Duration::from_millis(100));
    assert!(
        !compressor.timer.running(),
        "update polling must stop once no jobs remain"
    );

    compressor.shutdown();
}

pub(super) fn host_encode_errors_return_the_clip_to_waiting_with_feedback() {
    let directory = TestDirectory::new("compression-host-error");
    let source = directory.file("selected.mkv");
    write_compression_video_with_two_audio_tracks(&source);
    let ui = test_ui();
    set_clips(
        &ui,
        vec![clip(TestClip {
            source,
            selected: true,
            target_size: "0.000001",
        })],
    );
    let mut compressor = Compressor::new(&ui, directory.file("output")).expect("create compressor");
    connect_compression(&ui, &compressor);

    ui.invoke_compress_requested();
    run_until(&ui, "user-facing compression error", |ui| {
        !ui.get_import_message().is_empty()
            && ui.get_clips().row_data(0).unwrap().state == ClipState::Waiting
            && ui.get_selected_waiting_count() == 1
    });

    let clip = ui.get_clips().row_data(0).unwrap();
    assert_eq!(clip.state, ClipState::Waiting);
    assert_eq!(clip.progress, 0.0);
    assert_eq!(ui.get_selected_waiting_count(), 1);
    assert_eq!(ui.get_selected_compressing_count(), 0);
    assert!(ui.get_import_message().contains("target size is too small"));

    compressor.shutdown();
}
