use std::path::{Path, PathBuf};
use std::sync::{Mutex, MutexGuard};

use gst::prelude::*;
use gstreamer as gst;

static GST_TEST_LOCK: Mutex<()> = Mutex::new(());
static TEST_UI_INITIALIZED: std::sync::Once = std::sync::Once::new();

pub fn initialize_test_ui() {
    TEST_UI_INITIALIZED.call_once(|| {
        i_slint_backend_testing::init_integration_test_with_system_time();
    });
}

pub fn lock_gst_tests() -> MutexGuard<'static, ()> {
    GST_TEST_LOCK
        .lock()
        .unwrap_or_else(|error| error.into_inner())
}

pub struct TestDirectory(pub PathBuf);

impl TestDirectory {
    pub fn new(name: &str) -> Self {
        let path = std::env::temp_dir().join(format!("optima-media-{name}-{}", std::process::id()));
        std::fs::create_dir_all(&path).expect("create media test directory");
        Self(path)
    }

    pub fn file(&self, name: &str) -> PathBuf {
        self.0.join(name)
    }
}

impl Drop for TestDirectory {
    fn drop(&mut self) {
        std::fs::remove_dir_all(&self.0).expect("remove media test directory");
    }
}

pub fn write_video(path: &Path) {
    write_media(
        "videotestsrc num-buffers=3 ! video/x-raw,width=16,height=16,framerate=1/1 ! vp8enc ! matroskamux ! filesink name=output",
        path,
    );
}

pub fn write_video_with_audio(path: &Path) {
    write_media(
        "videotestsrc num-buffers=3 ! video/x-raw,width=16,height=16,framerate=1/1 ! vp8enc ! matroskamux name=mux ! filesink name=output audiotestsrc num-buffers=3 ! audio/x-raw,rate=44100,channels=1 ! vorbisenc ! mux.",
        path,
    );
}

pub fn write_video_with_two_audio_tracks(path: &Path) {
    write_media(
        "videotestsrc num-buffers=3 ! video/x-raw,width=16,height=16,framerate=1/1 ! vp8enc ! matroskamux name=mux ! filesink name=output audiotestsrc num-buffers=3 ! audio/x-raw,rate=44100,channels=1 ! vorbisenc ! mux. audiotestsrc num-buffers=3 ! audio/x-raw,rate=48000,channels=2 ! vorbisenc ! mux.",
        path,
    );
}

pub fn write_compression_video(path: &Path) {
    // NOTE: 32x32 survives the 16x16 output cap and 1800 frames leave the cancel test a progress window.
    write_media(
        "videotestsrc num-buffers=1800 ! video/x-raw,width=32,height=32,framerate=30/1 ! vp8enc ! matroskamux ! filesink name=output",
        path,
    );
}

pub fn write_compression_video_with_two_audio_tracks(path: &Path) {
    write_media(
        "videotestsrc num-buffers=3 ! video/x-raw,width=16,height=16,framerate=1/1 ! vp8enc ! matroskamux name=mux ! filesink name=output audiotestsrc num-buffers=200 ! audio/x-raw,rate=44100,channels=1 ! vorbisenc ! mux. audiotestsrc num-buffers=200 ! audio/x-raw,rate=48000,channels=2 ! vorbisenc ! mux.",
        path,
    );
}

pub fn write_audio(path: &Path) {
    write_media(
        "audiotestsrc num-buffers=3 ! wavenc ! filesink name=output",
        path,
    );
}

pub fn write_image(path: &Path) {
    write_media(
        "videotestsrc num-buffers=1 ! video/x-raw,width=16,height=16 ! pngenc ! filesink name=output",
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
