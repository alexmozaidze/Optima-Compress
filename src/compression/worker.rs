use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, Sender};
use std::sync::{Arc, Mutex};

use crate::compress::{EncodeError, EncodeProgress, EncodeRequest, encode};

use super::updates::{JobUpdate, UpdateKind};

#[derive(Debug)]
pub(super) struct JobControl {
    pub(super) cancel: AtomicBool,
    pub(super) completed_output: Mutex<Option<PathBuf>>,
}

impl JobControl {
    pub(super) fn new() -> Self {
        Self {
            cancel: AtomicBool::new(false),
            completed_output: Mutex::new(None),
        }
    }
}

pub(super) enum Command {
    Start(StartJob),
    Shutdown,
}

pub(super) struct StartJob {
    pub(super) id: u64,
    pub(super) request: EncodeRequest,
    pub(super) control: Arc<JobControl>,
}

pub(super) fn run_worker(
    receiver: Receiver<Command>,
    updates: Sender<JobUpdate>,
    output_directory: PathBuf,
) {
    for command in receiver {
        match command {
            Command::Start(job) => run_job(job, &updates, &output_directory),
            Command::Shutdown => break,
        }
    }
}

fn run_job(job: StartJob, updates: &Sender<JobUpdate>, output_directory: &Path) {
    // NOTE: shutdown cancels queued jobs; returning here avoids probing every source.
    if job.control.cancel.load(Ordering::Relaxed) {
        return;
    }
    if !send_update(
        updates,
        JobUpdate {
            id: job.id,
            source: job.request.source.clone(),
            kind: UpdateKind::Started,
        },
    ) {
        cancel_job(&job.control);
        return;
    }
    let mut last_progress = -1.0_f32;
    let result = encode(
        &job.request,
        output_directory,
        &job.control.cancel,
        &mut |progress: EncodeProgress| {
            if progress.fraction > last_progress + 0.01 {
                last_progress = progress.fraction;
                if !send_update(
                    updates,
                    JobUpdate {
                        id: job.id,
                        source: job.request.source.clone(),
                        kind: UpdateKind::Progress(progress.fraction),
                    },
                ) {
                    job.control.cancel.store(true, Ordering::Relaxed);
                }
            }
        },
    );
    let kind = match result {
        Ok(report) => {
            let mut completed_output = job
                .control
                .completed_output
                .lock()
                .unwrap_or_else(|error| error.into_inner());
            if job.control.cancel.load(Ordering::Relaxed) {
                drop(completed_output);
                let _ = std::fs::remove_file(&report.output_path);
                UpdateKind::Cancelled
            } else {
                *completed_output = Some(report.output_path.clone());
                UpdateKind::Finished(report.output_path)
            }
        }
        Err(EncodeError::Cancelled) => UpdateKind::Cancelled,
        Err(error) => UpdateKind::Failed(error.to_string()),
    };
    let _ = send_update(
        updates,
        JobUpdate {
            id: job.id,
            source: job.request.source,
            kind,
        },
    );
}

pub(super) fn stop_job(control: &JobControl) {
    control.cancel.store(true, Ordering::Relaxed);
}

pub(super) fn cancel_job(control: &JobControl) {
    control.cancel.store(true, Ordering::Relaxed);
    let mut completed_output = control
        .completed_output
        .lock()
        .unwrap_or_else(|error| error.into_inner());
    if let Some(path) = completed_output.take() {
        let _ = std::fs::remove_file(path);
    }
}

fn send_update(updates: &Sender<JobUpdate>, update: JobUpdate) -> bool {
    updates.send(update).is_ok()
}
