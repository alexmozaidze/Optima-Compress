use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, Sender};
use std::sync::{Arc, Mutex};

use crate::compress::{EncodeError, EncodeProgress, EncodeRequest, encode};

use super::updates::{JobUpdate, UpdateKind};

const PROGRESS_REPORT_STEP: f32 = 0.01;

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
    // NOTE: the loop ends when every sender is gone, which happens only while the process exits.
    for command in receiver {
        match command {
            // TODO: catch the encode unwind and send a failure update, or a panicked job stays stuck.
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
        cancel_discarding_output(&job.control);
        return;
    }
    let mut last_progress = -1.0_f32;
    let result = encode(
        &job.request,
        output_directory,
        &job.control.cancel,
        &mut |progress: EncodeProgress| {
            let is_report_due = progress.fraction > last_progress + PROGRESS_REPORT_STEP;
            if !is_report_due {
                return;
            }
            last_progress = progress.fraction;
            let is_sent = send_update(
                updates,
                JobUpdate {
                    id: job.id,
                    source: job.request.source.clone(),
                    kind: UpdateKind::Progress(progress.fraction),
                },
            );
            if !is_sent {
                job.control.cancel.store(true, Ordering::Relaxed);
            }
        },
    );
    let kind = match result {
        Err(EncodeError::Cancelled) => UpdateKind::Cancelled,
        Err(error) => UpdateKind::Failed(error),
        Ok(report) => {
            let mut completed_output = job
                .control
                .completed_output
                .lock()
                .unwrap_or_else(|error| error.into_inner());
            let is_cancelled = job.control.cancel.load(Ordering::Relaxed);
            if is_cancelled {
                drop(completed_output);
                let _ = std::fs::remove_file(&report.output_path);
                UpdateKind::Cancelled
            } else {
                *completed_output = Some(report.output_path.clone());
                UpdateKind::Finished(report.output_path)
            }
        }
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

pub(super) fn cancel_keeping_output(control: &JobControl) {
    control.cancel.store(true, Ordering::Relaxed);
}

pub(super) fn cancel_discarding_output(control: &JobControl) {
    control.cancel.store(true, Ordering::Relaxed);
    let completed_output = {
        let mut guard = control
            .completed_output
            .lock()
            .unwrap_or_else(|error| error.into_inner());
        guard.take()
    };
    if let Some(path) = completed_output {
        let _ = std::fs::remove_file(path);
    }
}

fn send_update(updates: &Sender<JobUpdate>, update: JobUpdate) -> bool {
    updates.send(update).is_ok()
}
