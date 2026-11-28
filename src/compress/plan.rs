use gstreamer as gst;

use crate::EncodingOptions;
use crate::media::VideoFile;

use super::EncodeError;

const MEBIBYTE: f64 = 1024.0 * 1024.0;
const CONTAINER_RESERVE_BYTES: u64 = 64 * 1024;
const AUDIO_BITRATE_BPS: u64 = 128_000;
const MIN_VIDEO_BITRATE_BPS: u64 = 100_000;
const MIN_OUTPUT_DIMENSION: u32 = 16;

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct BitratePlan {
    pub total_bitrate_bps: u32,
    pub video_bitrate_bps: u32,
    pub audio_bitrate_bps: u32,
    pub audio_track_bitrates: Vec<u32>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum VideoCodec {
    H264,
    Av1,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Av1Encoder {
    Svt,
    Rav1e,
}

#[derive(Debug, Clone)]
pub(super) struct ResolvedOptions {
    pub codec: VideoCodec,
    pub av1_encoder: Option<Av1Encoder>,
    pub frame_rate: gst::Fraction,
    pub width: u32,
    pub height: u32,
    pub bitrate: BitratePlan,
}

pub(super) fn bitrate_plan(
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

pub(super) fn resolve_options(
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

pub(super) fn output_dimensions(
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
    if width < MIN_OUTPUT_DIMENSION || height < MIN_OUTPUT_DIMENSION {
        return Err(EncodeError::InvalidOptions(
            "The selected resolution is too small.".into(),
        ));
    }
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

pub(super) fn corrected_av1_bitrate(
    target_bps: u32,
    duration_seconds: f64,
    analysis_bytes: u64,
) -> u32 {
    let desired_bytes = target_bps as f64 * duration_seconds / 8.0;
    (target_bps as f64 * desired_bytes / analysis_bytes as f64)
        .round()
        .clamp(
            MIN_VIDEO_BITRATE_BPS as f64,
            (target_bps as f64 * 4.0).min(i32::MAX as f64),
        ) as u32
}

pub(super) fn av1_factory(encoder: Av1Encoder) -> &'static str {
    match encoder {
        Av1Encoder::Svt => "svtav1enc",
        Av1Encoder::Rav1e => "rav1enc",
    }
}

fn select_av1_encoder() -> Result<Av1Encoder, EncodeError> {
    if gst::ElementFactory::find(av1_factory(Av1Encoder::Svt)).is_some() {
        return Ok(Av1Encoder::Svt);
    }
    if gst::ElementFactory::find(av1_factory(Av1Encoder::Rav1e)).is_some() {
        return Ok(Av1Encoder::Rav1e);
    }
    Err(EncodeError::MissingPlugin(
        "AV1 compression requires the GStreamer svtav1enc or rav1enc encoder plugin.".into(),
    ))
}
