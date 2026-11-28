use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

use gst::glib::prelude::*;
use gst::prelude::*;
use gstreamer as gst;

use super::EncodeError;
use super::files::JobFiles;
use super::plan::{Av1Encoder, ResolvedOptions, VideoCodec, av1_factory};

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

#[derive(Default)]
struct SignalState {
    setup_error: Mutex<Option<String>>,
    video_linked: AtomicBool,
    audio_linked: AtomicUsize,
    audio_ordinal: AtomicUsize,
}

pub(super) struct PassSignals {
    state: Arc<SignalState>,
    expected_audio_tracks: usize,
}

pub(super) fn run_pass(
    spec: PassSpec<'_>,
    duration_seconds: f64,
    cancel: &AtomicBool,
    progress: &mut dyn FnMut(super::EncodeProgress),
) -> Result<(), EncodeError> {
    let (pipeline, signals) = build_pipeline(spec)?;
    pipeline
        .set_state(gst::State::Playing)
        .map_err(|error| EncodeError::Pipeline(format!("Cannot start compression: {error}")))?;
    let result = wait_for_pass(
        &pipeline,
        &pipeline.bus().expect("pipeline has a bus"),
        pass_number(spec.output),
        &signals,
        duration_seconds,
        cancel,
        progress,
    );
    let _ = pipeline.set_state(gst::State::Null);
    result
}

