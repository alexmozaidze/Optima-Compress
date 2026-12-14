use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

use gst::glib::prelude::*;
use gst::prelude::*;
use gstreamer as gst;

use elements::{URI_DECODE, build_mp4_output, make_element};
use linker::{PadLinker, PassLink, VideoPaths};

use super::EncodeError;
use super::files::JobFiles;
use super::plan::ResolvedOptions;

pub(super) mod elements;
pub(super) mod linker;
pub(super) mod roles;

pub(super) use elements::{AUDIO_ELEMENTS, SOURCE_ELEMENTS};

#[derive(Clone, Debug)]
pub(super) struct SelectedAudio {
    pub stream_id: Option<String>,
    pub ordinal: usize,
    pub bitrate_bps: u32,
}

#[derive(Debug)]
pub(super) struct StreamSelection {
    pub video_stream_id: Option<String>,
    pub audio: Vec<SelectedAudio>,
}

#[derive(Clone, Copy)]
pub(super) enum PassOutput {
    Analysis,
    Final,
}

#[derive(Clone, Copy)]
pub(super) struct PassSpec<'a> {
    pub uri: &'a str,
    pub options: &'a ResolvedOptions,
    pub selection: &'a StreamSelection,
    pub video_bitrate_bps: u32,
    pub output: PassOutput,
    pub files: &'a JobFiles,
}

fn pass_number(output: PassOutput) -> u8 {
    match output {
        PassOutput::Analysis => 1,
        PassOutput::Final => 2,
    }
}

/// State written by pad-added callbacks: link counters read at EOS, and the first setup error, which the 100 ms poll reports before EOS.
#[derive(Default)]
struct SignalState {
    setup_error: Mutex<Option<EncodeError>>,
    video_linked: AtomicBool,
    audio_linked: AtomicUsize,
    audio_ordinal: AtomicUsize,
}

pub(super) struct PassSignals {
    state: Arc<SignalState>,
    expected_audio_tracks: usize,
}

struct PassWatch<'a> {
    pipeline: &'a gst::Pipeline,
    bus: &'a gst::Bus,
    pass: u8,
    duration_seconds: f64,
    cancel: &'a AtomicBool,
}

pub(super) fn run_pass(
    spec: PassSpec<'_>,
    duration_seconds: f64,
    cancel: &AtomicBool,
    progress: &mut dyn FnMut(u8, f32),
) -> Result<(), EncodeError> {
    let (pipeline, signals) = build_pipeline(spec)?;
    let bus = pipeline.bus().ok_or(EncodeError::PipelineBus)?;
    pipeline
        .set_state(gst::State::Playing)
        .map_err(|source| EncodeError::CompressionStart { source })?;
    let watch = PassWatch {
        pipeline: &pipeline,
        bus: &bus,
        pass: pass_number(spec.output),
        duration_seconds,
        cancel,
    };
    let result = wait_for_pass(watch, &signals, progress);

    if let Err(error) = pipeline.set_state(gst::State::Null) {
        eprintln!("Cannot stop the compression pipeline: {error}");
    }

    result
}

pub(super) fn build_pipeline(
    spec: PassSpec<'_>,
) -> Result<(gst::Pipeline, PassSignals), EncodeError> {
    let pipeline = gst::Pipeline::with_name("optima-compression");
    let source = make_element(URI_DECODE)?;
    source.set_property("uri", spec.uri);
    pipeline
        .add(&source)
        .map_err(|source| EncodeError::SourceDecoderAdd { source })?;
    let link = match spec.output {
        PassOutput::Final => PassLink::Final {
            mux: build_mp4_output(&pipeline, spec.files)?,
        },
        PassOutput::Analysis => PassLink::Analysis,
    };
    let signals = Arc::new(SignalState::default());
    // NOTE: a strong pipeline capture in pad-added closes a reference cycle through the source.
    let linker = PadLinker {
        pipeline: pipeline.downgrade(),
        link,
        options: spec.options.clone(),
        paths: VideoPaths {
            analysis_output: spec.files.analysis_output.clone(),
            encoder_cache: spec.files.encoder_cache.clone(),
        },
        video_bitrate_bps: spec.video_bitrate_bps,
        video_stream_id: spec.selection.video_stream_id.clone(),
        audio: spec.selection.audio.clone(),
        signals: signals.clone(),
    };
    source.connect_pad_added(move |_, pad| linker.handle(pad));
    Ok((
        pipeline,
        PassSignals {
            state: signals,
            expected_audio_tracks: spec.selection.audio.len(),
        },
    ))
}

fn setup_failure(state: &SignalState) -> Option<EncodeError> {
    state
        .setup_error
        .lock()
        .unwrap_or_else(|error| error.into_inner())
        .take()
}

fn record_setup_error(error: &Mutex<Option<EncodeError>>, failure: EncodeError) {
    let mut guard = error.lock().unwrap_or_else(|error| error.into_inner());
    if guard.is_none() {
        *guard = Some(failure);
    }
}

enum PassEvent {
    Eos,
    Error(EncodeError),
}

fn poll_pass_event(watch: &PassWatch<'_>, signals: &PassSignals) -> Option<PassEvent> {
    if watch.cancel.load(Ordering::Relaxed) {
        return Some(PassEvent::Error(EncodeError::Cancelled));
    }
    if let Some(error) = setup_failure(&signals.state) {
        return Some(PassEvent::Error(error));
    }

    let message = watch.bus.timed_pop_filtered(
        gst::ClockTime::from_nseconds(100_000_000),
        &[gst::MessageType::Eos, gst::MessageType::Error],
    )?;
    match message.view() {
        gst::MessageView::Eos(_) => Some(PassEvent::Eos),
        gst::MessageView::Error(error) => Some(PassEvent::Error(EncodeError::PassFailed {
            pass: watch.pass,
            message: error.error().to_string(),
            debug: error.debug().map(|debug| debug.to_string()),
        })),
        _ => None,
    }
}

fn wait_for_pass(
    watch: PassWatch<'_>,
    signals: &PassSignals,
    progress: &mut dyn FnMut(u8, f32),
) -> Result<(), EncodeError> {
    loop {
        match poll_pass_event(&watch, signals) {
            Some(PassEvent::Eos) => break,
            Some(PassEvent::Error(error)) => return Err(error),
            None => {}
        }
        if let Some(position) = watch.pipeline.query_position::<gst::ClockTime>() {
            let fraction = (position.nseconds() as f64 / 1_000_000_000.0 / watch.duration_seconds)
                .clamp(0.0, 1.0);
            progress(watch.pass, fraction as f32);
        }
    }
    if watch.cancel.load(Ordering::Relaxed) {
        return Err(EncodeError::Cancelled);
    }
    if let Some(error) = setup_failure(&signals.state) {
        return Err(error);
    }
    if !signals.state.video_linked.load(Ordering::Relaxed) {
        return Err(EncodeError::NoVideoStream);
    }
    if signals.state.audio_linked.load(Ordering::Relaxed) != signals.expected_audio_tracks {
        return Err(EncodeError::MissingAudioStream);
    }

    Ok(())
}
