use std::collections::HashSet;
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};

use gstreamer as gst;

use crate::media::{self, VideoFile};

use super::EncodeRequest;
use super::files::JobFiles;
use super::pipeline::{self, PassOutput, PassSpec, SelectedAudio, StreamSelection, run_pass};
use super::plan::{self, VideoCodec, VideoEncoder};
use super::{EncodeError, EncodeReport};

pub(super) struct EncodeJob {
    options: plan::ResolvedOptions,
    uri: String,
    selection: StreamSelection,
    files: JobFiles,
}

impl EncodeJob {
    fn spec(&self, output: PassOutput, video_bitrate_bps: u32) -> PassSpec<'_> {
        PassSpec {
            uri: &self.uri,
            options: &self.options,
            selection: &self.selection,
            video_bitrate_bps,
            output,
            files: &self.files,
        }
    }
}

pub(super) fn prepare_job(
    request: &EncodeRequest,
    output_directory: &Path,
    cancel: &AtomicBool,
) -> Result<EncodeJob, EncodeError> {
    gst::init().map_err(|source| EncodeError::GStreamerInit { source })?;
    let prepared = plan::prepare_options(&request.options)?;
    let encoder = resolve_encoder(prepared.codec)?;
    let audio_stream_indices = selected_audio_indices(&request.audio_stream_indices);
    let video = probe_source(request)?;

    if cancel.load(Ordering::Relaxed) {
        return Err(EncodeError::Cancelled);
    }

    let resolved = plan::resolve_options(prepared, encoder, &video, audio_stream_indices.len())?;
    let audio_track_bitrates = &resolved.bitrate.audio_track_bitrates;
    let selection = stream_selection(&video, &audio_stream_indices, audio_track_bitrates)?;

    require_elements(encoder, &audio_stream_indices)?;
    let uri = source_uri(&request.source)?;
    let files = JobFiles::new(output_directory, &request.source)?;

    Ok(EncodeJob {
        options: resolved,
        uri,
        selection,
        files,
    })
}

pub(super) fn run_analysis_pass(
    job: &EncodeJob,
    cancel: &AtomicBool,
    progress: &mut dyn FnMut(u8, f32),
) -> Result<u64, EncodeError> {
    progress(1, 0.0);
    let video_bitrate_bps = job.options.bitrate.video_bitrate_bps;
    let spec = job.spec(PassOutput::Analysis, video_bitrate_bps);
    run_pass(spec, job.options.duration_seconds, cancel, progress)?;

    if cancel.load(Ordering::Relaxed) {
        return Err(EncodeError::Cancelled);
    }

    let analysis_bytes = job.files.pass1_bytes(job.options.encoder)?;
    if analysis_bytes == 0 {
        return Err(EncodeError::AnalysisMissing);
    }

    Ok(analysis_bytes)
}

pub(super) fn run_final_pass(
    job: EncodeJob,
    analysis_bytes: u64,
    cancel: &AtomicBool,
    progress: &mut dyn FnMut(u8, f32),
) -> Result<EncodeReport, EncodeError> {
    progress(2, 0.0);
    let video_bitrate_bps = final_video_bitrate(
        job.options.encoder,
        job.options.bitrate.video_bitrate_bps,
        job.options.duration_seconds,
        analysis_bytes,
    );
    let spec = job.spec(PassOutput::Final, video_bitrate_bps);
    run_pass(spec, job.options.duration_seconds, cancel, progress)?;

    if cancel.load(Ordering::Relaxed) {
        return Err(EncodeError::Cancelled);
    }

    let output_path = job.files.finalize()?;
    if cancel.load(Ordering::Relaxed) {
        if let Err(error) = std::fs::remove_file(&output_path) {
            eprintln!("Cannot remove the cancelled output {output_path:?}: {error}");
        }

        return Err(EncodeError::Cancelled);
    }

    Ok(EncodeReport { output_path })
}

fn final_video_bitrate(
    encoder: VideoEncoder,
    planned_bps: u32,
    duration_seconds: f64,
    analysis_bytes: u64,
) -> u32 {
    match encoder {
        VideoEncoder::H264 => planned_bps,
        VideoEncoder::Av1(_) => {
            plan::corrected_av1_bitrate(planned_bps, duration_seconds, analysis_bytes)
        }
    }
}

fn resolve_encoder(codec: VideoCodec) -> Result<VideoEncoder, EncodeError> {
    match codec {
        VideoCodec::H264 => Ok(VideoEncoder::H264),
        VideoCodec::Av1 => Ok(VideoEncoder::Av1(plan::select_av1_encoder()?)),
    }
}

fn selected_audio_indices(requested: &[usize]) -> Vec<usize> {
    let mut seen = HashSet::new();
    requested
        .iter()
        .copied()
        .filter(|index| seen.insert(*index))
        .collect()
}

fn stream_selection(
    video: &VideoFile,
    audio_stream_indices: &[usize],
    audio_track_bitrates: &[u32],
) -> Result<StreamSelection, EncodeError> {
    let audio = audio_stream_indices
        .iter()
        .enumerate()
        .map(|(position, index)| {
            let track = video
                .audio_tracks()
                .get(*index)
                .ok_or(EncodeError::AudioSelectionStale)?;
            let bitrate_bps = audio_track_bitrates
                .get(position)
                .copied()
                .ok_or(EncodeError::AudioSelectionStale)?;
            Ok(SelectedAudio {
                stream_id: track.stream_id.clone(),
                ordinal: *index,
                bitrate_bps,
            })
        })
        .collect::<Result<Vec<_>, EncodeError>>()?;

    Ok(StreamSelection {
        video_stream_id: video.video_stream_id().map(str::to_owned),
        audio,
    })
}

fn require_elements(
    encoder: VideoEncoder,
    audio_stream_indices: &[usize],
) -> Result<(), EncodeError> {
    for name in pipeline::SOURCE_ELEMENTS {
        require_element(name)?;
    }
    if !audio_stream_indices.is_empty() {
        for name in pipeline::AUDIO_ELEMENTS {
            require_element(name)?;
        }
    }
    require_element(encoder.factory())
}

fn require_element(name: &'static str) -> Result<(), EncodeError> {
    let is_installed = gst::ElementFactory::find(name).is_some();
    if !is_installed {
        return Err(EncodeError::MissingPlugin { name });
    }

    Ok(())
}

fn source_uri(source: &Path) -> Result<String, EncodeError> {
    let absolute = source
        .canonicalize()
        .map_err(|source| EncodeError::SourceUnreadable { source })?;

    gst::glib::filename_to_uri(absolute, None)
        .map(|uri| uri.to_string())
        .map_err(|source| EncodeError::SourceUri { source })
}

fn probe_source(request: &EncodeRequest) -> Result<VideoFile, EncodeError> {
    let batch = media::inspect_files(vec![request.source.clone()])
        .map_err(|source| EncodeError::Inspect { source })?;

    if let Some(rejection) = batch.rejected.into_iter().next() {
        return Err(EncodeError::Rejected {
            source: rejection.error,
        });
    }
    batch
        .videos
        .into_iter()
        .next()
        .ok_or(EncodeError::NotAVideo)
}
