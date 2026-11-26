// NOTE: no console window for Windows release builds started from a file manager. Ignored elsewhere.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use std::error::Error;
use std::path::{Path, PathBuf};

use slint::winit_030::{EventResult, WinitWindowAccessor, winit};
use slint::{DataTransfer, SharedString};

use import::Importer;

slint::include_modules!();

#[cfg_attr(feature = "demo-clips", allow(dead_code))]
mod compress;
#[cfg_attr(feature = "demo-clips", allow(dead_code))]
mod compression;
mod import;
mod media;

#[cfg(test)]
mod test_support;

#[cfg(test)]
mod import_tests;

#[cfg(feature = "demo-clips")]
mod demo_clips;

fn size_label(bytes: u64) -> SharedString {
    const KILOBYTE: u64 = 1024;
    const MEGABYTE: u64 = KILOBYTE * 1024;
    // NOTE: compare rounded values so 1048575 bytes reads as 1 MB, not 1024 KB.
    if bytes >= MEGABYTE - KILOBYTE / 2 {
        format!("{:.0} MB", bytes as f64 / MEGABYTE as f64).into()
    } else if bytes >= KILOBYTE {
        format!("{:.0} KB", bytes as f64 / KILOBYTE as f64).into()
    } else {
        format!("{bytes} B").into()
    }
}

fn imported_paths(transfer: &DataTransfer) -> Vec<PathBuf> {
    transfer
        .file_paths()
        .into_iter()
        .flatten()
        .map(Path::to_path_buf)
        .collect()
}

#[derive(Debug)]
enum DropAction {
    Hover,
    Cancel,
    Drop(Vec<PathBuf>),
}

