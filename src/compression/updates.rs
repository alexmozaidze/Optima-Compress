use std::path::PathBuf;

use crate::AppWindow;
use crate::feedback::append_feedback_message;

use super::CompressionState;
use super::ui_state::{
    finish_job_rows, progress_job_row, refresh_selection_counts, reset_compressing_rows,
    start_job_rows,
};

pub(super) struct JobUpdate {
    pub(super) id: u64,
    pub(super) source: PathBuf,
    pub(super) kind: UpdateKind,
}

pub(super) enum UpdateKind {
    Started,
    Progress(f32),
    Finished(PathBuf),
    Failed(String),
    Cancelled,
}

pub(super) fn poll_updates(ui: &AppWindow, state: &CompressionState) {
    let updates = state.updates.borrow();
    let Some(receiver) = updates.as_ref() else {
        return;
    };
    let mut changed = false;
    while let Ok(update) = receiver.try_recv() {
        changed |= apply_update(ui, state, update);
    }
    if changed {
        refresh_selection_counts(ui);
    }
}

fn apply_update(ui: &AppWindow, state: &CompressionState, update: JobUpdate) -> bool {
    let Some((active_id, source_occurrence)) = state.active_job(&update.source) else {
        return false;
    };
    if active_id != update.id {
        return false;
    }
    match update.kind {
        UpdateKind::Started => start_job_rows(ui, &update.source, source_occurrence),
        UpdateKind::Progress(fraction) => {
            progress_job_row(ui, &update.source, source_occurrence, fraction)
        }
        UpdateKind::Finished(output_path) => {
            state.remove_job(&update.source);
            finish_job_rows(ui, &update.source, source_occurrence, &output_path)
        }
        UpdateKind::Failed(message) => {
            state.remove_job(&update.source);
            let file_name = update
                .source
                .file_name()
                .map(|name| name.to_string_lossy().into_owned())
                .unwrap_or_else(|| update.source.display().to_string());
            append_feedback_message(ui, format!("{file_name}: {message}"));
            reset_compressing_rows(ui, &update.source)
        }
        UpdateKind::Cancelled => {
            state.remove_job(&update.source);
            reset_compressing_rows(ui, &update.source)
        }
    }
}
