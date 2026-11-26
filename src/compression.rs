use std::cell::{Cell, RefCell};
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver, Sender, TryRecvError};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;
use std::time::Duration;

use slint::{ComponentHandle, Model, ModelRc, SharedString, VecModel};

use crate::compress::{EncodeError, EncodeProgress, EncodeRequest, encode};
use crate::{AppWindow, ClipData, ClipState};

#[derive(Debug)]
struct JobControl {
    cancel: AtomicBool,
    completed_output: Mutex<Option<PathBuf>>,
}

#[derive(Debug)]
struct JobHandle {
    id: u64,
    control: Arc<JobControl>,
}

struct CompressionState {
    ui: slint::Weak<AppWindow>,
    jobs: RefCell<HashMap<PathBuf, JobHandle>>,
    updates: RefCell<Option<Receiver<JobUpdate>>>,
    next_job_id: Cell<u64>,
}

enum Command {
    Start(StartJob),
    Shutdown,
}

struct StartJob {
    id: u64,
    request: EncodeRequest,
    control: Arc<JobControl>,
}

struct JobUpdate {
    id: u64,
    source: PathBuf,
    kind: UpdateKind,
}

enum UpdateKind {
    Started,
    Progress(f32),
    Finished(PathBuf),
    Failed(String),
    Cancelled,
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
            cancel_job(&job.control);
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
        cancel_selected(&ui, &delete_state);
    });
}

fn queue_selected(
    ui: &AppWindow,
    sender: &Sender<Command>,
    state: &Rc<CompressionState>,
    timer: &slint::Timer,
) {
    let clips = ui.get_clips();
    let mut queued = false;
    let mut seen = HashSet::new();
    for index in 0..clips.row_count() {
        let Some(clip) = clips.row_data(index) else {
            continue;
        };
        if !clip.selected || clip.state != ClipState::Waiting {
            continue;
        }
        let source = PathBuf::from(clip.source_path.as_str());
        if !seen.insert(source.clone()) {
            continue;
        }
        if state.jobs.borrow().contains_key(&source) {
            continue;
        }
        let audio_streams = match enabled_audio_streams(&clip) {
            Ok(streams) => streams,
            Err(error) => {
                crate::import::append_feedback_message(ui, format!("{}: {error}", clip.file_name));
                continue;
            }
        };
        let id = state.next_job_id.get();
        state.next_job_id.set(id + 1);
        let control = Arc::new(JobControl {
            cancel: AtomicBool::new(false),
            completed_output: Mutex::new(None),
        });
        state.jobs.borrow_mut().insert(
            source.clone(),
            JobHandle {
                id,
                control: control.clone(),
            },
        );
        let command = Command::Start(StartJob {
            id,
            request: EncodeRequest {
                source: source.clone(),
                options: clip.options.clone(),
                audio_streams,
            },
            control,
        });
        if let Err(error) = sender.send(command) {
            state.jobs.borrow_mut().remove(&source);
            crate::import::append_feedback_message(
                ui,
                format!("{}: Cannot queue compression: {error}", clip.file_name),
            );
            continue;
        }
        queued = true;
    }
    if queued {
        start_update_polling(state, timer);
    }
}

fn start_update_polling(state: &Rc<CompressionState>, timer: &slint::Timer) {
    let poll_state = Rc::clone(state);
    let poll_ui = state.ui.clone();
    timer.start(
        slint::TimerMode::Repeated,
        Duration::from_millis(50),
        move || {
            let Some(ui) = poll_ui.upgrade() else {
                return;
            };
            poll_updates(&ui, &poll_state);
        },
    );
}

fn enabled_audio_streams(clip: &ClipData) -> Result<Vec<usize>, String> {
    clip.audio_tracks
        .iter()
        .filter(|track| track.enabled)
        .map(|track| {
            usize::try_from(track.stream_index)
                .map_err(|_| "An enabled audio track has no valid source stream index.".into())
        })
        .collect()
}

fn cancel_selected(ui: &AppWindow, state: &CompressionState) {
    let clips = ui.get_clips();
    let selected_sources = clips
        .iter()
        .filter(|clip| clip.selected)
        .map(|clip| PathBuf::from(clip.source_path.as_str()))
        .collect::<HashSet<_>>();
    let mut changed = false;
    for source in selected_sources {
        if let Some(job) = state.jobs.borrow_mut().remove(&source) {
            cancel_job(&job.control);
            changed = true;
        }
        changed |= update_clip_rows(ui, &source, |clip| {
            if clip.state != ClipState::Compressing {
                return;
            }
            clip.state = ClipState::Waiting;
            clip.progress = 0.0;
            clip.output_path = SharedString::default();
        });
    }
    if changed {
        refresh_selection_counts(ui);
    }
}

fn cancel_job(control: &JobControl) {
    control.cancel.store(true, Ordering::Relaxed);
    let mut completed_output = control
        .completed_output
        .lock()
        .unwrap_or_else(|error| error.into_inner());
    if let Some(path) = completed_output.take() {
        let _ = std::fs::remove_file(path);
    }
}

