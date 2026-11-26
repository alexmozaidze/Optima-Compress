use std::fmt;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

use gst::prelude::*;
use gstreamer as gst;

use crate::EncodingOptions;
use crate::media::VideoFile;

const MEBIBYTE: f64 = 1024.0 * 1024.0;
const CONTAINER_RESERVE_BYTES: u64 = 64 * 1024;
const AUDIO_BITRATE_BPS: u64 = 128_000;
const MIN_VIDEO_BITRATE_BPS: u64 = 100_000;
static NEXT_JOB_ID: AtomicU64 = AtomicU64::new(1);

#[derive(Debug)]
pub(crate) enum EncodeError {
    Cancelled,
    InvalidOptions(String),
    MissingPlugin(String),
    Media(String),
    Pipeline(String),
    Io(String),
}

impl fmt::Display for EncodeError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Cancelled => formatter.write_str("Compression was cancelled."),
            Self::InvalidOptions(message)
            | Self::MissingPlugin(message)
            | Self::Media(message)
            | Self::Pipeline(message)
            | Self::Io(message) => formatter.write_str(message),
        }
    }
}

impl std::error::Error for EncodeError {}

#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct EncodeProgress {
    pub pass: u8,
    pub fraction: f32,
}

#[derive(Debug)]
pub(crate) struct EncodeReport {
    pub output_path: PathBuf,
    #[cfg(test)]
    pub output_bytes: u64,
    #[cfg(test)]
    pub analysis_bytes: u64,
    #[cfg(test)]
    pub passes: u8,
}

