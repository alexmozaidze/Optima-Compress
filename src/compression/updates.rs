use std::path::PathBuf;

use crate::AppWindow;
use crate::compress::EncodeError;
use crate::feedback::append_feedback_message;

use super::jobs::CompressionState;
use super::ui_state::{
    finish_job_rows, progress_job_row, reset_compressing_rows, start_job_rows,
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
    Failed(EncodeError),
    Cancelled,
}

pub(super) fn poll_updates(ui: &AppWindow, state: &CompressionState) -> bool {
    let updates = state.updates.try_iter().collect::<Vec<_>>();
    let mut changed = false;
    for update in updates {
        changed |= apply_update(ui, state, update);
    }
    changed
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
        UpdateKind::Cancelled => {
            state.remove_job(&update.source);
            reset_compressing_rows(ui, &update.source)
        }
        UpdateKind::Finished(output_path) => {
            state.remove_job(&update.source);
            finish_job_rows(ui, &update.source, source_occurrence, &output_path)
        }
        UpdateKind::Failed(error) => {
            state.remove_job(&update.source);
            let file_name = update
                .source
                .file_name()
                .map(|name| name.to_string_lossy().into_owned())
                .unwrap_or_else(|| update.source.display().to_string());
            append_feedback_message(ui, format!("{file_name}: {error}"));
            reset_compressing_rows(ui, &update.source)
        }
    }
}
