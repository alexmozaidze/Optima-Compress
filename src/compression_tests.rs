use std::cell::RefCell;
use std::path::PathBuf;
use std::rc::Rc;
use std::time::{Duration, Instant};

use slint::{ComponentHandle, Model, ModelRc, VecModel};

use crate::compression::{Compressor, connect_compression};
use crate::test_support::{
    TestDirectory, write_compression_video, write_compression_video_with_two_audio_tracks,
};
use crate::{AppWindow, AudioTrack, ClipData, ClipState, EncodingOptions};

fn test_ui() -> AppWindow {
    crate::test_support::initialize_test_ui();
    let ui = AppWindow::new().expect("create test window");
    ui.show().expect("show test window");
    ui
}

fn options(target_size: &str) -> EncodingOptions {
    EncodingOptions {
        codec: 0,
        frame_rate: 2,
        custom_frame_rate: "60".into(),
        size: 3,
        custom_size: target_size.into(),
        resolution: 3,
        custom_width: "16".into(),
        custom_height: "16".into(),
    }
}

fn clip(source: PathBuf, selected: bool, target_size: &str) -> ClipData {
    let file_name = source.file_name().unwrap().to_string_lossy().into_owned();
    ClipData {
        file_name: file_name.into(),
        source_path: source.to_string_lossy().into_owned().into(),
        output_path: "".into(),
        metadata: "".into(),
        state: ClipState::Waiting,
        progress: 0.0,
        selected,
        audio_tracks: ModelRc::new(VecModel::from(vec![
            AudioTrack {
                name: "Audio 1".into(),
                info: "Vorbis · Mono · 44.1 kHz".into(),
                enabled: false,
                stream_index: 0,
            },
            AudioTrack {
                name: "Audio 2".into(),
                info: "Vorbis · Stereo · 48 kHz".into(),
                enabled: true,
                stream_index: 1,
            },
        ])),
        options: options(target_size),
    }
}

fn set_clips(ui: &AppWindow, clips: Vec<ClipData>) {
    ui.set_clips(ModelRc::new(VecModel::from(clips)));
}

