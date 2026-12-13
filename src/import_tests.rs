use std::path::Path;

use slint::winit_030::winit;
use slint::{ComponentHandle, DataTransfer};

use crate::AppWindow;
use crate::ClipState;
use crate::clip_view::size_label;
use crate::drag_drop::{DropAction, apply_drop_action, connect, handle_drop_event};
use crate::import::Importer;
#[cfg(target_os = "linux")]
use crate::picker::{PickerError, connect_with_opener, poll_picker};
use crate::test_support::{TestDirectory, write_video, write_video_with_two_audio_tracks};
use slint::{Model, ModelRc, VecModel};
use std::rc::Rc;

fn wait_for_import(ui: &AppWindow) {
    let timer = slint::Timer::default();
    let handle = ui.as_weak();
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(20);
    timer.start(
        slint::TimerMode::Repeated,
        std::time::Duration::from_millis(10),
        move || {
            if !handle.unwrap().get_importing() || std::time::Instant::now() >= deadline {
                slint::quit_event_loop().expect("quit test event loop");
            }
        },
    );
    slint::run_event_loop().expect("run import event loop");
    timer.stop();
    assert!(
        !ui.get_importing(),
        "Import did not finish before the deadline"
    );
}

fn wait_for_clip_count(ui: &AppWindow, expected: usize) {
    let timer = slint::Timer::default();
    let handle = ui.as_weak();
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(20);
    timer.start(
        slint::TimerMode::Repeated,
        std::time::Duration::from_millis(10),
        move || {
            if handle.unwrap().get_clips().row_count() >= expected
                || std::time::Instant::now() >= deadline
            {
                slint::quit_event_loop().expect("quit test event loop");
            }
        },
    );
    slint::run_event_loop().expect("run picker event loop");
    timer.stop();
    assert_eq!(ui.get_clips().row_count(), expected);
}

#[cfg(target_os = "linux")]
fn picker_callback_imports_successful_results_and_allows_retry(
    ui: &AppWindow,
    importer: &Importer,
) {
    use std::cell::RefCell;
    use std::collections::VecDeque;
    use std::sync::mpsc;

    let directory = TestDirectory::new("picker-success");
    let first_video = directory.file("first.mkv");
    let second_video = directory.file("second.mkv");
    write_video(&first_video);
    write_video(&second_video);
    let initial_clip_count = ui.get_clips().row_count();

    let (first_sender, first_receiver) = mpsc::channel();
    let (second_sender, second_receiver) = mpsc::channel();
    let receivers = Rc::new(RefCell::new(VecDeque::from([
        first_receiver,
        second_receiver,
    ])));
    let opener_receivers = receivers.clone();
    connect_with_opener(ui, importer, move || {
        opener_receivers
            .borrow_mut()
            .pop_front()
            .ok_or_else(|| std::io::Error::other("No picker receiver"))
    });

    ui.invoke_add_videos_requested();
    first_sender
        .send(Ok(Some(vec![first_video.clone()])))
        .expect("deliver first picker result");
    wait_for_clip_count(ui, initial_clip_count + 1);
    assert!(!ui.get_importing());
    assert_eq!(
        ui.get_clips()
            .row_data(initial_clip_count)
            .unwrap()
            .source_path,
        first_video.to_string_lossy().as_ref()
    );

    ui.invoke_add_videos_requested();
    second_sender
        .send(Ok(Some(vec![second_video.clone()])))
        .expect("deliver second picker result");
    wait_for_clip_count(ui, initial_clip_count + 2);
    assert!(!ui.get_importing());
    assert_eq!(
        ui.get_clips()
            .row_data(initial_clip_count + 1)
            .unwrap()
            .source_path,
        second_video.to_string_lossy().as_ref()
    );
}

