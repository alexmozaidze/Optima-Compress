use std::cell::{Cell, RefCell};
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::Arc;
use std::sync::mpsc::{self, Receiver, Sender};
use std::thread::JoinHandle;
use std::time::Duration;

use slint::{ComponentHandle, Model};

use crate::compress::EncodeRequest;
use crate::feedback::append_feedback_message;
use crate::{AppWindow, ClipData, ClipState};

mod ui_state;
mod updates;
mod worker;

use ui_state::{
    enabled_audio_indices, job_row, refresh_selection_counts, reset_compressing_rows,
    update_clip_rows_with_index, waiting_after_stop,
};
use updates::{JobUpdate, poll_updates};
use worker::{Command, JobControl, StartJob, cancel_job, run_worker, stop_job};

#[derive(Debug)]
struct JobHandle {
    id: u64,
    control: Arc<JobControl>,
    source_occurrence: usize,
}

struct CompressionState {
    ui: slint::Weak<AppWindow>,
    jobs: RefCell<HashMap<PathBuf, JobHandle>>,
    updates: RefCell<Option<Receiver<JobUpdate>>>,
    next_job_id: Cell<u64>,
}

impl CompressionState {
    fn active_job(&self, source: &Path) -> Option<(u64, usize)> {
        self.jobs
            .borrow()
            .get(source)
            .map(|job| (job.id, job.source_occurrence))
    }

    fn has_job(&self, source: &Path) -> bool {
        self.jobs.borrow().contains_key(source)
    }

    fn remove_job(&self, source: &Path) {
        self.jobs.borrow_mut().remove(source);
    }

    fn shift_job(&self, source: &Path, occurrence: usize) {
        if let Some(job) = self.jobs.borrow_mut().get_mut(source) {
            job.source_occurrence = occurrence;
        }
    }

    fn has_no_jobs(&self) -> bool {
        self.jobs.borrow().is_empty()
    }

    fn next_job_id(&self) -> u64 {
        let id = self.next_job_id.get();
        self.next_job_id.set(id + 1);
        id
    }

    fn register(
        &self,
        source: PathBuf,
        id: u64,
        control: Arc<JobControl>,
        source_occurrence: usize,
    ) {
        self.jobs.borrow_mut().insert(
            source,
            JobHandle {
                id,
                control,
                source_occurrence,
            },
        );
    }
}

pub(crate) struct Compressor {
    sender: Sender<Command>,
    state: Rc<CompressionState>,
    timer: Rc<slint::Timer>,
    join: Option<JoinHandle<()>>,
}

impl Compressor {
    pub(crate) fn new(ui: &AppWindow, output_directory: PathBuf) -> std::io::Result<Self> {
        let (command_sender, command_receiver) = mpsc::channel();
        let (update_sender, update_receiver) = mpsc::channel();
        let join = std::thread::Builder::new()
            .name("video-compression".into())
            .spawn(move || run_worker(command_receiver, update_sender, output_directory))?;
        let state = Rc::new(CompressionState {
            ui: ui.as_weak(),
            jobs: RefCell::new(HashMap::new()),
            updates: RefCell::new(Some(update_receiver)),
            next_job_id: Cell::new(1),
        });
        let timer = Rc::new(slint::Timer::default());
        Ok(Self {
            sender: command_sender,
            state,
            timer,
            join: Some(join),
        })
    }

    pub(crate) fn shutdown(&mut self) {
        self.timer.stop();
        let jobs = self.state.jobs.borrow_mut().drain().collect::<Vec<_>>();
        for (_, job) in jobs {
            stop_job(&job.control);
        }
        let _ = self.sender.send(Command::Shutdown);
        if let Some(join) = self.join.take()
            && let Err(error) = join.join()
        {
            eprintln!("The compression worker failed while shutting down: {error:?}");
        }
    }
}

pub(crate) fn connect_compression(ui: &AppWindow, compressor: &Compressor) {
    let compress_sender = compressor.sender.clone();
    let compress_state = compressor.state.clone();
    let compress_timer = compressor.timer.clone();
    let compress_ui = compressor.state.ui.clone();
    ui.on_compress_requested(move || {
        let Some(ui) = compress_ui.upgrade() else {
            return;
        };
        queue_selected(&ui, &compress_sender, &compress_state, &compress_timer);
    });

    let cancel_state = compressor.state.clone();
    let cancel_ui = compressor.state.ui.clone();
    ui.on_cancel_requested(move || {
        let Some(ui) = cancel_ui.upgrade() else {
            return;
        };
        cancel_selected(&ui, &cancel_state);
    });

    let delete_state = compressor.state.clone();
    let delete_ui = compressor.state.ui.clone();
    ui.on_delete_requested(move || {
        let Some(ui) = delete_ui.upgrade() else {
            return;
        };
        delete_selected(&ui, &delete_state);
    });
}

