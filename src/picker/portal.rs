use std::cell::RefCell;
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::mpsc::{self, Receiver, TryRecvError};
use std::time::Duration;

use slint::ComponentHandle;

use crate::AppWindow;
use crate::feedback::append_feedback_message;
use crate::import::Importer;
use crate::picker::VIDEO_EXTENSIONS;

#[derive(Debug, thiserror::Error)]
pub(crate) enum PickerError {
    #[error("Cannot open file chooser: {0}")]
    Spawn(#[source] std::io::Error),
    #[error("Cannot open the file chooser: {0}")]
    Open(#[source] ashpd::Error),
    #[error("The file chooser failed: {0}")]
    Failed(#[source] ashpd::Error),
    #[error("The selected files are not local paths.")]
    NotLocal,
    #[error("File chooser closed unexpectedly.")]
    Closed,
}

pub(crate) type PickerResult = Result<Option<Vec<PathBuf>>, PickerError>;

pub(crate) type PickerReceiver = std::cell::RefCell<Option<Receiver<PickerResult>>>;

pub(crate) fn poll_picker(
    ui: &AppWindow,
    importer: &Importer,
    picker_receiver: &PickerReceiver,
    timer: &slint::Timer,
) {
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
        Ok(Err(error)) => append_feedback_message(ui, error.to_string()),
        Err(_) => append_feedback_message(ui, PickerError::Closed.to_string()),
    }
}

fn classify_picker_error(error: ashpd::Error) -> Result<(), PickerError> {
    match error {
        ashpd::Error::Response(ashpd::desktop::ResponseError::Cancelled) => Ok(()),
        error => Err(PickerError::Failed(error)),
    }
}

fn local_picker_paths(files: Vec<Option<PathBuf>>) -> Result<Option<Vec<PathBuf>>, PickerError> {
    if files.is_empty() {
        return Ok(None);
    }

    let files = files
        .into_iter()
        .map(|path| path.ok_or(PickerError::NotLocal))
        .collect::<Result<Vec<_>, _>>()?;
    Ok(Some(files))
}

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
    .map_err(PickerError::Open)?;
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

fn spawn_picker() -> Result<Receiver<PickerResult>, PickerError> {
    let (sender, receiver) = mpsc::channel();
    // NOTE: the portal dialog lives in another process, so a worker thread can block on it.
    // NOTE: the dialog outlives the click, so this thread is detached rather than joined.
    std::thread::Builder::new()
        .name("video-picker".into())
        .spawn(move || {
            if let Err(error) = sender.send(pick_files_via_portal()) {
                eprintln!("Cannot deliver the picked files: {error}");
            }
        })
        .map_err(PickerError::Spawn)?;
    Ok(receiver)
}

fn start_picker_polling(
    ui: &AppWindow,
    importer: &Importer,
    picker_receiver: Rc<PickerReceiver>,
    timer: Rc<slint::Timer>,
) {
    let poll_importer = importer.clone();
    let poll_timer = timer.clone();
    let poll_handle = ui.as_weak();
    timer.start(
        slint::TimerMode::Repeated,
        Duration::from_millis(100),
        move || {
            if let Some(ui) = poll_handle.upgrade() {
                poll_picker(&ui, &poll_importer, &picker_receiver, &poll_timer);
            }
        },
    );
}

pub(crate) fn connect_with_opener(
    ui: &AppWindow,
    importer: &Importer,
    mut open_picker: impl FnMut() -> Result<Receiver<PickerResult>, PickerError> + 'static,
) {
    let picker_receiver: Rc<PickerReceiver> = Rc::new(RefCell::new(None));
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
                append_feedback_message(&ui, error.to_string());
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

pub(crate) fn connect(ui: &AppWindow, importer: &Importer) {
    connect_with_opener(ui, importer, spawn_picker);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn portal_cancellation_is_not_a_failure() {
        let cancelled = classify_picker_error(ashpd::Error::Response(
            ashpd::desktop::ResponseError::Cancelled,
        ));
        assert!(cancelled.is_ok());

        let other =
            classify_picker_error(ashpd::Error::Response(ashpd::desktop::ResponseError::Other));
        assert!(other.is_err());
    }

    #[test]
    fn mixed_local_and_non_local_picker_results_are_rejected() {
        let error = local_picker_paths(vec![Some(PathBuf::from("/videos/clip.mp4")), None])
            .expect_err("a non-local path must be rejected");
        assert_eq!(error.to_string(), "The selected files are not local paths.");
    }
}
