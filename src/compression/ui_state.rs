use std::path::Path;

use slint::{Model, SharedString, VecModel};

use super::rows::{ActiveRow, SourceRows, active_row};
use crate::{AppWindow, ClipData, ClipState, SelectionCounts};

#[derive(Clone, Copy)]
pub(super) struct RowTarget<'a> {
    pub(super) ui: &'a AppWindow,
    pub(super) source: &'a Path,
    pub(super) occurrence: usize,
}

pub(super) fn enabled_audio_indices(clip: &ClipData) -> Vec<usize> {
    clip.audio_tracks
        .iter()
        .enumerate()
        .filter(|(_, track)| track.enabled)
        .map(|(index, _)| index)
        .collect()
}

pub(super) fn refresh_selection_counts(ui: &AppWindow) {
    let mut waiting = 0;
    let mut compressing = 0;
    let mut finished = 0;
    for clip in ui.get_clips().iter().filter(|clip| clip.selected) {
        match clip.state {
            ClipState::Waiting => waiting += 1,
            ClipState::Compressing => compressing += 1,
            ClipState::Finished => finished += 1,
        }
    }
    ui.invoke_refresh_selection_counts(SelectionCounts {
        waiting,
        compressing,
        finished,
    });
}

pub(super) fn waiting_after_stop(clip: &mut ClipData) {
    clip.state = ClipState::Waiting;
    clip.progress = 0.0;
    clip.output_path = SharedString::default();
}

pub(super) fn start_job_rows(target: RowTarget<'_>) -> bool {
    let Some(row) = job_row(target) else {
        return false;
    };

    update_clip_rows_with_index(target.ui, target.source, |index, clip| {
        let is_job_row = index == row;
        if is_job_row && matches!(clip.state, ClipState::Waiting | ClipState::Compressing) {
            clip.state = ClipState::Compressing;
            clip.progress = 0.0;
        } else if !is_job_row && clip.state == ClipState::Compressing {
            waiting_after_stop(clip);
        }
    })
}

pub(super) fn progress_job_row(target: RowTarget<'_>, fraction: f32) -> bool {
    let Some(row) = job_row(target) else {
        return false;
    };

    update_clip_rows_with_index(target.ui, target.source, |index, clip| {
        let is_progressing_row =
            index == row && clip.state == ClipState::Compressing && fraction > clip.progress;
        if !is_progressing_row {
            return;
        }

        clip.progress = fraction;
    })
}

pub(super) fn finish_job_rows(target: RowTarget<'_>, output_path: &Path) -> bool {
    let Some(row) = job_row(target) else {
        return false;
    };

    update_clip_rows_with_index(target.ui, target.source, |index, clip| {
        if index == row {
            finish_clip(clip, output_path);
        } else if clip.state == ClipState::Compressing {
            waiting_after_stop(clip);
        }
    })
}

fn finish_clip(clip: &mut ClipData, output_path: &Path) {
    clip.state = ClipState::Finished;
    clip.progress = 1.0;
    clip.output_path = output_path.to_string_lossy().into_owned().into();
}

pub(super) fn job_row(target: RowTarget<'_>) -> Option<usize> {
    let rows = SourceRows::collect(target.ui);
    match active_row(target.ui, &rows, target.source) {
        ActiveRow::Unique(row) => Some(row),
        ActiveRow::Ambiguous => rows.row(target.source, target.occurrence),
        ActiveRow::Missing => rows
            .row(target.source, target.occurrence)
            .or_else(|| rows.row(target.source, 0)),
    }
}

pub(super) fn reset_compressing_rows(ui: &AppWindow, source: &Path) -> bool {
    update_clip_rows_with_index(ui, source, |_, clip| {
        if clip.state == ClipState::Compressing {
            waiting_after_stop(clip);
        }
    })
}

pub(super) fn update_clip_rows_with_index(
    ui: &AppWindow,
    source: &Path,
    mut update: impl FnMut(usize, &mut ClipData),
) -> bool {
    let clips = ui.get_clips();
    // NOTE: every producer sets a VecModel, so a foreign model would silently drop row updates.
    let Some(model) = clips.as_any().downcast_ref::<VecModel<ClipData>>() else {
        return false;
    };
    let rows = SourceRows::collect(ui);
    let mut changed = false;
    for index in rows.rows(source) {
        let Some(mut clip) = model.row_data(*index) else {
            continue;
        };
        if !update_row(*index, &mut clip, &mut update) {
            continue;
        }

        model.set_row_data(*index, clip);
        changed = true;
    }

    changed
}

fn update_row(
    index: usize,
    clip: &mut ClipData,
    update: &mut impl FnMut(usize, &mut ClipData),
) -> bool {
    let previous = clip.clone();
    update(index, clip);
    *clip != previous
}
