use std::collections::HashMap;
use std::path::{Path, PathBuf};

use slint::Model;

use crate::{AppWindow, ClipState};

pub(super) enum ActiveRow {
    Unique(usize),
    Ambiguous,
    Missing,
}

pub(super) struct RowOccurrence {
    pub(super) source: PathBuf,
    pub(super) occurrence: usize,
}

pub(super) struct SourceRows {
    rows_by_source: HashMap<PathBuf, Vec<usize>>,
    occurrences: Vec<Option<RowOccurrence>>,
}

impl SourceRows {
    pub(super) fn collect(ui: &AppWindow) -> Self {
        let clips = ui.get_clips();
        let mut rows_by_source: HashMap<PathBuf, Vec<usize>> = HashMap::new();
        let mut occurrences = Vec::with_capacity(clips.row_count());
        for index in 0..clips.row_count() {
            let Some(clip) = clips.row_data(index) else {
                occurrences.push(None);
                continue;
            };
            let source = PathBuf::from(clip.source_path.as_str());
            let rows = rows_by_source.entry(source.clone()).or_default();
            let occurrence = rows.len();
            rows.push(index);
            occurrences.push(Some(RowOccurrence { source, occurrence }));
        }
        Self {
            rows_by_source,
            occurrences,
        }
    }

    pub(super) fn occurrence(&self, row: usize) -> Option<&RowOccurrence> {
        self.occurrences.get(row).and_then(Option::as_ref)
    }

    pub(super) fn row(&self, source: &Path, occurrence: usize) -> Option<usize> {
        let rows = self.rows_by_source.get(source)?;
        rows.get(occurrence).copied()
    }

    pub(super) fn rows(&self, source: &Path) -> &[usize] {
        match self.rows_by_source.get(source) {
            None => &[],
            Some(rows) => rows,
        }
    }

    pub(super) fn sources(&self) -> impl Iterator<Item = (&Path, &[usize])> {
        self.rows_by_source
            .iter()
            .map(|(source, rows)| (source.as_path(), rows.as_slice()))
    }
}

pub(super) fn active_row(ui: &AppWindow, rows: &SourceRows, source: &Path) -> ActiveRow {
    let clips = ui.get_clips();
    let mut found = None;
    for index in rows.rows(source) {
        let Some(clip) = clips.row_data(*index) else {
            continue;
        };
        if clip.state != ClipState::Compressing {
            continue;
        }
        if found.is_some() {
            return ActiveRow::Ambiguous;
        }

        found = Some(*index);
    }
    found.map_or(ActiveRow::Missing, ActiveRow::Unique)
}
