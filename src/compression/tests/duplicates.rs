use slint::{Model, ModelRc, VecModel};

use super::{TestClip, clip, run_until, set_clips, test_ui};
use crate::compression::{Compressor, connect_compression};
use crate::test_support::{TestDirectory, write_compression_video};
use crate::{ClipData, ClipState};

pub(super) fn duplicate_source_rows_keep_the_unqueued_row_waiting() {
    let directory = TestDirectory::new("compression-duplicate-source");
    let source = directory.file("shared.mkv");
    write_compression_video(&source);
    let ui = test_ui();
    let mut first = clip(TestClip {
        source: source.clone(),
        selected: true,
        target_size: "1",
    });
    first.audio_tracks = ModelRc::new(VecModel::from(Vec::new()));
    let mut second = clip(TestClip {
        source,
        selected: true,
        target_size: "2",
    });
    second.audio_tracks = ModelRc::new(VecModel::from(Vec::new()));
    set_clips(&ui, vec![first, second]);
    let mut compressor = Compressor::new(&ui, directory.file("output")).expect("create compressor");
    connect_compression(&ui, &compressor);

    ui.invoke_compress_requested();

    run_until(&ui, "duplicate source settings warning", |ui| {
        ui.get_import_message()
            .contains("another row for this file is already queued")
    });
    run_until(&ui, "queued row compressing", |ui| {
        ui.get_clips()
            .row_data(0)
            .is_some_and(|clip| clip.state == ClipState::Compressing && clip.progress > 0.0)
    });
    assert_eq!(
        ui.get_clips().row_data(1).expect("duplicate row").state,
        ClipState::Waiting,
        "an unqueued duplicate must not show the queued job's progress"
    );
    ui.invoke_compress_requested();
    run_until(&ui, "already compressing warning", |ui| {
        ui.get_import_message()
            .contains("this file is already being compressed")
    });
    let clips = ui.get_clips();
    let model = clips
        .as_any()
        .downcast_ref::<VecModel<ClipData>>()
        .expect("vec model");
    let mut optimistic = model.row_data(1).expect("duplicate row");
    optimistic.state = ClipState::Compressing;
    model.set_row_data(1, optimistic);
    run_until(&ui, "refused duplicate reverted", |ui| {
        ui.get_clips().row_data(1).expect("duplicate row").state == ClipState::Waiting
    });
    assert_eq!(
        model.row_data(1).expect("duplicate row").state,
        ClipState::Waiting,
        "the host must undo the UI's optimistic state for a refused duplicate"
    );
    run_until(&ui, "queued row finished", |ui| {
        ui.get_clips()
            .row_data(0)
            .is_some_and(|clip| clip.state == ClipState::Finished)
    });

    let clips = ui.get_clips();
    let queued = clips.row_data(0).expect("queued row");
    let duplicate = clips.row_data(1).expect("duplicate row");
    assert_eq!(queued.state, ClipState::Finished);
    assert!(!queued.output_path.is_empty());
    assert_eq!(duplicate.state, ClipState::Waiting);
    assert_eq!(duplicate.progress, 0.0);
    assert!(duplicate.output_path.is_empty());
    assert_eq!(ui.get_selected_finished_count(), 1);
    assert_eq!(ui.get_selected_waiting_count(), 1);
    let first_output = queued.output_path.clone();

    ui.invoke_compress_requested();
    run_until(&ui, "duplicate row recompressed", |ui| {
        ui.get_clips()
            .row_data(1)
            .is_some_and(|clip| clip.state == ClipState::Finished)
    });

    let clips = ui.get_clips();
    let first = clips.row_data(0).expect("first row");
    let second = clips.row_data(1).expect("second row");
    assert_eq!(first.output_path, first_output);
    assert_ne!(first.output_path, second.output_path);
    compressor.shutdown();
}

