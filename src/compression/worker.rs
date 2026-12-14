use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, Sender};
use std::sync::{Arc, Mutex};

use crate::compress::{EncodeError, EncodeProgress, EncodeRequest, encode};

use super::updates::{JobUpdate, UpdateKind};

const PROGRESS_REPORT_STEP: f32 = 0.01;

/// One job's cross-thread state: the UI and the worker both set the cancel flag, and the worker publishes the output path.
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
            Command::Start(job) => run_supervised_job(job, &updates, &output_directory),
            Command::Shutdown => break,
        }
    }
}

fn run_supervised_job(job: StartJob, updates: &Sender<JobUpdate>, output_directory: &Path) {
    let id = job.id;
    let source = job.request.source.clone();
    run_reporting_panics(id, source, updates, || {
        run_job(job, updates, output_directory);
    });
}

fn run_reporting_panics(id: u64, source: PathBuf, updates: &Sender<JobUpdate>, run: impl FnOnce()) {
    let outcome = std::panic::catch_unwind(std::panic::AssertUnwindSafe(run));
    let panic_payload = match outcome {
        Ok(()) => return,
        Err(payload) => payload,
    };
    let kind = UpdateKind::Failed(EncodeError::WorkerPanic {
        message: panic_message(panic_payload),
    });
    let update = JobUpdate { id, source, kind };
    if !send_update(updates, update) {
        eprintln!("Cannot report a panicked encode job for {id}: the update channel is closed");
    }
}

fn panic_message(payload: Box<dyn std::any::Any + Send>) -> String {
    if let Some(message) = payload.downcast_ref::<&str>() {
        return (*message).to_owned();
    }
    if let Some(message) = payload.downcast_ref::<String>() {
        return message.clone();
    }

    String::from("panic with a non-string payload")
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
            if !is_cancelled {
                *completed_output = Some(report.output_path.clone());
                UpdateKind::Finished(report.output_path)
            } else {
                drop(completed_output);
                if let Err(error) = std::fs::remove_file(&report.output_path) {
                    eprintln!(
                        "Cannot remove the cancelled output {:?}: {error}",
                        report.output_path
                    );
                }

                UpdateKind::Cancelled
            }
        }
    };
    let update = JobUpdate {
        id: job.id,
        source: job.request.source,
        kind,
    };
    if !send_update(updates, update) {
        eprintln!(
            "Cannot report the end of encode job {}: the update channel is closed",
            job.id
        );
    }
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
    if let Some(path) = completed_output
        && let Err(error) = std::fs::remove_file(&path)
    {
        eprintln!("Cannot remove the discarded output {path:?}: {error}");
    }
}

fn send_update(updates: &Sender<JobUpdate>, update: JobUpdate) -> bool {
    updates.send(update).is_ok()
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;
    use std::sync::mpsc;

    use super::{UpdateKind, run_reporting_panics};
    use crate::compress::EncodeError;

    #[test]
    fn a_panicked_job_reports_a_named_failure() {
        let (sender, receiver) = mpsc::channel();
        let source = PathBuf::from("/videos/clip.mkv");
        run_reporting_panics(7, source.clone(), &sender, || panic!("encoder exploded"));

        let update = receiver.try_recv().expect("the panic must be reported");
        assert_eq!(update.id, 7);
        assert_eq!(update.source, source);
        let UpdateKind::Failed(error) = update.kind else {
            panic!("a panicked job must fail, not finish");
        };
        assert!(
            matches!(error, EncodeError::WorkerPanic { .. }),
            "{error:?}"
        );
        assert_eq!(
            error.to_string(),
            "Compression failed: The encode job stopped unexpectedly: encoder exploded"
        );
    }

    #[test]
    fn a_job_that_returns_reports_no_extra_update() {
        let (sender, receiver) = mpsc::channel();
        run_reporting_panics(7, PathBuf::from("/videos/clip.mkv"), &sender, || {});

        assert!(
            receiver.try_recv().is_err(),
            "supervision must not report a job that returned"
        );
    }
}