fn queue_selected(
    ui: &AppWindow,
    sender: &Sender<Command>,
    state: &Rc<CompressionState>,
    timer: &Rc<slint::Timer>,
) {
    let clips = ui.get_clips();
    let mut queued = false;
    let mut queued_by_source: HashMap<PathBuf, (ClipData, Vec<usize>)> = HashMap::new();
    let mut source_occurrences: HashMap<PathBuf, usize> = HashMap::new();
    for index in 0..clips.row_count() {
        let Some(clip) = clips.row_data(index) else {
            continue;
        };
        let source = PathBuf::from(clip.source_path.as_str());
        let source_occurrence = *source_occurrences.entry(source.clone()).or_insert(0);
        *source_occurrences.get_mut(&source).expect("inserted above") += 1;
        if !clip.selected || clip.state != ClipState::Waiting {
            continue;
        }
        let audio_stream_indices = match enabled_audio_indices(&clip) {
            Ok(streams) => streams,
            Err(error) => {
                append_feedback_message(ui, format!("{}: {error}", clip.file_name));
                continue;
            }
        };
        if let Some((first, first_audio)) = queued_by_source.get(&source) {
            if first.options != clip.options || *first_audio != audio_stream_indices {
                append_feedback_message(
                    ui,
                    format!(
                        "{}: another row for this file is already queued; it uses that row's settings.",
                        clip.file_name
                    ),
                );
            }
            continue;
        }
        if state.has_job(&source) {
            append_feedback_message(
                ui,
                format!("{}: this file is already being compressed.", clip.file_name),
            );
            continue;
        }
        if start_job(
            ui,
            sender,
            state,
            &clip,
            source.clone(),
            audio_stream_indices.clone(),
            source_occurrence,
        ) {
            queued_by_source.insert(source, (clip.clone(), audio_stream_indices));
            queued = true;
        }
    }
    if queued {
        start_update_polling(state, timer);
    }
}

fn start_job(
    ui: &AppWindow,
    sender: &Sender<Command>,
    state: &Rc<CompressionState>,
    clip: &ClipData,
    source: PathBuf,
    audio_stream_indices: Vec<usize>,
    source_occurrence: usize,
) -> bool {
    let id = state.next_job_id();
    let control = Arc::new(JobControl::new());
    state.register(source.clone(), id, control.clone(), source_occurrence);
    let command = Command::Start(StartJob {
        id,
        request: EncodeRequest {
            source: source.clone(),
            options: clip.options.clone(),
            audio_stream_indices,
        },
        control,
    });
    if let Err(error) = sender.send(command) {
        state.remove_job(&source);
        append_feedback_message(
            ui,
            format!("{}: Cannot queue compression: {error}", clip.file_name),
        );
        return false;
    }
    true
}

fn start_update_polling(state: &Rc<CompressionState>, timer: &Rc<slint::Timer>) {
    if timer.running() {
        return;
    }
    let poll_state = Rc::clone(state);
    let poll_ui = state.ui.clone();
    let poll_timer = Rc::clone(timer);
    timer.start(
        slint::TimerMode::Repeated,
        Duration::from_millis(50),
        move || {
            let Some(ui) = poll_ui.upgrade() else {
                return;
            };
            poll_updates(&ui, &poll_state);
            if settle_compressing_rows(&ui, &poll_state) {
                refresh_selection_counts(&ui);
            }
            if poll_state.has_no_jobs() {
                poll_timer.stop();
            }
        },
    );
}

fn cancel_selected(ui: &AppWindow, state: &CompressionState) {
    stop_selected(ui, state, false);
}

fn delete_selected(ui: &AppWindow, state: &CompressionState) {
    stop_selected(ui, state, true);
}

fn stop_selected(ui: &AppWindow, state: &CompressionState, removing_rows: bool) {
    let mut changed = false;
    for (source, selected) in selected_occurrences(ui) {
        let job = state
            .jobs
            .borrow()
            .get(&source)
            .map(|job| (job.source_occurrence, job.control.clone()));
        let Some((occurrence, control)) = job else {
            continue;
        };
        if selected.includes_compressing || selected.occurrences.contains(&occurrence) {
            state.remove_job(&source);
            cancel_job(&control);
            changed = true;
            changed |= reset_compressing_rows(ui, &source);
            continue;
        }
        if removing_rows {
            let removed_below = selected
                .occurrences
                .iter()
                .filter(|removed| **removed < occurrence)
                .count();
            if removed_below > 0 {
                state.shift_job(&source, occurrence - removed_below);
            }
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
    let mut counts: HashMap<PathBuf, usize> = HashMap::new();
    let mut selected: HashMap<PathBuf, SelectedSource> = HashMap::new();
    for index in 0..clips.row_count() {
        let Some(clip) = clips.row_data(index) else {
            continue;
        };
        let source = PathBuf::from(clip.source_path.as_str());
        let entry = counts.entry(source.clone()).or_default();
        let occurrence = *entry;
        *entry += 1;
        if !clip.selected {
            continue;
        }
        let selected = selected.entry(source).or_insert_with(|| SelectedSource {
            occurrences: HashSet::new(),
            includes_compressing: false,
        });
        selected.occurrences.insert(occurrence);
        selected.includes_compressing |= clip.state == ClipState::Compressing;
    }
    selected
}

fn settle_compressing_rows(ui: &AppWindow, state: &CompressionState) -> bool {
    let sources: HashSet<PathBuf> = ui
        .get_clips()
        .iter()
        .filter(|clip| clip.state == ClipState::Compressing)
        .map(|clip| PathBuf::from(clip.source_path.as_str()))
        .collect();
    let mut changed = false;
    for source in sources {
        let Some((_, occurrence)) = state.active_job(&source) else {
            changed |= reset_compressing_rows(ui, &source);
            continue;
        };
        let Some(row) = job_row(ui, &source, occurrence) else {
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

#[cfg(test)]
#[path = "../compression_tests.rs"]
pub(crate) mod tests;