pub(super) fn deleting_a_waiting_duplicate_lets_the_running_job_finish() {
    let directory = TestDirectory::new("compression-delete-duplicate");
    let source = directory.file("shared.mkv");
    write_compression_video(&source);
    let ui = test_ui();
    let mut first = clip(TestClip {
        source: source.clone(),
        selected: true,
        target_size: "1",
    });
    first.audio_tracks = ModelRc::new(VecModel::from(Vec::new()));
    let mut second = clip(TestClip {
        source: source.clone(),
        selected: true,
        target_size: "1",
    });
    second.audio_tracks = ModelRc::new(VecModel::from(Vec::new()));
    set_clips(&ui, vec![first, second]);
    let output_directory = directory.file("output");
    let mut compressor = Compressor::new(&ui, output_directory.clone()).expect("create compressor");
    connect_compression(&ui, &compressor);

    ui.invoke_compress_requested();
    run_until(&ui, "first duplicate compressing", |ui| {
        ui.get_clips()
            .row_data(0)
            .is_some_and(|clip| clip.state == ClipState::Compressing && clip.progress > 0.0)
    });

    let clips = ui.get_clips();
    let mut queued = clips.row_data(0).expect("queued row");
    let mut duplicate = clips.row_data(1).expect("duplicate row");
    queued.selected = false;
    duplicate.selected = true;
    set_clips(&ui, vec![queued.clone(), duplicate]);
    ui.invoke_delete_requested();
    queued.selected = true;
    set_clips(&ui, vec![queued]);

    run_until(&ui, "queued row finishes after sibling deletion", |ui| {
        ui.get_clips()
            .row_data(0)
            .is_some_and(|clip| clip.state == ClipState::Finished)
    });
    assert!(output_directory.join("shared.mp4").exists());
    compressor.shutdown();
}

pub(super) fn a_refused_duplicate_after_a_deletion_stays_waiting() {
    let directory = TestDirectory::new("compression-refused-after-delete");
    let source = directory.file("shared.mkv");
    write_compression_video(&source);
    let ui = test_ui();
    let mut first = clip(TestClip {
        source: source.clone(),
        selected: false,
        target_size: "1",
    });
    first.audio_tracks = ModelRc::new(VecModel::from(Vec::new()));
    let mut second = clip(TestClip {
        source: source.clone(),
        selected: true,
        target_size: "1",
    });
    second.audio_tracks = ModelRc::new(VecModel::from(Vec::new()));
    let mut third = clip(TestClip {
        source: source.clone(),
        selected: false,
        target_size: "1",
    });
    third.audio_tracks = ModelRc::new(VecModel::from(Vec::new()));
    set_clips(&ui, vec![first, second, third]);
    let output_directory = directory.file("output");
    let mut compressor = Compressor::new(&ui, output_directory.clone()).expect("create compressor");
    connect_compression(&ui, &compressor);

    ui.invoke_compress_requested();
    run_until(&ui, "middle duplicate compressing", |ui| {
        ui.get_clips()
            .row_data(1)
            .is_some_and(|clip| clip.state == ClipState::Compressing && clip.progress > 0.0)
    });

    let clips = ui.get_clips();
    let mut earlier = clips.row_data(0).expect("earlier row");
    let mut queued = clips.row_data(1).expect("queued row");
    let third = clips.row_data(2).expect("third row");
    earlier.selected = true;
    queued.selected = false;
    set_clips(&ui, vec![earlier, queued.clone(), third.clone()]);
    ui.invoke_delete_requested();
    set_clips(&ui, vec![queued, third]);

    let clips = ui.get_clips();
    let mut queued = clips.row_data(0).expect("queued row");
    let mut refused = clips.row_data(1).expect("refused row");
    queued.selected = false;
    refused.selected = true;
    set_clips(&ui, vec![queued, refused.clone()]);
    ui.invoke_compress_requested();
    let clips = ui.get_clips();
    let model = clips
        .as_any()
        .downcast_ref::<VecModel<ClipData>>()
        .expect("vec model");
    let mut optimistic = model.row_data(1).expect("refused row");
    optimistic.state = ClipState::Compressing;
    model.set_row_data(1, optimistic);
    run_until(&ui, "refused duplicate reverted", |ui| {
        ui.get_clips().row_data(1).expect("refused row").state == ClipState::Waiting
    });

    let clips = ui.get_clips();
    assert!(
        matches!(
            clips.row_data(0).expect("queued row").state,
            ClipState::Compressing | ClipState::Finished
        ),
        "the real job row must keep the job"
    );
    assert_eq!(
        clips.row_data(1).expect("refused row").state,
        ClipState::Waiting,
        "the refused duplicate must settle to Waiting"
    );
    run_until(&ui, "queued row finished after refusal", |ui| {
        ui.get_clips()
            .row_data(0)
            .is_some_and(|clip| clip.state == ClipState::Finished && !clip.output_path.is_empty())
    });
    let clips = ui.get_clips();
    assert_eq!(
        clips.row_data(1).expect("refused row").state,
        ClipState::Waiting
    );
    assert!(
        clips
            .row_data(1)
            .expect("refused row")
            .output_path
            .is_empty()
    );
    assert!(output_directory.join("shared.mp4").exists());
    compressor.shutdown();
}
