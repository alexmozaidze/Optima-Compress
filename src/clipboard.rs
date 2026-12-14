use slint::{ComponentHandle, SharedString};

use crate::AppWindow;

#[derive(Debug, thiserror::Error)]
pub(crate) enum ClipboardError {
    #[error("This clip has no output path to copy.")]
    EmptyPath,
    #[error("Cannot open the clipboard: {0}")]
    Open(#[source] arboard::Error),
    #[error("Cannot copy the output path: {0}")]
    Copy(#[source] arboard::Error),
}

/// The app's single clipboard handle, opened on the first non-empty copy and kept even when that write fails.
#[derive(Default)]
pub(crate) struct Clipboard {
    handle: Option<arboard::Clipboard>,
}

impl Clipboard {
    pub(crate) fn copy(&mut self, path: &str) -> Result<(), ClipboardError> {
        if path.is_empty() {
            return Err(ClipboardError::EmptyPath);
        }

        let handle = match &mut self.handle {
            Some(handle) => handle,
            None => self
                .handle
                .insert(arboard::Clipboard::new().map_err(ClipboardError::Open)?),
        };

        handle.set_text(path).map_err(ClipboardError::Copy)
    }
}

pub(crate) fn connect(ui: &AppWindow) {
    // NOTE: one handle lives for the app: X11 keeps the selection, Wayland serves the offer.
    let mut clipboard = Clipboard::default();
    let handle = ui.as_weak();
    ui.on_copy_requested(move |path| {
        let result = clipboard.copy(&path);
        let Some(ui) = handle.upgrade() else {
            return;
        };
        match result {
            Ok(()) => ui.set_clipboard_message(SharedString::default()),
            Err(error) => ui.set_clipboard_message(error.to_string().into()),
        }
    });
}

#[cfg(test)]
mod tests {
    use super::Clipboard;

    #[test]
    fn copying_an_empty_output_path_fails_without_opening_the_clipboard() {
        let mut clipboard = Clipboard::default();
        let error = clipboard.copy("").expect_err("empty path must fail");

        assert_eq!(error.to_string(), "This clip has no output path to copy.");
        assert!(clipboard.handle.is_none());
    }
}
