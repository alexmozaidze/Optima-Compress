use slint::{Model, ModelRc, VecModel};

use super::{TestClip, clip, run_until, set_clips, test_ui};
use crate::ClipState;
use crate::compression::{Compressor, connect_compression};
use crate::test_support::{TestDirectory, write_compression_video};

pub(super) fn deleting_an_earlier_duplicate_still_records_the_output() {
    let directory = TestDirectory::new("compression-delete-earlier-duplicate");
    let source = directory.file("shared.mkv");
    write_compression_video(&source);
    let ui = test_ui();
    let mut finished = clip(TestClip {
        source: source.clone(),
        selected: false,
        target_size: "1",
    });
    finished.state = ClipState::Finished;
    finished.progress = 1.0;
    finished.output_path = "old.mp4".into();
    finished.audio_tracks = ModelRc::new(VecModel::from(Vec::new()));
    let mut waiting = clip(TestClip {
        source: source.clone(),
        selected: true,
        target_size: "1",
    });
    waiting.audio_tracks = ModelRc::new(VecModel::from(Vec::new()));
    set_clips(&ui, vec![finished, waiting]);
    let output_directory = directory.file("output");
    let mut compressor = Compressor::new(&ui, output_directory.clone()).expect("create compressor");
    connect_compression(&ui, &compressor);

    ui.invoke_compress_requested();
    run_until(&ui, "second duplicate compressing", |ui| {
        ui.get_clips()
            .row_data(1)
            .is_some_and(|clip| clip.state == ClipState::Compressing && clip.progress > 0.0)
    });

    let clips = ui.get_clips();
    let mut earlier = clips.row_data(0).expect("earlier row");
    let mut queued = clips.row_data(1).expect("queued row");
    earlier.selected = true;
    queued.selected = false;
    set_clips(&ui, vec![earlier, queued.clone()]);
    ui.invoke_delete_requested();
    set_clips(&ui, vec![queued]);

    run_until(&ui, "surviving duplicate finished", |ui| {
        ui.get_clips()
            .row_data(0)
            .is_some_and(|clip| clip.state == ClipState::Finished && !clip.output_path.is_empty())
    });
    assert!(output_directory.join("shared.mp4").exists());
    compressor.shutdown();
}

pub(super) fn deleting_an_earlier_duplicate_keeps_the_job_on_the_real_row() {
    let directory = TestDirectory::new("compression-delete-earlier-three");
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
    let remaining = clips.row_data(2).expect("remaining row");
    earlier.selected = true;
    queued.selected = false;
    set_clips(&ui, vec![earlier, queued.clone(), remaining.clone()]);
    ui.invoke_delete_requested();
    set_clips(&ui, vec![queued, remaining]);

    run_until(&ui, "queued middle row finished", |ui| {
        ui.get_clips()
            .row_data(0)
            .is_some_and(|clip| clip.state == ClipState::Finished && !clip.output_path.is_empty())
    });
    let clips = ui.get_clips();
    assert_eq!(
        clips.row_data(1).expect("remaining row").state,
        ClipState::Waiting
    );
    assert!(
        clips
            .row_data(1)
            .expect("remaining row")
            .output_path
            .is_empty()
    );
    assert!(output_directory.join("shared.mp4").exists());
    compressor.shutdown();
}

pub(super) fn cancelling_after_an_earlier_duplicate_deletion_stops_the_job() {
    let directory = TestDirectory::new("compression-cancel-after-shift");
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
    let remaining = clips.row_data(2).expect("remaining row");
    earlier.selected = true;
    queued.selected = false;
    set_clips(&ui, vec![earlier, queued.clone(), remaining.clone()]);
    ui.invoke_delete_requested();
    queued.selected = true;
    set_clips(&ui, vec![queued, remaining]);

    ui.invoke_cancel_requested();
    run_until(&ui, "shifted job cancelled", |ui| {
        ui.get_clips()
            .row_data(0)
            .is_some_and(|clip| clip.state == ClipState::Waiting)
    });
    assert!(!output_directory.join("shared.mp4").exists());
    compressor.shutdown();
}
