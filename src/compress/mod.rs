use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};

use gstreamer as gst;

use crate::EncodingOptions;
use crate::media::VideoFile;

mod files;
mod pipeline;
mod plan;

pub(crate) use files::default_output_directory;
use pipeline::{PassOutput, PassSpec, SelectedAudio, StreamSelection, run_pass};

#[derive(Debug, thiserror::Error)]
pub(crate) enum EncodeError {
    #[error("Compression was cancelled.")]
    Cancelled,
    #[error("Invalid compression options: {0}")]
    InvalidOptions(String),
    #[error("Compression requires the GStreamer {0} plugin.")]
    MissingPlugin(String),
    #[error("AV1 compression requires the GStreamer svtav1enc or rav1enc encoder plugin.")]
    MissingAv1Encoder,
    #[error("Unusable source video: {0}")]
    Media(String),
    #[error("Compression failed: {0}")]
    Pipeline(String),
    #[error("Cannot create the output directory: {0}")]
    OutputDirectory(#[source] std::io::Error),
    #[error("Cannot create a temporary compression directory: {0}")]
    TemporaryDirectory(#[source] std::io::Error),
    #[error("Cannot read the compressed video: {0}")]
    ReadOutput(#[source] std::io::Error),
    #[error(
        "Cannot finalize the compressed video at {destination}: {source}. \
         The encoded file is at {temporary}."
    )]
    Finalize {
        destination: PathBuf,
        temporary: PathBuf,
        #[source]
        source: std::io::Error,
    },
    #[error("The compression path is not valid UTF-8.")]
    NonUtf8Path,
    #[error("Cannot find the home directory for compressed videos.")]
    MissingHomeDirectory,
}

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
}

#[derive(Debug)]
pub(crate) struct EncodeRequest {
    pub source: PathBuf,
    pub options: EncodingOptions,
    pub audio_stream_indices: Vec<usize>,
}

pub(crate) fn encode(
    request: &EncodeRequest,
    output_directory: &Path,
    cancel: &AtomicBool,
    progress: &mut dyn FnMut(EncodeProgress),
) -> Result<EncodeReport, EncodeError> {
    if cancel.load(Ordering::Relaxed) {
        return Err(EncodeError::Cancelled);
    }
    gst::init()
        .map_err(|error| EncodeError::Pipeline(format!("Cannot initialize GStreamer: {error}")))?;
    let audio_stream_indices = selected_audio_indices(&request.audio_stream_indices);
    let video = probe_source(request)?;
    if cancel.load(Ordering::Relaxed) {
        return Err(EncodeError::Cancelled);
    }
    check_audio_stream_indices(&video, &audio_stream_indices)?;
    let resolved = plan::resolve_options(&request.options, &video, audio_stream_indices.len())?;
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
    if !audio_stream_indices.is_empty() {
        require_elements(&["audioconvert", "audioresample", "avenc_aac"])?;
    }
    if resolved.codec == plan::VideoCodec::H264 {
        require_elements(&["x264enc"])?;
    }

    let source = request
        .source
        .canonicalize()
        .map_err(|error| EncodeError::Media(format!("Cannot read the source video: {error}")))?;
    let uri = gst::glib::filename_to_uri(source, None)
        .map_err(|error| EncodeError::Media(format!("Cannot open the source video: {error}")))?;
    let selection = select_streams(
        &video,
        &audio_stream_indices,
        &resolved.bitrate.audio_track_bitrates,
    );
    let duration_seconds = video
        .duration()
        .expect("duration checked while resolving options")
        .nseconds() as f64
        / 1_000_000_000.0;
    let files = files::JobFiles::new(output_directory, &request.source)?;
    progress(EncodeProgress {
        pass: 1,
        fraction: 0.0,
    });
    run_pass(
        PassSpec {
            uri: &uri,
            options: &resolved,
            selection: &selection,
            video_bitrate_bps: resolved.bitrate.video_bitrate_bps,
            output: PassOutput::Analysis,
            files: &files,
        },
        duration_seconds,
        cancel,
        progress,
    )?;
    if cancel.load(Ordering::Relaxed) {
        return Err(EncodeError::Cancelled);
    }
    let analysis_bytes = files.pass1_bytes(resolved.codec);
    if analysis_bytes == 0 {
        return Err(EncodeError::Pipeline(
            "Pass 1 did not produce encoder analysis data.".into(),
        ));
    }

    let final_video_bitrate = match resolved.codec {
        plan::VideoCodec::Av1 => plan::corrected_av1_bitrate(
            resolved.bitrate.video_bitrate_bps,
            duration_seconds,
            analysis_bytes,
        ),
        plan::VideoCodec::H264 => resolved.bitrate.video_bitrate_bps,
    };
    progress(EncodeProgress {
        pass: 2,
        fraction: 0.5,
    });
    run_pass(
        PassSpec {
            uri: &uri,
            options: &resolved,
            selection: &selection,
            video_bitrate_bps: final_video_bitrate,
            output: PassOutput::Final,
            files: &files,
        },
        duration_seconds,
        cancel,
        progress,
    )?;
    if cancel.load(Ordering::Relaxed) {
        return Err(EncodeError::Cancelled);
    }
    #[cfg(not(test))]
    let (output_path, _output_bytes) = files.finalize()?;
    #[cfg(test)]
    let (output_path, output_bytes) = files.finalize()?;
    if cancel.load(Ordering::Relaxed) {
        let _ = std::fs::remove_file(&output_path);
        return Err(EncodeError::Cancelled);
    }
    progress(EncodeProgress {
        pass: 2,
        fraction: 1.0,
    });
    Ok(EncodeReport {
        output_path,
        #[cfg(test)]
        output_bytes,
        #[cfg(test)]
        analysis_bytes,
    })
}