#[cfg(target_os = "linux")]
thread_local! {
    static WAYLAND_DROP: std::cell::RefCell<Option<(limn_dnd::FileDnd, slint::Weak<AppWindow>, Importer)>> =
        const { std::cell::RefCell::new(None) };
    static WAYLAND_DROP_TRIED: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

#[cfg(target_os = "linux")]
fn attach_wayland_drop(window: &slint::Window, ui: &AppWindow, importer: &Importer) {
    let already_tried = WAYLAND_DROP_TRIED.with(|tried| tried.replace(true));
    if already_tried {
        return;
    }
    let attached = window.with_winit_window(|winit_window| {
        limn_dnd::FileDnd::attach(winit_window, || {
            let _ = slint::invoke_from_event_loop(poll_wayland_drop);
        })
    });
    let Some(Some(file_dnd)) = attached else {
        return;
    };
    WAYLAND_DROP.with_borrow_mut(|state| *state = Some((file_dnd, ui.as_weak(), importer.clone())));
}

#[cfg(target_os = "linux")]
fn poll_wayland_drop() {
    let events = WAYLAND_DROP.with_borrow(|state| {
        state
            .as_ref()
            .map(|(file_dnd, _, _)| file_dnd.poll())
            .unwrap_or_default()
    });
    let Some((ui, importer)) = WAYLAND_DROP.with_borrow(|state| {
        state
            .as_ref()
            .and_then(|(_, ui, importer)| ui.upgrade().map(|ui| (ui, importer.clone())))
    }) else {
        return;
    };
    for event in events {
        apply_drop_action(&ui, wayland_drop_action(event), &importer);
    }
}

#[cfg(target_os = "linux")]
fn wayland_drop_action(event: limn_dnd::DndEvent) -> DropAction {
    match event {
        limn_dnd::DndEvent::Hovered { .. } => DropAction::Hover,
        limn_dnd::DndEvent::Left | limn_dnd::DndEvent::DragEnded => DropAction::Cancel,
        limn_dnd::DndEvent::Dropped { paths, .. } => DropAction::Drop(paths),
    }
}

fn winit_drop_action(event: &winit::event::WindowEvent) -> Option<DropAction> {
    match event {
        winit::event::WindowEvent::HoveredFile(_) => Some(DropAction::Hover),
        winit::event::WindowEvent::HoveredFileCancelled => Some(DropAction::Cancel),
        winit::event::WindowEvent::DroppedFile(path) => Some(DropAction::Drop(vec![path.clone()])),
        _ => None,
    }
}

fn apply_drop_action(ui: &AppWindow, action: DropAction, importer: &Importer) {
    match action {
        DropAction::Hover => ui.set_file_drag_active(true),
        DropAction::Cancel => ui.set_file_drag_active(false),
        DropAction::Drop(paths) => {
            ui.set_file_drag_active(false);
            importer.import_files(paths);
        }
    }
}

fn handle_drop_event(ui: &AppWindow, event: &winit::event::WindowEvent, importer: &Importer) {
    if let Some(action) = winit_drop_action(event) {
        apply_drop_action(ui, action, importer);
    }
}

fn connect_import(ui: &AppWindow, importer: &Importer) {
    let drop_importer = importer.clone();
    ui.on_files_dropped(move |transfer| {
        drop_importer.import_files(imported_paths(&transfer));
    });

    // NOTE: the winit backend never feeds DropArea, so file drops arrive as raw window events.
    let event_handle = ui.as_weak();
    let event_importer = importer.clone();
    ui.window().on_winit_window_event(move |window, event| {
        if let Some(ui) = event_handle.upgrade() {
            #[cfg(target_os = "linux")]
            attach_wayland_drop(window, &ui, &event_importer);
            handle_drop_event(&ui, event, &event_importer);
        }
        EventResult::Propagate
    });
}

#[cfg(target_os = "linux")]
type PickerResult = Result<Option<Vec<PathBuf>>, String>;

#[cfg(target_os = "linux")]
fn poll_picker(
    ui: &AppWindow,
    importer: &Importer,
    picker_receiver: &std::cell::RefCell<Option<std::sync::mpsc::Receiver<PickerResult>>>,
    timer: &slint::Timer,
) {
    use std::sync::mpsc::TryRecvError;

    let result = match picker_receiver
        .borrow()
        .as_ref()
        .map(|receiver| receiver.try_recv())
    {
        Some(Err(TryRecvError::Empty)) | None => return,
        Some(result) => result,
    };
    *picker_receiver.borrow_mut() = None;
    timer.stop();
    match result {
        Ok(Ok(Some(files))) => importer.import_files(files),
        Ok(Ok(None)) => {}
        Ok(Err(error)) => import::append_feedback_message(ui, error),
        Err(_) => import::append_feedback_message(ui, "File chooser closed unexpectedly.".into()),
    }
}

const VIDEO_EXTENSIONS: [&str; 6] = ["mp4", "mkv", "mov", "avi", "webm", "m4v"];

#[cfg(target_os = "linux")]
type PickerReceiver =
    std::rc::Rc<std::cell::RefCell<Option<std::sync::mpsc::Receiver<PickerResult>>>>;

#[cfg(target_os = "linux")]
fn classify_picker_error(error: ashpd::Error) -> Result<(), String> {
    match error {
        ashpd::Error::Response(ashpd::desktop::ResponseError::Cancelled) => Ok(()),
        error => Err(format!("The file chooser failed: {error}")),
    }
}

#[cfg(target_os = "linux")]
fn local_picker_paths(files: Vec<Option<PathBuf>>) -> Result<Option<Vec<PathBuf>>, String> {
    if files.is_empty() {
        return Ok(None);
    }
    let files = files
        .into_iter()
        .map(|path| path.ok_or_else(|| String::from("The selected files are not local paths.")))
        .collect::<Result<Vec<_>, _>>()?;
    Ok(Some(files))
}

#[cfg(target_os = "linux")]
fn pick_files_via_portal() -> PickerResult {
    use ashpd::desktop::file_chooser::{FileFilter, OpenFileRequest};

    let video_filter = VIDEO_EXTENSIONS
        .iter()
        .fold(FileFilter::new("Videos"), |filter, extension| {
            filter.glob(&format!("*.{extension}"))
        });
    let filters = [video_filter, FileFilter::new("All files").glob("*")];
    let request = pollster::block_on(
        OpenFileRequest::default()
            .multiple(true)
            .title("Choose videos")
            .filters(filters)
            .send(),
    )
    .map_err(|error| format!("Cannot open the file chooser: {error}"))?;
    let response = match request.response() {
        Ok(response) => response,
        Err(error) => {
            classify_picker_error(error)?;
            return Ok(None);
        }
    };
    let files = response
        .uris()
        .iter()
        .map(|uri| uri.to_file_path().ok())
        .collect();
    local_picker_paths(files)
}

#[cfg(target_os = "linux")]
fn spawn_picker() -> std::io::Result<std::sync::mpsc::Receiver<PickerResult>> {
    use std::sync::mpsc;

    let (sender, receiver) = mpsc::channel();
    // NOTE: the portal dialog lives in another process, so a worker thread can block on it.
    std::thread::Builder::new()
        .name("video-picker".into())
        .spawn(move || {
            let _ = sender.send(pick_files_via_portal());
        })?;
    Ok(receiver)
}

#[cfg(target_os = "linux")]
fn start_picker_polling(
    ui: &AppWindow,
    importer: &Importer,
    picker_receiver: PickerReceiver,
    timer: std::rc::Rc<slint::Timer>,
) {
    use std::time::Duration;

    let poll_importer = importer.clone();
    let poll_receiver = picker_receiver;
    let poll_timer = timer.clone();
    let poll_handle = ui.as_weak();
    timer.start(
        slint::TimerMode::Repeated,
        Duration::from_millis(100),
        move || {
            if let Some(ui) = poll_handle.upgrade() {
                poll_picker(&ui, &poll_importer, &poll_receiver, &poll_timer);
            }
        },
    );
}

#[cfg(target_os = "linux")]
fn connect_picker_with_opener(
    ui: &AppWindow,
    importer: &Importer,
    mut open_picker: impl FnMut() -> std::io::Result<std::sync::mpsc::Receiver<PickerResult>> + 'static,
) {
    use std::cell::RefCell;
    use std::rc::Rc;

    let picker_receiver: PickerReceiver = Rc::new(RefCell::new(None));
    let timer = Rc::new(slint::Timer::default());
    let click_importer = importer.clone();
    let click_receiver = picker_receiver.clone();
    let click_timer = timer.clone();
    let click_handle = ui.as_weak();
    ui.on_add_videos_requested(move || {
        if click_receiver.borrow().is_some() {
            return;
        }
        let Some(ui) = click_handle.upgrade() else {
            return;
        };
        let receiver = match open_picker() {
            Ok(receiver) => receiver,
            Err(error) => {
                import::append_feedback_message(&ui, format!("Cannot open file chooser: {error}"));
                return;
            }
        };
        *click_receiver.borrow_mut() = Some(receiver);
        start_picker_polling(
            &ui,
            &click_importer,
            click_receiver.clone(),
            click_timer.clone(),
        );
    });
}

#[cfg(target_os = "linux")]
fn connect_picker(ui: &AppWindow, importer: &Importer) {
    connect_picker_with_opener(ui, importer, spawn_picker);
}

#[cfg(not(target_os = "linux"))]
fn connect_picker(ui: &AppWindow, importer: &Importer) {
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

fn copy_output_path(clipboard: &mut Option<arboard::Clipboard>, path: &str) -> Result<(), String> {
    if path.is_empty() {
        return Err("This clip has no output path to copy.".into());
    }
    if clipboard.is_none() {
        match arboard::Clipboard::new() {
            Ok(opened) => *clipboard = Some(opened),
            Err(error) => return Err(format!("Cannot open the clipboard: {error}")),
        }
    }
    let clipboard = clipboard.as_mut().expect("clipboard opened above");
    clipboard
        .set_text(path)
        .map_err(|error| format!("Cannot copy the output path: {error}"))
}

fn main() -> Result<(), Box<dyn Error>> {
    let ui = AppWindow::new()?;
    let importer = Importer::new(&ui)?;
    connect_import(&ui, &importer);
    connect_picker(&ui, &importer);

    // NOTE: demo clips have no source files, so their viewer-style state transitions stay local.
    #[cfg(not(feature = "demo-clips"))]
    let mut compressor = {
        let output_directory = compress::default_output_directory()?;
        let compressor = compression::Compressor::new(&ui, output_directory)?;
        compression::connect_compression(&ui, &compressor);
        Some(compressor)
    };

    #[cfg(feature = "demo-clips")]
    demo_clips::seed(&ui);

    // NOTE: keep one handle: on X11 dropping the last handle destroys its selection window and
    // relies on a clipboard manager; on Wayland a detached server owns the offer.
    let mut clipboard: Option<arboard::Clipboard> = None;
    let copy_handle = ui.as_weak();
    ui.on_copy_requested(move |path| {
        let result = copy_output_path(&mut clipboard, &path);
        let Some(ui) = copy_handle.upgrade() else {
            return;
        };
        match result {
            Ok(()) => ui.set_clipboard_message(SharedString::default()),
            Err(message) => ui.set_clipboard_message(message.into()),
        }
    });

    let result = ui.run();

    #[cfg(not(feature = "demo-clips"))]
    if let Some(compressor) = compressor.as_mut() {
        compressor.shutdown();
    }

    // NOTE: the worker must be joined while the window's surface is still alive; the thread-local
    // would otherwise only be dropped after `ui`.
    #[cfg(target_os = "linux")]
    WAYLAND_DROP.with_borrow_mut(|state| state.take());

    result?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::TestDirectory;

    #[cfg(target_os = "linux")]
    #[test]
    fn portal_cancellation_is_not_a_failure() {
        assert!(
            classify_picker_error(ashpd::Error::Response(
                ashpd::desktop::ResponseError::Cancelled
            ))
            .is_ok()
        );
        assert!(
            classify_picker_error(ashpd::Error::Response(ashpd::desktop::ResponseError::Other))
                .is_err()
        );
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn mixed_local_and_non_local_picker_results_are_rejected() {
        assert_eq!(
            local_picker_paths(vec![Some(PathBuf::from("/videos/clip.mp4")), None]),
            Err("The selected files are not local paths.".into())
        );
    }

    #[test]
    fn size_label_rounds_at_the_unit_boundary() {
        assert_eq!(size_label(0), "0 B");
        assert_eq!(size_label(512), "512 B");
        assert_eq!(size_label(2048), "2 KB");
        assert_eq!(size_label(2 * 1024 * 1024), "2 MB");
        assert_eq!(size_label(1_048_575), "1 MB");
        assert_eq!(size_label(1_048_064), "1 MB");
        assert_eq!(size_label(1_048_063), "1023 KB");
    }

    #[test]
    fn copying_an_empty_output_path_fails_without_opening_the_clipboard() {
        let mut clipboard = None;
        let error = copy_output_path(&mut clipboard, "").expect_err("empty path must fail");
        assert_eq!(error, "This clip has no output path to copy.");
        assert!(clipboard.is_none());
    }

    #[cfg(target_os = "linux")]
    #[test]
    #[ignore = "requires an isolated X11 clipboard; set OPTIMA_TEST_X11_CLIPBOARD=1"]
    fn copying_an_output_path_writes_the_exact_text_to_a_real_clipboard() {
        assert!(
            std::env::var_os("OPTIMA_TEST_X11_CLIPBOARD").is_some(),
            "Set OPTIMA_TEST_X11_CLIPBOARD=1 only when running under an isolated Xvfb display"
        );
        assert!(
            std::env::var_os("DISPLAY").is_some()
                && std::env::var_os("WAYLAND_DISPLAY").is_none()
                && std::env::var_os("WAYLAND_SOCKET").is_none(),
            "This test requires DISPLAY and no Wayland environment"
        );
        let path = "/home/alex/Videos/Compressed/Friend_Clip.mp4";
        let mut clipboard = None;
        copy_output_path(&mut clipboard, path).expect("copy output path");

        let mut reader = arboard::Clipboard::new().expect("open clipboard reader");
        assert_eq!(reader.get_text().expect("read clipboard"), path);
    }

    #[test]
    fn imported_paths_preserves_order_and_unreadable_paths() {
        let paths = [
            PathBuf::from("/videos/clip.mp4"),
            PathBuf::from("/videos"),
            PathBuf::from("/videos/missing.mp4"),
        ];
        let mut transfer = DataTransfer::default();
        transfer.set_file_paths(&paths);

        assert_eq!(imported_paths(&transfer), paths);
    }

    #[test]
    fn imported_files_rejects_non_video_with_a_video_extension() {
        let _gst = crate::test_support::lock_gst_tests();
        let directory = TestDirectory::new("disguised");
        let file = directory.file("not-a-video.mp4");
        std::fs::write(&file, b"This is not a video.").expect("write non-video");
        let mut transfer = DataTransfer::default();
        transfer.set_file_paths([&file]);

        let batch = media::inspect_files(imported_paths(&transfer)).expect("inspect dropped files");
        assert!(
            batch.videos.is_empty(),
            "A renamed text file must not be imported"
        );
        assert_eq!(batch.rejected.len(), 1);
    }

    #[test]
    fn imported_paths_is_empty_without_file_paths() {
        assert!(imported_paths(&DataTransfer::default()).is_empty());
    }

    #[test]
    fn drop_events_map_to_the_overlay_and_the_imported_path() {
        let file = PathBuf::from("/videos/clip.mp4");
        assert!(matches!(
            winit_drop_action(&winit::event::WindowEvent::HoveredFile(file.clone())),
            Some(DropAction::Hover)
        ));
        assert!(matches!(
            winit_drop_action(&winit::event::WindowEvent::HoveredFileCancelled),
            Some(DropAction::Cancel)
        ));
        match winit_drop_action(&winit::event::WindowEvent::DroppedFile(file.clone())) {
            Some(DropAction::Drop(paths)) => assert_eq!(paths, vec![file]),
            other => panic!("expected dropped paths, got {other:?}"),
        }
        assert!(winit_drop_action(&winit::event::WindowEvent::Focused(true)).is_none());
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn wayland_events_map_to_the_shared_drop_actions() {
        let file = PathBuf::from("/videos/clip.mp4");
        assert!(matches!(
            wayland_drop_action(limn_dnd::DndEvent::Hovered { x: 1.0, y: 2.0 }),
            DropAction::Hover
        ));
        assert!(matches!(
            wayland_drop_action(limn_dnd::DndEvent::Left),
            DropAction::Cancel
        ));
        assert!(matches!(
            wayland_drop_action(limn_dnd::DndEvent::DragEnded),
            DropAction::Cancel
        ));
        match wayland_drop_action(limn_dnd::DndEvent::Dropped {
            x: 1.0,
            y: 2.0,
            paths: vec![file.clone()],
        }) {
            DropAction::Drop(paths) => assert_eq!(paths, vec![file]),
            other => panic!("expected dropped paths, got {other:?}"),
        }
    }
}
