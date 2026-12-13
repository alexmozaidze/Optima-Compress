use std::rc::Rc;

use slint::winit_030::winit;
use slint::{DataTransfer, Model, ModelRc, VecModel};

use super::{ImportFixture, wait_for_import};
use crate::ClipState;
use crate::drag_drop::{DropAction, apply_drop_action, handle_drop_event};

pub(super) fn overlay_tracks_hover_and_cancel(fixture: &ImportFixture) {
    let ui = &fixture.ui;
    let importer = &fixture.importer;

    ui.set_file_drag_active(true);
    apply_drop_action(ui, DropAction::Drop(Vec::new()), importer);
    assert!(
        !ui.get_file_drag_active(),
        "An empty drop must hide the drop overlay"
    );
    handle_drop_event(
        ui,
        &winit::event::WindowEvent::HoveredFile(fixture.video.clone()),
        importer,
    );
    assert!(
        ui.get_file_drag_active(),
        "Hovering a file must show the drop overlay"
    );
    handle_drop_event(
        ui,
        &winit::event::WindowEvent::HoveredFileCancelled,
        importer,
    );
    assert!(
        !ui.get_file_drag_active(),
        "Cancelling a hover must hide the drop overlay"
    );
}

pub(super) fn dropped_files_import_off_thread_with_track_metadata(fixture: &ImportFixture) {
    let ui = &fixture.ui;
    let importer = &fixture.importer;
    let mut transfer = DataTransfer::default();
    transfer.set_file_paths([&fixture.video, &fixture.text]);
    ui.invoke_files_dropped(transfer);
    assert!(ui.get_importing());
    assert_eq!(
        ui.get_clips().row_count(),
        0,
        "Discovery must not run synchronously"
    );
    handle_drop_event(
        ui,
        &winit::event::WindowEvent::HoveredFile(fixture.video.clone()),
        importer,
    );
    assert!(ui.get_file_drag_active());
    handle_drop_event(
        ui,
        &winit::event::WindowEvent::DroppedFile(fixture.video.clone()),
        importer,
    );
    assert!(
        !ui.get_file_drag_active(),
        "Dropping a file must hide the drop overlay"
    );
    wait_for_import(ui);
    assert_eq!(
        ui.get_clips().row_count(),
        2,
        "Consecutive drop events must all be imported"
    );

    let clip = ui.get_clips().row_data(0).unwrap();
    assert_eq!(clip.file_name, "game.mkv");
    assert_eq!(clip.source_path, fixture.video.to_string_lossy().as_ref());
    assert_eq!(clip.metadata, "32 KB");
    assert!(!clip.selected);
    assert_eq!(clip.output_path, "");
    assert_eq!(clip.state, ClipState::Waiting);
    assert_eq!(clip.progress, 0.0);
    assert_eq!(clip.audio_tracks.row_count(), 2);
    let first_audio = clip.audio_tracks.row_data(0).unwrap();
    assert_eq!(first_audio.name, "Audio 1");
    assert!(first_audio.info.contains("Vorbis"), "{first_audio:?}");
    assert!(first_audio.info.contains("44.1 kHz"), "{first_audio:?}");
    assert!(first_audio.enabled);
    assert_eq!(first_audio.stream_index, 0);
    let second_audio = clip.audio_tracks.row_data(1).unwrap();
    assert_eq!(second_audio.name, "Audio 2");
    assert!(second_audio.info.contains("Vorbis"), "{second_audio:?}");
    assert!(second_audio.info.contains("48 kHz"), "{second_audio:?}");
    assert!(!second_audio.enabled);
    assert_eq!(second_audio.stream_index, 1);
    assert_eq!(clip.options, ui.get_default_options());
    assert!(ui.get_import_message().contains("not-a-video.mp4"));
}

pub(super) fn imports_extend_the_callers_model_and_keep_edits(fixture: &ImportFixture) {
    let ui = &fixture.ui;
    let importer = &fixture.importer;
    handle_drop_event(
        ui,
        &winit::event::WindowEvent::DroppedFile(fixture.video.clone()),
        importer,
    );
    let mut edited = ui.get_clips().row_data(0).unwrap();
    edited.options.codec = 1;
    let model = Rc::new(VecModel::from(vec![edited]));
    ui.set_clips(ModelRc::from(model.clone()));
    wait_for_import(ui);
    assert_eq!(
        model.row_count(),
        2,
        "Import must extend the caller's model instead of replacing it"
    );
    assert_eq!(model.row_data(0).unwrap().options.codec, 1);
    assert_eq!(model.row_data(1).unwrap().options, ui.get_default_options());
    assert_eq!(ui.get_clips().row_count(), 2);
    assert!(
        ui.get_import_message().is_empty(),
        "A successful import clears previous rejections"
    );
}

pub(super) fn rejected_files_report_feedback_without_adding_clips(fixture: &ImportFixture) {
    let ui = &fixture.ui;
    let importer = &fixture.importer;
    handle_drop_event(
        ui,
        &winit::event::WindowEvent::DroppedFile(fixture.text.clone()),
        importer,
    );
    wait_for_import(ui);
    assert_eq!(
        ui.get_clips().row_count(),
        2,
        "A rejected file must not become a clip"
    );
    let message = ui.get_import_message();
    assert!(!message.is_empty());
    importer.import_files(vec![]);
    assert!(!ui.get_importing());
    assert_eq!(
        ui.get_import_message(),
        message,
        "Cancelling the picker preserves feedback"
    );
}
