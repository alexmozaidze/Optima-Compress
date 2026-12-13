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

pub(crate) fn copy_output_path(
    clipboard: &mut Option<arboard::Clipboard>,
    path: &str,
) -> Result<(), ClipboardError> {
    if path.is_empty() {
        return Err(ClipboardError::EmptyPath);
    }
    if clipboard.is_none() {
        match arboard::Clipboard::new() {
            Ok(opened) => *clipboard = Some(opened),
            Err(error) => return Err(ClipboardError::Open(error)),
        }
    }
    let clipboard = clipboard.as_mut().expect("clipboard opened above");
    clipboard
        .set_text(path)
        .map_err(ClipboardError::Copy)
}

pub(crate) fn connect(ui: &AppWindow) {
    // NOTE: keep one handle: on X11 dropping the last handle destroys its selection window and
    // relies on a clipboard manager; on Wayland a detached server owns the offer.
    let mut clipboard: Option<arboard::Clipboard> = None;
    let handle = ui.as_weak();
    ui.on_copy_requested(move |path| {
        let result = copy_output_path(&mut clipboard, &path);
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
    use super::copy_output_path;

    #[test]
    fn copying_an_empty_output_path_fails_without_opening_the_clipboard() {
        let mut clipboard = None;
        let error = copy_output_path(&mut clipboard, "").expect_err("empty path must fail");
        assert_eq!(error.to_string(), "This clip has no output path to copy.");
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
}