#[cfg(target_os = "linux")]
fn picker_results_recover_from_disconnection_and_import_selected_files(
    ui: &AppWindow,
    importer: &Importer,
    video: &Path,
) {
    use std::cell::RefCell;
    use std::sync::mpsc;

    let (sender, receiver) = mpsc::channel();
    let pending = RefCell::new(Some(receiver));
    let timer = slint::Timer::default();
    timer.start(
        slint::TimerMode::Repeated,
        std::time::Duration::from_millis(100),
        || {},
    );
    ui.set_import_message("Previous rejection.".into());

    poll_picker(ui, importer, &pending, &timer);
    assert!(pending.borrow().is_some());
    assert!(timer.running());
    assert_eq!(ui.get_import_message(), "Previous rejection.");

    drop(sender);
    poll_picker(ui, importer, &pending, &timer);
    assert!(pending.borrow().is_none());
    assert!(!timer.running());
    assert_eq!(
        ui.get_import_message(),
        "Previous rejection.\nFile chooser closed unexpectedly."
    );

    let (sender, receiver) = mpsc::channel();
    *pending.borrow_mut() = Some(receiver);
    timer.start(
        slint::TimerMode::Repeated,
        std::time::Duration::from_millis(100),
        || {},
    );
    sender.send(Ok(None)).expect("deliver cancelled chooser");
    poll_picker(ui, importer, &pending, &timer);
    assert!(pending.borrow().is_none());
    assert!(!timer.running());
    assert!(!ui.get_importing());
    assert_eq!(
        ui.get_import_message(),
        "Previous rejection.\nFile chooser closed unexpectedly."
    );

    let (sender, receiver) = mpsc::channel();
    *pending.borrow_mut() = Some(receiver);
    timer.start(
        slint::TimerMode::Repeated,
        std::time::Duration::from_millis(100),
        || {},
    );
    let failure = PickerError::Failed(ashpd::Error::NoResponse);
    let expected_message =
        format!("Previous rejection.\nFile chooser closed unexpectedly.\n{failure}");
    sender
        .send(Err(failure))
        .expect("deliver chooser failure");
    poll_picker(ui, importer, &pending, &timer);
    assert!(pending.borrow().is_none());
    assert!(!timer.running());
    assert_eq!(ui.get_import_message(), expected_message);

    let initial_clip_count = ui.get_clips().row_count();
    let (sender, receiver) = mpsc::channel();
    *pending.borrow_mut() = Some(receiver);
    timer.start(
        slint::TimerMode::Repeated,
        std::time::Duration::from_millis(100),
        || {},
    );
    sender
        .send(Ok(Some(vec![video.to_path_buf()])))
        .expect("deliver picked video");
    poll_picker(ui, importer, &pending, &timer);
    assert!(pending.borrow().is_none());
    assert!(!timer.running());
    assert!(
        ui.get_importing(),
        "A completed picker must forward its selected files to the importer"
    );
    wait_for_import(ui);
    assert_eq!(ui.get_clips().row_count(), initial_clip_count + 1);
    assert_eq!(
        ui.get_clips()
            .row_data(initial_clip_count)
            .unwrap()
            .source_path,
        video.to_str().expect("UTF-8 fixture path")
    );
}

#[test]
fn imports_validate_off_thread_preserve_edits_and_report_rejections() {
    let _gst = crate::test_support::lock_gst_tests();
    crate::test_support::initialize_test_ui();
    let directory = TestDirectory::new("import");
    let video = directory.file("game.mkv");
    let text = directory.file("not-a-video.mp4");
    write_video_with_two_audio_tracks(&video);
    std::fs::write(&text, b"This is not a video.").expect("write non-video fixture");
    let ui = AppWindow::new().expect("create test window");
    let importer = Importer::new(&ui).expect("create test importer");
    connect(&ui, &importer);
    ui.set_file_drag_active(true);
    apply_drop_action(&ui, DropAction::Drop(Vec::new()), &importer);
    assert!(!ui.get_file_drag_active());
    handle_drop_event(
        &ui,
        &winit::event::WindowEvent::HoveredFile(video.clone()),
        &importer,
    );
    assert!(
        ui.get_file_drag_active(),
        "Hovering a file must show the drop overlay"
    );
    handle_drop_event(
        &ui,
        &winit::event::WindowEvent::HoveredFileCancelled,
        &importer,
    );
    assert!(
        !ui.get_file_drag_active(),
        "Cancelling a hover must hide the drop overlay"
    );
    let mut transfer = DataTransfer::default();
    transfer.set_file_paths([&video, &text]);
    ui.invoke_files_dropped(transfer);
    assert!(ui.get_importing());
    assert_eq!(
        ui.get_clips().row_count(),
        0,
        "Discovery must not run synchronously"
    );
    handle_drop_event(
        &ui,
        &winit::event::WindowEvent::HoveredFile(video.clone()),
        &importer,
    );
    assert!(ui.get_file_drag_active());
    handle_drop_event(
        &ui,
        &winit::event::WindowEvent::DroppedFile(video.clone()),
        &importer,
    );
    assert!(
        !ui.get_file_drag_active(),
        "Dropping a file must hide the drop overlay"
    );
    wait_for_import(&ui);
    assert_eq!(
        ui.get_clips().row_count(),
        2,
        "Consecutive drop events must all be imported"
    );
    let clip = ui.get_clips().row_data(0).unwrap();
    assert_eq!(clip.file_name, "game.mkv");
    assert_eq!(clip.source_path, video.to_string_lossy().as_ref());
    assert_eq!(
        clip.metadata,
        size_label(std::fs::metadata(&video).unwrap().len())
    );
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

    handle_drop_event(
        &ui,
        &winit::event::WindowEvent::DroppedFile(video.clone()),
        &importer,
    );
    let mut edited = clip;
    edited.options.codec = 1;
    let model = Rc::new(VecModel::from(vec![edited]));
    ui.set_clips(ModelRc::from(model.clone()));
    wait_for_import(&ui);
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

    handle_drop_event(
        &ui,
        &winit::event::WindowEvent::DroppedFile(text),
        &importer,
    );
    wait_for_import(&ui);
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

    #[cfg(target_os = "linux")]
    picker_results_recover_from_disconnection_and_import_selected_files(&ui, &importer, &video);
    #[cfg(target_os = "linux")]
    picker_callback_imports_successful_results_and_allows_retry(&ui, &importer);

    // NOTE: the compression host suite shares this thread-affine Slint event loop.
    crate::compression::tests::run_all();
}
