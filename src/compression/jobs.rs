use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::Arc;
use std::sync::mpsc::{Receiver, Sender};

use slint::{Model, Weak};

use super::rows::SourceRows;
use super::start_update_polling;
use super::ui_state::enabled_audio_indices;
use super::updates::JobUpdate;
use super::worker::{Command, JobControl, StartJob};
use crate::compress::EncodeRequest;
use crate::feedback::append_feedback_message;
use crate::{AppWindow, ClipData, ClipState};

#[derive(Debug)]
pub(super) struct JobHandle {
    id: u64,
    control: Arc<JobControl>,
    source_occurrence: usize,
}

pub(super) struct CompressionState {
    pub(super) ui: Weak<AppWindow>,
    jobs: RefCell<HashMap<PathBuf, JobHandle>>,
    pub(super) updates: Receiver<JobUpdate>,
    next_job_id: Cell<u64>,
}

impl CompressionState {
    pub(super) fn new(ui: Weak<AppWindow>, updates: Receiver<JobUpdate>) -> Self {
        Self {
            ui,
            jobs: RefCell::new(HashMap::new()),
            updates,
            next_job_id: Cell::new(1),
        }
    }

    pub(super) fn active_job(&self, source: &Path) -> Option<(u64, usize)> {
        self.jobs
            .borrow()
            .get(source)
            .map(|job| (job.id, job.source_occurrence))
    }

    pub(super) fn job_control(&self, source: &Path) -> Option<(usize, Arc<JobControl>)> {
        self.jobs
            .borrow()
            .get(source)
            .map(|job| (job.source_occurrence, job.control.clone()))
    }

    pub(super) fn has_job(&self, source: &Path) -> bool {
        self.jobs.borrow().contains_key(source)
    }

    pub(super) fn remove_job(&self, source: &Path) {
        self.jobs.borrow_mut().remove(source);
    }

    pub(super) fn shift_job(&self, source: &Path, occurrence: usize) {
        if let Some(job) = self.jobs.borrow_mut().get_mut(source) {
            job.source_occurrence = occurrence;
        }
    }

    pub(super) fn has_no_jobs(&self) -> bool {
        self.jobs.borrow().is_empty()
    }

    pub(super) fn drain_controls(&self) -> Vec<Arc<JobControl>> {
        self.jobs
            .borrow_mut()
            .drain()
            .map(|(_, job)| job.control)
            .collect()
    }

    fn next_job_id(&self) -> u64 {
        let id = self.next_job_id.get();
        self.next_job_id.set(id + 1);
        id
    }

    fn register(&self, source: PathBuf, handle: JobHandle) {
        self.jobs.borrow_mut().insert(source, handle);
    }
}

#[derive(Clone, Copy)]
pub(super) struct QueueTarget<'a> {
    pub(super) ui: &'a AppWindow,
    pub(super) sender: &'a Sender<Command>,
    pub(super) state: &'a Rc<CompressionState>,
}

struct JobOrder {
    clip: ClipData,
    source: PathBuf,
    audio_stream_indices: Vec<usize>,
    occurrence: usize,
}

pub(super) fn queue_selected(target: QueueTarget<'_>, timer: &Rc<slint::Timer>) {
    let clips = target.ui.get_clips();
    let rows = SourceRows::collect(target.ui);
    let mut queued = false;
    let mut queued_by_source: HashMap<PathBuf, (ClipData, Vec<usize>)> = HashMap::new();

    for index in 0..clips.row_count() {
        let Some(clip) = clips.row_data(index) else {
            continue;
        };
        let Some(row) = rows.occurrence(index) else {
            continue;
        };
        let source = row.source.clone();
        let is_queued = clip.selected && clip.state == ClipState::Waiting;
        if !is_queued {
            continue;
        }

        let audio_stream_indices = enabled_audio_indices(&clip);
        if let Some(previous) = queued_by_source.get(&source) {
            warn_conflicting_duplicate(target.ui, &clip, previous, &audio_stream_indices);
            continue;
        }
        if target.state.has_job(&source) {
            append_feedback_message(
                target.ui,
                format!("{}: this file is already being compressed.", clip.file_name),
            );
            continue;
        }

        let order = JobOrder {
            clip: clip.clone(),
            source: source.clone(),
            audio_stream_indices: audio_stream_indices.clone(),
            occurrence: row.occurrence,
        };
        if start_job(target, order) {
            queued_by_source.insert(source, (clip, audio_stream_indices));
            queued = true;
        }
    }
    if queued {
        start_update_polling(target.state, timer);
    }
}

fn warn_conflicting_duplicate(
    ui: &AppWindow,
    clip: &ClipData,
    previous: &(ClipData, Vec<usize>),
    audio_stream_indices: &[usize],
) {
    let (previous_clip, previous_audio) = previous;
    let uses_different_settings =
        previous_clip.options != clip.options || *previous_audio != audio_stream_indices;
    if !uses_different_settings {
        return;
    }

    append_feedback_message(
        ui,
        format!(
            "{}: another row for this file is already queued; it uses that row's settings.",
            clip.file_name
        ),
    );
}

fn start_job(target: QueueTarget<'_>, order: JobOrder) -> bool {
    let id = target.state.next_job_id();
    let control = Arc::new(JobControl::new());
    let handle = JobHandle {
        id,
        control: control.clone(),
        source_occurrence: order.occurrence,
    };
    target.state.register(order.source.clone(), handle);
    let command = Command::Start(StartJob {
        id,
        request: EncodeRequest {
            source: order.source.clone(),
            options: order.clip.options,
            audio_stream_indices: order.audio_stream_indices,
        },
        control,
    });
    if let Err(error) = target.sender.send(command) {
        target.state.remove_job(&order.source);
        append_feedback_message(
            target.ui,
            format!(
                "{}: Cannot queue compression: {error}",
                order.clip.file_name
            ),
        );

        return false;
    }

    true
}
