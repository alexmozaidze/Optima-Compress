use gstreamer as gst;

use crate::EncodingOptions;

use super::EncodeError;
use super::VideoCodec;

// NOTE: the frame-rate, size and resolution lists name their custom entry last at index 3; codec-labels holds no custom entry.
const CUSTOM_OPTION: i32 = 3;

#[derive(Debug, Clone, Copy)]
pub(in crate::compress) struct PreparedOptions {
    pub codec: VideoCodec,
    pub frame_rate: gst::Fraction,
    pub target_mebibytes: f64,
    pub resolution: ResolutionRequest,
}

#[derive(Debug, Clone, Copy)]
pub(in crate::compress) enum ResolutionRequest {
    PresetHeight(u32),
    Bounded {
        maximum_width: f64,
        maximum_height: f64,
    },
}

pub(in crate::compress) fn prepare_options(
    options: &EncodingOptions,
) -> Result<PreparedOptions, EncodeError> {
    Ok(PreparedOptions {
        codec: decode_codec(options.codec)?,
        frame_rate: decode_frame_rate(options)?,
        target_mebibytes: decode_target_mebibytes(options)?,
        resolution: decode_resolution(options)?,
    })
}

fn decode_codec(codec: i32) -> Result<VideoCodec, EncodeError> {
    match codec {
        0 => Ok(VideoCodec::H264),
        1 => Ok(VideoCodec::Av1),
        _ => Err(EncodeError::UnsupportedCodec),
    }
}

fn decode_frame_rate(options: &EncodingOptions) -> Result<gst::Fraction, EncodeError> {
    if options.frame_rate == CUSTOM_OPTION {
        let custom = parse_positive_number(&options.custom_frame_rate, "frame rate")?;

        return gst::Fraction::approximate_f64(custom).ok_or(EncodeError::FrameRateOutOfRange);
    }

    match options.frame_rate {
        0 => Ok(gst::Fraction::new(60, 1)),
        1 => Ok(gst::Fraction::new(30, 1)),
        2 => Ok(gst::Fraction::new(15, 1)),
        _ => Err(EncodeError::UnsupportedFrameRate),
    }
}

fn decode_target_mebibytes(options: &EncodingOptions) -> Result<f64, EncodeError> {
    match options.size {
        0 => Ok(20.0),
        1 => Ok(25.0),
        2 => Ok(64.0),
        CUSTOM_OPTION => parse_positive_number(&options.custom_size, "target size"),
        _ => Err(EncodeError::UnsupportedTargetSize),
    }
}

fn decode_resolution(options: &EncodingOptions) -> Result<ResolutionRequest, EncodeError> {
    if options.resolution == CUSTOM_OPTION {
        let maximum_width = parse_positive_number(&options.custom_width, "width")?;
        let maximum_height = parse_positive_number(&options.custom_height, "height")?;
        let is_too_large = maximum_width > u32::MAX as f64 || maximum_height > u32::MAX as f64;
        if is_too_large {
            return Err(EncodeError::CustomResolutionTooLarge);
        }

        return Ok(ResolutionRequest::Bounded {
            maximum_width,
            maximum_height,
        });
    }

    match options.resolution {
        0 => Ok(ResolutionRequest::PresetHeight(480)),
        1 => Ok(ResolutionRequest::PresetHeight(720)),
        2 => Ok(ResolutionRequest::PresetHeight(1080)),
        _ => Err(EncodeError::UnsupportedResolution),
    }
}

fn parse_positive_number(value: &str, field: &'static str) -> Result<f64, EncodeError> {
    let number = value
        .trim()
        .parse::<f64>()
        .map_err(|_| EncodeError::OptionNotANumber { field })?;
    let is_usable = number.is_finite() && number > 0.0;
    if !is_usable {
        return Err(EncodeError::OptionNotPositiveFinite { field });
    }

    Ok(number)
}
