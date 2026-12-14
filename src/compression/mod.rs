use std::path::PathBuf;
use std::rc::Rc;
use std::sync::mpsc::{self, Sender};
use std::thread::JoinHandle;
use std::time::Duration;

use slint::ComponentHandle;

use crate::AppWindow;

mod jobs;
mod rows;
mod selection;
mod ui_state;
mod updates;
mod worker;

use jobs::{CompressionState, QueueTarget, queue_selected};
use selection::{SelectionAction, settle_compressing_rows, stop_selected};
use ui_state::refresh_selection_counts;
use updates::poll_updates;
use worker::{Command, cancel_keeping_output, run_worker};

pub(crate) struct Compressor {
    sender: Option<Sender<Command>>,
    state: Rc<CompressionState>,
    timer: Rc<slint::Timer>,
    worker: Option<JoinHandle<()>>,
}

impl Compressor {
    pub(crate) fn new(ui: &AppWindow, output_directory: PathBuf) -> std::io::Result<Self> {
        let (command_sender, command_receiver) = mpsc::channel();
        let (update_sender, update_receiver) = mpsc::channel();
        let worker = std::thread::Builder::new()
            .name("video-compression".into())
            .spawn(move || run_worker(command_receiver, update_sender, output_directory))?;
        let state = Rc::new(CompressionState::new(ui.as_weak(), update_receiver));
        Ok(Self {
            sender: Some(command_sender),
            state,
            timer: Rc::new(slint::Timer::default()),
            worker: Some(worker),
        })
    }

    pub(crate) fn shutdown(&mut self) {
        self.timer.stop();
        for control in self.state.drain_controls() {
            cancel_keeping_output(&control);
        }
        if let Some(sender) = self.sender.take()
            && let Err(error) = sender.send(Command::Shutdown)
        {
            eprintln!("The compression worker stopped before shutdown: {error}");
        }
        if let Some(worker) = self.worker.take()
            && let Err(error) = worker.join()
        {
            eprintln!("The compression worker failed while shutting down: {error:?}");
        }
    }
}

impl Drop for Compressor {
    fn drop(&mut self) {
        self.shutdown();
    }
}

pub(crate) fn connect_compression(ui: &AppWindow, compressor: &Compressor) {
    let Some(sender) = compressor.sender.clone() else {
        return;
    };
    let compress_state = compressor.state.clone();
    let compress_timer = compressor.timer.clone();
    let compress_ui = compressor.state.ui.clone();
    ui.on_compress_requested(move || {
        let Some(ui) = compress_ui.upgrade() else {
            return;
        };
        let target = QueueTarget {
            ui: &ui,
            sender: &sender,
            state: &compress_state,
        };
        queue_selected(target, &compress_timer);
    });

    let cancel_state = compressor.state.clone();
    let cancel_ui = compressor.state.ui.clone();
    ui.on_cancel_requested(move || {
        let Some(ui) = cancel_ui.upgrade() else {
            return;
        };
        stop_selected(&ui, &cancel_state, SelectionAction::Cancel);
    });

    let delete_state = compressor.state.clone();
    let delete_ui = compressor.state.ui.clone();
    ui.on_delete_requested(move || {
        let Some(ui) = delete_ui.upgrade() else {
            return;
        };
        stop_selected(&ui, &delete_state, SelectionAction::Delete);
    });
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
            let updates_changed = poll_updates(&ui, &poll_state);
            let rows_changed = settle_compressing_rows(&ui, &poll_state);
            if updates_changed || rows_changed {
                refresh_selection_counts(&ui);
            }
            if poll_state.has_no_jobs() {
                poll_timer.stop();
            }
        },
    );
}

#[cfg(test)]
pub(crate) mod tests;