#[derive(Debug)]
pub(crate) struct EncodeRequest {
    pub source: PathBuf,
    pub options: EncodingOptions,
    pub audio_streams: Vec<usize>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct BitratePlan {
    pub total_bitrate_bps: u32,
    pub video_bitrate_bps: u32,
    pub audio_bitrate_bps: u32,
    pub audio_track_bitrates: Vec<u32>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum VideoCodec {
    H264,
    Av1,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Av1Encoder {
    Svt,
    Rav1e,
}

#[derive(Debug)]
struct ResolvedOptions {
    codec: VideoCodec,
    av1_encoder: Option<Av1Encoder>,
    frame_rate: gst::Fraction,
    width: u32,
    height: u32,
    bitrate: BitratePlan,
}

#[derive(Debug)]
struct JobFiles {
    directory: PathBuf,
    output_path: PathBuf,
    temporary_output: PathBuf,
    analysis_output: PathBuf,
    encoder_cache: PathBuf,
}

impl JobFiles {
    fn new(output_directory: &Path, source: &Path) -> Result<Self, EncodeError> {
        std::fs::create_dir_all(output_directory).map_err(|error| {
            EncodeError::Io(format!("Cannot create the output directory: {error}"))
        })?;
        let job_id = NEXT_JOB_ID.fetch_add(1, Ordering::Relaxed);
        let mut attempt = 0;
        let directory = loop {
            let candidate =
                output_directory.join(format!(".optima-{}-{job_id}-{attempt}", std::process::id()));
            match std::fs::create_dir(&candidate) {
                Ok(()) => break candidate,
                Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => {
                    attempt += 1;
                    continue;
                }
                Err(error) => {
                    return Err(EncodeError::Io(format!(
                        "Cannot create a temporary compression directory: {error}"
                    )));
                }
            }
        };
        let stem = source
            .file_stem()
            .map(|stem| stem.to_string_lossy().into_owned())
            .filter(|stem| !stem.is_empty())
            .unwrap_or_else(|| String::from("video"));
        let output_path = available_output_path(output_directory, &stem);
        Ok(Self {
            temporary_output: directory.join("output.mp4"),
            analysis_output: directory.join("analysis.av1"),
            encoder_cache: directory.join("x264-two-pass"),
            output_path,
            directory,
        })
    }

    fn analysis_bytes(&self, codec: VideoCodec) -> u64 {
        if codec == VideoCodec::Av1 {
            return std::fs::metadata(&self.analysis_output)
                .map(|metadata| metadata.len())
                .unwrap_or(0);
        }
        let Ok(entries) = std::fs::read_dir(&self.directory) else {
            return 0;
        };
        entries
            .filter_map(Result::ok)
            .filter(|entry| {
                entry
                    .file_name()
                    .to_string_lossy()
                    .starts_with("x264-two-pass")
            })
            .filter_map(|entry| entry.metadata().ok())
            .filter(|metadata| metadata.is_file())
            .map(|metadata| metadata.len())
            .sum()
    }

    fn refresh_output_path(&mut self) {
        if path_exists(&self.output_path) {
            let stem = self
                .output_path
                .file_stem()
                .and_then(|stem| stem.to_str())
                .unwrap_or("video");
            self.output_path = available_output_path(
                self.output_path.parent().expect("output path has a parent"),
                stem,
            );
        }
    }
}

impl Drop for JobFiles {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.directory);
    }
}

fn path_exists(path: &Path) -> bool {
    std::fs::symlink_metadata(path).is_ok()
}

fn available_output_path(directory: &Path, stem: &str) -> PathBuf {
    for suffix in 1.. {
        let name = if suffix == 1 {
            format!("{stem}.mp4")
        } else {
            format!("{stem}-{suffix}.mp4")
        };
        let candidate = directory.join(name);
        if !path_exists(&candidate) {
            return candidate;
        }
    }
    unreachable!("output suffix loop always returns")
}

pub(crate) fn default_output_directory() -> Result<PathBuf, EncodeError> {
    let home = if cfg!(windows) {
        std::env::var_os("USERPROFILE")
    } else {
        std::env::var_os("HOME")
    }
    .ok_or_else(|| {
        EncodeError::Io("Cannot find the home directory for compressed videos.".into())
    })?;
    Ok(PathBuf::from(home).join("Videos").join("Compressed"))
}

pub(crate) fn bitrate_plan(
    target_megabytes: f64,
    duration_seconds: f64,
    audio_track_count: usize,
) -> Result<BitratePlan, EncodeError> {
    if !target_megabytes.is_finite() || target_megabytes <= 0.0 {
        return Err(EncodeError::InvalidOptions(
            "The target size must be a positive, finite number.".into(),
        ));
    }
    if !duration_seconds.is_finite() || duration_seconds <= 0.0 {
        return Err(EncodeError::Media(
            "Cannot determine a positive duration for this video.".into(),
        ));
    }
    let target_bytes = (target_megabytes * MEBIBYTE).round();
    if !target_bytes.is_finite() || target_bytes >= u64::MAX as f64 {
        return Err(EncodeError::InvalidOptions(
            "The target size is too large.".into(),
        ));
    }
    let total_bitrate = ((target_bytes as u64).saturating_sub(CONTAINER_RESERVE_BYTES) as f64 * 8.0
        / duration_seconds)
        .floor() as u64;
    let audio_bitrate = if audio_track_count == 0 {
        0
    } else {
        AUDIO_BITRATE_BPS.min(total_bitrate / 4)
    };
    let video_bitrate = total_bitrate.saturating_sub(audio_bitrate);
    if video_bitrate < MIN_VIDEO_BITRATE_BPS {
        return Err(EncodeError::InvalidOptions(
            "The target size is too small for the selected audio and video duration.".into(),
        ));
    }
    let total_bitrate = u32::try_from(total_bitrate)
        .map_err(|_| EncodeError::InvalidOptions("The target size is too large.".into()))?;
    let video_bitrate = u32::try_from(video_bitrate)
        .map_err(|_| EncodeError::InvalidOptions("The target size is too large.".into()))?;
    let audio_bitrate = u32::try_from(audio_bitrate)
        .map_err(|_| EncodeError::InvalidOptions("The target size is too large.".into()))?;
    let audio_track_bitrates = split_audio_bitrate(audio_bitrate, audio_track_count)?;
    Ok(BitratePlan {
        total_bitrate_bps: total_bitrate,
        video_bitrate_bps: video_bitrate,
        audio_bitrate_bps: audio_bitrate,
        audio_track_bitrates,
    })
}

fn split_audio_bitrate(total: u32, track_count: usize) -> Result<Vec<u32>, EncodeError> {
    if track_count == 0 {
        return Ok(Vec::new());
    }
    let per_track = total / track_count as u32;
    let remainder = total % track_count as u32;
    Ok((0..track_count)
        .map(|index| per_track + u32::from(index < remainder as usize))
        .collect())
}

fn parse_positive_number(value: &str, field: &str) -> Result<f64, EncodeError> {
    let number = value.trim().parse::<f64>().map_err(|_| {
        EncodeError::InvalidOptions(format!("The {field} must be a positive number."))
    })?;
    if !number.is_finite() || number <= 0.0 {
        return Err(EncodeError::InvalidOptions(format!(
            "The {field} must be a positive, finite number."
        )));
    }
    Ok(number)
}

fn resolve_options(
    options: &EncodingOptions,
    video: &VideoFile,
    audio_track_count: usize,
) -> Result<ResolvedOptions, EncodeError> {
    let codec = match options.codec {
        0 => VideoCodec::H264,
        1 => VideoCodec::Av1,
        _ => {
            return Err(EncodeError::InvalidOptions(
                "The selected video codec is not supported.".into(),
            ));
        }
    };
    let av1_encoder = match codec {
        VideoCodec::H264 => None,
        VideoCodec::Av1 => Some(select_av1_encoder()?),
    };
    let frame_rate = match options.frame_rate {
        0 => 60.0,
        1 => 30.0,
        2 => 15.0,
        3 => parse_positive_number(&options.custom_frame_rate, "frame rate")?,
        _ => {
            return Err(EncodeError::InvalidOptions(
                "The selected frame rate is not supported.".into(),
            ));
        }
    };
    let frame_rate = if [60.0, 30.0, 15.0].contains(&frame_rate) {
        gst::Fraction::new(frame_rate as i32, 1)
    } else {
        gst::Fraction::approximate_f64(frame_rate).ok_or_else(|| {
            EncodeError::InvalidOptions("The frame rate is outside the supported range.".into())
        })?
    };
    let (width, height) = output_dimensions(video.width(), video.height(), options)?;
    let target_megabytes = match options.size {
        0 => 20.0,
        1 => 25.0,
        2 => 64.0,
        3 => parse_positive_number(&options.custom_size, "target size")?,
        _ => {
            return Err(EncodeError::InvalidOptions(
                "The selected target size is not supported.".into(),
            ));
        }
    };
    let duration = video
        .duration()
        .map(|duration| duration.nseconds() as f64 / 1_000_000_000.0)
        .ok_or_else(|| EncodeError::Media("Cannot determine the video duration.".into()))?;
    let bitrate = bitrate_plan(target_megabytes, duration, audio_track_count)?;
    Ok(ResolvedOptions {
        codec,
        av1_encoder,
        frame_rate,
        width,
        height,
        bitrate,
    })
}

fn output_dimensions(
    source_width: u32,
    source_height: u32,
    options: &EncodingOptions,
) -> Result<(u32, u32), EncodeError> {
    if source_width == 0 || source_height == 0 {
        return Err(EncodeError::Media(
            "Cannot determine the video resolution.".into(),
        ));
    }
    let (width, height) = match options.resolution {
        0 => scaled_preset_dimensions(source_width, source_height, 480),
        1 => scaled_preset_dimensions(source_width, source_height, 720),
        2 => scaled_preset_dimensions(source_width, source_height, 1080),
        3 => {
            let maximum_width = parse_positive_number(&options.custom_width, "width")?;
            let maximum_height = parse_positive_number(&options.custom_height, "height")?;
            if maximum_width > u32::MAX as f64 || maximum_height > u32::MAX as f64 {
                return Err(EncodeError::InvalidOptions(
                    "The custom resolution is too large.".into(),
                ));
            }
            let scale =
                (maximum_width / source_width as f64).min(maximum_height / source_height as f64);
            (
                (source_width as f64 * scale).round() as u32,
                (source_height as f64 * scale).round() as u32,
            )
        }
        _ => {
            return Err(EncodeError::InvalidOptions(
                "The selected resolution is not supported.".into(),
            ));
        }
    };
    let width = even_dimension(width)?;
    let height = even_dimension(height)?;
    Ok((width, height))
}

fn scaled_preset_dimensions(source_width: u32, source_height: u32, preset: u32) -> (u32, u32) {
    if source_width >= source_height {
        (
            (source_width as f64 * preset as f64 / source_height as f64).round() as u32,
            preset,
        )
    } else {
        (
            preset,
            (source_height as f64 * preset as f64 / source_width as f64).round() as u32,
        )
    }
}

fn even_dimension(value: u32) -> Result<u32, EncodeError> {
    if value < 2 {
        return Err(EncodeError::InvalidOptions(
            "The selected resolution is too small.".into(),
        ));
    }
    Ok(value - value % 2)
}

fn select_av1_encoder() -> Result<Av1Encoder, EncodeError> {
    if gst::ElementFactory::find("svtav1enc").is_some() {
        return Ok(Av1Encoder::Svt);
    }
    if gst::ElementFactory::find("rav1e").is_some() {
        return Ok(Av1Encoder::Rav1e);
    }
    Err(EncodeError::MissingPlugin(
        "AV1 compression requires the GStreamer svtav1enc or rav1e encoder plugin.".into(),
    ))
}

fn require_elements(names: &[&str]) -> Result<(), EncodeError> {
    if let Some(name) = names
        .iter()
        .find(|name| gst::ElementFactory::find(name).is_none())
    {
        return Err(EncodeError::MissingPlugin(format!(
            "Compression requires the GStreamer {name} plugin."
        )));
    }
    Ok(())
}

fn make_element(name: &str) -> Result<gst::Element, EncodeError> {
    let factory = gst::ElementFactory::find(name)
        .ok_or_else(|| EncodeError::MissingPlugin(format!("Missing GStreamer plugin: {name}.")))?;
    factory
        .create()
        .build()
        .map_err(|error| EncodeError::Pipeline(format!("Cannot create {name}: {error}")))
}

fn path_string(path: &Path) -> Result<String, EncodeError> {
    path.to_str()
        .map(str::to_owned)
        .ok_or_else(|| EncodeError::Io("The compression path is not valid UTF-8.".into()))
}

fn probe_source(request: &EncodeRequest) -> Result<VideoFile, EncodeError> {
    let batch =
        crate::media::inspect_files(vec![request.source.clone()]).map_err(EncodeError::Media)?;
    if let Some(rejection) = batch.rejected.first() {
        return Err(EncodeError::Media(rejection.error.to_string()));
    }
    batch.videos.into_iter().next().ok_or_else(|| {
        EncodeError::Media("The selected source is not a video with a decodable stream.".into())
    })
}

pub(crate) fn encode(
    request: &EncodeRequest,
    output_directory: &Path,
    cancel: &AtomicBool,
    progress: &mut dyn FnMut(EncodeProgress),
) -> Result<EncodeReport, EncodeError> {
    gst::init()
        .map_err(|error| EncodeError::Pipeline(format!("Cannot initialize GStreamer: {error}")))?;
    let mut audio_streams = request.audio_streams.clone();
    audio_streams.sort_unstable();
    audio_streams.dedup();
    let video = probe_source(request)?;
    if audio_streams
        .iter()
        .any(|index| *index >= video.audio_tracks().len())
    {
        return Err(EncodeError::Media(
            "The selected audio tracks no longer match the source streams.".into(),
        ));
    }
    let resolved = resolve_options(&request.options, &video, audio_streams.len())?;
    require_elements(&[
        "uridecodebin",
        "queue",
        "videorate",
        "videoconvert",
        "videoscale",
        "capsfilter",
        "fakesink",
        "mp4mux",
        "filesink",
    ])?;
    if !audio_streams.is_empty() {
        require_elements(&["audioconvert", "audioresample", "avenc_aac"])?;
    }
    if resolved.codec == VideoCodec::H264 {
        require_elements(&["x264enc"])?;
    }

    let source = request
        .source
        .canonicalize()
        .map_err(|error| EncodeError::Media(format!("Cannot read the source video: {error}")))?;
    let uri = gst::glib::filename_to_uri(source, None)
        .map_err(|error| EncodeError::Media(format!("Cannot open the source video: {error}")))?;
    let mut files = JobFiles::new(output_directory, &request.source)?;
    progress(EncodeProgress {
        pass: 1,
        fraction: 0.0,
    });
    run_pass(
        PassSpec {
            uri: &uri,
            options: &resolved,
            audio_streams: &audio_streams,
            pass: 1,
            video_bitrate_bps: resolved.bitrate.video_bitrate_bps,
            audio_track_bitrates: &[],
            output: PassOutput::Analysis,
            files: &files,
        },
        video.duration().expect("duration checked above").nseconds() as f64 / 1_000_000_000.0,
        cancel,
        progress,
    )?;
    let analysis_bytes = files.analysis_bytes(resolved.codec);
    if analysis_bytes == 0 {
        return Err(EncodeError::Pipeline(
            "Pass 1 did not produce encoder analysis data.".into(),
        ));
    }
    if cancel.load(Ordering::Relaxed) {
        return Err(EncodeError::Cancelled);
    }

    let final_video_bitrate = if resolved.codec == VideoCodec::Av1 {
        let duration =
            video.duration().expect("duration checked above").nseconds() as f64 / 1_000_000_000.0;
        let desired_bytes = resolved.bitrate.video_bitrate_bps as f64 * duration / 8.0;
        let corrected = (resolved.bitrate.video_bitrate_bps as f64 * desired_bytes
            / analysis_bytes as f64)
            .round()
            .clamp(
                64_000.0,
                (resolved.bitrate.video_bitrate_bps as f64 * 4.0).min(i32::MAX as f64),
            );
        corrected as u32
    } else {
        resolved.bitrate.video_bitrate_bps
    };
    progress(EncodeProgress {
        pass: 2,
        fraction: 0.5,
    });
    run_pass(
        PassSpec {
            uri: &uri,
            options: &resolved,
            audio_streams: &audio_streams,
            pass: 2,
            video_bitrate_bps: final_video_bitrate,
            audio_track_bitrates: &resolved.bitrate.audio_track_bitrates,
            output: PassOutput::Final,
            files: &files,
        },
        video.duration().expect("duration checked above").nseconds() as f64 / 1_000_000_000.0,
        cancel,
        progress,
    )?;
    if cancel.load(Ordering::Relaxed) {
        return Err(EncodeError::Cancelled);
    }
    files.refresh_output_path();
    std::fs::rename(&files.temporary_output, &files.output_path).map_err(|error| {
        EncodeError::Io(format!(
            "Cannot finalize the compressed video at {}: {error}",
            files.output_path.display()
        ))
    })?;
    if cancel.load(Ordering::Relaxed) {
        let _ = std::fs::remove_file(&files.output_path);
        return Err(EncodeError::Cancelled);
    }
    let output_bytes = std::fs::metadata(&files.output_path)
        .map_err(|error| EncodeError::Io(format!("Cannot read the compressed video: {error}")))?
        .len();
    #[cfg(not(test))]
    let _ = output_bytes;
    progress(EncodeProgress {
        pass: 2,
        fraction: 1.0,
    });
    Ok(EncodeReport {
        output_path: files.output_path.clone(),
        #[cfg(test)]
        output_bytes,
        #[cfg(test)]
        analysis_bytes,
        #[cfg(test)]
        passes: 2,
    })
}

#[derive(Clone, Copy)]
enum PassOutput {
    Analysis,
    Final,
}

#[derive(Clone, Copy)]
struct PassSpec<'a> {
    uri: &'a str,
    options: &'a ResolvedOptions,
    audio_streams: &'a [usize],
    pass: u8,
    video_bitrate_bps: u32,
    audio_track_bitrates: &'a [u32],
    output: PassOutput,
    files: &'a JobFiles,
}

