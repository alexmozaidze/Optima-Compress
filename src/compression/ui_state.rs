use std::path::Path;

use slint::{Model, ModelRc, SharedString, VecModel};

use crate::{AppWindow, ClipData, ClipState};

#[derive(Debug, thiserror::Error)]
pub(super) enum AudioSelectionError {
    #[error("An enabled audio track has no valid source stream index.")]
    InvalidStreamIndex,
}

pub(super) fn enabled_audio_indices(clip: &ClipData) -> Result<Vec<usize>, AudioSelectionError> {
    clip.audio_tracks
        .iter()
        .filter(|track| track.enabled)
        .map(|track| {
            usize::try_from(track.stream_index)
                .map_err(|_| AudioSelectionError::InvalidStreamIndex)
        })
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
    ui.invoke_refresh_selection_counts(waiting, compressing, finished);
}

pub(super) fn waiting_after_stop(clip: &mut ClipData) {
    clip.state = ClipState::Waiting;
    clip.progress = 0.0;
    clip.output_path = SharedString::default();
}

pub(super) fn update_clip_rows(
    ui: &AppWindow,
    source: &Path,
    mut update: impl FnMut(&mut ClipData),
) -> bool {
    update_clip_rows_with_index(ui, source, move |_, clip| update(clip))
}

pub(super) fn start_job_rows(ui: &AppWindow, source: &Path, occurrence: usize) -> bool {
    let Some(row) = job_row(ui, source, occurrence) else {
        return false;
    };
    update_clip_rows_with_index(ui, source, |index, clip| {
        if index == row {
            if matches!(clip.state, ClipState::Waiting | ClipState::Compressing) {
                clip.state = ClipState::Compressing;
                clip.progress = 0.0;
            }
        } else if clip.state == ClipState::Compressing {
            waiting_after_stop(clip);
        }
    })
}

pub(super) fn progress_job_row(
    ui: &AppWindow,
    source: &Path,
    occurrence: usize,
    fraction: f32,
) -> bool {
    let Some(row) = job_row(ui, source, occurrence) else {
        return false;
    };
    update_clip_rows_with_index(ui, source, |index, clip| {
        if index == row && clip.state == ClipState::Compressing && fraction > clip.progress {
            clip.progress = fraction;
        }
    })
}

pub(super) fn finish_job_rows(
    ui: &AppWindow,
    source: &Path,
    occurrence: usize,
    output_path: &Path,
) -> bool {
    let Some(row) = job_row(ui, source, occurrence) else {
        return false;
    };
    update_clip_rows_with_index(ui, source, |index, clip| {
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

pub(super) fn job_row(ui: &AppWindow, source: &Path, occurrence: usize) -> Option<usize> {
    compressing_row(ui, source)
        .or_else(|| resolve_row(ui, source, occurrence))
        .or_else(|| resolve_row(ui, source, 0))
}

// NOTE: None means several rows look active; the stored occurrence decides.
fn compressing_row(ui: &AppWindow, source: &Path) -> Option<usize> {
    let source_text = source.to_string_lossy();
    let clips = ui.get_clips();
    let mut found = None;
    for index in 0..clips.row_count() {
        let Some(clip) = clips.row_data(index) else {
            continue;
        };
        if clip.source_path.as_str() != source_text || clip.state != ClipState::Compressing {
            continue;
        }
        if found.is_some() {
            return None;
        }
        found = Some(index);
    }
    found
}

pub(super) fn resolve_row(ui: &AppWindow, source: &Path, occurrence: usize) -> Option<usize> {
    let source_text = source.to_string_lossy();
    let clips = ui.get_clips();
    let mut seen = 0;
    for index in 0..clips.row_count() {
        let Some(clip) = clips.row_data(index) else {
            continue;
        };
        if clip.source_path.as_str() != source_text {
            continue;
        }
        if seen == occurrence {
            return Some(index);
        }
        seen += 1;
    }
    None
}

pub(super) fn reset_compressing_rows(ui: &AppWindow, source: &Path) -> bool {
    update_clip_rows(ui, source, |clip| {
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
    let source_text = source.to_string_lossy();
    let clips = ui.get_clips();
    let Some(model) = clips.as_any().downcast_ref::<VecModel<ClipData>>() else {
        let mut all_clips = clips.iter().collect::<Vec<_>>();
        let changed = update_rows(&mut all_clips, &source_text, &mut update);
        if changed {
            ui.set_clips(ModelRc::new(VecModel::from(all_clips)));
        }
        return changed;
    };
    let mut changed = false;
    for index in 0..model.row_count() {
        let Some(mut clip) = model.row_data(index) else {
            continue;
        };
        if clip.source_path.as_str() != source_text || !update_row(index, &mut clip, &mut update) {
            continue;
        }
        model.set_row_data(index, clip);
        changed = true;
    }
    changed
}

fn update_rows(
    clips: &mut [ClipData],
    source: &str,
    update: &mut impl FnMut(usize, &mut ClipData),
) -> bool {
    let mut changed = false;
    for (index, clip) in clips.iter_mut().enumerate() {
        if clip.source_path.as_str() != source {
            continue;
        }
        changed |= update_row(index, clip, update);
    }
    changed
}

fn update_row(
    index: usize,
    clip: &mut ClipData,
    update: &mut impl FnMut(usize, &mut ClipData),
) -> bool {
    let previous_state = clip.state;
    let previous_progress = clip.progress;
    let previous_output = clip.output_path.clone();
    // NOTE: extend this comparison when a job update starts writing another field.
    update(index, clip);
    clip.state != previous_state
        || clip.progress != previous_progress
        || clip.output_path != previous_output
}