fn run_until(
    ui: &AppWindow,
    description: &str,
    condition: impl FnMut(&AppWindow) -> bool + 'static,
) {
    let condition = Rc::new(RefCell::new(
        Box::new(condition) as Box<dyn FnMut(&AppWindow) -> bool>
    ));
    let timer = slint::Timer::default();
    let handle = ui.as_weak();
    let check = condition.clone();
    let deadline = Instant::now() + Duration::from_secs(30);
    timer.start(
        slint::TimerMode::Repeated,
        Duration::from_millis(10),
        move || {
            let ui = handle.unwrap();
            if check.borrow_mut()(&ui) || Instant::now() >= deadline {
                slint::quit_event_loop().expect("quit compression test event loop");
            }
        },
    );
    slint::run_event_loop().expect("run compression test event loop");
    timer.stop();
    assert!(
        condition.borrow_mut()(ui),
        "{description} did not finish before the deadline; clips={:?}, message={}, counts={:?}",
        ui.get_clips()
            .iter()
            .map(|clip| {
                (
                    clip.state,
                    clip.progress,
                    clip.selected,
                    clip.output_path.to_string(),
                )
            })
            .collect::<Vec<_>>(),
        ui.get_import_message(),
        (
            ui.get_selected_count(),
            ui.get_selected_waiting_count(),
            ui.get_selected_compressing_count(),
            ui.get_selected_finished_count(),
        ),
    );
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

fn host_encode_finishes_and_refreshes_selection_action_counts() {
    let directory = TestDirectory::new("compression-host-success");
    let source = directory.file("selected.mkv");
    write_compression_video_with_two_audio_tracks(&source);
    let ui = test_ui();
    set_clips(&ui, vec![clip(source, true, "1")]);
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

fn duplicate_source_rows_keep_the_unqueued_row_waiting() {
    let directory = TestDirectory::new("compression-duplicate-source");
    let source = directory.file("shared.mkv");
    write_compression_video(&source);
    let ui = test_ui();
    let mut first = clip(source.clone(), true, "1");
    first.audio_tracks = ModelRc::new(VecModel::from(Vec::new()));
    let mut second = clip(source, true, "2");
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
    run_for(&ui, Duration::from_millis(100));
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

fn deleting_an_earlier_duplicate_still_records_the_output() {
    let directory = TestDirectory::new("compression-delete-earlier-duplicate");
    let source = directory.file("shared.mkv");
    write_compression_video(&source);
    let ui = test_ui();
    let mut finished = clip(source.clone(), false, "1");
    finished.state = ClipState::Finished;
    finished.progress = 1.0;
    finished.output_path = "old.mp4".into();
    finished.audio_tracks = ModelRc::new(VecModel::from(Vec::new()));
    let mut waiting = clip(source.clone(), true, "1");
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

fn deleting_an_earlier_duplicate_keeps_the_job_on_the_real_row() {
    let directory = TestDirectory::new("compression-delete-earlier-three");
    let source = directory.file("shared.mkv");
    write_compression_video(&source);
    let ui = test_ui();
    let mut first = clip(source.clone(), false, "1");
    first.audio_tracks = ModelRc::new(VecModel::from(Vec::new()));
    let mut second = clip(source.clone(), true, "1");
    second.audio_tracks = ModelRc::new(VecModel::from(Vec::new()));
    let mut third = clip(source.clone(), false, "1");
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

fn cancelling_after_an_earlier_duplicate_deletion_stops_the_job() {
    let directory = TestDirectory::new("compression-cancel-after-shift");
    let source = directory.file("shared.mkv");
    write_compression_video(&source);
    let ui = test_ui();
    let mut first = clip(source.clone(), false, "1");
    first.audio_tracks = ModelRc::new(VecModel::from(Vec::new()));
    let mut second = clip(source.clone(), true, "1");
    second.audio_tracks = ModelRc::new(VecModel::from(Vec::new()));
    let mut third = clip(source.clone(), false, "1");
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

fn a_refused_duplicate_after_a_deletion_stays_waiting() {
    let directory = TestDirectory::new("compression-refused-after-delete");
    let source = directory.file("shared.mkv");
    write_compression_video(&source);
    let ui = test_ui();
    let mut first = clip(source.clone(), false, "1");
    first.audio_tracks = ModelRc::new(VecModel::from(Vec::new()));
    let mut second = clip(source.clone(), true, "1");
    second.audio_tracks = ModelRc::new(VecModel::from(Vec::new()));
    let mut third = clip(source.clone(), false, "1");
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
    run_for(&ui, Duration::from_millis(100));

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

fn deleting_a_waiting_duplicate_lets_the_running_job_finish() {
    let directory = TestDirectory::new("compression-delete-duplicate");
    let source = directory.file("shared.mkv");
    write_compression_video(&source);
    let ui = test_ui();
    let mut first = clip(source.clone(), true, "1");
    first.audio_tracks = ModelRc::new(VecModel::from(Vec::new()));
    let mut second = clip(source.clone(), true, "1");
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

fn cancel_and_delete_stop_workers_and_ignore_stale_progress() {
    let directory = TestDirectory::new("compression-host-cancel");
    let source = directory.file("long.mkv");
    write_compression_video(&source);
    let ui = test_ui();
    let mut long_clip = clip(source.clone(), true, "1");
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
    let mut replacement = clip(source, false, "1");
    replacement.audio_tracks = ModelRc::new(VecModel::from(Vec::new()));
    set_clips(&ui, vec![replacement]);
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

fn host_encode_errors_return_the_clip_to_waiting_with_feedback() {
    let directory = TestDirectory::new("compression-host-error");
    let source = directory.file("selected.mkv");
    write_compression_video_with_two_audio_tracks(&source);
    let ui = test_ui();
    set_clips(&ui, vec![clip(source, true, "0.000001")]);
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

#[test]
fn stop_job_keeps_a_finalized_output_that_was_not_polled() {
    let directory = TestDirectory::new("compression-shutdown-finalized");
    let output = directory.file("finished.mp4");
    std::fs::write(&output, b"encoded output").expect("write finalized output");
    let control = super::JobControl {
        cancel: std::sync::atomic::AtomicBool::new(false),
        completed_output: std::sync::Mutex::new(Some(output.clone())),
    };

    super::worker::stop_job(&control);

    assert!(control.cancel.load(std::sync::atomic::Ordering::Relaxed));
    assert!(
        output.exists(),
        "shutdown must not delete an output the worker already finalized"
    );
}

#[test]
fn cancelling_a_finalized_job_removes_its_unaccepted_output() {
    let directory = TestDirectory::new("compression-finalize-cancel");
    let output = directory.file("finalized.mp4");
    std::fs::write(&output, b"encoded output").expect("write finalized output");
    let control = super::JobControl {
        cancel: std::sync::atomic::AtomicBool::new(false),
        completed_output: std::sync::Mutex::new(Some(output.clone())),
    };

    super::cancel_job(&control);

    assert!(control.cancel.load(std::sync::atomic::Ordering::Relaxed));
    assert!(
        !output.exists(),
        "cancel must remove an output the UI never accepted"
    );
}

pub(crate) fn run_all() {
    host_encode_finishes_and_refreshes_selection_action_counts();
    duplicate_source_rows_keep_the_unqueued_row_waiting();
    deleting_a_waiting_duplicate_lets_the_running_job_finish();
    deleting_an_earlier_duplicate_still_records_the_output();
    deleting_an_earlier_duplicate_keeps_the_job_on_the_real_row();
    cancelling_after_an_earlier_duplicate_deletion_stops_the_job();
    a_refused_duplicate_after_a_deletion_stays_waiting();
    cancel_and_delete_stop_workers_and_ignore_stale_progress();
    host_encode_errors_return_the_clip_to_waiting_with_feedback();
}