fn build_pipeline(spec: PassSpec<'_>) -> Result<(gst::Pipeline, PassSignals), EncodeError> {
    let pipeline = gst::Pipeline::with_name("optima-compression");
    let source = make_element("uridecodebin")?;
    source.set_property("uri", spec.uri);
    pipeline.add(&source).map_err(|error| {
        EncodeError::Pipeline(format!("Cannot add the source decoder: {error}"))
    })?;
    let mux = match spec.output {
        PassOutput::Final => Some(build_mp4_output(&pipeline, spec.files)?),
        PassOutput::Analysis => None,
    };

    let signals = Arc::new(SignalState::default());
    // NOTE: a strong pipeline capture in pad-added closes a reference cycle through the source.
    let linker = PadLinker {
        pipeline: pipeline.downgrade(),
        mux,
        output: spec.output,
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

fn build_mp4_output(
    pipeline: &gst::Pipeline,
    files: &JobFiles,
) -> Result<gst::Element, EncodeError> {
    let mux = make_element("mp4mux")?;
    let sink = make_element("filesink")?;
    sink.set_property("location", path_to_location(&files.temporary_output)?);
    pipeline
        .add_many([&mux, &sink])
        .map_err(|error| EncodeError::Pipeline(format!("Cannot build the MP4 output: {error}")))?;
    link_elements(&mux, &sink)?;
    Ok(mux)
}

struct VideoPaths {
    analysis_output: PathBuf,
    encoder_cache: PathBuf,
}

struct PadLinker {
    pipeline: gst::glib::WeakRef<gst::Pipeline>,
    mux: Option<gst::Element>,
    output: PassOutput,
    options: ResolvedOptions,
    paths: VideoPaths,
    video_bitrate_bps: u32,
    video_stream_id: Option<String>,
    audio: Vec<SelectedAudio>,
    signals: Arc<SignalState>,
}

#[derive(Debug, PartialEq, Eq)]
enum PadRole {
    Video,
    Audio(usize),
    Discard,
}

#[derive(Clone, Copy)]
enum PadKind {
    Video,
    Audio,
    Other,
}

impl PadLinker {
    fn handle(&self, pad: &gst::Pad) {
        let Some(pipeline) = self.pipeline.upgrade() else {
            return;
        };
        if let Err(error) = self.route(pad, &pipeline) {
            record_setup_error(&self.signals.setup_error, error);
        }
    }

    fn route(&self, pad: &gst::Pad, pipeline: &gst::Pipeline) -> Result<(), EncodeError> {
        match self.classify(pad) {
            PadRole::Video => {
                if self.signals.video_linked.swap(true, Ordering::Relaxed) {
                    return link_discard_pad(pad, pipeline);
                }
                let queue = self.build_video_branch(pipeline)?;
                link_decode_pad(pad, &queue)
            }
            PadRole::Audio(position) => {
                let track = &self.audio[position];
                link_audio_pad(
                    pad,
                    position,
                    track,
                    self.output,
                    self.mux.as_ref(),
                    pipeline,
                )?;
                self.signals.audio_linked.fetch_add(1, Ordering::Relaxed);
                Ok(())
            }
            PadRole::Discard => link_discard_pad(pad, pipeline),
        }
    }

    fn build_video_branch(&self, pipeline: &gst::Pipeline) -> Result<gst::Element, EncodeError> {
        // NOTE: building on the matching pad keeps an unmatched source from leaving an unfed sink that blocks EOS.
        let queue = make_element("queue")?;
        let videorate = make_element("videorate")?;
        let videoconvert = make_element("videoconvert")?;
        let videoscale = make_element("videoscale")?;
        let caps = gst::Caps::builder("video/x-raw")
            .field("format", "I420")
            .field("width", self.options.width as i32)
            .field("height", self.options.height as i32)
            .field("framerate", self.options.frame_rate)
            .field("pixel-aspect-ratio", gst::Fraction::new(1, 1))
            .build();
        let capsfilter = gst::ElementFactory::make("capsfilter")
            .property("caps", &caps)
            .build()
            .map_err(|error| EncodeError::Pipeline(format!("Cannot create video caps: {error}")))?;
        let encoder = create_video_encoder(
            &self.options,
            pass_number(self.output),
            self.video_bitrate_bps,
            &self.paths.encoder_cache,
        )?;
        let elements = [&queue, &videorate, &videoconvert, &videoscale, &capsfilter];
        pipeline.add_many(elements).map_err(|error| {
            EncodeError::Pipeline(format!("Cannot build the video branch: {error}"))
        })?;
        pipeline.add(&encoder).map_err(|error| {
            EncodeError::Pipeline(format!("Cannot build the video branch: {error}"))
        })?;
        link_elements(&queue, &videorate)?;
        link_elements(&videorate, &videoconvert)?;
        link_elements(&videoconvert, &videoscale)?;
        link_elements(&videoscale, &capsfilter)?;
        link_elements(&capsfilter, &encoder)?;
        self.link_video_output(pipeline, &encoder)?;
        for element in elements.into_iter().chain([&encoder]) {
            element.sync_state_with_parent().map_err(|error| {
                EncodeError::Pipeline(format!("Cannot start the video branch: {error}"))
            })?;
        }
        Ok(queue)
    }

    fn link_video_output(
        &self,
        pipeline: &gst::Pipeline,
        encoder: &gst::Element,
    ) -> Result<(), EncodeError> {
        match self.output {
            PassOutput::Final => {
                let mux = self.mux.as_ref().expect("final pass has an MP4 mux");
                let video_pad = mux.request_pad_simple("video_0").ok_or_else(|| {
                    EncodeError::Pipeline("Cannot create the MP4 video track.".into())
                })?;
                link_pads(
                    encoder.static_pad("src").expect("encoder has src"),
                    &video_pad,
                )
            }
            PassOutput::Analysis => {
                let sink = analysis_output_sink(self.options.codec, &self.paths.analysis_output)?;
                pipeline.add(&sink).map_err(|error| {
                    EncodeError::Pipeline(format!("Cannot add pass 1 output: {error}"))
                })?;
                sink.sync_state_with_parent().map_err(|error| {
                    EncodeError::Pipeline(format!("Cannot start pass 1 output: {error}"))
                })?;
                link_elements(encoder, &sink)
            }
        }
    }

    fn classify(&self, pad: &gst::Pad) -> PadRole {
        let stream_id = pad.stream_id().map(|id| id.to_string());
        if let Some(role) = matching_stream_role(
            self.video_stream_id.as_deref(),
            &self.audio,
            stream_id.as_deref(),
        ) {
            return role;
        }
        let kind = media_kind(pad.current_caps().as_ref());
        fallback_role(
            self.video_stream_id.as_deref(),
            &self.audio,
            kind,
            &self.signals.audio_ordinal,
        )
    }
}

fn matching_stream_role(
    video_stream_id: Option<&str>,
    audio: &[SelectedAudio],
    stream_id: Option<&str>,
) -> Option<PadRole> {
    let stream_id = stream_id?;
    if video_stream_id == Some(stream_id) {
        return Some(PadRole::Video);
    }
    audio
        .iter()
        .position(|track| track.stream_id.as_deref() == Some(stream_id))
        .map(PadRole::Audio)
}

fn media_kind(caps: Option<&gst::Caps>) -> PadKind {
    let name = caps
        .and_then(|caps| caps.structure(0))
        .map(|structure| structure.name().to_owned());
    match name.as_deref() {
        Some("video/x-raw") => PadKind::Video,
        Some("audio/x-raw") => PadKind::Audio,
        _ => PadKind::Other,
    }
}

fn fallback_role(
    video_stream_id: Option<&str>,
    audio: &[SelectedAudio],
    kind: PadKind,
    audio_ordinal: &AtomicUsize,
) -> PadRole {
    match kind {
        PadKind::Video if video_stream_id.is_none() => PadRole::Video,
        PadKind::Audio if audio.iter().all(|track| track.stream_id.is_none()) => {
            let ordinal = audio_ordinal.fetch_add(1, Ordering::Relaxed);
            match audio.iter().position(|track| track.ordinal == ordinal) {
                Some(position) => PadRole::Audio(position),
                None => PadRole::Discard,
            }
        }
        _ => PadRole::Discard,
    }
}

fn analysis_output_sink(codec: VideoCodec, output: &Path) -> Result<gst::Element, EncodeError> {
    if codec == VideoCodec::H264 {
        return make_element("fakesink");
    }
    let sink = make_element("filesink")?;
    sink.set_property("location", path_to_location(output)?);
    sink.set_property("async", false);
    Ok(sink)
}

fn create_video_encoder(
    options: &ResolvedOptions,
    pass: u8,
    video_bitrate_bps: u32,
    encoder_cache: &Path,
) -> Result<gst::Element, EncodeError> {
    match options.codec {
        VideoCodec::H264 => {
            let encoder = make_element("x264enc")?;
            encoder.set_property_from_str("pass", if pass == 1 { "pass1" } else { "pass2" });
            encoder.set_property("bitrate", video_bitrate_bps.div_ceil(1000));
            encoder.set_property_from_str("speed-preset", "medium");
            encoder.set_property("multipass-cache-file", path_to_location(encoder_cache)?);
            Ok(encoder)
        }
        VideoCodec::Av1 => match options.av1_encoder.expect("AV1 encoder selected") {
            Av1Encoder::Svt => {
                let encoder = make_element(av1_factory(Av1Encoder::Svt))?;
                encoder.set_property("target-bitrate", video_bitrate_bps.div_ceil(1000));
                encoder.set_property("preset", 10u32);
                Ok(encoder)
            }
            Av1Encoder::Rav1e => {
                let bitrate = i32::try_from(video_bitrate_bps).map_err(|_| {
                    EncodeError::InvalidOptions("The target size is too large for rav1enc.".into())
                })?;
                let encoder = make_element(av1_factory(Av1Encoder::Rav1e))?;
                encoder.set_property("bitrate", bitrate);
                encoder.set_property("speed-preset", 6u32);
                Ok(encoder)
            }
        },
    }
}

fn link_elements(source: &gst::Element, destination: &gst::Element) -> Result<(), EncodeError> {
    source.link(destination).map_err(|error| {
        EncodeError::Pipeline(format!("Cannot link compression elements: {error}"))
    })
}

fn link_pads(source: gst::Pad, destination: &gst::Pad) -> Result<(), EncodeError> {
    source
        .link(destination)
        .map(|_| ())
        .map_err(|error| EncodeError::Pipeline(format!("Cannot link compression pads: {error}")))
}

fn link_decode_pad(pad: &gst::Pad, destination: &gst::Element) -> Result<(), EncodeError> {
    let sink = destination
        .static_pad("sink")
        .ok_or_else(|| EncodeError::Pipeline("A compression branch has no sink pad.".into()))?;
    link_pads(pad.clone(), &sink)
}

fn link_audio_pad(
    pad: &gst::Pad,
    position: usize,
    track: &SelectedAudio,
    output: PassOutput,
    mux: Option<&gst::Element>,
    pipeline: &gst::Pipeline,
) -> Result<(), EncodeError> {
    let queue = make_element("queue")?;
    let convert = make_element("audioconvert")?;
    let resample = make_element("audioresample")?;
    let final_pass = matches!(output, PassOutput::Final);
    let tail = if final_pass {
        let encoder = make_element("avenc_aac")?;
        encoder.set_property("bitrate", track.bitrate_bps as i32);
        encoder
    } else {
        let sink = make_element("fakesink")?;
        sink.set_property("sync", false);
        sink
    };
    let elements = [&queue, &convert, &resample, &tail];
    pipeline.add_many(elements).map_err(|error| {
        EncodeError::Pipeline(format!("Cannot add audio track {position}: {error}"))
    })?;
    for element in elements {
        element.sync_state_with_parent().map_err(|error| {
            EncodeError::Pipeline(format!("Cannot start audio track {position}: {error}"))
        })?;
    }
    link_decode_pad(pad, &queue)?;
    link_elements(&queue, &convert)?;
    link_elements(&convert, &resample)?;
    link_elements(&resample, &tail)?;
    if !final_pass {
        return Ok(());
    }
    let mux = mux.expect("final pass has an MP4 mux");
    let mux_pad = mux
        .request_pad_simple(&format!("audio_{position}"))
        .ok_or_else(|| EncodeError::Pipeline(format!("Cannot create audio track {position}.")))?;
    link_pads(
        tail.static_pad("src").expect("AAC encoder has src"),
        &mux_pad,
    )
}

fn link_discard_pad(pad: &gst::Pad, pipeline: &gst::Pipeline) -> Result<(), EncodeError> {
    let sink = make_element("fakesink")?;
    sink.set_property("sync", false);
    sink.set_property("async", false);
    pipeline.add(&sink).map_err(|error| {
        EncodeError::Pipeline(format!("Cannot discard a source stream: {error}"))
    })?;
    sink.sync_state_with_parent().map_err(|error| {
        EncodeError::Pipeline(format!("Cannot discard a source stream: {error}"))
    })?;
    link_decode_pad(pad, &sink)
}

fn setup_failure(state: &SignalState) -> Option<String> {
    state
        .setup_error
        .lock()
        .unwrap_or_else(|error| error.into_inner())
        .clone()
}

fn record_setup_error(error: &Mutex<Option<String>>, failure: EncodeError) {
    let mut guard = error.lock().unwrap_or_else(|error| error.into_inner());
    if guard.is_none() {
        *guard = Some(failure.to_string());
    }
}

fn wait_for_pass(
    pipeline: &gst::Pipeline,
    bus: &gst::Bus,
    pass: u8,
    signals: &PassSignals,
    duration_seconds: f64,
    cancel: &AtomicBool,
    progress: &mut dyn FnMut(super::EncodeProgress),
) -> Result<(), EncodeError> {
    loop {
        if cancel.load(Ordering::Relaxed) {
            return Err(EncodeError::Cancelled);
        }
        if let Some(error) = setup_failure(&signals.state) {
            return Err(EncodeError::Pipeline(error));
        }
        if let Some(message) = bus.timed_pop_filtered(
            gst::ClockTime::from_nseconds(100_000_000),
            &[gst::MessageType::Eos, gst::MessageType::Error],
        ) {
            match message.view() {
                gst::MessageView::Eos(_) => break,
                gst::MessageView::Error(error) => {
                    return Err(EncodeError::Pipeline(format!(
                        "Compression pass {pass} failed: {} ({:?})",
                        error.error(),
                        error.debug()
                    )));
                }
                _ => {}
            }
        }
        if let Some(position) = pipeline.query_position::<gst::ClockTime>() {
            let fraction =
                (position.nseconds() as f64 / 1_000_000_000.0 / duration_seconds).clamp(0.0, 1.0);
            let overall = if pass == 1 {
                fraction * 0.5
            } else {
                0.5 + fraction * 0.5
            };
            progress(super::EncodeProgress {
                pass,
                fraction: overall as f32,
            });
        }
    }
    if cancel.load(Ordering::Relaxed) {
        return Err(EncodeError::Cancelled);
    }
    if let Some(error) = setup_failure(&signals.state) {
        return Err(EncodeError::Pipeline(error));
    }
    if !signals.state.video_linked.load(Ordering::Relaxed) {
        return Err(EncodeError::Media(
            "The source did not provide a decodable video stream.".into(),
        ));
    }
    if signals.state.audio_linked.load(Ordering::Relaxed) != signals.expected_audio_tracks {
        return Err(EncodeError::Media(
            "The source did not provide every selected audio stream.".into(),
        ));
    }
    Ok(())
}

fn path_to_location(path: &Path) -> Result<String, EncodeError> {
    path.to_str()
        .map(str::to_owned)
        .ok_or_else(|| EncodeError::Io("The compression path is not valid UTF-8.".into()))
}

fn make_element(name: &str) -> Result<gst::Element, EncodeError> {
    let factory = gst::ElementFactory::find(name)
        .ok_or_else(|| EncodeError::MissingPlugin(format!("Missing GStreamer plugin: {name}.")))?;
    factory
        .create()
        .build()
        .map_err(|error| EncodeError::Pipeline(format!("Cannot create {name}: {error}")))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::compress::plan::BitratePlan;
    use crate::test_support::TestDirectory;
    use std::path::Path;

    #[test]
    fn a_built_pipeline_does_not_keep_itself_alive() {
        let _gst = crate::test_support::lock_gst_tests();
        gst::init().expect("initialize GStreamer");
        let directory = TestDirectory::new("pipeline-cycle");
        let files = JobFiles::new(&directory.file("output"), Path::new("/videos/clip.mkv"))
            .expect("create job files");
        let uri = gst::glib::filename_to_uri("/videos/clip.mkv", None).expect("source uri");
        let options = ResolvedOptions {
            codec: VideoCodec::H264,
            av1_encoder: None,
            frame_rate: gst::Fraction::new(15, 1),
            width: 16,
            height: 16,
            bitrate: BitratePlan {
                total_bitrate_bps: 200_000,
                video_bitrate_bps: 100_000,
                audio_bitrate_bps: 0,
                audio_track_bitrates: Vec::new(),
            },
        };
        let selection = StreamSelection {
            video_stream_id: None,
            audio: Vec::new(),
        };
        let (pipeline, signals) = build_pipeline(PassSpec {
            uri: uri.as_str(),
            options: &options,
            selection: &selection,
            video_bitrate_bps: 100_000,
            output: PassOutput::Analysis,
            files: &files,
        })
        .expect("build an analysis pipeline");
        let weak = pipeline.downgrade();

        drop(signals);
        drop(pipeline);

        assert!(
            weak.upgrade().is_none(),
            "a pad-added handler must not keep the pipeline alive"
        );
    }

    #[test]
    fn stream_ids_override_the_media_ordinal() {
        let audio = vec![
            SelectedAudio {
                stream_id: Some(String::from("audio-9")),
                ordinal: 0,
                bitrate_bps: 96_000,
            },
            SelectedAudio {
                stream_id: Some(String::from("audio-8")),
                ordinal: 1,
                bitrate_bps: 96_000,
            },
        ];

        assert_eq!(
            matching_stream_role(Some("video-7"), &audio, Some("video-7")),
            Some(PadRole::Video)
        );
        assert_eq!(
            matching_stream_role(Some("video-7"), &audio, Some("audio-8")),
            Some(PadRole::Audio(1)),
            "the second selected track must win by stream id, not by pad order"
        );
        assert_eq!(
            matching_stream_role(Some("video-7"), &audio, Some("audio-9")),
            Some(PadRole::Audio(0))
        );
        assert_eq!(
            matching_stream_role(Some("video-7"), &audio, Some("cover-art")),
            None
        );
    }

    #[test]
    fn missing_discovery_ids_fall_back_to_caps_and_ordinals() {
        let audio = vec![SelectedAudio {
            stream_id: None,
            ordinal: 1,
            bitrate_bps: 96_000,
        }];
        let counter = AtomicUsize::new(0);

        assert_eq!(
            fallback_role(None, &[], PadKind::Video, &counter),
            PadRole::Video
        );
        assert_eq!(
            fallback_role(None, &audio, PadKind::Audio, &counter),
            PadRole::Discard,
            "ordinal 0 is not selected"
        );
        assert_eq!(
            fallback_role(None, &audio, PadKind::Audio, &counter),
            PadRole::Audio(0),
            "ordinal 1 is selected"
        );
        assert_eq!(
            fallback_role(Some("video-7"), &audio, PadKind::Video, &counter),
            PadRole::Discard,
            "a known video id must not fall back to any video pad"
        );
    }

    #[test]
    fn av1_encoder_factories_are_the_element_names() {
        assert_eq!(av1_factory(Av1Encoder::Svt), "svtav1enc");
        assert_eq!(av1_factory(Av1Encoder::Rav1e), "rav1enc");
    }

    #[test]
    fn rav1e_selection_builds_the_rav1enc_factory() {
        let _gst = crate::test_support::lock_gst_tests();
        gst::init().expect("initialize GStreamer");
        if gst::ElementFactory::find("rav1enc").is_none() {
            eprintln!("skipping rav1enc property check: the plugin is not installed");
            return;
        }
        let directory = TestDirectory::new("pipeline-rav1enc");
        let files = JobFiles::new(&directory.file("output"), Path::new("/videos/clip.mkv"))
            .expect("create job files");
        let options = ResolvedOptions {
            codec: VideoCodec::Av1,
            av1_encoder: Some(Av1Encoder::Rav1e),
            frame_rate: gst::Fraction::new(15, 1),
            width: 16,
            height: 16,
            bitrate: BitratePlan {
                total_bitrate_bps: 200_000,
                video_bitrate_bps: 100_000,
                audio_bitrate_bps: 0,
                audio_track_bitrates: Vec::new(),
            },
        };
        let encoder = create_video_encoder(&options, 2, 100_000, &files.encoder_cache)
            .expect("create the rav1enc element");

        assert_eq!(
            encoder.factory().expect("element factory").name(),
            "rav1enc"
        );
        assert_eq!(encoder.property::<i32>("bitrate"), 100_000);
    }

    #[test]
    fn an_unmatched_video_id_fails_the_pass_without_hanging() {
        let _gst = crate::test_support::lock_gst_tests();
        gst::init().expect("initialize GStreamer");
        let directory = TestDirectory::new("pipeline-stale-video");
        let source = directory.file("clip.mkv");
        crate::test_support::write_compression_video(&source);
        let uri =
            gst::glib::filename_to_uri(source.canonicalize().expect("canonical source"), None)
                .expect("source uri");
        let files = JobFiles::new(&directory.file("output"), &source).expect("create job files");
        let options = ResolvedOptions {
            codec: VideoCodec::H264,
            av1_encoder: None,
            frame_rate: gst::Fraction::new(15, 1),
            width: 16,
            height: 16,
            bitrate: BitratePlan {
                total_bitrate_bps: 200_000,
                video_bitrate_bps: 100_000,
                audio_bitrate_bps: 0,
                audio_track_bitrates: Vec::new(),
            },
        };
        let selection = StreamSelection {
            video_stream_id: Some(String::from("missing-stream")),
            audio: Vec::new(),
        };

        let error = run_pass(
            PassSpec {
                uri: uri.as_str(),
                options: &options,
                selection: &selection,
                video_bitrate_bps: 100_000,
                output: PassOutput::Analysis,
                files: &files,
            },
            60.0,
            &AtomicBool::new(false),
            &mut |_| {},
        )
        .expect_err("an unmatched video id must fail the pass");

        assert!(matches!(error, EncodeError::Media(_)), "{error:?}");
    }
}
