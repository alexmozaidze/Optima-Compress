use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::mpsc::{self, Receiver, Sender};

use slint::{ComponentHandle, Model, ModelRc, SharedString, VecModel};

use crate::AppWindow;
use crate::ClipData;
use crate::clip_view::clip_from_video;
use crate::feedback::append_feedback_message;
use crate::media::{ImportBatch, InspectError, VideoFile};

#[derive(Clone)]
pub(crate) struct Importer {
    sender: Sender<Vec<PathBuf>>,
    // NOTE: the worker decrements the counter when delivery fails, so it must cross threads.
    pending_batches: Arc<AtomicUsize>,
    ui: slint::Weak<AppWindow>,
}

impl Importer {
    pub(crate) fn new(ui: &AppWindow) -> std::io::Result<Self> {
        let (sender, receiver) = mpsc::channel();
        let pending_batches = Arc::new(AtomicUsize::new(0));
        let worker_pending = pending_batches.clone();
        let worker_ui = ui.as_weak();
        // NOTE: the worker's JoinHandle is dropped; the process exits with the window.
        std::thread::Builder::new()
            .name("video-discovery".into())
            .spawn(move || run_imports(receiver, worker_ui, worker_pending))?;
        Ok(Self {
            sender,
            pending_batches,
            ui: ui.as_weak(),
        })
    }

    pub(crate) fn import_files(&self, files: Vec<PathBuf>) {
        if files.is_empty() {
            return;
        }
        let Some(ui) = self.ui.upgrade() else { return };

        if self.pending_batches.fetch_add(1, Ordering::Relaxed) == 0 {
            ui.set_import_message(SharedString::default());
        }
        ui.set_importing(true);
        if let Err(error) = self.sender.send(files) {
            let remaining = self.pending_batches.fetch_sub(1, Ordering::Relaxed) - 1;
            ui.set_importing(remaining > 0);
            append_feedback_message(&ui, format!("Cannot queue video discovery: {error}"));
        }
    }
}

fn run_imports(
    receiver: Receiver<Vec<PathBuf>>,
    handle: slint::Weak<AppWindow>,
    pending_batches: Arc<AtomicUsize>,
) {
    for files in receiver {
        let result = crate::media::inspect_files(files);
        let completed_pending = pending_batches.clone();
        let delivered = handle.upgrade_in_event_loop(move |ui| {
            complete_import(&ui, result);
            let remaining = completed_pending.fetch_sub(1, Ordering::Relaxed) - 1;
            ui.set_importing(remaining > 0);
        });
        if let Err(error) = delivered {
            // NOTE: the window is gone, so only the counter still needs to come back down.
            pending_batches.fetch_sub(1, Ordering::Relaxed);
            eprintln!("Cannot deliver video discovery results: {error}");
            break;
        }
    }
}

fn complete_import(ui: &AppWindow, result: Result<ImportBatch, InspectError>) {
    match result {
        Ok(batch) => {
            append_clips(ui, &batch.videos);
            let message = batch
                .rejected
                .iter()
                .map(|rejection| format!("{}: {}", rejection.path.display(), rejection.error))
                .collect::<Vec<_>>()
                .join("\n");
            append_feedback_message(ui, message);
        }
        Err(error) => append_feedback_message(ui, error.to_string()),
    }
}

fn append_clips(ui: &AppWindow, files: &[VideoFile]) {
    if files.is_empty() {
        return;
    }

    let options = ui.get_default_options();
    let new_clips: Vec<ClipData> = files
        .iter()
        .map(|file| clip_from_video(file, &options))
        .collect();
    let clips = ui.get_clips();
    if let Some(model) = clips.as_any().downcast_ref::<VecModel<ClipData>>() {
        model.extend(new_clips);

        return;
    }

    // NOTE: an unset array property is ModelRc(None), so the first import has nothing to extend.
    let mut all_clips: Vec<ClipData> = clips.iter().collect();
    all_clips.extend(new_clips);
    ui.set_clips(ModelRc::new(VecModel::from(all_clips)));
}

#[cfg(test)]
mod tests;