fn refresh_selection_counts(ui: &AppWindow) {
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

fn run_worker(receiver: Receiver<Command>, updates: Sender<JobUpdate>, output_directory: PathBuf) {
    for command in receiver {
        match command {
            Command::Start(job) => run_job(job, &updates, &output_directory),
            Command::Shutdown => break,
        }
    }
}

fn run_job(job: StartJob, updates: &Sender<JobUpdate>, output_directory: &Path) {
    if !send_update(
        updates,
        JobUpdate {
            id: job.id,
            source: job.request.source.clone(),
            kind: UpdateKind::Started,
        },
    ) {
        cancel_job(&job.control);
        return;
    }
    let mut last_progress = -1.0_f32;
    let result = encode(
        &job.request,
        output_directory,
        &job.control.cancel,
        &mut |progress: EncodeProgress| {
            if progress.fraction > last_progress + 0.01 {
                last_progress = progress.fraction;
                if !send_update(
                    updates,
                    JobUpdate {
                        id: job.id,
                        source: job.request.source.clone(),
                        kind: UpdateKind::Progress(progress.fraction),
                    },
                ) {
                    job.control.cancel.store(true, Ordering::Relaxed);
                }
            }
        },
    );
    let kind = match result {
        Ok(report) => {
            let mut completed_output = job
                .control
                .completed_output
                .lock()
                .unwrap_or_else(|error| error.into_inner());
            if job.control.cancel.load(Ordering::Relaxed) {
                drop(completed_output);
                let _ = std::fs::remove_file(&report.output_path);
                UpdateKind::Cancelled
            } else {
                *completed_output = Some(report.output_path.clone());
                UpdateKind::Finished(report.output_path)
            }
        }
        Err(EncodeError::Cancelled) => UpdateKind::Cancelled,
        Err(error) => UpdateKind::Failed(error.to_string()),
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

fn send_update(updates: &Sender<JobUpdate>, update: JobUpdate) -> bool {
    updates.send(update).is_ok()
}

fn poll_updates(ui: &AppWindow, state: &CompressionState) {
    let updates = state.updates.borrow();
    let Some(receiver) = updates.as_ref() else {
        return;
    };
    let mut changed = false;
    loop {
        match receiver.try_recv() {
            Ok(update) => changed |= apply_update(ui, state, update),
            Err(TryRecvError::Empty) => break,
            Err(TryRecvError::Disconnected) => break,
        }
    }
    if changed {
        refresh_selection_counts(ui);
    }
}

fn apply_update(ui: &AppWindow, state: &CompressionState, update: JobUpdate) -> bool {
    let active_id = state.jobs.borrow().get(&update.source).map(|job| job.id);
    if active_id != Some(update.id) {
        return false;
    }
    match update.kind {
        UpdateKind::Started => update_clip_rows(ui, &update.source, |clip| {
            if !matches!(clip.state, ClipState::Waiting | ClipState::Compressing) {
                return;
            }
            clip.state = ClipState::Compressing;
            clip.progress = 0.0;
        }),
        UpdateKind::Progress(fraction) => update_clip_rows(ui, &update.source, |clip| {
            if clip.state != ClipState::Compressing || fraction <= clip.progress {
                return;
            }
            clip.progress = fraction;
        }),
        UpdateKind::Finished(output_path) => {
            state.jobs.borrow_mut().remove(&update.source);
            update_clip_rows(ui, &update.source, |clip| {
                clip.state = ClipState::Finished;
                clip.progress = 1.0;
                clip.output_path = output_path.to_string_lossy().into_owned().into();
            })
        }
        UpdateKind::Failed(message) => {
            state.jobs.borrow_mut().remove(&update.source);
            let file_name = update
                .source
                .file_name()
                .map(|name| name.to_string_lossy().into_owned())
                .unwrap_or_else(|| update.source.display().to_string());
            crate::import::append_feedback_message(ui, format!("{file_name}: {message}"));
            update_clip_rows(ui, &update.source, waiting_after_stop)
        }
        UpdateKind::Cancelled => {
            state.jobs.borrow_mut().remove(&update.source);
            update_clip_rows(ui, &update.source, waiting_after_stop)
        }
    }
}

fn waiting_after_stop(clip: &mut ClipData) {
    clip.state = ClipState::Waiting;
    clip.progress = 0.0;
    clip.output_path = SharedString::default();
}

fn update_clip_rows(ui: &AppWindow, source: &Path, mut update: impl FnMut(&mut ClipData)) -> bool {
    let source_text = source.to_string_lossy();
    let clips = ui.get_clips();
    if let Some(model) = clips.as_any().downcast_ref::<VecModel<ClipData>>() {
        let mut changed = false;
        for index in 0..model.row_count() {
            let Some(mut clip) = model.row_data(index) else {
                continue;
            };
            if clip.source_path.as_str() != source_text {
                continue;
            }
            let previous_state = clip.state;
            let previous_progress = clip.progress;
            let previous_output = clip.output_path.clone();
            update(&mut clip);
            if clip.state != previous_state
                || clip.progress != previous_progress
                || clip.output_path != previous_output
            {
                model.set_row_data(index, clip);
                changed = true;
            }
        }
        return changed;
    }
    let mut all_clips = clips.iter().collect::<Vec<_>>();
    let mut changed = false;
    for clip in &mut all_clips {
        if clip.source_path.as_str() != source_text {
            continue;
        }
        let previous_state = clip.state;
        let previous_progress = clip.progress;
        let previous_output = clip.output_path.clone();
        update(clip);
        if clip.state != previous_state
            || clip.progress != previous_progress
            || clip.output_path != previous_output
        {
            changed = true;
        }
    }
    if changed {
        ui.set_clips(ModelRc::new(VecModel::from(all_clips)));
    }
    changed
}

#[cfg(test)]
#[path = "compression_tests.rs"]
pub(crate) mod tests;