struct PassPipelines {
    setup_error: Arc<Mutex<Option<String>>>,
    video_linked: Arc<AtomicBool>,
    audio_linked: Arc<AtomicUsize>,
    expected_audio_tracks: usize,
}

fn run_pass(
    spec: PassSpec<'_>,
    duration_seconds: f64,
    cancel: &AtomicBool,
    progress: &mut dyn FnMut(EncodeProgress),
) -> Result<(), EncodeError> {
    let (pipeline, signals) = build_pipeline(spec)?;
    pipeline
        .set_state(gst::State::Playing)
        .map_err(|error| EncodeError::Pipeline(format!("Cannot start compression: {error}")))?;
    let result = wait_for_pass(
        &pipeline,
        &pipeline.bus().expect("pipeline has a bus"),
        spec.pass,
        &signals,
        duration_seconds,
        cancel,
        progress,
    );
    let _ = pipeline.set_state(gst::State::Null);
    result
}

fn build_pipeline(spec: PassSpec<'_>) -> Result<(gst::Pipeline, PassPipelines), EncodeError> {
    let pipeline = gst::Pipeline::with_name("optima-compression");
    let source = make_element("uridecodebin")?;
    source.set_property("uri", spec.uri);
    pipeline.add(&source).map_err(|error| {
        EncodeError::Pipeline(format!("Cannot add the source decoder: {error}"))
    })?;

    let queue = make_element("queue")?;
    let videorate = make_element("videorate")?;
    let videoconvert = make_element("videoconvert")?;
    let videoscale = make_element("videoscale")?;
    let caps = gst::Caps::builder("video/x-raw")
        .field("format", "I420")
        .field("width", spec.options.width as i32)
        .field("height", spec.options.height as i32)
        .field("framerate", spec.options.frame_rate)
        .field("pixel-aspect-ratio", gst::Fraction::new(1, 1))
        .build();
    let capsfilter = gst::ElementFactory::make("capsfilter")
        .property("caps", &caps)
        .build()
        .map_err(|error| EncodeError::Pipeline(format!("Cannot create video caps: {error}")))?;
    let encoder = create_video_encoder(spec)?;
    let video_elements = [
        &queue,
        &videorate,
        &videoconvert,
        &videoscale,
        &capsfilter,
        &encoder,
    ];
    pipeline.add_many(video_elements).map_err(|error| {
        EncodeError::Pipeline(format!("Cannot build the video branch: {error}"))
    })?;
    link_elements(&queue, &videorate)?;
    link_elements(&videorate, &videoconvert)?;
    link_elements(&videoconvert, &videoscale)?;
    link_elements(&videoscale, &capsfilter)?;
    link_elements(&capsfilter, &encoder)?;

    let mux = match spec.output {
        PassOutput::Final => {
            let mux = make_element("mp4mux")?;
            let sink = make_element("filesink")?;
            sink.set_property("location", path_string(&spec.files.temporary_output)?);
            pipeline.add_many([&mux, &sink]).map_err(|error| {
                EncodeError::Pipeline(format!("Cannot build the MP4 output: {error}"))
            })?;
            link_elements(&mux, &sink)?;
            let video_pad = mux.request_pad_simple("video_0").ok_or_else(|| {
                EncodeError::Pipeline("Cannot create the MP4 video track.".into())
            })?;
            link_pads(
                encoder.static_pad("src").expect("encoder has src"),
                &video_pad,
            )?;
            Some(mux)
        }
        PassOutput::Analysis => {
            let sink = analysis_sink(spec)?;
            pipeline.add(&sink).map_err(|error| {
                EncodeError::Pipeline(format!("Cannot add pass 1 output: {error}"))
            })?;
            link_elements(&encoder, &sink)?;
            None
        }
    };

    let setup_error = Arc::new(Mutex::new(None));
    let video_linked = Arc::new(AtomicBool::new(false));
    let audio_index = Arc::new(AtomicUsize::new(0));
    let audio_linked = Arc::new(AtomicUsize::new(0));
    let callback_error = setup_error.clone();
    let callback_video = video_linked.clone();
    let callback_audio = audio_index.clone();
    let callback_linked_audio = audio_linked.clone();
    let callback_pipeline = pipeline.clone();
    let audio_streams = spec.audio_streams.to_vec();
    let audio_bitrates = spec.audio_track_bitrates.to_vec();
    let output = spec.output;
    source.connect_pad_added(move |_, pad| {
        let caps = pad.current_caps();
        let media_type = caps
            .as_ref()
            .and_then(|caps| caps.structure(0))
            .map(|structure| structure.name().to_owned())
            .unwrap_or_default();
        let result = match media_type.as_str() {
            "video/x-raw" => {
                if callback_video.swap(true, Ordering::Relaxed) {
                    Ok(())
                } else {
                    link_decode_pad(pad, &queue)
                }
            }
            "audio/x-raw" => {
                let index = callback_audio.fetch_add(1, Ordering::Relaxed);
                match audio_streams.binary_search(&index) {
                    Ok(track_position) => {
                        let result = link_audio_pad(
                            pad,
                            index,
                            audio_bitrates.get(track_position).copied().unwrap_or(0),
                            output,
                            mux.as_ref(),
                            &callback_pipeline,
                        );
                        if result.is_ok() {
                            callback_linked_audio.fetch_add(1, Ordering::Relaxed);
                        }
                        result
                    }
                    Err(_) => Ok(()),
                }
            }
            _ => Ok(()),
        };
        if let Err(error) = result {
            record_setup_error(&callback_error, error);
        }
    });
    Ok((
        pipeline,
        PassPipelines {
            setup_error,
            video_linked,
            audio_linked,
            expected_audio_tracks: spec.audio_streams.len(),
        },
    ))
}

