use std::path::{Path, PathBuf};

use slint::winit_030::{WinitWindowAccessor, winit};
use slint::{ComponentHandle, DataTransfer};

use crate::AppWindow;
use crate::import::Importer;

#[cfg(not(target_os = "linux"))]
mod native;
#[cfg(target_os = "linux")]
mod wayland;

#[cfg(not(target_os = "linux"))]
use native as platform;
#[cfg(target_os = "linux")]
use wayland as platform;

pub(crate) fn imported_paths(transfer: &DataTransfer) -> Vec<PathBuf> {
    transfer
        .file_paths()
        .into_iter()
        .flatten()
        .map(Path::to_path_buf)
        .collect()
}

#[derive(Debug)]
pub(crate) enum DropAction {
    Hover,
    Cancel,
    Drop(Vec<PathBuf>),
}

fn winit_drop_action(event: &winit::event::WindowEvent) -> Option<DropAction> {
    match event {
        winit::event::WindowEvent::HoveredFile(_) => Some(DropAction::Hover),
        winit::event::WindowEvent::HoveredFileCancelled => Some(DropAction::Cancel),
        winit::event::WindowEvent::DroppedFile(path) => Some(DropAction::Drop(vec![path.clone()])),
        _ => None,
    }
}

pub(crate) fn apply_drop_action(ui: &AppWindow, action: DropAction, importer: &Importer) {
    match action {
        DropAction::Hover => ui.set_file_drag_active(true),
        DropAction::Cancel => ui.set_file_drag_active(false),
        DropAction::Drop(paths) => {
            ui.set_file_drag_active(false);
            importer.import_files(paths);
        }
    }
}

pub(crate) fn handle_drop_event(
    ui: &AppWindow,
    event: &winit::event::WindowEvent,
    importer: &Importer,
) {
    if let Some(action) = winit_drop_action(event) {
        apply_drop_action(ui, action, importer);
    }
}

pub(crate) fn connect(ui: &AppWindow, importer: &Importer) {
    let drop_importer = importer.clone();
    ui.on_files_dropped(move |transfer| {
        drop_importer.import_files(imported_paths(&transfer));
    });

    // NOTE: the winit backend never feeds DropArea, so file drops arrive as raw window events.
    let event_handle = ui.as_weak();
    let event_importer = importer.clone();
    ui.window().on_winit_window_event(move |window, event| {
        if let Some(ui) = event_handle.upgrade() {
            platform::attach(window, &ui, &event_importer);
            handle_drop_event(&ui, event, &event_importer);
        }
        slint::winit_030::EventResult::Propagate
    });
}

pub(crate) fn detach_wayland_drop() {
    platform::detach();
}

pub(crate) struct DropGuard;

impl Drop for DropGuard {
    fn drop(&mut self) {
        detach_wayland_drop();
    }
}

// NOTE: src/lib.rs holds this guard so detach runs before the window's surface dies.
pub(crate) fn guard() -> DropGuard {
    DropGuard
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::TestDirectory;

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
    fn imported_paths_is_empty_without_file_paths() {
        assert!(imported_paths(&DataTransfer::default()).is_empty());
    }

    #[test]
    fn imported_files_rejects_non_video_with_a_video_extension() {
        let _gst = crate::test_support::lock_gst_tests();
        let directory = TestDirectory::new("disguised");
        let file = directory.file("not-a-video.mp4");
        std::fs::write(&file, b"This is not a video.").expect("write non-video");
        let mut transfer = DataTransfer::default();
        transfer.set_file_paths([&file]);

        let batch =
            crate::media::inspect_files(imported_paths(&transfer)).expect("inspect dropped files");
        assert!(
            batch.videos.is_empty(),
            "A renamed text file must not be imported"
        );
        assert_eq!(batch.rejected.len(), 1);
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
}
