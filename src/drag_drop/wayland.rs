use std::cell::{Cell, RefCell};

use slint::ComponentHandle;
use slint::winit_030::WinitWindowAccessor;

use super::{DropAction, apply_drop_action};
use crate::AppWindow;
use crate::import::Importer;

thread_local! {
    static WAYLAND_DROP: RefCell<
        Option<(limn_dnd::FileDnd, slint::Weak<AppWindow>, Importer)>,
    > = const { RefCell::new(None) };
    // NOTE: a second attach would register a second worker, so only the first event attempts one.
    static WAYLAND_DROP_TRIED: Cell<bool> = const { Cell::new(false) };
}

pub(super) fn attach(window: &slint::Window, ui: &AppWindow, importer: &Importer) {
    let already_tried = WAYLAND_DROP_TRIED.with(|tried| tried.replace(true));
    if already_tried {
        return;
    }

    let attached = window.with_winit_window(|winit_window| {
        limn_dnd::FileDnd::attach(winit_window, || {
            if let Err(error) = slint::invoke_from_event_loop(poll) {
                eprintln!("Cannot poll the Wayland drop queue: {error}");
            }
        })
    });
    let Some(winit_attached) = attached else {
        return;
    };
    let Some(file_dnd) = winit_attached else {
        if std::env::var_os("WAYLAND_DISPLAY").is_some() {
            eprintln!("Cannot start the Wayland drop worker");
        }

        return;
    };

    WAYLAND_DROP.with_borrow_mut(|state| *state = Some((file_dnd, ui.as_weak(), importer.clone())));
}

pub(super) fn detach() {
    // NOTE: the worker must join while the window's surface is alive, before the window drops.
    WAYLAND_DROP.with_borrow_mut(|state| state.take());
}

fn poll() {
    let Some((events, ui, importer)) = WAYLAND_DROP.with_borrow(|state| {
        let (file_dnd, ui, importer) = state.as_ref()?;
        Some((file_dnd.poll(), ui.upgrade()?, importer.clone()))
    }) else {
        return;
    };

    for event in events {
        apply_drop_action(&ui, drop_action(event), &importer);
    }
}

fn drop_action(event: limn_dnd::DndEvent) -> DropAction {
    match event {
        limn_dnd::DndEvent::Hovered { .. } => DropAction::Hover,
        limn_dnd::DndEvent::Left | limn_dnd::DndEvent::DragEnded => DropAction::Cancel,
        limn_dnd::DndEvent::Dropped { paths, .. } => DropAction::Drop(paths),
    }
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use super::drop_action;
    use crate::drag_drop::DropAction;

    #[test]
    fn wayland_events_map_to_the_shared_drop_actions() {
        let file = PathBuf::from("/videos/clip.mp4");
        assert!(matches!(
            drop_action(limn_dnd::DndEvent::Hovered { x: 1.0, y: 2.0 }),
            DropAction::Hover
        ));
        assert!(matches!(
            drop_action(limn_dnd::DndEvent::Left),
            DropAction::Cancel
        ));
        assert!(matches!(
            drop_action(limn_dnd::DndEvent::DragEnded),
            DropAction::Cancel
        ));
        match drop_action(limn_dnd::DndEvent::Dropped {
            x: 1.0,
            y: 2.0,
            paths: vec![file.clone()],
        }) {
            DropAction::Drop(paths) => assert_eq!(paths, vec![file]),
            other => panic!("expected dropped paths, got {other:?}"),
        }
    }
}
