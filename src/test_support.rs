use std::cell::RefCell;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::{Mutex, MutexGuard};
use std::time::{Duration, Instant};

use gst::prelude::*;
use gstreamer as gst;
use slint::ComponentHandle;
use slint::Model;

use crate::{AppWindow, EncodingOptions};

// NOTE: GStreamer fixtures and probes share process-global plugin state, so tests serialize on it.
static GST_TEST_LOCK: Mutex<()> = Mutex::new(());
// NOTE: the testing backend installs one process-wide Slint platform, so init must run once.
static TEST_UI_INITIALIZED: std::sync::Once = std::sync::Once::new();

const TEST_POLL_INTERVAL: Duration = Duration::from_millis(10);
const TEST_EVENT_LOOP_DEADLINE: Duration = Duration::from_secs(30);

pub(crate) fn initialize_test_ui() {
    TEST_UI_INITIALIZED.call_once(|| {
        i_slint_backend_testing::init_integration_test_with_system_time();
    });
}

// NOTE: fixtures and probes share process-global plugin state, so tests serialize on it and
// initialise GStreamer while they hold the lock.
pub(crate) fn lock_gst_tests() -> MutexGuard<'static, ()> {
    let guard = GST_TEST_LOCK
        .lock()
        .unwrap_or_else(|error| error.into_inner());
    gst::init().expect("initialize GStreamer for tests");

    guard
}

// NOTE: a miss panics with the description, the clip states and the feedback message.
pub(crate) fn run_until(
    ui: &AppWindow,
    description: &str,
    condition: impl FnMut(&AppWindow) -> bool + 'static,
) {
    let condition = Rc::new(RefCell::new(condition));
    let timer = slint::Timer::default();
    let handle = ui.as_weak();
    let check = condition.clone();
    let deadline = Instant::now() + TEST_EVENT_LOOP_DEADLINE;

    timer.start(slint::TimerMode::Repeated, TEST_POLL_INTERVAL, move || {
        let Some(ui) = handle.upgrade() else {
            slint::quit_event_loop().expect("quit test event loop");
            return;
        };
        if check.borrow_mut()(&ui) || Instant::now() >= deadline {
            slint::quit_event_loop().expect("quit test event loop");
        }
    });
    slint::run_event_loop().expect("run test event loop");
    timer.stop();

    assert!(
        condition.borrow_mut()(ui),
        "{description} did not finish before the deadline; clips={:?}, message={}, counts={:?}",
        ui.get_clips()
            .iter()
            .map(|clip| {
                (
                    clip.state,
                    clip.progress,
                    clip.selected,
                    clip.output_path.to_string(),
                )
            })
            .collect::<Vec<_>>(),
        ui.get_import_message(),
        (
            ui.get_selected_count(),
            ui.get_selected_waiting_count(),
            ui.get_selected_compressing_count(),
            ui.get_selected_finished_count(),
        ),
    );
}

pub(crate) fn encoding_options(target_size: &str) -> EncodingOptions {
    EncodingOptions {
        codec: 0,
        frame_rate: 2,
        custom_frame_rate: "60".into(),
        size: 3,
        custom_size: target_size.into(),
        resolution: 3,
        custom_width: "16".into(),
        custom_height: "16".into(),
    }
}

// NOTE: one test drives a whole suite, so a failure names its scenario instead of the suite.
pub(crate) fn run_scenario(suite: &str, name: &str, run: impl FnOnce()) {
    let payload = match std::panic::catch_unwind(std::panic::AssertUnwindSafe(run)) {
        Ok(()) => return,
        Err(payload) => payload,
    };
    let message = if let Some(message) = payload.downcast_ref::<&str>() {
        (*message).to_owned()
    } else if let Some(message) = payload.downcast_ref::<String>() {
        message.clone()
    } else {
        String::from("panic with a non-string payload")
    };
    panic!("{suite} scenario `{name}` failed: {message}");
}

pub(crate) struct TestDirectory {
    pub(crate) path: PathBuf,
}

impl TestDirectory {
    pub(crate) fn new(name: &str) -> Self {
        let path = std::env::temp_dir().join(format!("optima-media-{name}-{}", std::process::id()));
        std::fs::create_dir_all(&path).expect("create media test directory");
        Self { path }
    }