fn analysis_sink(spec: PassSpec<'_>) -> Result<gst::Element, EncodeError> {
    if spec.options.codec == VideoCodec::H264 {
        return make_element("fakesink");
    }
    let sink = make_element("filesink")?;
    sink.set_property("location", path_string(&spec.files.analysis_output)?);
    sink.set_property("async", false);
    Ok(sink)
}

fn create_video_encoder(spec: PassSpec<'_>) -> Result<gst::Element, EncodeError> {
    match spec.options.codec {
        VideoCodec::H264 => {
            let encoder = make_element("x264enc")?;
            encoder.set_property_from_str("pass", if spec.pass == 1 { "pass1" } else { "pass2" });
            encoder.set_property("bitrate", spec.video_bitrate_bps.div_ceil(1000));
            encoder.set_property_from_str("speed-preset", "medium");
            encoder.set_property(
                "multipass-cache-file",
                path_string(&spec.files.encoder_cache)?,
            );
            Ok(encoder)
        }
        VideoCodec::Av1 => match spec.options.av1_encoder.expect("AV1 encoder selected") {
            Av1Encoder::Svt => {
                let encoder = make_element("svtav1enc")?;
                encoder.set_property("target-bitrate", spec.video_bitrate_bps.div_ceil(1000));
                encoder.set_property("preset", 10u32);
                Ok(encoder)
            }
            Av1Encoder::Rav1e => {
                let bitrate = i32::try_from(spec.video_bitrate_bps).map_err(|_| {
                    EncodeError::InvalidOptions("The target size is too large for rav1e.".into())
                })?;
                let encoder = make_element("rav1e")?;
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

fn link_decode_pad(pad: &gst::Pad, queue: &gst::Element) -> Result<(), EncodeError> {
    let sink = queue
        .static_pad("sink")
        .ok_or_else(|| EncodeError::Pipeline("Video queue has no sink pad.".into()))?;
    link_pads(pad.clone(), &sink)
}

fn link_audio_pad(
    pad: &gst::Pad,
    index: usize,
    bitrate_bps: u32,
    output: PassOutput,
    mux: Option<&gst::Element>,
    pipeline: &gst::Pipeline,
) -> Result<(), EncodeError> {
    let queue = make_element("queue")?;
    let convert = make_element("audioconvert")?;
    let resample = make_element("audioresample")?;
    let mut elements = vec![queue.clone(), convert.clone(), resample.clone()];
    let analysis_sink = if matches!(output, PassOutput::Final) {
        let encoder = make_element("avenc_aac")?;
        encoder.set_property("bitrate", bitrate_bps as i32);
        elements.push(encoder);
        None
    } else {
        let sink = make_element("fakesink")?;
        elements.push(sink.clone());
        Some(sink)
    };
    pipeline
        .add_many(elements.iter().collect::<Vec<_>>())
        .map_err(|error| {
            EncodeError::Pipeline(format!("Cannot add audio track {index}: {error}"))
        })?;
    for element in &elements {
        element.sync_state_with_parent().map_err(|error| {
            EncodeError::Pipeline(format!("Cannot start audio track {index}: {error}"))
        })?;
    }
    link_decode_pad(pad, &queue)?;
    link_elements(&queue, &convert)?;
    link_elements(&convert, &resample)?;
    if matches!(output, PassOutput::Final) {
        let encoder = elements[3].clone();
        link_elements(&resample, &encoder)?;
        let mux = mux.expect("final pass has an MP4 mux");
        let pad = mux
            .request_pad_simple(&format!("audio_{index}"))
            .ok_or_else(|| EncodeError::Pipeline(format!("Cannot create audio track {index}.")))?;
        link_pads(
            encoder.static_pad("src").expect("AAC encoder has src"),
            &pad,
        )?;
    } else {
        link_elements(
            &resample,
            &analysis_sink.expect("analysis pass has an audio sink"),
        )?;
    }
    Ok(())
}

fn record_setup_error(error: &Arc<Mutex<Option<String>>>, failure: EncodeError) {
    let mut guard = error.lock().unwrap_or_else(|error| error.into_inner());
    if guard.is_none() {
        *guard = Some(failure.to_string());
    }
}

fn wait_for_pass(
    pipeline: &gst::Pipeline,
    bus: &gst::Bus,
    pass: u8,
    signals: &PassPipelines,
    duration_seconds: f64,
    cancel: &AtomicBool,
    progress: &mut dyn FnMut(EncodeProgress),
) -> Result<(), EncodeError> {
    loop {
        if cancel.load(Ordering::Relaxed) {
            return Err(EncodeError::Cancelled);
        }
        if let Some(error) = signals
            .setup_error
            .lock()
            .unwrap_or_else(|error| error.into_inner())
            .clone()
        {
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
            progress(EncodeProgress {
                pass,
                fraction: overall as f32,
            });
        }
    }
    if cancel.load(Ordering::Relaxed) {
        return Err(EncodeError::Cancelled);
    }
    if let Some(error) = signals
        .setup_error
        .lock()
        .unwrap_or_else(|error| error.into_inner())
        .clone()
    {
        return Err(EncodeError::Pipeline(error));
    }
    if !signals.video_linked.load(Ordering::Relaxed) {
        return Err(EncodeError::Media(
            "The source did not provide a decodable video stream.".into(),
        ));
    }
    if signals.audio_linked.load(Ordering::Relaxed) != signals.expected_audio_tracks {
        return Err(EncodeError::Media(
            "The source did not provide every selected audio stream.".into(),
        ));
    }
    Ok(())
}

#[cfg(test)]
#[path = "compress_tests.rs"]
mod tests;
