use gstreamer as gst;

use crate::media::VideoFile;

use super::EncodeError;

mod bitrate;
mod dimensions;
mod options;

pub(super) use bitrate::{BitrateBudget, BitratePlan, bitrate_plan, corrected_av1_bitrate};
pub(super) use dimensions::{SourceSize, output_dimensions};
pub(super) use options::{PreparedOptions, prepare_options};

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

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum VideoEncoder {
    H264,
    Av1(Av1Encoder),
}

impl VideoEncoder {
    pub(super) fn factory(self) -> &'static str {
        match self {
            Self::H264 => "x264enc",
            Self::Av1(encoder) => av1_factory(encoder),
        }
    }

    pub(super) fn writes_analysis_file(self) -> bool {
        matches!(self, Self::Av1(_))
    }
}

#[derive(Debug, Clone)]
pub(super) struct ResolvedOptions {
    pub encoder: VideoEncoder,
    pub frame_rate: gst::Fraction,
    pub width: u32,
    pub height: u32,
    pub duration_seconds: f64,
    pub bitrate: BitratePlan,
}

pub(super) fn resolve_options(
    prepared: PreparedOptions,
    encoder: VideoEncoder,
    video: &VideoFile,
    audio_track_count: usize,
) -> Result<ResolvedOptions, EncodeError> {
    let duration_seconds = video
        .duration()
        .map(|duration| duration.nseconds() as f64 / 1_000_000_000.0)
        .ok_or(EncodeError::DurationMissing)?;
    let (width, height) = output_dimensions(
        SourceSize {
            width: video.width(),
            height: video.height(),
        },
        prepared.resolution,
    )?;
    let bitrate = bitrate_plan(BitrateBudget {
        target_mebibytes: prepared.target_mebibytes,
        duration_seconds,
        audio_track_count,
    })?;
    Ok(ResolvedOptions {
        encoder,
        frame_rate: prepared.frame_rate,
        width,
        height,
        duration_seconds,
        bitrate,
    })
}

pub(super) fn av1_factory(encoder: Av1Encoder) -> &'static str {
    match encoder {
        Av1Encoder::Svt => "svtav1enc",
        Av1Encoder::Rav1e => "rav1enc",
    }
}

pub(super) fn select_av1_encoder() -> Result<Av1Encoder, EncodeError> {
    for encoder in [Av1Encoder::Svt, Av1Encoder::Rav1e] {
        let is_installed = gst::ElementFactory::find(av1_factory(encoder)).is_some();
        if is_installed {
            return Ok(encoder);
        }
    }

    Err(EncodeError::MissingAv1Encoder)
}
