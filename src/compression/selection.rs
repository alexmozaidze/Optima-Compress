use std::collections::{HashMap, HashSet};
use std::path::PathBuf;

use slint::{Model, ModelRc};

use super::jobs::CompressionState;
use super::rows::SourceRows;
use super::ui_state::{
    RowTarget, job_row, refresh_selection_counts, reset_compressing_rows,
    update_clip_rows_with_index, waiting_after_stop,
};
use super::worker::cancel_discarding_output;
use crate::{AppWindow, ClipData, ClipState};

#[derive(Clone, Copy, PartialEq)]
pub(super) enum SelectionAction {
    Cancel,
    Delete,
}

pub(super) fn stop_selected(ui: &AppWindow, state: &CompressionState, action: SelectionAction) {
    let mut changed = false;
    for (source, selection) in selected_occurrences(ui) {
        let Some((occurrence, control)) = state.job_control(&source) else {
            continue;
        };
        let is_job_selected =
            selection.includes_compressing || selection.occurrences.contains(&occurrence);
        if is_job_selected {
            state.remove_job(&source);
            cancel_discarding_output(&control);
            changed = true;
            changed |= reset_compressing_rows(ui, &source);
            continue;
        }

        if action != SelectionAction::Delete {
            continue;
        }

        let removed_below = selection
            .occurrences
            .iter()
            .filter(|removed| **removed < occurrence)
            .count();
        if removed_below > 0 {
            state.shift_job(&source, occurrence - removed_below);
        }
    }
    if changed {
        refresh_selection_counts(ui);
    }
}

struct SelectedSource {
    occurrences: HashSet<usize>,
    includes_compressing: bool,
}

fn selected_occurrences(ui: &AppWindow) -> HashMap<PathBuf, SelectedSource> {
    let clips = ui.get_clips();
    let rows = SourceRows::collect(ui);
    let mut selected: HashMap<PathBuf, SelectedSource> = HashMap::new();
    for index in 0..clips.row_count() {
        let Some(clip) = clips.row_data(index) else {
            continue;
        };
        let Some(row) = rows.occurrence(index) else {
            continue;
        };
        if !clip.selected {
            continue;
        }

        let source_selection =
            selected
                .entry(row.source.clone())
                .or_insert_with(|| SelectedSource {
                    occurrences: HashSet::new(),
                    includes_compressing: false,
                });
        source_selection.occurrences.insert(row.occurrence);
        source_selection.includes_compressing |= clip.state == ClipState::Compressing;
    }
    selected
}

pub(super) fn settle_compressing_rows(ui: &AppWindow, state: &CompressionState) -> bool {
    let mut changed = false;
    for source in compressing_sources(ui) {
        let Some((_, occurrence)) = state.active_job(&source) else {
            changed |= reset_compressing_rows(ui, &source);
            continue;
        };
        let Some(row) = job_row(RowTarget {
            ui,
            source: &source,
            occurrence,
        }) else {
            continue;
        };
        changed |= update_clip_rows_with_index(ui, &source, |index, clip| {
            if clip.state == ClipState::Compressing && index != row {
                waiting_after_stop(clip);
            }
        });
    }
    changed
}

fn compressing_sources(ui: &AppWindow) -> Vec<PathBuf> {
    let clips = ui.get_clips();
    let rows = SourceRows::collect(ui);
    rows.sources()
        .filter(|(_, indices)| indices.iter().any(|index| is_compressing(&clips, *index)))
        .map(|(source, _)| source.to_path_buf())
        .collect()
}

fn is_compressing(clips: &ModelRc<ClipData>, index: usize) -> bool {
    clips
        .row_data(index)
        .is_some_and(|clip| clip.state == ClipState::Compressing)
}