    pub(crate) fn file(&self, name: &str) -> PathBuf {
        self.path.join(name)
    }
}

impl Drop for TestDirectory {
    fn drop(&mut self) {
        if let Err(error) = std::fs::remove_dir_all(&self.path) {
            eprintln!("Cannot remove the test directory {:?}: {error}", self.path);
        }
    }
}

// NOTE: test cleanup must not fail on a file another assertion already removed.
pub(crate) fn discard(path: &Path) {
    match std::fs::remove_file(path) {
        Ok(()) => {}
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
        Err(error) => panic!("cannot remove {}: {error}", path.display()),
    }
}

pub(crate) fn write_video(path: &Path) {
    write_media(
        "videotestsrc num-buffers=3 ! video/x-raw,width=16,height=16,framerate=1/1 \
         ! vp8enc ! matroskamux ! filesink name=output",
        path,
    );
}

pub(crate) fn write_video_with_audio(path: &Path) {
    write_media(
        "videotestsrc num-buffers=3 ! video/x-raw,width=16,height=16,framerate=1/1 \
         ! vp8enc ! matroskamux name=mux ! filesink name=output \
         audiotestsrc num-buffers=3 ! audio/x-raw,rate=44100,channels=1 ! vorbisenc ! mux.",
        path,
    );
}

pub(crate) fn write_video_with_two_audio_tracks(path: &Path) {
    write_media(
        "videotestsrc num-buffers=3 ! video/x-raw,width=16,height=16,framerate=1/1 \
         ! vp8enc ! matroskamux name=mux ! filesink name=output \
         audiotestsrc num-buffers=3 ! audio/x-raw,rate=44100,channels=1 ! vorbisenc ! mux. \
         audiotestsrc num-buffers=3 ! audio/x-raw,rate=48000,channels=2 ! vorbisenc ! mux.",
        path,
    );
}

pub(crate) fn write_compression_video(path: &Path) {
    // NOTE: 32x32 survives the 16x16 cap and 1800 frames leave the cancel test a progress window.
    write_media(
        "videotestsrc num-buffers=1800 ! video/x-raw,width=32,height=32,framerate=30/1 \
         ! vp8enc ! matroskamux ! filesink name=output",
        path,
    );
}

pub(crate) fn write_compression_video_with_two_audio_tracks(path: &Path) {
    write_media(
        "videotestsrc num-buffers=3 ! video/x-raw,width=16,height=16,framerate=1/1 \
         ! vp8enc ! matroskamux name=mux ! filesink name=output \
         audiotestsrc num-buffers=200 ! audio/x-raw,rate=44100,channels=1 ! vorbisenc ! mux. \
         audiotestsrc num-buffers=200 ! audio/x-raw,rate=48000,channels=2 ! vorbisenc ! mux.",
        path,
    );
}

pub(crate) fn write_audio(path: &Path) {
    write_media(
        "audiotestsrc num-buffers=3 ! wavenc ! filesink name=output",
        path,
    );
}

pub(crate) fn write_image(path: &Path) {
    write_media(
        "videotestsrc num-buffers=1 ! video/x-raw,width=16,height=16 ! pngenc \
         ! filesink name=output",
        path,
    );
}

fn write_media(description: &str, path: &Path) {
    gst::init().expect("initialize GStreamer for fixtures");
    let pipeline = gst::parse::launch(description)
        .expect("create fixture pipeline")
        .downcast::<gst::Pipeline>()
        .expect("fixture must be a pipeline");
    pipeline
        .by_name("output")
        .expect("fixture output")
        .set_property("location", path.to_str().expect("UTF-8 fixture path"));
    pipeline
        .set_state(gst::State::Playing)
        .expect("start fixture pipeline");
    let message = pipeline.bus().expect("fixture bus").timed_pop_filtered(
        gst::ClockTime::from_seconds(10),
        &[gst::MessageType::Eos, gst::MessageType::Error],
    );
    pipeline
        .set_state(gst::State::Null)
        .expect("stop fixture pipeline");
    match message.as_ref().map(|message| message.view()) {
        Some(gst::MessageView::Eos(_)) => {}
        Some(gst::MessageView::Error(error)) => panic!("fixture failed: {}", error.error()),
        _ => panic!("fixture pipeline timed out"),
    }
}