fn selected_audio_indices(requested: &[usize]) -> Vec<usize> {
    let mut seen = HashSet::new();
    requested
        .iter()
        .copied()
        .filter(|index| seen.insert(*index))
        .collect()
}

fn check_audio_stream_indices(
    video: &VideoFile,
    audio_stream_indices: &[usize],
) -> Result<(), EncodeError> {
    if audio_stream_indices
        .iter()
        .all(|index| *index < video.audio_tracks().len())
    {
        return Ok(());
    }
    Err(EncodeError::Media(
        "The selected audio tracks no longer match the source streams.".into(),
    ))
}

fn select_streams(
    video: &VideoFile,
    audio_stream_indices: &[usize],
    audio_bitrates: &[u32],
) -> StreamSelection {
    let audio = audio_stream_indices
        .iter()
        .enumerate()
        .map(|(position, index)| {
            let track = &video.audio_tracks()[*index];
            SelectedAudio {
                stream_id: track.stream_id.clone(),
                ordinal: *index,
                bitrate_bps: audio_bitrates.get(position).copied().unwrap_or(0),
            }
        })
        .collect();
    StreamSelection {
        video_stream_id: video.video_stream_id().map(str::to_owned),
        audio,
    }
}

fn require_elements(names: &[&str]) -> Result<(), EncodeError> {
    if let Some(name) = names
        .iter()
        .find(|name| gst::ElementFactory::find(name).is_none())
    {
        return Err(EncodeError::MissingPlugin(name.to_string()));
    }
    Ok(())
}

fn probe_source(request: &EncodeRequest) -> Result<VideoFile, EncodeError> {
    let batch = crate::media::inspect_files(vec![request.source.clone()])
        .map_err(|error| EncodeError::Media(error.to_string()))?;
    if let Some(rejection) = batch.rejected.first() {
        return Err(EncodeError::Media(rejection.error.to_string()));
    }
    batch.videos.into_iter().next().ok_or_else(|| {
        EncodeError::Media("The selected source is not a video with a decodable stream.".into())
    })
}

#[cfg(test)]
#[path = "../compress_tests.rs"]
mod tests;
